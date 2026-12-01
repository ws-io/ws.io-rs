use async_trait::async_trait;
use bytes::Bytes;

/// Encoding runs after the packet codec and decoding before it. Implementations use
/// [`async_trait::async_trait`], may run concurrently, and may have their futures dropped mid-call.
///
/// The server consumes one-byte binary WebSocket frames as heartbeats before decoding. The client
/// passes them to the decoder.
#[async_trait]
pub trait WsIoPacketCustomTransformer: Send + Sync + 'static {
    async fn decode(&self, bytes: &[u8]) -> anyhow::Result<Bytes>;

    async fn encode(&self, bytes: &[u8]) -> anyhow::Result<Bytes>;
}
