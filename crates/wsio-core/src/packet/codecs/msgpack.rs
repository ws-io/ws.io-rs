use std::io::Write;

use bytes::Bytes;
use rmp::encode::{
    write_array_len,
    write_bin_len,
    write_nil,
    write_str_len,
    write_uint,
};
use serde::Serialize;

mod serializer;

use super::{
    PacketEncodeLimit,
    WsIoCodecOperation,
    WsIoError,
    WsIoPacket,
    WsIoPacketType,
    WsIoResult,
    bounded::BoundedPayloadWriter,
};

const MAX_LENGTH_HEADER: usize = 5;
const MAX_PREFIX_HEADER: usize = 1 + 2 + MAX_LENGTH_HEADER;

#[expect(clippy::cast_possible_truncation, reason = "rmp encodes field lengths as u32")]
fn wire_field_len(len: usize) -> u32 {
    len as u32
}

struct PacketPrefix<'a> {
    header: [u8; MAX_PREFIX_HEADER],
    header_len: usize,
    key: &'a [u8],
}

impl<'a> PacketPrefix<'a> {
    fn new(kind: &WsIoPacketType, key: Option<&'a str>) -> Self {
        let mut header = [0; MAX_PREFIX_HEADER];
        let mut tail = header.as_mut_slice();
        write_array_len(&mut tail, 3).expect("space for the packet array marker");
        write_uint(&mut tail, u64::from(kind.clone() as u8)).expect("space for the packet type");
        if let Some(key) = key {
            write_str_len(&mut tail, wire_field_len(key.len())).expect("space for the key length");
        } else {
            write_nil(&mut tail).expect("space for the absent key marker");
        }

        let header_len = MAX_PREFIX_HEADER - tail.len();
        Self {
            header,
            header_len,
            key: key.unwrap_or_default().as_bytes(),
        }
    }

    fn len(&self) -> usize {
        self.header_len + self.key.len()
    }

    fn write(&self, output: &mut impl Write) {
        output
            .write_all(&self.header[..self.header_len])
            .expect("space for the packet prefix");

        output.write_all(self.key).expect("space for the packet key");
    }
}

fn payload_header(payload_size: Option<usize>) -> ([u8; MAX_LENGTH_HEADER], usize) {
    let mut header = [0; MAX_LENGTH_HEADER];
    let mut tail = header.as_mut_slice();
    if let Some(size) = payload_size {
        write_bin_len(&mut tail, wire_field_len(size)).expect("space for the payload length");
    } else {
        write_nil(&mut tail).expect("space for the absent payload marker");
    }

    let header_len = MAX_LENGTH_HEADER - tail.len();
    (header, header_len)
}

pub(super) fn packet_size(packet: &WsIoPacket) -> usize {
    packet_size_from_parts(
        &packet.r#type,
        packet.key.as_deref(),
        packet.data.as_deref().map(<[u8]>::len),
    )
}

pub(super) fn packet_size_from_parts(kind: &WsIoPacketType, key: Option<&str>, payload_size: Option<usize>) -> usize {
    let prefix = PacketPrefix::new(kind, key);
    let (_, header_len) = payload_header(payload_size);
    (prefix.len() + header_len).saturating_add(payload_size.unwrap_or_default())
}

pub(super) fn write_bounded_data<D: Serialize + ?Sized>(writer: &mut BoundedPayloadWriter, data: &D) -> WsIoResult<()> {
    data.serialize(serializer::Serializer(writer))
        .map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))
}

pub(crate) fn encode_msgpack_event<D: Serialize>(
    event: &str,
    data: Option<&D>,
    limit: PacketEncodeLimit,
) -> WsIoResult<Bytes> {
    let prefix = PacketPrefix::new(&WsIoPacketType::Event, Some(event));
    let Some(data) = data else {
        let (header, len) = payload_header(None);
        let size = prefix.len() + len;
        limit.check(size)?;
        let mut buffer = Vec::with_capacity(size);
        prefix.write(&mut buffer);
        buffer.extend_from_slice(&header[..len]);
        return Ok(buffer.into());
    };

    // Reserve enough headroom to write the binary length on completion without moving the payload.
    let payload_offset = prefix.len() + MAX_LENGTH_HEADER;
    let mut writer = BoundedPayloadWriter::new(limit.storage_limit().saturating_sub(prefix.len() + 2), payload_offset);
    write_bounded_data(&mut writer, data)?;
    let payload_size = writer.payload_size();
    let (header, header_len) = payload_header(Some(payload_size));
    let header = &header[..header_len];
    let size = (prefix.len() + header_len).saturating_add(payload_size);
    limit.check(size)?;
    writer.finish(prefix.len() + header_len, |mut output| {
        prefix.write(&mut output);
        output.copy_from_slice(header);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        fmt,
    };

    use serde::ser::{
        Error,
        SerializeMap,
        SerializeSeq,
        SerializeTuple,
    };

    use super::*;
    use crate::packet::codecs::WsIoPacketCodec;

    #[test]
    fn typed_events_match_packet_encoding_and_report_exact_limits() {
        let codec = WsIoPacketCodec::Msgpack;
        for (key_len, data_len) in [
            (1, None),
            (1, Some(0)),
            (1, Some(31)),
            (1, Some(32)),
            (31, Some(253)),
            (32, Some(254)),
            (255, Some(255)),
            (256, Some(65_532)),
            (65_535, Some(65_533)),
            (65_536, Some(65_536)),
        ] {
            let event = "e".repeat(key_len);
            let data = data_len.map(|len| Bytes::from(vec![7; len]));
            let packet = WsIoPacket::from_event_data(&event, data.as_ref(), &codec).unwrap();
            let expected = rmp_serde::to_vec_named(&(&packet.r#type, &packet.key, &packet.data)).unwrap();
            let limit = expected.len() - 1;
            let encoders = [
                encode_msgpack_event(&event, data.as_ref(), PacketEncodeLimit::Outgoing(limit)),
                codec.encode_with_limit(&packet, Some(PacketEncodeLimit::Outgoing(limit))),
            ];

            for result in encoders {
                assert!(matches!(
                    result,
                    Err(WsIoError::MessageTooLarge {
                        limit: reported_limit, limit_name: "max_outgoing_message_size", size,
                    }) if reported_limit == limit && size == expected.len()
                ));
            }

            for wire in [
                encode_msgpack_event(&event, data.as_ref(), PacketEncodeLimit::Outgoing(expected.len())).unwrap(),
                codec
                    .encode_with_limit(&packet, Some(PacketEncodeLimit::Outgoing(expected.len())))
                    .unwrap(),
            ] {
                assert_eq!(wire, expected);
            }
        }
    }

    #[test]
    fn named_structs_enum_variants_and_extensions_match_rmp_serde() {
        #[derive(Serialize)]
        #[serde(rename = "_ExtStruct")]
        struct Extension((i8, Bytes));

        #[derive(Serialize)]
        struct Coordinates(i64, u128);

        #[derive(Serialize)]
        enum Value {
            Unit,
            Extension(Extension),
            Pair(char, Option<Coordinates>),
            Named { amount: i128, active: bool },
        }

        let payload = [
            Value::Unit,
            Value::Extension(Extension((-7, Bytes::from_static(b"tag")))),
            Value::Pair('茶', Some(Coordinates(i64::MIN, u128::MAX))),
            Value::Pair('a', None),
            Value::Named {
                amount: i128::MIN,
                active: true,
            },
        ];

        let codec = WsIoPacketCodec::Msgpack;
        let packet = WsIoPacket::from_event_data("e", Some(&payload), &codec).unwrap();
        let expected = codec.encode(&packet).unwrap();
        let limit = PacketEncodeLimit::Outgoing(expected.len());
        assert_eq!(encode_msgpack_event("e", Some(&payload), limit).unwrap(), expected);
    }

    struct UnknownSequence(usize);

    impl Serialize for UnknownSequence {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            serializer.collect_seq((0..self.0).filter(|_| true))
        }
    }

    struct UnknownMap(usize);

    impl Serialize for UnknownMap {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            let mut map = serializer.serialize_map(None)?;
            for key in 0..self.0 {
                map.serialize_entry(&key, &())?;
            }

            map.end()
        }
    }

    #[derive(Serialize)]
    struct Flattened<T> {
        id: u8,
        #[serde(flatten)]
        data: T,
    }

    #[derive(Serialize)]
    struct FlattenedFields {
        list: UnknownSequence,
        map: UnknownMap,
    }

    #[test]
    fn unknown_collection_headers_match_rmp_serde_at_each_width() {
        let codec = WsIoPacketCodec::Msgpack;
        for len in [0, 15, 16, 65_535, 65_536] {
            let payload = Flattened {
                id: 1,
                data: FlattenedFields {
                    list: UnknownSequence(len),
                    map: UnknownMap(len),
                },
            };

            let packet = WsIoPacket::from_event_data("event", Some(&payload), &codec).unwrap();
            let expected = codec.encode(&packet).unwrap();
            let limit = PacketEncodeLimit::Outgoing(expected.len());
            assert_eq!(encode_msgpack_event("event", Some(&payload), limit).unwrap(), expected);
        }
    }

    #[derive(Serialize)]
    struct LargeFlattenedFields<'a> {
        chunks: LargeSequence<'a>,
    }

    struct LargeSequence<'a> {
        calls: &'a Cell<usize>,
        fail: bool,
    }

    impl Serialize for LargeSequence<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            self.calls.set(self.calls.get() + 1);
            let mut sequence = serializer.serialize_seq(None)?;
            for _ in 0..1024 {
                sequence.serialize_element(&Bytes::from_static(&[7; 4096]))?;
            }

            if self.fail {
                return Err(S::Error::custom("late collection error"));
            }

            sequence.end()
        }
    }

    #[test]
    fn oversized_flatten_preserves_exact_size_and_inner_errors() {
        let codec = WsIoPacketCodec::Msgpack;
        let calls = Cell::new(0);
        let mut payload = Flattened {
            id: 1,
            data: LargeFlattenedFields {
                chunks: LargeSequence {
                    calls: &calls,
                    fail: false,
                },
            },
        };

        let packet = WsIoPacket::from_event_data("event", Some(&payload), &codec).unwrap();
        let expected_size = codec.encode(&packet).unwrap().len();
        let limit = crate::transport::DEFAULT_MAX_OUTGOING_MESSAGE_SIZE;
        let bound = PacketEncodeLimit::Outgoing(limit);
        calls.set(0);
        assert!(matches!(
            encode_msgpack_event("event", Some(&payload), bound),
            Err(WsIoError::MessageTooLarge { limit: actual_limit, size, .. }) if actual_limit == limit && size == expected_size
        ));

        assert_eq!(calls.get(), 1);

        payload.data.chunks.fail = true;
        calls.set(0);
        assert!(matches!(
            encode_msgpack_event("event", Some(&payload), bound),
            Err(WsIoError::Codec { operation: WsIoCodecOperation::EncodeData, source })
                if source.to_string() == "late collection error"
        ));

        assert_eq!(calls.get(), 1);
    }

    struct FailedChild<'a>(&'a Cell<usize>);

    impl Serialize for FailedChild<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            self.0.set(self.0.get() + 1);
            let mut sequence = serializer.serialize_seq(None)?;
            sequence.serialize_element(&Bytes::from_static(&[17; 40]))?;
            sequence.serialize_element(&Bytes::from_static(&[7; 4096]))?;
            Err(S::Error::custom("failed child"))
        }
    }

    struct RecoveredChild<'a> {
        calls: &'a Cell<usize>,
        prefix: &'a [u8],
    }

    impl Serialize for RecoveredChild<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            let mut sequence = serializer.serialize_seq(None)?;
            sequence.serialize_element(&self.prefix)?;
            assert!(sequence.serialize_element(&FailedChild(self.calls)).is_err());
            sequence.serialize_element(&Bytes::from_static(&[77; 60]))?;
            sequence.end()
        }
    }

    #[test]
    fn failed_unknown_length_child_restores_parent_bytes_and_size() {
        let codec = WsIoPacketCodec::Msgpack;
        let bytes = [123; 65];
        for len in [8, bytes.len()] {
            let calls = Cell::new(0);
            let payload = RecoveredChild {
                calls: &calls,
                prefix: &bytes[..len],
            };

            let packet = WsIoPacket::from_event_data("event", Some(&payload), &codec).unwrap();
            let expected = codec.encode(&packet).unwrap();
            let limit = PacketEncodeLimit::Outgoing(expected.len());
            calls.set(0);
            assert_eq!(encode_msgpack_event("event", Some(&payload), limit).unwrap(), expected);
            assert_eq!(calls.get(), 1);
        }
    }

    struct DisplayPayload<'a> {
        calls: &'a Cell<usize>,
        repeat: usize,
    }

    impl fmt::Display for DisplayPayload<'_> {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.calls.set(self.calls.get() + 1);
            for _ in 0..self.repeat {
                formatter.write_str("MessagePack")?;
            }

            Ok(())
        }
    }

    impl Serialize for DisplayPayload<'_> {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            serializer.collect_str(self)
        }
    }

    #[test]
    fn display_payload_preserves_wire_and_reports_exact_oversize_in_one_pass() {
        let codec = WsIoPacketCodec::Msgpack;
        let calls = Cell::new(0);
        let payload = (
            9,
            DisplayPayload {
                calls: &calls,
                repeat: 9000,
            },
        );

        let packet = WsIoPacket::from_event_data("event", Some(&payload), &codec).unwrap();
        let expected = codec.encode(&packet).unwrap();
        let limit = expected.len();
        calls.set(0);
        assert_eq!(
            encode_msgpack_event("event", Some(&payload), PacketEncodeLimit::Outgoing(limit)).unwrap(),
            expected
        );

        assert_eq!(calls.get(), 1);

        calls.set(0);
        let limit = 32;
        assert!(matches!(
            encode_msgpack_event("event", Some(&payload), PacketEncodeLimit::Outgoing(limit)),
            Err(WsIoError::MessageTooLarge { limit: 32, size, .. }) if size == expected.len()
        ));

        assert_eq!(calls.get(), 1);
    }

    struct CountedPayload {
        calls: Cell<usize>,
        fail: bool,
    }

    impl Serialize for CountedPayload {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            self.calls.set(self.calls.get() + 1);
            let mut tuple = serializer.serialize_tuple(3)?;
            tuple.serialize_element(&Bytes::from_static(&[7; 64]))?;
            tuple.serialize_element(&Bytes::from_static(&[7; 96]))?;
            if self.fail {
                return Err(S::Error::custom("payload encode failure"));
            }

            tuple.serialize_element(&42)?;
            tuple.end()
        }
    }

    #[test]
    fn oversized_payloads_are_serialized_once_and_preserve_serialize_errors() {
        let codecs = [
            WsIoPacketCodec::Msgpack,
            #[cfg(feature = "packet-codec-cbor")]
            WsIoPacketCodec::Cbor,
            #[cfg(feature = "packet-codec-postcard")]
            WsIoPacketCodec::Postcard,
        ];

        for codec in codecs {
            let data = CountedPayload {
                calls: Cell::new(0),
                fail: false,
            };

            let packet = WsIoPacket::from_event_data("e", Some(&data), &codec).unwrap();
            let expected = codec.encode(&packet).unwrap().len();
            data.calls.set(0);
            let limit = PacketEncodeLimit::Outgoing(100);
            assert!(matches!(
                codec.encode_builtin_event("e", Some(&data), limit).unwrap(),
                Err(WsIoError::MessageTooLarge { limit: 100, size, .. }) if size == expected
            ));

            assert_eq!(data.calls.get(), 1);

            let failed = CountedPayload {
                calls: Cell::new(0),
                fail: true,
            };

            let error = codec
                .encode_builtin_event("e", Some(&failed), limit)
                .unwrap()
                .unwrap_err();

            assert_eq!(failed.calls.get(), 1);
            let WsIoError::Codec { operation, source } = error else {
                panic!("expected payload encoder error, got {error:?}");
            };

            let old_error = codec.encode_data(&failed).unwrap_err();
            let WsIoError::Codec { source: old_source, .. } = old_error else {
                panic!("expected payload encoder error, got {old_error:?}");
            };

            assert_eq!(operation, WsIoCodecOperation::EncodeData);
            assert_eq!(source.to_string(), old_source.to_string());
        }
    }
}
