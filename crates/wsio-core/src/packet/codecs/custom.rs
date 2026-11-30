use bytes::Bytes;
use erased_serde::{
    Deserializer,
    Serialize,
};

use super::super::WsIoPacket;

/// A custom serialization format for ws.io packets and packet payloads.
///
/// Payload methods use erased Serde values so the codec can be shared as a trait
/// object. Calls may run concurrently.
pub trait WsIoPacketCustomCodec: Send + Sync + 'static {
    /// Decodes one complete ws.io packet.
    fn decode(&self, bytes: &[u8]) -> anyhow::Result<WsIoPacket>;

    /// Creates a type-erased deserializer for one packet payload; errors may be returned here or
    /// deferred until the deserializer is used.
    fn decode_data<'de>(&self, bytes: &'de [u8]) -> anyhow::Result<Box<dyn Deserializer<'de> + 'de>>;

    /// Encodes one complete ws.io packet.
    fn encode(&self, packet: &WsIoPacket) -> anyhow::Result<Bytes>;

    /// Encodes one type-erased packet payload.
    fn encode_data(&self, data: &dyn Serialize) -> anyhow::Result<Bytes>;
}
