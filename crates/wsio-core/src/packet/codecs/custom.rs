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
    ///
    /// # Errors
    ///
    /// Returns an implementation-defined error for invalid or unsupported `bytes`.
    fn decode(&self, bytes: &[u8]) -> anyhow::Result<WsIoPacket>;

    /// Creates a type-erased deserializer for one packet payload.
    ///
    /// # Errors
    ///
    /// Returns an implementation-defined error if no deserializer can be created
    /// for `bytes`; later errors surface when the deserializer is used.
    fn decode_data<'de>(&self, bytes: &'de [u8]) -> anyhow::Result<Box<dyn Deserializer<'de> + 'de>>;

    /// Encodes one complete ws.io packet.
    ///
    /// # Errors
    ///
    /// Returns an implementation-defined error if `packet` cannot be serialized.
    fn encode(&self, packet: &WsIoPacket) -> anyhow::Result<Bytes>;

    /// Encodes one type-erased packet payload.
    ///
    /// # Errors
    ///
    /// Returns an implementation-defined error if `data` cannot be serialized.
    fn encode_data(&self, data: &dyn Serialize) -> anyhow::Result<Bytes>;
}
