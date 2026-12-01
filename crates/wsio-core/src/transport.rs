use std::{
    iter,
    sync::Arc,
    time::Duration,
};

use bytes::Bytes;
use futures_util::{
    Sink,
    SinkExt,
};
use serde::Serialize;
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
        transformers::{
            PacketEncodeLimit,
            WsIoPacketTransformer,
        },
    },
};

// Caps the number of queued messages that can defer a flush under sustained load.
const WRITE_BATCH_SIZE: usize = 64;

const DEFAULT_BUFFER_SIZE: usize = 8 * 1024;
pub(crate) const DEFAULT_MAX_PAYLOAD_SIZE: usize = 4 * 1024 * 1024;

pub const DEFAULT_CHANNEL_CAPACITY: usize = 2048;

/// Counts transformed payload bytes, before adding WebSocket frame headers.
pub const DEFAULT_MAX_OUTGOING_MESSAGE_SIZE: usize = DEFAULT_MAX_PAYLOAD_SIZE;

/// Per-connection budget for the codec input of received events awaiting dispatch.
pub const DEFAULT_MAX_PENDING_EVENT_BYTES: usize = 64 * 1024 * 1024;

/// Write-buffer bytes reserved beyond an outgoing payload: the maximum masked frame header (14 bytes)
/// plus room for queued control frames.
pub const OUTGOING_FRAME_OVERHEAD: usize = 14 + 256;

pub fn default_websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_frame_size(Some(DEFAULT_MAX_PAYLOAD_SIZE))
        .max_message_size(Some(DEFAULT_MAX_PAYLOAD_SIZE))
        .max_write_buffer_size(DEFAULT_BUFFER_SIZE + DEFAULT_MAX_OUTGOING_MESSAGE_SIZE + OUTGOING_FRAME_OVERHEAD)
        .read_buffer_size(DEFAULT_BUFFER_SIZE)
        .write_buffer_size(DEFAULT_BUFFER_SIZE)
}

/// # Errors
///
/// Returns [`WsIoError::MessageTooLarge`] if the transformed bytes exceed `max_outgoing_message_size`.
pub async fn encode_packet_to_message(
    packet_codec: &WsIoPacketCodec,
    packet_transformer: &WsIoPacketTransformer,
    max_outgoing_message_size: usize,
    packet: &WsIoPacket,
) -> WsIoResult<Message> {
    let bytes = packet_codec.encode_with_limit(
        packet,
        packet_transformer.packet_encode_limit(max_outgoing_message_size),
    )?;

    transform_outgoing_message(packet_transformer, max_outgoing_message_size, bytes).await
}

async fn transform_outgoing_message(
    packet_transformer: &WsIoPacketTransformer,
    max_outgoing_message_size: usize,
    bytes: Bytes,
) -> WsIoResult<Message> {
    let bytes = packet_transformer.encode(bytes).await?;
    PacketEncodeLimit::Outgoing(max_outgoing_message_size).check(bytes.len())?;
    Ok(Message::Binary(bytes))
}

#[doc(hidden)]
pub async fn encode_event_to_message<D: Serialize>(
    packet_codec: &WsIoPacketCodec,
    packet_transformer: &WsIoPacketTransformer,
    max_outgoing_message_size: usize,
    event: &str,
    data: Option<&D>,
) -> WsIoResult<Message> {
    if let Some(limit) = packet_transformer.packet_encode_limit(max_outgoing_message_size)
        && let Some(bytes) = packet_codec.encode_builtin_event(event, data, limit)
    {
        let bytes = bytes?;
        if matches!(limit, PacketEncodeLimit::Outgoing(_)) {
            return Ok(Message::Binary(bytes));
        }

        return transform_outgoing_message(packet_transformer, max_outgoing_message_size, bytes).await;
    }

    let packet = WsIoPacket::from_event_data(event, data, packet_codec)?;
    encode_packet_to_message(packet_codec, packet_transformer, max_outgoing_message_size, &packet).await
}

#[doc(hidden)]
#[derive(Debug)]
pub struct PreparedInitPacket(WsIoResult<WsIoPacket>);

impl Default for PreparedInitPacket {
    fn default() -> Self {
        Self(Ok(WsIoPacket::new_init(None)))
    }
}

impl PreparedInitPacket {
    #[doc(hidden)]
    pub fn into_packet(self) -> WsIoResult<WsIoPacket> {
        self.0
    }
}

#[doc(hidden)]
pub fn prepare_init_packet<D: Serialize>(
    packet_codec: &WsIoPacketCodec,
    packet_transformer: &WsIoPacketTransformer,
    max_outgoing_message_size: usize,
    data: Option<&D>,
) -> WsIoResult<PreparedInitPacket> {
    let Some(data) = data else {
        return Ok(PreparedInitPacket::default());
    };

    let data = match packet_transformer.packet_encode_limit(max_outgoing_message_size) {
        Some(limit) => packet_codec.encode_init_payload(data, limit)?,
        None => Ok(packet_codec.encode_data(data)?),
    };

    Ok(PreparedInitPacket(data.map(|data| WsIoPacket::new_init(Some(data)))))
}

/// Batching preserves backpressure because the next message is dequeued only after the current
/// `feed` completes. With `tokio-tungstenite`, `poll_ready` flushes a previously blocked write
/// before the next `feed`, which [`validate_transport_config`] accounts for.
///
/// Cancellation closes the channel to new sends and drains it before sending the Close frame.
/// The writer also tries to close the sink after a failed write so Tungstenite can flush any
/// pending reply to the peer's Close. Completing or dropping the future cancels `close`, even before its first poll.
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

/// The same deadline covers sending Close and waiting for the peer's reply. Keep the read task
/// running during shutdown so Tungstenite can flush any pending reply.
pub async fn shutdown_websocket_stream_tasks(
    mut read_task: tokio::task::JoinHandle<()>,
    mut write_task: tokio::task::JoinHandle<()>,
    shutdown_timeout: Duration,
) {
    // The writer may already have been joined when the reader times out.
    let mut write_done = false;
    if timeout(shutdown_timeout, async {
        let _ = (&mut write_task).await;
        write_done = true;
        let _ = (&mut read_task).await;
    })
    .await
    .is_ok()
    {
        return;
    }

    #[cfg(feature = "tracing")]
    tracing::warn!(
        timeout_ms = u64::try_from(shutdown_timeout.as_millis()).unwrap_or(u64::MAX),
        "graceful WebSocket shutdown timed out; aborting tasks"
    );

    if !write_done {
        write_task.abort();
        let _ = write_task.await;
    }

    read_task.abort();
    let _ = read_task.await;
}

pub type PendingEvent = (WsIoPacket, OwnedSemaphorePermit);

/// Charge the codec input length because zero-copy payloads keep that buffer alive. Decoded keys
/// and custom codec expansion are outside the budget. The read loop waits for a permit before
/// receiving more messages, and dispatch holds that permit until the event finishes or is dropped.
#[derive(Debug)]
pub struct PendingEventBudget {
    max_bytes: u32,
    semaphore: Arc<Semaphore>,
}

impl PendingEventBudget {
    /// Clamps `max_bytes` to the `u32` permit count supported by Tokio. Builders reject larger values.
    pub fn new(max_bytes: usize) -> Self {
        let max_bytes = u32::try_from(max_bytes).unwrap_or(u32::MAX);
        Self {
            max_bytes,
            semaphore: Arc::new(Semaphore::new(max_bytes as usize)),
        }
    }

    /// An event above the budget acquires all permits, waiting for earlier events and blocking later ones.
    pub async fn acquire(&self, size: usize) -> OwnedSemaphorePermit {
        let permits = u32::try_from(size).unwrap_or(u32::MAX).min(self.max_bytes);
        Arc::clone(&self.semaphore)
            .acquire_many_owned(permits)
            .await
            .expect("pending event semaphore is never closed")
    }
}

/// Tungstenite buffers up to `write_buffer_size` bytes before flushing, so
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
    use std::io::Cursor;

    use bytes::Bytes;
    use tungstenite::{
        WebSocket,
        error::CapacityError,
        protocol::{
            Role,
            frame::{
                Frame,
                coding::{
                    Data,
                    OpCode,
                },
            },
        },
    };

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
    async fn a_full_budget_blocks_later_events_until_the_permit_is_dropped() {
        let above_permit_limit = u32::MAX as usize + 1;
        for (max_bytes, size, permits) in [
            (4, 4, 4),
            (4, 16, 4),
            (4, above_permit_limit, 4),
            (above_permit_limit, usize::MAX, u32::MAX as usize),
        ] {
            let budget = PendingEventBudget::new(max_bytes);
            let full = timeout(TEST_TIMEOUT, budget.acquire(size)).await.unwrap();
            assert_eq!(full.num_permits(), permits);
            let mut next = Box::pin(budget.acquire(1));
            assert!(futures_util::poll!(&mut next).is_pending());
            drop(full);
            let _next = timeout(TEST_TIMEOUT, next).await.unwrap();
        }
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
    async fn outgoing_limit_uses_the_exact_wire_size() {
        let packet = WsIoPacket::new_event("e", Some(WsIoPacketCodec::Msgpack.encode_data(&vec![7_u8; 8]).unwrap()));
        let encoded = WsIoPacketCodec::Msgpack.encode(&packet).unwrap();
        for transformer in [WsIoPacketTransformer::default(), tagged_transformer(usize::MAX)] {
            let wire = transformer.encode(encoded.clone()).await.unwrap();
            for limit in [wire.len() - 1, wire.len(), wire.len() + 1] {
                let result = encode_packet_to_message(&WsIoPacketCodec::Msgpack, &transformer, limit, &packet).await;
                if limit < wire.len() {
                    assert!(matches!(result, Err(WsIoError::MessageTooLarge {
                        limit: reported_limit, limit_name: "max_outgoing_message_size", size,
                    }) if reported_limit == limit && size == wire.len()));
                } else {
                    assert_eq!(result.unwrap(), Message::Binary(wire.clone()));
                }
            }
        }
    }

    #[test]
    fn prepared_init_packets_match_the_existing_wire_layout_and_size_limit() {
        let transformer = WsIoPacketTransformer::default();
        for codec in [
            WsIoPacketCodec::Msgpack,
            #[cfg(feature = "packet-codec-cbor")]
            WsIoPacketCodec::Cbor,
            #[cfg(feature = "packet-codec-postcard")]
            WsIoPacketCodec::Postcard,
        ] {
            for data in [None, Some(&())] {
                let packet = WsIoPacket::new_init(data.map(|data| codec.encode_data(data).unwrap()));
                let encoded = codec.encode(&packet).unwrap();
                let prepared = prepare_init_packet(&codec, &transformer, encoded.len(), data)
                    .unwrap()
                    .into_packet()
                    .unwrap();

                assert_eq!(codec.encode(&prepared).unwrap(), encoded);
            }

            let data = Bytes::from_static(&[0; 256]);
            let packet = WsIoPacket::new_init(Some(codec.encode_data(&data).unwrap()));
            let encoded = codec.encode(&packet).unwrap();
            let prepared = prepare_init_packet(&codec, &transformer, encoded.len(), Some(&data))
                .unwrap()
                .into_packet()
                .unwrap();

            assert_eq!(codec.encode(&prepared).unwrap(), encoded);

            for limit in [32, encoded.len() - 1] {
                let rejected = prepare_init_packet(&codec, &transformer, limit, Some(&data)).unwrap();
                assert!(matches!(
                    rejected.into_packet(),
                    Err(WsIoError::MessageTooLarge {
                        limit: reported_limit, limit_name: "max_outgoing_message_size", size,
                    }) if reported_limit == limit && size == encoded.len()
                ));
            }
        }
    }

    #[tokio::test]
    async fn default_outgoing_limit_accepts_four_mib_and_rejects_one_byte_more() {
        const LIMIT: usize = 4 * 1024 * 1024;

        let codec = WsIoPacketCodec::Msgpack;
        let transformer = WsIoPacketTransformer::default();
        let data = Bytes::from(vec![0; LIMIT + 1]);
        let mut packet = WsIoPacket::new_event("e", Some(data.clone()));
        let overhead = codec.encode(&packet).unwrap().len() - data.len();

        packet.data = Some(data.slice(..=LIMIT - overhead));
        assert!(matches!(
            encode_packet_to_message(&codec, &transformer, DEFAULT_MAX_OUTGOING_MESSAGE_SIZE, &packet).await,
            Err(WsIoError::MessageTooLarge { limit: LIMIT, limit_name: "max_outgoing_message_size", size })
                if size == LIMIT + 1
        ));

        packet.data = Some(data.slice(..LIMIT - overhead));
        let message = encode_packet_to_message(&codec, &transformer, DEFAULT_MAX_OUTGOING_MESSAGE_SIZE, &packet)
            .await
            .unwrap();

        assert_eq!(message.len(), LIMIT);

        let mut writer =
            WebSocket::from_raw_socket(Cursor::new(Vec::new()), Role::Client, Some(default_websocket_config()));

        let first = Message::Binary(Bytes::from_static(b"buffered"));
        writer.write(first.clone()).unwrap();
        writer.send(message.clone()).unwrap();
        let mut reader = WebSocket::from_raw_socket(
            Cursor::new(writer.into_inner().into_inner()),
            Role::Server,
            Some(default_websocket_config()),
        );

        assert_eq!(reader.read().unwrap(), first);
        assert_eq!(reader.read().unwrap(), message);
    }

    #[test]
    fn default_incoming_limit_bounds_frames_and_fragmented_messages() {
        const LIMIT: usize = 4 * 1024 * 1024;

        let data = Bytes::from(vec![0; LIMIT + 1]);
        for fragmented in [false, true] {
            for size in [LIMIT, LIMIT + 1] {
                let payload = data.slice(..size);
                let mut wire = Vec::new();
                if fragmented {
                    Frame::message(payload.slice(..1), OpCode::Data(Data::Binary), false)
                        .format(&mut wire)
                        .unwrap();

                    Frame::message(payload.slice(1..), OpCode::Data(Data::Continue), true)
                        .format(&mut wire)
                        .unwrap();
                } else {
                    Frame::message(payload.clone(), OpCode::Data(Data::Binary), true)
                        .format(&mut wire)
                        .unwrap();
                }

                let mut socket =
                    WebSocket::from_raw_socket(Cursor::new(wire), Role::Client, Some(default_websocket_config()));

                let message = socket.read();
                if size == LIMIT {
                    assert_eq!(message.unwrap(), Message::Binary(payload));
                } else {
                    assert!(matches!(
                        message,
                        Err(tungstenite::Error::Capacity(CapacityError::MessageTooLong { size: actual, max_size: LIMIT }))
                            if actual == size
                    ));
                }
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

    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    #[tokio::test]
    async fn typed_packets_apply_the_input_limit_before_the_outgoing_limit() {
        let transformers: &[fn(usize) -> WsIoPacketTransformer] = &[
            #[cfg(feature = "packet-transformer-lz4")]
            |limit| {
                use crate::packet::transformers::lz4::WsIoPacketLz4TransformerConfig;
                WsIoPacketTransformer::lz4(
                    WsIoPacketLz4TransformerConfig::default()
                        .compression_threshold(0)
                        .max_decompressed_size(limit),
                )
            },
            #[cfg(feature = "packet-transformer-zstd")]
            |limit| {
                WsIoPacketTransformer::zstd(
                    WsIoPacketZstdTransformerConfig::default()
                        .compression_threshold(0)
                        .max_decompressed_size(limit),
                )
            },
        ];

        for codec in [
            WsIoPacketCodec::Msgpack,
            #[cfg(feature = "packet-codec-cbor")]
            WsIoPacketCodec::Cbor,
            #[cfg(feature = "packet-codec-postcard")]
            WsIoPacketCodec::Postcard,
        ] {
            let data = Bytes::from_static(&[0; 4_096]);
            let packet = WsIoPacket::from_event_data("e", Some(&data), &codec).unwrap();
            let encoded = codec.encode(&packet).unwrap();
            for transformer in transformers {
                let allowed = transformer(encoded.len());
                let Message::Binary(wire) = encode_event_to_message(&codec, &allowed, 64, "e", Some(&data))
                    .await
                    .unwrap()
                else {
                    panic!("expected binary message");
                };

                assert_eq!(allowed.decode(wire.clone()).await.unwrap(), encoded);
                let wire_limit = wire.len() - 1;
                assert!(matches!(
                    encode_event_to_message(&codec, &allowed, wire_limit, "e", Some(&data)).await,
                    Err(WsIoError::MessageTooLarge { limit, limit_name: "max_outgoing_message_size", size })
                        if limit == wire_limit && size == wire.len()
                ));

                let raw_limit = encoded.len() - 1;
                let strict = transformer(raw_limit);
                for rejected in [
                    encode_event_to_message(&codec, &strict, wire_limit, "e", Some(&data)).await,
                    encode_packet_to_message(&codec, &strict, wire_limit, &packet).await,
                ] {
                    assert!(matches!(
                        rejected,
                        Err(WsIoError::MessageTooLarge { limit, limit_name: "max_decompressed_size", size })
                            if limit == raw_limit && size == encoded.len()
                    ));
                }

                let init = WsIoPacket::new_init(Some(codec.encode_data(&data).unwrap()));
                let raw = codec.encode(&init).unwrap();
                let allowed = transformer(raw.len());
                let prepared = prepare_init_packet(&codec, &allowed, 64, Some(&data))
                    .unwrap()
                    .into_packet()
                    .unwrap();

                let Message::Binary(wire) = encode_packet_to_message(&codec, &allowed, 64, &prepared).await.unwrap()
                else {
                    panic!("expected binary message");
                };

                assert_eq!(allowed.decode(wire).await.unwrap(), raw);

                let strict = transformer(raw.len() - 1);
                let rejected = prepare_init_packet(&codec, &strict, 64, Some(&data)).unwrap();
                assert!(matches!(
                    rejected.into_packet(),
                    Err(WsIoError::MessageTooLarge { limit, limit_name: "max_decompressed_size", size })
                        if limit == raw.len() - 1 && size == raw.len()
                ));
            }
        }
    }

    #[tokio::test]
    async fn typed_events_leave_custom_transformer_validation_in_order() {
        let codec = WsIoPacketCodec::Msgpack;
        let strict = tagged_transformer(4);
        assert!(matches!(
            encode_event_to_message(&codec, &strict, 1, "e", Some(&42)).await,
            Err(WsIoError::Transformer { source, .. }) if source.to_string() == "custom input too large"
        ));
    }
}
