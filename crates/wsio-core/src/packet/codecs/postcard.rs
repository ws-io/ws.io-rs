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

pub(super) struct WsIoPacketPostcardCodec;

impl WsIoPacketPostcardCodec {
    #[inline]
    pub(super) fn decode(bytes: &Bytes) -> WsIoResult<WsIoPacket> {
        WsIoPacket::from_borrowed_inner(
            postcard::from_bytes(bytes).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
            bytes,
        )
    }

    #[inline]
    pub(super) fn decode_data<D: DeserializeOwned>(bytes: &[u8]) -> WsIoResult<D> {
        postcard::from_bytes::<D>(bytes).map_err(WsIoError::codec(WsIoCodecOperation::DecodeData))
    }

    #[inline]
    pub(super) fn encode(packet: &WsIoPacket) -> WsIoResult<Bytes> {
        let buffer = Vec::with_capacity(encoded_packet_capacity(packet));
        Ok(postcard::to_extend(&packet.to_inner_ref(), buffer)
            .map_err(WsIoError::codec(WsIoCodecOperation::Encode))?
            .into())
    }

    #[inline]
    pub(super) fn encode_data<D: Serialize>(data: &D) -> WsIoResult<Bytes> {
        Ok(postcard::to_allocvec(data)
            .map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?
            .into())
    }
}
