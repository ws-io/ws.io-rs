use std::{
    sync::Arc,
    time::Duration,
};

use anyhow::{
    Result,
    anyhow,
    ensure,
};
use tokio::{
    select,
    sync::Semaphore,
    time::timeout,
};
use tungstenite::{
    Message,
    protocol::WebSocketConfig,
};

use crate::packet::{
    WsIoPacket,
    codecs::WsIoPacketCodec,
    transformers::WsIoPacketTransformer,
};

enum CompletedWebSocketTask {
    Read,
    Write,
}

const DEFAULT_BUFFER_SIZE: usize = 8 * 1024;

/// Default message capacity of each internal channel.
pub const DEFAULT_CHANNEL_CAPACITY: usize = 2048;

/// Default maximum outgoing Binary payload size after packet transformation, excluding frame headers.
pub const DEFAULT_MAX_OUTGOING_MESSAGE_SIZE: usize = 2 * 1024 * 1024;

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
/// Returns an error if encoding or transformation fails, or the transformed bytes exceed
/// `max_outgoing_message_size`.
pub async fn encode_packet_to_message(
    packet_codec: &WsIoPacketCodec,
    packet_transformer: &WsIoPacketTransformer,
    max_outgoing_message_size: usize,
    packet: &WsIoPacket,
) -> Result<Arc<Message>> {
    let bytes = packet_codec.encode(packet)?;
    let bytes = packet_transformer.encode(bytes).await?;
    ensure!(
        bytes.len() <= max_outgoing_message_size,
        "outgoing message exceeds max_outgoing_message_size ({} > {max_outgoing_message_size} bytes)",
        bytes.len()
    );

    Ok(Arc::new(Message::Binary(bytes)))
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

/// Validates channel capacity and the outgoing WebSocket buffer limits.
///
/// tungstenite buffers up to `write_buffer_size` bytes before flushing, so
/// `max_write_buffer_size` must also fit one maximum outgoing message plus
/// [`OUTGOING_FRAME_OVERHEAD`]; otherwise sending it can fail while earlier data
/// is still buffered.
///
/// # Errors
///
/// Returns an error when a limit is out of range, too small, or overflows.
pub fn validate_transport_config(
    config: &WebSocketConfig,
    channel_capacity: usize,
    max_outgoing_message_size: usize,
) -> Result<()> {
    ensure!(
        channel_capacity > 0 && channel_capacity <= Semaphore::MAX_PERMITS,
        "channel_capacity must be between 1 and {}",
        Semaphore::MAX_PERMITS
    );

    ensure!(
        max_outgoing_message_size > 0,
        "max_outgoing_message_size must be greater than zero"
    );

    let required = config
        .write_buffer_size
        .checked_add(max_outgoing_message_size)
        .and_then(|size| size.checked_add(OUTGOING_FRAME_OVERHEAD))
        .ok_or_else(|| anyhow!("outgoing WebSocket buffer size calculation overflowed"))?;

    ensure!(
        config.max_write_buffer_size >= required,
        "websocket_config.max_write_buffer_size ({}) must be at least {required} bytes for write_buffer_size ({}) and max_outgoing_message_size ({max_outgoing_message_size})",
        config.max_write_buffer_size,
        config.write_buffer_size
    );

    Ok(())
}

#[cfg(test)]
mod tests;
