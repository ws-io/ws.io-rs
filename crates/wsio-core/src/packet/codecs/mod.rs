use std::sync::Arc;

use bytes::Bytes;
use derive_more::Debug;
use erased_serde::deserialize;
use serde::{
    Deserialize,
    Serialize,
    de::DeserializeOwned,
};

mod bounded;
#[cfg(feature = "packet-codec-cbor")]
mod cbor;
pub mod custom;
mod msgpack;

use self::{
    bounded::BoundedPayloadWriter,
    custom::WsIoPacketCustomCodec,
    msgpack::encode_msgpack_event,
};
use super::{
    WsIoPacket,
    WsIoPacketType,
    transformers::PacketEncodeLimit,
};
#[cfg(any(feature = "packet-codec-cbor", feature = "packet-codec-postcard"))]
use crate::error::WsIoBoxError;
use crate::{
    error::{
        WsIoCodecOperation,
        WsIoError,
        WsIoResult,
    },
    event::validate_event_name,
};

#[derive(Deserialize, Serialize)]
struct InnerPacket<Kind, Key, Data>(Kind, Option<Key>, Option<Data>);

#[derive(Deserialize)]
struct BorrowedInnerPacket<'a>(WsIoPacketType, Option<String>, #[serde(borrow)] Option<&'a [u8]>);

#[derive(Clone, Copy)]
pub(crate) enum PayloadKind {
    Binary,
    Text,
}

fn decoded_packet(r#type: WsIoPacketType, key: Option<String>, data: Option<Bytes>) -> WsIoResult<WsIoPacket> {
    if matches!(r#type, WsIoPacketType::Event) && key.as_deref().is_none_or(str::is_empty) {
        return Err(WsIoError::Protocol("Event packet missing key".to_owned()));
    }

    Ok(WsIoPacket { data, key, r#type })
}

#[inline]
fn encoded_packet_capacity(packet: &WsIoPacket) -> usize {
    // Covers array, type, option, and length headers for payloads under 4 GiB.
    const HEADER_RESERVE: usize = 16;

    packet.key.as_ref().map_or(0, String::len) + packet.data.as_ref().map_or(0, Bytes::len) + HEADER_RESERVE
}

#[cfg(feature = "packet-codec-postcard")]
fn postcard_packet_size(kind: &WsIoPacketType, key: Option<&str>, data_size: Option<usize>) -> WsIoResult<usize> {
    // Postcard prefixes the byte slice with the same varint it uses for usize.
    postcard::experimental::serialized_size(&InnerPacket(kind, key, data_size))
        .map(|headers| headers.saturating_add(data_size.unwrap_or_default()))
        .map_err(WsIoError::codec(WsIoCodecOperation::Encode))
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum WsIoPacketCodec {
    #[cfg(feature = "packet-codec-cbor")]
    #[debug("WsIoPacketCodec::Cbor")]
    Cbor,
    #[debug("WsIoPacketCodec::Custom(<codec>)")]
    Custom(Arc<dyn WsIoPacketCustomCodec>),
    /// Payload structs use rmp-serde's named representation.
    #[debug("WsIoPacketCodec::Msgpack")]
    Msgpack,
    #[cfg(feature = "packet-codec-postcard")]
    #[debug("WsIoPacketCodec::Postcard")]
    Postcard,
}

impl WsIoPacketCodec {
    /// `MessagePack`, Postcard and definite-length CBOR payloads can retain the input allocation.
    pub fn decode(&self, bytes: &Bytes) -> WsIoResult<WsIoPacket> {
        let BorrowedInnerPacket(r#type, key, data) = match self {
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => return cbor::decode(bytes),
            Self::Custom(codec) => {
                return codec
                    .decode(bytes)
                    .map_err(WsIoError::codec(WsIoCodecOperation::Decode));
            },
            Self::Msgpack => rmp_serde::from_slice(bytes).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => postcard::from_bytes(bytes).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
        };

        decoded_packet(r#type, key, data.map(|payload| bytes.slice_ref(payload)))
    }

    pub(crate) fn borrowed_payload<'a>(&self, input: &'a [u8], kind: PayloadKind) -> Option<&'a [u8]> {
        let (len, body) = match self {
            Self::Msgpack => {
                let mut reader = rmp::decode::Bytes::new(input);
                let len = match kind {
                    PayloadKind::Binary => rmp::decode::read_bin_len(&mut reader),
                    PayloadKind::Text => rmp::decode::read_str_len(&mut reader),
                }
                .ok()? as usize;

                (len, reader.remaining_slice())
            },
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => {
                use ciborium_ll::{
                    Decoder,
                    Header,
                };
                let mut body = input;
                let header = Decoder::from(&mut body).pull().ok()?;
                let ((PayloadKind::Binary, Header::Bytes(Some(len))) | (PayloadKind::Text, Header::Text(Some(len)))) =
                    (kind, header)
                else {
                    return None;
                };

                (len, body)
            },
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => {
                // Postcard encodes strings and byte slices with the same length prefix.
                let (body, trailing) = postcard::take_from_bytes::<&[u8]>(input).ok()?;
                return trailing.is_empty().then_some(body);
            },
            Self::Custom(_) => return None,
        };

        // Leave trailing bytes to the codec's regular deserializer.
        (len == body.len()).then_some(body)
    }

    /// For recursive payload types, bound nesting during deserialization. A transport byte
    /// limit alone cannot bound the stack space used to construct or drop `D`.
    #[inline]
    pub fn decode_data<D: DeserializeOwned>(&self, bytes: &[u8]) -> WsIoResult<D> {
        match self {
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => ciborium::from_reader(bytes).map_err(WsIoError::codec(WsIoCodecOperation::DecodeData)),
            Self::Custom(codec) => {
                let mut deserializer = codec
                    .decode_data(bytes)
                    .map_err(WsIoError::codec(WsIoCodecOperation::DecodeData))?;

                deserialize(&mut *deserializer).map_err(WsIoError::codec(WsIoCodecOperation::DecodeData))
            },
            Self::Msgpack => rmp_serde::from_slice(bytes).map_err(WsIoError::codec(WsIoCodecOperation::DecodeData)),
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => postcard::from_bytes(bytes).map_err(WsIoError::codec(WsIoCodecOperation::DecodeData)),
        }
    }

    pub fn encode(&self, packet: &WsIoPacket) -> WsIoResult<Bytes> {
        self.encode_with_limit(packet, None)
    }

    pub(crate) fn encode_with_limit(&self, packet: &WsIoPacket, limit: Option<PacketEncodeLimit>) -> WsIoResult<Bytes> {
        let inner = InnerPacket(&packet.r#type, packet.key.as_ref(), packet.data.as_ref());
        match self {
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => {
                if let Some(limit) = limit {
                    limit.check(cbor::packet_size(
                        &packet.r#type,
                        packet.key.as_deref(),
                        packet.data.as_deref().map(<[u8]>::len),
                    ))?;
                }

                let mut buffer = Vec::with_capacity(encoded_packet_capacity(packet));
                ciborium::into_writer(&inner, &mut buffer).map_err(WsIoError::codec(WsIoCodecOperation::Encode))?;
                Ok(buffer.into())
            },
            Self::Custom(codec) => codec
                .encode(packet)
                .map_err(WsIoError::codec(WsIoCodecOperation::Encode)),
            Self::Msgpack => {
                let capacity = encoded_packet_capacity(packet);
                if let Some(limit) = limit.filter(|limit| capacity > limit.storage_limit()) {
                    limit.check(msgpack::packet_size(packet))?;
                }

                let mut buffer = Vec::with_capacity(capacity);
                rmp_serde::encode::write_named(&mut buffer, &inner)
                    .map_err(WsIoError::codec(WsIoCodecOperation::Encode))?;

                Ok(buffer.into())
            },
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => {
                if let Some(limit) = limit {
                    limit.check(postcard_packet_size(
                        &packet.r#type,
                        packet.key.as_deref(),
                        packet.data.as_deref().map(<[u8]>::len),
                    )?)?;
                }

                postcard::to_extend(&inner, Vec::with_capacity(encoded_packet_capacity(packet)))
                    .map(Bytes::from)
                    .map_err(WsIoError::codec(WsIoCodecOperation::Encode))
            },
        }
    }

    pub(crate) fn encode_builtin_event<D: Serialize>(
        &self,
        event: &str,
        data: Option<&D>,
        limit: PacketEncodeLimit,
    ) -> Option<WsIoResult<Bytes>> {
        Some(match self {
            Self::Custom(_) => return None,
            Self::Msgpack => validate_event_name(event).and_then(|()| encode_msgpack_event(event, data, limit)),
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => self.encode_buffered_event(
                event,
                data,
                limit,
                cbor::write_bounded_data,
                |key, size| Ok(cbor::packet_size(&WsIoPacketType::Event, Some(key), size)),
                cbor::write_event_prefix,
            ),
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => self.encode_buffered_event(
                event,
                data,
                limit,
                |data, writer| postcard::to_io(data, writer).map(drop),
                |key, size| postcard_packet_size(&WsIoPacketType::Event, Some(key), size),
                |key, size, writer| {
                    postcard::to_io(&InnerPacket(WsIoPacketType::Event, Some(key), Some(size)), writer)
                        .map(drop)
                        .map_err(WsIoError::codec(WsIoCodecOperation::Encode))
                },
            ),
        })
    }

    pub(crate) fn encode_init_payload<D: Serialize>(
        &self,
        data: &D,
        limit: PacketEncodeLimit,
    ) -> WsIoResult<WsIoResult<Bytes>> {
        let mut writer = BoundedPayloadWriter::new(limit.storage_limit(), 0);
        let size = match self {
            Self::Custom(_) => return self.encode_data(data).map(Ok),
            Self::Msgpack => {
                msgpack::write_bounded_data(&mut writer, data)?;
                msgpack::packet_size_from_parts(&WsIoPacketType::Init, None, Some(writer.payload_size()))
            },
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => {
                cbor::write_bounded_data(data, &mut writer)
                    .map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?;

                cbor::packet_size(&WsIoPacketType::Init, None, Some(writer.payload_size()))
            },
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => {
                postcard::to_io(data, &mut writer).map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?;
                postcard_packet_size(&WsIoPacketType::Init, None, Some(writer.payload_size()))?
            },
        };

        // Report size failures when preparing the response for sending, after the handshake state changes.
        Ok(limit.check(size).and_then(|()| writer.finish(0, |_| Ok(()))))
    }

    #[cfg(any(feature = "packet-codec-cbor", feature = "packet-codec-postcard"))]
    fn encode_buffered_event<D: Serialize, E: Into<WsIoBoxError>>(
        &self,
        event: &str,
        data: Option<&D>,
        limit: PacketEncodeLimit,
        encode_data: impl FnOnce(&D, &mut BoundedPayloadWriter) -> anyhow::Result<(), E>,
        packet_size: impl FnOnce(&str, Option<usize>) -> WsIoResult<usize>,
        write_prefix: impl FnOnce(&str, usize, &mut [u8]) -> WsIoResult<()>,
    ) -> WsIoResult<Bytes> {
        // Postcard's kind, two option tags and two usize varints use at most 23 bytes.
        // CBOR's array, kind and two length headers fit within the same reserve.
        const MAX_PACKET_HEADERS: usize = 23;

        validate_event_name(event)?;
        let Some(data) = data else {
            limit.check(packet_size(event, None)?)?;
            return self.encode(&WsIoPacket::new_event(event, None));
        };

        let payload_offset = event.len() + MAX_PACKET_HEADERS;
        let mut writer = BoundedPayloadWriter::new(limit.storage_limit().saturating_sub(event.len()), payload_offset);
        encode_data(data, &mut writer).map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?;
        let payload_size = writer.payload_size();
        let size = packet_size(event, Some(payload_size))?;
        limit.check(size)?;
        writer.finish(size - payload_size, |prefix| write_prefix(event, payload_size, prefix))
    }

    #[inline]
    pub fn encode_data<D: Serialize>(&self, data: &D) -> WsIoResult<Bytes> {
        let buffer = match self {
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => {
                let mut buffer = Vec::new();
                ciborium::into_writer(data, &mut buffer).map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?;
                buffer
            },
            Self::Custom(codec) => {
                return codec
                    .encode_data(data)
                    .map_err(WsIoError::codec(WsIoCodecOperation::EncodeData));
            },
            Self::Msgpack => rmp_serde::to_vec_named(data).map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?,
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => postcard::to_allocvec(data).map_err(WsIoError::codec(WsIoCodecOperation::EncodeData))?,
        };

        Ok(buffer.into())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::ensure;
    use erased_serde::{
        Deserializer as ErasedDeserializer,
        Serialize as ErasedSerialize,
    };
    use serde::de::value::{
        Error as ValueError,
        U8Deserializer,
    };

    use super::{
        super::WsIoPacketType,
        *,
    };

    struct EventWireFixtures {
        codec: WsIoPacketCodec,
        kind_offset: usize,
        absent: &'static [u8],
        empty: &'static [u8],
    }

    fn event_wire_fixtures() -> Vec<EventWireFixtures> {
        vec![
            EventWireFixtures {
                codec: WsIoPacketCodec::Msgpack,
                kind_offset: 1,
                absent: &[0x93, 1, 0xa1, b'e', 0xc0],
                empty: &[0x93, 1, 0xa1, b'e', 0xc4, 0],
            },
            #[cfg(feature = "packet-codec-cbor")]
            EventWireFixtures {
                codec: WsIoPacketCodec::Cbor,
                kind_offset: 1,
                absent: &[0x83, 1, 0x61, b'e', 0xf6],
                empty: &[0x83, 1, 0x61, b'e', 0x40],
            },
            #[cfg(feature = "packet-codec-postcard")]
            EventWireFixtures {
                codec: WsIoPacketCodec::Postcard,
                kind_offset: 0,
                absent: &[1, 1, 1, b'e', 0],
                empty: &[1, 1, 1, b'e', 1, 0],
            },
        ]
    }

    #[test]
    fn wire_fixtures_distinguish_absent_and_empty_payload() {
        for EventWireFixtures {
            codec, absent, empty, ..
        } in event_wire_fixtures()
        {
            for (wire, data) in [(absent, None), (empty, Some(Bytes::new()))] {
                let packet = codec.decode(&Bytes::from_static(wire)).unwrap();
                assert!(matches!(packet.r#type, WsIoPacketType::Event));
                assert_eq!(packet.key.as_deref(), Some("e"));
                assert_eq!(packet.data, data);
                assert_eq!(codec.encode(&WsIoPacket::new_event("e", data)).unwrap().as_ref(), wire);
            }
        }
    }

    #[test]
    fn builtin_limits_match_packet_size_at_length_boundaries() {
        for EventWireFixtures { codec, .. } in event_wire_fixtures() {
            for (key_len, data_lengths) in [
                (1, &[None, Some(0), Some(31), Some(32)][..]),
                (23, &[None, Some(23)]),
                (24, &[None, Some(24)]),
                (31, &[Some(253)]),
                (32, &[Some(254)]),
                (127, &[None, Some(127)]),
                (128, &[None, Some(128)]),
                (255, &[None, Some(255)]),
                (256, &[None, Some(256), Some(65_532)]),
                (16_383, &[None, Some(16_383)]),
                (16_384, &[None, Some(16_384)]),
                (65_535, &[None, Some(65_533), Some(65_535)]),
                (65_536, &[None, Some(65_536)]),
            ] {
                let key = "e".repeat(key_len);
                for &data_len in data_lengths {
                    let data = data_len.map(|len| Bytes::from(vec![42; len]));
                    let packet = WsIoPacket::from_event_data(&key, data.as_ref(), &codec).unwrap();
                    let expected = codec.encode(&packet).unwrap();
                    if matches!(codec, WsIoPacketCodec::Msgpack) {
                        let reference = rmp_serde::to_vec_named(&(&packet.r#type, &packet.key, &packet.data)).unwrap();
                        assert_eq!(expected, reference);
                    }

                    let limit = expected.len() - 1;
                    let rejected = PacketEncodeLimit::Outgoing(limit);
                    for result in [
                        codec.encode_with_limit(&packet, Some(rejected)),
                        codec.encode_builtin_event(&key, data.as_ref(), rejected).unwrap(),
                    ] {
                        assert!(matches!(
                            result,
                            Err(WsIoError::MessageTooLarge {
                                limit: actual, limit_name: "max_outgoing_message_size", size,
                            }) if actual == limit && size == expected.len()
                        ));
                    }

                    let exact = PacketEncodeLimit::Outgoing(expected.len());
                    for result in [
                        codec.encode_with_limit(&packet, Some(exact)),
                        codec.encode_builtin_event(&key, data.as_ref(), exact).unwrap(),
                    ] {
                        assert_eq!(result.unwrap(), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn packets_and_typed_payload_round_trip_for_every_codec() {
        for EventWireFixtures { codec, .. } in event_wire_fixtures() {
            let payload = ("世界", vec![0_u32, 127, 128, u32::MAX]);
            let data = codec.encode_data(&payload).unwrap();
            assert_eq!(
                codec.decode_data::<(String, Vec<u32>)>(&data).unwrap(),
                (payload.0.to_owned(), payload.1)
            );

            for packet in [
                WsIoPacket::new_disconnect(),
                WsIoPacket::new_ready(),
                WsIoPacket::new_init(Some(data.clone())),
                WsIoPacket::new_event("世\0\u{200b}e\u{301}界", Some(data)),
            ] {
                let decoded = codec.decode(&codec.encode(&packet).unwrap()).unwrap();
                assert_eq!(decoded.r#type as u8, packet.r#type as u8);
                assert_eq!(decoded.key, packet.key);
                assert_eq!(decoded.data, packet.data);
            }
        }
    }

    #[test]
    fn struct_payloads_use_the_documented_layout_on_every_encode_path() {
        #[derive(Serialize)]
        struct Payload {
            a: u8,
        }

        let payload = Payload { a: 7 };
        let limit = PacketEncodeLimit::Outgoing(64);
        for EventWireFixtures { codec, .. } in event_wire_fixtures() {
            let expected: &[u8] = match codec {
                WsIoPacketCodec::Msgpack => &[0x81, 0xa1, b'a', 7],
                #[cfg(feature = "packet-codec-cbor")]
                WsIoPacketCodec::Cbor => &[0xa1, 0x61, b'a', 7],
                #[cfg(feature = "packet-codec-postcard")]
                WsIoPacketCodec::Postcard => &[7],
                WsIoPacketCodec::Custom(_) => unreachable!("fixtures cover built-in codecs only"),
            };

            assert_eq!(codec.encode_data(&payload).unwrap().as_ref(), expected, "{codec:?}");
            assert_eq!(
                codec.encode_init_payload(&payload, limit).unwrap().unwrap().as_ref(),
                expected,
                "{codec:?}"
            );

            let event = codec.encode_builtin_event("e", Some(&payload), limit).unwrap().unwrap();
            assert_eq!(
                codec.decode(&event).unwrap().data.as_deref(),
                Some(expected),
                "{codec:?}"
            );
        }
    }

    #[test]
    fn decoded_payload_shares_the_input_allocation() {
        for EventWireFixtures { codec, .. } in event_wire_fixtures() {
            let wire = codec
                .encode(&WsIoPacket::new_event("e", Some(Bytes::from_static(b"payload"))))
                .unwrap();

            let data = codec.decode(&wire).unwrap().data.unwrap();
            assert_eq!(data.as_ref(), b"payload");
            assert!(wire.as_ptr_range().contains(&data.as_ptr()), "{codec:?}");
        }
    }

    #[cfg(feature = "packet-codec-cbor")]
    #[test]
    fn cbor_decodes_definite_and_segmented_payloads() {
        let codec = WsIoPacketCodec::Cbor;
        for len in [24, 256, 65_536] {
            let payload = Bytes::from(vec![0x5a; len]);
            let wire = codec
                .encode(&WsIoPacket::new_event("e", Some(payload.clone())))
                .unwrap();

            let decoded = codec.decode(&wire).unwrap().data.unwrap();
            assert_eq!(decoded, payload);
            assert!(wire.as_ptr_range().contains(&decoded.as_ptr()));
        }

        let wire = Bytes::from_static(&[0x9f, 1, 0x7f, 0x61, b'e', 0xff, 0x5f, 0x42, b'o', b'k', 0xff, 0xff]);
        let decoded = codec.decode(&wire).unwrap();
        assert_eq!(decoded.key.as_deref(), Some("e"));
        assert_eq!(decoded.data.as_deref(), Some(b"ok".as_slice()));

        let key = "e".repeat(16 * 1024);
        for len in [2, 32 * 1024] {
            let payload = Bytes::from(vec![0x5a; len]);
            let wire = codec
                .encode(&WsIoPacket::new_event(key.as_str(), Some(payload.clone())))
                .unwrap();

            let decoded = codec.decode(&wire).unwrap();
            assert_eq!(decoded.key.as_deref(), Some(key.as_str()));
            let data = decoded.data.unwrap();
            assert_eq!(data, payload);
            assert_eq!(wire.as_ptr_range().contains(&data.as_ptr()), len > key.len());
        }
    }

    #[cfg(feature = "packet-codec-cbor")]
    #[test]
    fn cbor_rejects_length_headers_beyond_the_input() {
        const HUGE: [u8; 8] = [0xff; 8];

        for wire in [
            [&[0x83, 1, 0x7b][..], &HUGE, b"e"].concat(),
            vec![0x83, 1, 0x62, b'e'],
            [&[0x83, 1, 0x61, b'e', 0x5b][..], &HUGE, b"x"].concat(),
            vec![0x83, 1, 0x61, b'e', 0x42, b'x'],
        ] {
            assert!(
                matches!(
                    WsIoPacketCodec::Cbor.decode(&wire.clone().into()),
                    Err(WsIoError::Codec {
                        operation: WsIoCodecOperation::Decode,
                        ..
                    })
                ),
                "{wire:?}"
            );
        }
    }

    #[test]
    fn malformed_packets_and_every_truncated_fixture_are_rejected() {
        for EventWireFixtures {
            codec,
            kind_offset,
            absent,
            empty,
        } in event_wire_fixtures()
        {
            let assert_decode_error = |wire: Bytes| {
                assert!(
                    matches!(
                        codec.decode(&wire),
                        Err(WsIoError::Codec {
                            operation: WsIoCodecOperation::Decode,
                            ..
                        })
                    ),
                    "{codec:?}, {wire:?}"
                );
            };

            for fixture in [absent, empty] {
                for end in 0..fixture.len() {
                    assert_decode_error(Bytes::from_static(&fixture[..end]));
                }
            }

            assert_decode_error(Bytes::from_static(&[0xff]));
            let mut invalid_key = absent.to_vec();
            invalid_key[absent.len() - 2] = 0xff;
            assert_decode_error(invalid_key.into());

            assert!(matches!(
                codec.decode_data::<u64>(&[]),
                Err(WsIoError::Codec {
                    operation: WsIoCodecOperation::DecodeData,
                    ..
                })
            ));

            for key in [None, Some("")] {
                let invalid = WsIoPacket::new(WsIoPacketType::Event, key, None);
                assert!(matches!(
                    codec.decode(&codec.encode(&invalid).unwrap()),
                    Err(WsIoError::Protocol(_))
                ));
            }

            let mut invalid_type = absent.to_vec();
            invalid_type[kind_offset] = 7;
            assert_decode_error(invalid_type.into());
        }
    }

    struct ScalarCustomCodec {
        fail: bool,
    }

    impl WsIoPacketCustomCodec for ScalarCustomCodec {
        fn decode(&self, bytes: &[u8]) -> anyhow::Result<WsIoPacket> {
            ensure!(!self.fail, "custom decode failure");
            Ok(WsIoPacketCodec::Msgpack.decode(&Bytes::copy_from_slice(bytes))?)
        }

        fn encode(&self, packet: &WsIoPacket) -> anyhow::Result<Bytes> {
            ensure!(!self.fail, "custom encode failure");
            Ok(WsIoPacketCodec::Msgpack.encode(packet)?)
        }

        fn decode_data<'de>(&self, bytes: &'de [u8]) -> anyhow::Result<Box<dyn ErasedDeserializer<'de> + 'de>> {
            ensure!(!self.fail, "custom payload decode failure");
            ensure!(bytes.len() == 1, "expected a scalar byte");
            let decoder = U8Deserializer::<ValueError>::new(bytes[0]);
            Ok(Box::new(<dyn ErasedDeserializer>::erase(decoder)))
        }

        fn encode_data(&self, data: &dyn ErasedSerialize) -> anyhow::Result<Bytes> {
            ensure!(!self.fail, "custom payload encode failure");
            Ok(rmp_serde::to_vec_named(data)?.into())
        }
    }

    #[test]
    fn custom_codec_delegates_erased_payloads_and_preserves_errors() {
        let codec = WsIoPacketCodec::Custom(Arc::new(ScalarCustomCodec { fail: false }));
        let packet = WsIoPacket::new_event("e", Some(codec.encode_data(&7_u8).unwrap()));
        let decoded = codec.decode(&codec.encode(&packet).unwrap()).unwrap();
        assert_eq!(decoded.key, packet.key);
        assert_eq!(codec.decode_data::<u8>(&decoded.data.unwrap()).unwrap(), 7);
        assert!(matches!(
            codec.decode_data::<String>(&[7]),
            Err(WsIoError::Codec {
                operation: WsIoCodecOperation::DecodeData,
                ..
            })
        ));

        let codec = WsIoPacketCodec::Custom(Arc::new(ScalarCustomCodec { fail: true }));
        assert!(matches!(
            WsIoPacket::from_event_data("", Some(&7_u8), &codec),
            Err(WsIoError::EmptyEventName)
        ));

        for (result, expected_operation, expected_source) in [
            (
                codec.encode(&packet).map(drop),
                WsIoCodecOperation::Encode,
                "custom encode failure",
            ),
            (
                codec.decode(&Bytes::new()).map(drop),
                WsIoCodecOperation::Decode,
                "custom decode failure",
            ),
            (
                codec.encode_data(&7_u8).map(drop),
                WsIoCodecOperation::EncodeData,
                "custom payload encode failure",
            ),
            (
                codec.decode_data::<u8>(&[7]).map(drop),
                WsIoCodecOperation::DecodeData,
                "custom payload decode failure",
            ),
        ] {
            let WsIoError::Codec { operation, source } = result.unwrap_err() else {
                panic!("expected a codec error")
            };

            assert_eq!(operation, expected_operation);
            assert_eq!(source.to_string(), expected_source);
        }
    }
}
