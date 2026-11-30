use std::io::Cursor;

use bytes::Bytes;
use serde::{
    Serialize,
    de::DeserializeOwned,
};

use super::{
    super::WsIoPacket,
    encoded_packet_capacity,
};
use crate::error::{
    WsIoCodecOperation,
    WsIoError,
    WsIoResult,
};

pub(super) struct WsIoPacketCborCodec;

impl WsIoPacketCborCodec {
    #[inline]
    pub(super) fn decode(bytes: &[u8]) -> WsIoResult<WsIoPacket> {
        WsIoPacket::from_inner(
            ciborium::from_reader(Cursor::new(bytes)).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
        )
    }

    #[inline]
    pub(super) fn decode_data<D: DeserializeOwned>(bytes: &[u8]) -> WsIoResult<D> {
        ciborium::from_reader(Cursor::new(bytes)).map_err(WsIoError::codec(WsIoCodecOperation::DecodeData))
    }

    #[inline]
    pub(super) fn encode(packet: &WsIoPacket) -> WsIoResult<Bytes> {
        let mut buffer = Vec::with_capacity(encoded_packet_capacity(packet));
        ciborium::into_writer(&packet.to_inner_ref(), &mut buffer)
            .map_err(WsIoError::codec(WsIoCodecOperation::Encode))?;

        Ok(Bytes::from(buffer))
    }

    #[inline]
    pub(super) fn encode_data<D: Serialize>(data: &D) -> WsIoResult<Bytes> {
        let mut buffer = Vec::new();
        ciborium::into_writer(data, &mut buffer).map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?;
        Ok(Bytes::from(buffer))
    }
}
