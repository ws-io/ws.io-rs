use bytes::Bytes;
use erased_serde::{
    Deserializer,
    Serialize,
};

use super::super::WsIoPacket;

pub trait WsIoPacketCustomCodec: Send + Sync + 'static {
    fn decode(&self, bytes: &[u8]) -> anyhow::Result<WsIoPacket>;

    /// Payload errors may surface here or when the caller uses the deserializer.
    fn decode_data<'de>(&self, bytes: &'de [u8]) -> anyhow::Result<Box<dyn Deserializer<'de> + 'de>>;

    fn encode(&self, packet: &WsIoPacket) -> anyhow::Result<Bytes>;

    fn encode_data(&self, data: &dyn Serialize) -> anyhow::Result<Bytes>;
}
