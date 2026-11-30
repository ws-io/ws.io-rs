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

pub(super) struct WsIoPacketMsgpackCodec;

impl WsIoPacketMsgpackCodec {
    #[inline]
    pub(super) fn decode(bytes: &Bytes) -> WsIoResult<WsIoPacket> {
        WsIoPacket::from_borrowed_inner(
            rmp_serde::from_slice(bytes).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
            bytes,
        )
    }

    #[inline]
    pub(super) fn decode_data<D: DeserializeOwned>(bytes: &[u8]) -> WsIoResult<D> {
        rmp_serde::from_slice(bytes).map_err(WsIoError::codec(WsIoCodecOperation::DecodeData))
    }

    #[inline]
    pub(super) fn encode(packet: &WsIoPacket) -> WsIoResult<Bytes> {
        let mut buffer = Vec::with_capacity(encoded_packet_capacity(packet));
        rmp_serde::encode::write_named(&mut buffer, &packet.to_inner_ref())
            .map_err(WsIoError::codec(WsIoCodecOperation::Encode))?;

        Ok(buffer.into())
    }

    #[inline]
    pub(super) fn encode_data<D: Serialize>(data: &D) -> WsIoResult<Bytes> {
        Ok(rmp_serde::to_vec_named(data)
            .map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?
            .into())
    }
}
