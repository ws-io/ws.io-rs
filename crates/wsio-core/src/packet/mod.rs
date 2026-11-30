use bytes::Bytes;
use serde::{
    Deserialize,
    Serialize,
};
use serde_repr::{
    Deserialize_repr,
    Serialize_repr,
};

pub mod codecs;
pub mod transformers;

use crate::error::{
    WsIoError,
    WsIoResult,
};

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

#[derive(Deserialize)]
struct InnerPacket(WsIoPacketType, Option<String>, Option<Bytes>);

// Only slice-based deserializers can lend borrowed bytes, so reader-based CBOR decodes `InnerPacket`.
#[derive(Deserialize)]
struct BorrowedInnerPacket<'a>(WsIoPacketType, Option<String>, #[serde(borrow)] Option<&'a [u8]>);

#[derive(Serialize)]
struct InnerPacketRef<'a>(&'a WsIoPacketType, &'a Option<String>, &'a Option<Bytes>);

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

    #[inline]
    pub(self) fn from_inner(inner: InnerPacket) -> WsIoResult<Self> {
        let InnerPacket(r#type, key, data) = inner;
        if matches!(&r#type, WsIoPacketType::Event) && key.as_deref().is_none_or(str::is_empty) {
            return Err(WsIoError::Protocol("Event packet missing key".to_owned()));
        }

        Ok(Self { data, key, r#type })
    }

    /// `inner` must have been deserialized from `bytes`, so its payload slice can be shared instead of copied.
    #[inline]
    pub(self) fn from_borrowed_inner(inner: BorrowedInnerPacket<'_>, bytes: &Bytes) -> WsIoResult<Self> {
        let BorrowedInnerPacket(r#type, key, data) = inner;
        Self::from_inner(InnerPacket(r#type, key, data.map(|data| bytes.slice_ref(data))))
    }

    #[inline]
    pub(self) fn to_inner_ref(&self) -> InnerPacketRef<'_> {
        InnerPacketRef(&self.r#type, &self.key, &self.data)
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
    /// Returns [`WsIoError::EmptyEventName`] before encoding if the name is empty.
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
