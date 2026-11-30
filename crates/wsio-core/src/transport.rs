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
use tokio_util::sync::CancellationToken;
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

/// Writes queued messages until `close` is cancelled, then ends the WebSocket with a Close frame.
///
/// Messages already queued are fed without flushing, up to a batch, and flushed once, which saves a
/// write per message under load. Feeding without flushing is safe: tungstenite writes its buffer out
/// once it exceeds `write_buffer_size`, and a blocked write makes the next `poll_ready` drain it, so
/// each feed starts with at most `write_buffer_size` buffered bytes, which
/// [`validate_transport_config`] leaves room for. Messages are taken one at a time, so a slow socket
/// keeps the channel full and backpressure reaches producers as without batching.
///
/// On cancellation the channel stops accepting messages, everything already queued is written, and
/// the Close frame follows, so closing never competes with producers for queue capacity. Every exit,
/// including a failed write, closes the sink so tungstenite can still flush a pending reply to the
/// peer's Close. `close` is cancelled when the returned future completes or is dropped, even before
/// its first poll, so the owner always learns that the transport is ending.
pub fn write_websocket_messages<W>(
    mut message_rx: tokio::sync::mpsc::Receiver<Message>,
    mut writer: W,
    close: CancellationToken,
) -> impl Future<Output = ()>
where
    W: Sink<Message> + Unpin,
{
    let cancel_on_exit = close.clone().drop_guard();
    async move {
        let _cancel_on_exit = cancel_on_exit;
        if write_until_closed(&mut message_rx, &mut writer, &close).await.is_err() {
            #[cfg(feature = "tracing")]
            tracing::debug!("WebSocket write task failed to send message");
        }

        // Signal before closing the sink: on an unwritable socket `close` blocks, and only the
        // owner's shutdown timeout can then end it.
        close.cancel();
        message_rx.close();
        let _ = writer.close().await;
    }
}

async fn write_until_closed<W>(
    message_rx: &mut tokio::sync::mpsc::Receiver<Message>,
    writer: &mut W,
    close: &CancellationToken,
) -> anyhow::Result<(), W::Error>
where
    W: Sink<Message> + Unpin,
{
    loop {
        let first = select! {
            biased;
            () = close.cancelled() => break,
            message = message_rx.recv() => match message {
                Some(message) => message,
                None => break,
            },
        };

        // `take` bounds how many messages leave the channel, so nothing is dequeued past the batch.
        let batch = iter::once(first)
            .chain(iter::from_fn(|| message_rx.try_recv().ok()))
            .take(WRITE_BATCH_SIZE);

        for message in batch {
            writer.feed(message).await?;
        }

        writer.flush().await?;
    }

    message_rx.close();
    while let Some(message) = message_rx.recv().await {
        writer.feed(message).await?;
    }

    #[cfg(feature = "tracing")]
    tracing::debug!("WebSocket write task sending close frame");
    writer.feed(Message::Close(None)).await
}

/// Completes the close handshake within one `shutdown_timeout`, then aborts and joins what is left.
///
/// The write task ends after sending Close; the read task then ends on the peer's Close reply or
/// end of stream, and keeps driving tungstenite so its own queued replies are flushed. A peer that
/// stops reading or never replies is bounded by the timeout.
pub async fn shutdown_websocket_stream_tasks(
    mut read_task: tokio::task::JoinHandle<()>,
    mut write_task: tokio::task::JoinHandle<()>,
    shutdown_timeout: Duration,
) {
    // Tracks completion so a handle that already returned is never polled again.
    let mut write_done = false;
    let mut read_done = false;
    let graceful_shutdown = timeout(shutdown_timeout, async {
        let _ = (&mut write_task).await;
        write_done = true;
        let _ = (&mut read_task).await;
        read_done = true;
    })
    .await;

    if graceful_shutdown.is_err() {
        #[cfg(feature = "tracing")]
        tracing::warn!(
            timeout_ms = u64::try_from(shutdown_timeout.as_millis()).unwrap_or(u64::MAX),
            "graceful WebSocket shutdown timed out; aborting tasks"
        );
    }

    if !write_done {
        write_task.abort();
        let _ = write_task.await;
    }

    if !read_done {
        read_task.abort();
        let _ = read_task.await;
    }
}

/// A received event queued for dispatch with its [`PendingEventBudget`] charge.
pub type PendingEvent = (WsIoPacket, OwnedSemaphorePermit);

/// Per-connection byte budget for received events waiting in the dispatch queue.
///
/// Each event is charged the length of the codec input (the transformer output), held until its
/// dispatch finishes or it is dropped; zero-copy decoding keeps that buffer alive as long as the
/// payload slice, so the payload length alone would undercount it. This bounds the backlog, not
/// exact memory: the decoded key and any data a custom codec expands are allocated outside the
/// charge. An event larger than the budget is charged the whole budget, so it waits for all others
/// and blocks later ones while queued. The read loop awaits [`Self::acquire`], so an exhausted
/// budget stops reading the socket.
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
    async fn writer_drains_the_queue_before_close_and_always_signals_its_end() {
        #[derive(Debug, Clone, Copy)]
        enum Ending {
            CloseRequested,
            ChannelClosed,
            WriteFailed,
        }

        let binary = |index: u8| Message::Binary(Bytes::from(vec![index]));
        // More than one batch, so the normal path flushes more than once.
        let total = u8::try_from(WRITE_BATCH_SIZE + 2).unwrap();
        for ending in [Ending::CloseRequested, Ending::ChannelClosed, Ending::WriteFailed] {
            // A full queue must not keep the Close frame out.
            let (message_tx, message_rx) = tokio::sync::mpsc::channel(usize::from(total));
            for index in 0..total {
                message_tx.send(binary(index)).await.unwrap();
            }

            let (sink_tx, mut sink_rx) = tokio::sync::mpsc::channel(usize::from(total) + 1);
            let mut sink = tokio_util::sync::PollSender::new(sink_tx);
            let close = CancellationToken::new();
            // Already waiting on the full queue when the writer closes it.
            let mut blocked_send = Box::pin({
                let message_tx = message_tx.clone();
                async move { message_tx.send(binary(0)).await }
            });

            assert!(futures_util::poll!(&mut blocked_send).is_pending());
            let blocked_send = match ending {
                Ending::CloseRequested => {
                    close.cancel();
                    Some(blocked_send)
                },
                Ending::ChannelClosed => {
                    drop(blocked_send);
                    None
                },
                Ending::WriteFailed => {
                    drop(blocked_send);
                    sink_rx.close();
                    None
                },
            };

            if blocked_send.is_none() {
                drop(message_tx);
            }

            timeout(
                TEST_TIMEOUT,
                write_websocket_messages(message_rx, &mut sink, close.clone()),
            )
            .await
            .unwrap();

            assert!(close.is_cancelled(), "{ending:?}: the owner observes the writer ending");
            let mut written = Vec::new();
            while let Ok(message) = sink_rx.try_recv() {
                written.push(message);
            }

            let expected: Vec<_> = match ending {
                Ending::CloseRequested | Ending::ChannelClosed => {
                    (0..total).map(binary).chain(iter::once(Message::Close(None))).collect()
                },
                Ending::WriteFailed => Vec::new(),
            };

            assert_eq!(written, expected, "{ending:?}");
            assert!(sink.is_closed(), "{ending:?}: every exit closes the sink");
            if let Some(blocked_send) = blocked_send {
                assert!(
                    blocked_send.await.is_err(),
                    "closing the queue releases waiting senders"
                );
            }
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

    #[test]
    fn dropping_the_writer_before_its_first_poll_still_signals_the_owner() {
        let (_message_tx, message_rx) = tokio::sync::mpsc::channel(1);
        let close = CancellationToken::new();
        drop(write_websocket_messages(
            message_rx,
            Vec::<Message>::new(),
            close.clone(),
        ));

        assert!(close.is_cancelled());
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_waits_for_the_close_handshake_within_one_deadline() {
        let shutdown_timeout = Duration::from_secs(5);
        let finished = || tokio::task::spawn(async {});
        // Read replies after the write: the handshake completes before the deadline.
        let start = tokio::time::Instant::now();
        shutdown_websocket_stream_tasks(finished(), finished(), shutdown_timeout).await;
        assert_eq!(start.elapsed(), Duration::ZERO);

        // A silent peer or a stuck writer is aborted at the shared deadline.
        for write_finishes in [false, true] {
            let (read, mut read_alive) = spawn_parked_task().await;
            let (write, mut write_alive) = if write_finishes {
                (finished(), tokio::sync::mpsc::unbounded_channel().1)
            } else {
                spawn_parked_task().await
            };

            let start = tokio::time::Instant::now();
            shutdown_websocket_stream_tasks(read, write, shutdown_timeout).await;
            assert_eq!(start.elapsed(), shutdown_timeout, "write finishes: {write_finishes}");
            for alive in [&mut read_alive, &mut write_alive] {
                assert_eq!(
                    alive.try_recv(),
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected),
                    "write finishes: {write_finishes}"
                );
            }
        }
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
