use async_trait::async_trait;
use bytes::Bytes;

/// Encoding runs after the packet codec and decoding before it. Use [`async_trait::async_trait`]
/// on implementations. Calls may run concurrently. Document which side effects survive a dropped
/// future and whether the transformer can be reused after cancellation.
///
/// The server consumes one-byte binary WebSocket frames as heartbeats before decoding. The client
/// passes them to the decoder.
#[async_trait]
pub trait WsIoPacketCustomTransformer: Send + Sync + 'static {
    async fn decode(&self, bytes: &[u8]) -> anyhow::Result<Bytes>;

    async fn encode(&self, bytes: &[u8]) -> anyhow::Result<Bytes>;
}
