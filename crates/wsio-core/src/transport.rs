use std::{
    iter,
    sync::Arc,
    time::Duration,
};

use futures_util::{
    Sink,
    SinkExt,
};
use tokio::{
    select,
    sync::{
        OwnedSemaphorePermit,
        Semaphore,
    },
    time::timeout,
};
use tungstenite::{
    Message,
    protocol::WebSocketConfig,
};

use crate::{
    error::{
        WsIoError,
        WsIoResult,
    },
    packet::{
        WsIoPacket,
        codecs::WsIoPacketCodec,
        transformers::WsIoPacketTransformer,
    },
};

/// Bounds how long a flush can be deferred while more messages are already queued.
const WRITE_BATCH_SIZE: usize = 64;

enum CompletedWebSocketTask {
    Read,
    Write,
}

const DEFAULT_BUFFER_SIZE: usize = 8 * 1024;

/// Default message capacity of each internal channel.
pub const DEFAULT_CHANNEL_CAPACITY: usize = 2048;

/// Default maximum outgoing Binary payload size after packet transformation, excluding frame headers.
pub const DEFAULT_MAX_OUTGOING_MESSAGE_SIZE: usize = 2 * 1024 * 1024;

/// Default per-connection byte budget of [`PendingEventBudget`].
///
/// Four default-sized maximum messages (16 MiB each), so a burst of large events still pipelines
/// while a slow handler stops further reads.
pub const DEFAULT_MAX_PENDING_EVENT_BYTES: usize = 64 * 1024 * 1024;

/// Write-buffer bytes reserved beyond an outgoing payload: the maximum masked frame header (14 bytes)
/// plus room for queued control frames.
pub const OUTGOING_FRAME_OVERHEAD: usize = 14 + 256;

/// Returns the WebSocket configuration shared by servers and clients.
///
/// It passes [`validate_transport_config`] with [`DEFAULT_MAX_OUTGOING_MESSAGE_SIZE`].
pub fn default_websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_frame_size(Some(8 * 1024 * 1024))
        .max_message_size(Some(16 * 1024 * 1024))
        .max_write_buffer_size(DEFAULT_BUFFER_SIZE + DEFAULT_MAX_OUTGOING_MESSAGE_SIZE + OUTGOING_FRAME_OVERHEAD)
        .read_buffer_size(DEFAULT_BUFFER_SIZE)
        .write_buffer_size(DEFAULT_BUFFER_SIZE)
}

/// Encodes and transforms a packet into a Binary message.
///
/// # Errors
///
/// Returns [`WsIoError::MessageTooLarge`] if the transformed bytes exceed `max_outgoing_message_size`.
pub async fn encode_packet_to_message(
    packet_codec: &WsIoPacketCodec,
    packet_transformer: &WsIoPacketTransformer,
    max_outgoing_message_size: usize,
    packet: &WsIoPacket,
) -> WsIoResult<Message> {
    let bytes = packet_codec.encode(packet)?;
    let bytes = packet_transformer.encode(bytes).await?;
    if bytes.len() > max_outgoing_message_size {
        return Err(WsIoError::MessageTooLarge {
            limit: max_outgoing_message_size,
            limit_name: "max_outgoing_message_size",
            size: bytes.len(),
        });
    }

    Ok(Message::Binary(bytes))
}

/// Writes queued messages until the channel closes, a write fails, or a Close frame is sent.
///
/// Messages already queued are fed without flushing, up to a batch, and flushed once, which saves a
/// write per message under load. Feeding without flushing is safe: tungstenite writes its buffer out
/// once it exceeds `write_buffer_size`, and a blocked write makes the next `poll_ready` drain it, so
/// each feed starts with at most `write_buffer_size` buffered bytes, which
/// [`validate_transport_config`] leaves room for. Messages are taken one at a time, so a slow socket
/// keeps the channel full and backpressure reaches producers as without batching. Messages queued
/// behind a Close frame are discarded.
pub async fn write_websocket_messages<W>(mut message_rx: tokio::sync::mpsc::Receiver<Message>, mut writer: W)
where
    W: Sink<Message> + Unpin,
{
    while let Some(first) = message_rx.recv().await {
        // `take` bounds how many messages leave the channel, so nothing is dequeued past the batch.
        let batch = iter::once(first)
            .chain(iter::from_fn(|| message_rx.try_recv().ok()))
            .take(WRITE_BATCH_SIZE);

        for message in batch {
            let is_close = matches!(message, Message::Close(_));
            if writer.feed(message).await.is_err() {
                #[cfg(feature = "tracing")]
                tracing::debug!("WebSocket write task failed to send message");
                return;
            }

            if is_close {
                #[cfg(feature = "tracing")]
                tracing::debug!("WebSocket write task sent close frame");
                let _ = writer.close().await;
                return;
            }
        }

        if writer.flush().await.is_err() {
            #[cfg(feature = "tracing")]
            tracing::debug!("WebSocket write task failed to flush messages");
            return;
        }
    }
}

/// Waits for either transport task to finish, then aborts and joins the other.
/// If neither finishes within `shutdown_timeout`, aborts and joins both.
pub async fn shutdown_websocket_stream_tasks(
    mut read_task: tokio::task::JoinHandle<()>,
    mut write_task: tokio::task::JoinHandle<()>,
    shutdown_timeout: Duration,
) {
    let graceful_shutdown = timeout(shutdown_timeout, async {
        select! {
            _ = &mut read_task => CompletedWebSocketTask::Read,
            _ = &mut write_task => CompletedWebSocketTask::Write,
        }
    })
    .await;

    match graceful_shutdown {
        Ok(CompletedWebSocketTask::Read) => {
            write_task.abort();
            let _ = write_task.await;
        },
        Ok(CompletedWebSocketTask::Write) => {
            read_task.abort();
            let _ = read_task.await;
        },
        Err(_) => {
            #[cfg(feature = "tracing")]
            tracing::warn!(
                timeout_ms = u64::try_from(shutdown_timeout.as_millis()).unwrap_or(u64::MAX),
                "graceful WebSocket shutdown timed out; aborting tasks"
            );

            read_task.abort();
            write_task.abort();
            let _ = read_task.await;
            let _ = write_task.await;
        },
    }
}

/// A received event queued for dispatch with its [`PendingEventBudget`] charge.
pub type PendingEvent = (WsIoPacket, OwnedSemaphorePermit);

/// Per-connection byte budget for received events waiting in the dispatch queue.
///
/// Each event is charged the length of the codec input (the transformer output), held until its
/// dispatch finishes or it is dropped. This bounds the backlog, not exact memory: the decoded key
/// and any data a custom codec expands are allocated outside the charge. An event larger than the budget is charged the
/// whole budget, so it waits for all others and blocks later ones while queued. The read loop awaits
/// [`Self::acquire`], so an exhausted budget stops reading the socket.
#[derive(Debug)]
pub struct PendingEventBudget {
    max_bytes: u32,
    semaphore: Arc<Semaphore>,
}

impl PendingEventBudget {
    /// `max_bytes` above `u32::MAX` is clamped; [`validate_transport_config`] rejects such values earlier.
    pub fn new(max_bytes: usize) -> Self {
        let max_bytes = u32::try_from(max_bytes).unwrap_or(u32::MAX);
        Self {
            max_bytes,
            semaphore: Arc::new(Semaphore::new(max_bytes as usize)),
        }
    }

    /// Waits until the budget can hold `size` bytes.
    ///
    /// Pass the codec input length: zero-copy decoding keeps that buffer alive for as long as the
    /// payload slice, so the payload length alone would undercount it.
    #[expect(clippy::missing_panics_doc, reason = "the semaphore is never closed")]
    pub async fn acquire(&self, size: usize) -> OwnedSemaphorePermit {
        let permits = u32::try_from(size).unwrap_or(u32::MAX).min(self.max_bytes);
        Arc::clone(&self.semaphore)
            .acquire_many_owned(permits)
            .await
            .expect("pending event semaphore is never closed")
    }
}

/// Validates channel capacity, the pending event budget, and the outgoing WebSocket buffer limits.
///
/// tungstenite buffers up to `write_buffer_size` bytes before flushing, so
/// `max_write_buffer_size` must also fit one maximum outgoing message plus
/// [`OUTGOING_FRAME_OVERHEAD`]; otherwise sending it can fail while earlier data
/// is still buffered.
///
/// # Errors
///
/// Returns [`WsIoError::InvalidConfig`] when a limit is out of range, too small, or overflows.
pub fn validate_transport_config(
    config: &WebSocketConfig,
    channel_capacity: usize,
    max_outgoing_message_size: usize,
    max_pending_event_bytes: usize,
) -> WsIoResult<()> {
    if channel_capacity == 0 || channel_capacity > Semaphore::MAX_PERMITS {
        return Err(WsIoError::invalid_config(format!(
            "channel_capacity must be between 1 and {}",
            Semaphore::MAX_PERMITS
        )));
    }

    if max_pending_event_bytes == 0 || u32::try_from(max_pending_event_bytes).is_err() {
        return Err(WsIoError::invalid_config(format!(
            "max_pending_event_bytes must be between 1 and {}",
            u32::MAX
        )));
    }

    if max_outgoing_message_size == 0 {
        return Err(WsIoError::invalid_config(
            "max_outgoing_message_size must be greater than zero",
        ));
    }

    let required = config
        .write_buffer_size
        .checked_add(max_outgoing_message_size)
        .and_then(|size| size.checked_add(OUTGOING_FRAME_OVERHEAD))
        .ok_or_else(|| WsIoError::invalid_config("outgoing WebSocket buffer size calculation overflowed"))?;

    if config.max_write_buffer_size < required {
        return Err(WsIoError::invalid_config(format!(
            "websocket_config.max_write_buffer_size ({}) must be at least {required} bytes for write_buffer_size ({}) and max_outgoing_message_size ({max_outgoing_message_size})",
            config.max_write_buffer_size, config.write_buffer_size
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;

    #[tokio::test]
    async fn writer_delivers_every_message_across_batches_and_stops_at_close() {
        let binary = |index: u8| Message::Binary(Bytes::from(vec![index]));
        for close_at in [None, Some(WRITE_BATCH_SIZE)] {
            let (message_tx, message_rx) = tokio::sync::mpsc::channel(WRITE_BATCH_SIZE * 2);
            let total = u8::try_from(WRITE_BATCH_SIZE + 2).unwrap();
            for index in 0..total {
                let message = if close_at == Some(usize::from(index)) {
                    Message::Close(None)
                } else {
                    binary(index)
                };

                message_tx.send(message).await.unwrap();
            }

            drop(message_tx);
            let mut written = Vec::new();
            write_websocket_messages(message_rx, &mut written).await;
            let expected: Vec<_> = match close_at {
                None => (0..total).map(binary).collect(),
                Some(close_at) => (0..total)
                    .take(close_at)
                    .map(binary)
                    .chain(iter::once(Message::Close(None)))
                    .collect(),
            };

            assert_eq!(written, expected, "close at {close_at:?}");
        }
    }

    #[cfg(feature = "packet-transformer-zstd")]
    use crate::packet::transformers::zstd::WsIoPacketZstdTransformerConfig;
    use crate::test_support::{
        TEST_TIMEOUT,
        park_until_dropped,
        tagged_transformer,
    };

    async fn spawn_parked_task() -> (tokio::task::JoinHandle<()>, tokio::sync::mpsc::UnboundedReceiver<()>) {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (alive_tx, alive_rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::task::spawn(async move {
            let _ = park_until_dropped(started_tx, alive_tx).await;
        });

        timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        (task, alive_rx)
    }

    #[tokio::test]
    async fn completion_of_either_side_aborts_and_joins_the_other() {
        for read_finishes in [false, true] {
            let (parked, mut alive) = spawn_parked_task().await;
            let completed = tokio::task::spawn(async {});
            let (read, write) = if read_finishes {
                (completed, parked)
            } else {
                (parked, completed)
            };

            timeout(
                TEST_TIMEOUT,
                shutdown_websocket_stream_tasks(read, write, Duration::from_secs(30)),
            )
            .await
            .unwrap();

            assert_eq!(
                alive.try_recv(),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn grace_timeout_aborts_and_joins_both_sides() {
        let (read, mut read_alive) = spawn_parked_task().await;
        let (write, mut write_alive) = spawn_parked_task().await;
        let start = tokio::time::Instant::now();
        shutdown_websocket_stream_tasks(read, write, Duration::from_secs(5)).await;
        assert_eq!(start.elapsed(), Duration::from_secs(5));
        assert_eq!(
            read_alive.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );

        assert_eq!(
            write_alive.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );
    }

    #[tokio::test]
    async fn oversized_pending_event_takes_the_whole_budget_instead_of_waiting_forever() {
        let budget = PendingEventBudget::new(4);
        let oversized = budget.acquire(16).await;
        let mut next = Box::pin(budget.acquire(1));
        assert!(futures_util::poll!(&mut next).is_pending());
        drop(oversized);
        let _next = timeout(TEST_TIMEOUT, next).await.unwrap();
    }

    #[test]
    fn config_validation_rejects_invalid_capacities_sizes_and_overflow() {
        let required = 8 + 16 + OUTGOING_FRAME_OVERHEAD;
        let max_capacity = Semaphore::MAX_PERMITS;
        let max_pending = u32::MAX as usize;
        for (channel_capacity, pending, write_buffer_size, max_write_buffer_size, max_outgoing_message_size, error) in [
            (1, 1, 8, required, 16, None),
            (max_capacity, max_pending, 8, required, 16, None),
            (0, 1, 8, required, 16, Some("channel_capacity")),
            (max_capacity + 1, 1, 8, required, 16, Some("channel_capacity")),
            (1, 0, 8, required, 16, Some("max_pending_event_bytes")),
            (1, max_pending + 1, 8, required, 16, Some("max_pending_event_bytes")),
            (1, 1, 8, required, 0, Some("greater than zero")),
            (1, 1, 8, required - 1, 16, Some("must be at least")),
            (1, 1, 1, usize::MAX, usize::MAX, Some("overflowed")),
            (
                1,
                1,
                0,
                usize::MAX,
                usize::MAX - OUTGOING_FRAME_OVERHEAD + 1,
                Some("overflowed"),
            ),
        ] {
            let mut config = default_websocket_config();
            config.write_buffer_size = write_buffer_size;
            config.max_write_buffer_size = max_write_buffer_size;
            let result = validate_transport_config(&config, channel_capacity, max_outgoing_message_size, pending);
            match error {
                None => result.unwrap(),
                Some(error) => assert!(
                    matches!(result, Err(WsIoError::InvalidConfig { message, .. }) if message.contains(error)),
                    "{error}"
                ),
            }
        }
    }

    #[tokio::test]
    async fn outgoing_limit_is_checked_after_transforming() {
        let packet = WsIoPacket::new_event("e", Some(WsIoPacketCodec::Msgpack.encode_data(&vec![7_u8; 8]).unwrap()));
        let mut wire = vec![0xa5];
        wire.extend_from_slice(&WsIoPacketCodec::Msgpack.encode(&packet).unwrap());
        let transformer = tagged_transformer(usize::MAX);
        for limit in [wire.len() - 1, wire.len(), wire.len() + 1] {
            let result = encode_packet_to_message(&WsIoPacketCodec::Msgpack, &transformer, limit, &packet).await;
            if limit < wire.len() {
                assert!(
                    matches!(
                        result,
                        Err(WsIoError::MessageTooLarge {
                            limit_name: "max_outgoing_message_size",
                            ..
                        })
                    ),
                    "{limit}"
                );
            } else {
                assert_eq!(result.unwrap(), Message::Binary(Bytes::copy_from_slice(&wire)));
            }
        }
    }

    #[cfg(feature = "packet-transformer-zstd")]
    #[tokio::test]
    async fn compression_can_make_an_oversized_codec_packet_fit_the_outgoing_limit() {
        let packet = WsIoPacket::new_event(
            "e",
            Some(WsIoPacketCodec::Msgpack.encode_data(&vec![0_u8; 256]).unwrap()),
        );

        let encoded = WsIoPacketCodec::Msgpack.encode(&packet).unwrap();
        assert!(encoded.len() > 64);
        let transformer = WsIoPacketTransformer::zstd(WsIoPacketZstdTransformerConfig {
            compression_threshold: 0,
            ..WsIoPacketZstdTransformerConfig::default()
        });

        let message = encode_packet_to_message(&WsIoPacketCodec::Msgpack, &transformer, 64, &packet)
            .await
            .unwrap();

        let Message::Binary(wire) = message else {
            panic!("expected binary message")
        };

        assert!(wire.len() <= 64);
        assert_eq!(transformer.decode(wire).await.unwrap(), encoded);
    }
}
