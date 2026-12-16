use async_trait::async_trait;
use bytes::Bytes;

/// Implement with [`async_trait::async_trait`]. Encoding runs after the packet codec and decoding
/// before it. Calls can overlap and the caller may drop a pending future.
///
/// The server consumes one-byte binary WebSocket messages as heartbeats before decoding. The client
/// passes them to the decoder.
#[async_trait]
pub trait WsIoPacketCustomTransformer: Send + Sync + 'static {
    async fn decode(&self, bytes: &[u8]) -> anyhow::Result<Bytes>;

    async fn encode(&self, bytes: &[u8]) -> anyhow::Result<Bytes>;
}
