use bytes::Bytes;
use ciborium_ll::{
    Decoder,
    Encoder,
    Header,
    simple::NULL,
};

mod bounded;

pub(super) use self::bounded::write_bounded_data;

pub(super) fn packet_size(kind: &WsIoPacketType, key: Option<&str>, bytes: Option<usize>) -> usize {
    // The fixed array and kind take at most one and two bytes, and each field header takes at most nine.
    const MAX_HEADERS: usize = 1 + 2 + 9 + 9;

    let mut buffer = [0; MAX_HEADERS];
    let mut remaining = buffer.as_mut_slice();
    let mut encoder = Encoder::from(&mut remaining);
    for header in [
        Header::Array(Some(3)),
        Header::Positive(u64::from(kind.clone() as u8)),
        key.map_or(Header::Simple(NULL), |key| Header::Text(Some(key.len()))),
        bytes.map_or(Header::Simple(NULL), |len| Header::Bytes(Some(len))),
    ] {
        encoder.push(header).expect("space for the CBOR packet headers");
    }

    (MAX_HEADERS - remaining.len() + key.map_or(0, str::len)).saturating_add(bytes.unwrap_or_default())
}

pub(super) fn write_event_prefix(event: &str, data_size: usize, buffer: &mut [u8]) -> WsIoResult<()> {
    let mut encoder = Encoder::from(buffer);
    encoder
        .push(Header::Array(Some(3)))
        .and_then(|()| encoder.push(Header::Positive(u64::from(WsIoPacketType::Event as u8))))
        .and_then(|()| encoder.text(event, None))
        .and_then(|()| encoder.push(Header::Bytes(Some(data_size))))
        .map_err(WsIoError::codec(WsIoCodecOperation::Encode))
}

use super::{
    InnerPacket,
    WsIoCodecOperation,
    WsIoError,
    WsIoPacket,
    WsIoPacketType,
    WsIoResult,
    decoded_packet,
};

pub(super) fn decode(bytes: &Bytes) -> WsIoResult<WsIoPacket> {
    let InnerPacket(kind, key, data) = match definite_packet(bytes) {
        Some(packet) => packet,
        None => ciborium::from_reader(bytes.as_ref()).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
    };

    decoded_packet(kind, key, data)
}

// Ciborium can decode tagged and indefinite packets, but its reader cannot lend payload bytes.
fn definite_packet(bytes: &Bytes) -> Option<InnerPacket<WsIoPacketType, String, Bytes>> {
    let [0x83, kind, fields @ ..] = bytes.as_ref() else {
        return None;
    };

    let kind = match kind {
        0 => WsIoPacketType::Disconnect,
        1 => WsIoPacketType::Event,
        2 => WsIoPacketType::Init,
        3 => WsIoPacketType::Ready,
        _ => return None,
    };

    let mut fields = fields;
    let key = match Decoder::from(&mut fields).pull().ok()? {
        Header::Text(Some(length)) => {
            let (key, rest) = fields.split_at_checked(length)?;
            fields = rest;
            Some(str::from_utf8(key).ok()?)
        },
        Header::Simple(NULL) => None,
        _ => return None,
    };

    let data = match Decoder::from(&mut fields).pull().ok()? {
        Header::Bytes(Some(length)) if fields.len() == length => {
            // The key is owned separately, so copying a short payload can release a much larger packet buffer.
            if key.is_some_and(|key| key.len() >= 8 * 1024 && key.len() > length) {
                Some(Bytes::copy_from_slice(fields))
            } else {
                Some(bytes.slice_ref(fields))
            }
        },
        Header::Simple(NULL) if fields.is_empty() => None,
        _ => return None,
    };

    Some(InnerPacket(kind, key.map(str::to_owned), data))
}
