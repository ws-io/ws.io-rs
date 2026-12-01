use bytes::Bytes;
use serde::Serialize;
use serde_repr::{
    Deserialize_repr,
    Serialize_repr,
};

pub mod codecs;
pub mod transformers;

use crate::error::WsIoResult;

/// Every ws.io client, including the TypeScript one, shares these discriminants.
///
/// The handshake carries no protocol version. An unknown discriminant fails packet decoding and
/// closes the connection, so a new packet type requires upgrading both peers before use.
#[repr(u8)]
#[derive(Debug, Clone, Serialize_repr, Deserialize_repr)]
#[non_exhaustive]
pub enum WsIoPacketType {
    Disconnect = 0,
    Event = 1,
    Init = 2,
    Ready = 3,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct WsIoPacket {
    pub data: Option<Bytes>,
    pub key: Option<String>,
    pub r#type: WsIoPacketType,
}

impl WsIoPacket {
    pub fn new(r#type: WsIoPacketType, key: Option<&str>, data: Option<Bytes>) -> Self {
        Self {
            data,
            key: key.map(str::to_owned),
            r#type,
        }
    }

    pub fn new_disconnect() -> Self {
        Self::new(WsIoPacketType::Disconnect, None, None)
    }

    #[inline]
    pub fn new_event(event: impl Into<String>, data: Option<Bytes>) -> Self {
        Self {
            data,
            key: Some(event.into()),
            r#type: WsIoPacketType::Event,
        }
    }

    /// # Errors
    ///
    /// Returns [`WsIoError::EmptyEventName`](crate::error::WsIoError::EmptyEventName) before encoding if the name is empty.
    pub fn from_event_data<D: Serialize>(
        event: &str,
        data: Option<&D>,
        codec: &codecs::WsIoPacketCodec,
    ) -> WsIoResult<Self> {
        crate::event::validate_event_name(event)?;
        Ok(Self::new_event(
            event,
            data.map(|data| codec.encode_data(data)).transpose()?,
        ))
    }

    pub fn new_init(data: Option<Bytes>) -> Self {
        Self::new(WsIoPacketType::Init, None, data)
    }

    pub fn new_ready() -> Self {
        Self::new(WsIoPacketType::Ready, None, None)
    }
}
