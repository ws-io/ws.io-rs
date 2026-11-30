use anyhow::Result;
use async_trait::async_trait;
use bytes::Bytes;

/// An asynchronous transformation of complete encoded ws.io packets, such as
/// encryption or compression; peers must use compatible implementations.
///
/// Encoding runs after the packet codec and decoding before it. Implementations
/// must use [`async_trait::async_trait`]. Calls may run concurrently, and callers
/// may drop a future before it completes; implementations must document side
/// effects that survive cancellation and whether they remain reusable afterward.
///
/// Client-to-server transformed packets must not contain exactly one byte. The
/// server treats every one-byte binary WebSocket frame as a client heartbeat
/// and ignores it before decoding. Server-to-client one-byte frames are passed
/// to the client's decoder instead.
#[async_trait]
pub trait WsIoPacketCustomTransformer: Send + Sync + 'static {
    /// Decodes one transformed packet received from the WebSocket.
    ///
    /// # Errors
    ///
    /// Returns an implementation-defined error for unsupported or invalid input.
    async fn decode(&self, bytes: &[u8]) -> Result<Bytes>;

    /// Encodes one codec packet before it is sent over the WebSocket.
    ///
    /// # Errors
    ///
    /// Returns an implementation-defined error for unsupported input.
    async fn encode(&self, bytes: &[u8]) -> Result<Bytes>;
}
