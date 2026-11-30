use std::sync::Arc;

use bytes::Bytes;
use derive_more::Debug;
use erased_serde::deserialize;
use serde::{
    Serialize,
    de::DeserializeOwned,
};

pub mod custom;

use self::custom::WsIoPacketCustomCodec;
use super::WsIoPacket;
use crate::error::{
    WsIoCodecOperation,
    WsIoError,
    WsIoResult,
};

/// The buffer's slack covers the array, packet type, option and
/// length headers of msgpack, CBOR and postcard for payloads under 4 GiB.
#[inline]
fn encoded_packet_buffer(packet: &WsIoPacket) -> Vec<u8> {
    Vec::with_capacity(packet.key.as_ref().map_or(0, String::len) + packet.data.as_ref().map_or(0, Bytes::len) + 16)
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum WsIoPacketCodec {
    #[cfg(feature = "packet-codec-cbor")]
    #[debug("WsIoPacketCodec::Cbor")]
    Cbor,
    #[debug("WsIoPacketCodec::Custom(<codec>)")]
    Custom(Arc<dyn WsIoPacketCustomCodec>),
    #[debug("WsIoPacketCodec::Msgpack")]
    Msgpack,
    #[cfg(feature = "packet-codec-postcard")]
    #[debug("WsIoPacketCodec::Postcard")]
    Postcard,
}

impl WsIoPacketCodec {
    /// Msgpack and postcard payloads share `bytes`' allocation instead of being copied.
    pub fn decode(&self, bytes: &Bytes) -> WsIoResult<WsIoPacket> {
        let inner = match self {
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => {
                let inner =
                    ciborium::from_reader(bytes.as_ref()).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?;

                return WsIoPacket::from_inner(inner);
            },
            Self::Custom(codec) => {
                return codec
                    .decode(bytes)
                    .map_err(WsIoError::codec(WsIoCodecOperation::Decode));
            },
            Self::Msgpack => rmp_serde::from_slice(bytes).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => postcard::from_bytes(bytes).map_err(WsIoError::codec(WsIoCodecOperation::Decode))?,
        };

        WsIoPacket::from_borrowed_inner(inner, bytes)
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
        let inner = packet.to_inner_ref();
        let buffer = match self {
            #[cfg(feature = "packet-codec-cbor")]
            Self::Cbor => {
                let mut buffer = encoded_packet_buffer(packet);
                ciborium::into_writer(&inner, &mut buffer).map_err(WsIoError::codec(WsIoCodecOperation::Encode))?;
                buffer
            },
            Self::Custom(codec) => {
                return codec
                    .encode(packet)
                    .map_err(WsIoError::codec(WsIoCodecOperation::Encode));
            },
            Self::Msgpack => {
                let mut buffer = encoded_packet_buffer(packet);
                rmp_serde::encode::write_named(&mut buffer, &inner)
                    .map_err(WsIoError::codec(WsIoCodecOperation::Encode))?;

                buffer
            },
            #[cfg(feature = "packet-codec-postcard")]
            Self::Postcard => postcard::to_extend(&inner, encoded_packet_buffer(packet))
                .map_err(WsIoError::codec(WsIoCodecOperation::Encode))?,
        };

        Ok(buffer.into())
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

    /// Codec, packet-type byte index, `[Event, "e", null]` wire bytes, and `[Event, "e", empty bytes]` wire bytes.
    fn fixtures() -> Vec<(WsIoPacketCodec, usize, &'static [u8], &'static [u8])> {
        vec![
            (
                WsIoPacketCodec::Msgpack,
                1,
                &[0x93, 1, 0xa1, b'e', 0xc0],
                &[0x93, 1, 0xa1, b'e', 0xc4, 0],
            ),
            #[cfg(feature = "packet-codec-cbor")]
            (
                WsIoPacketCodec::Cbor,
                1,
                &[0x83, 1, 0x61, b'e', 0xf6],
                &[0x83, 1, 0x61, b'e', 0x40],
            ),
            #[cfg(feature = "packet-codec-postcard")]
            (
                WsIoPacketCodec::Postcard,
                0,
                &[1, 1, 1, b'e', 0],
                &[1, 1, 1, b'e', 1, 0],
            ),
        ]
    }

    #[test]
    fn wire_fixtures_distinguish_absent_and_empty_payload() {
        for (codec, _, absent, empty) in fixtures() {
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
    fn packets_and_typed_payload_round_trip_for_every_codec() {
        for (codec, _, _, _) in fixtures() {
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
                WsIoPacket::new_event("世界", Some(data)),
            ] {
                let decoded = codec.decode(&codec.encode(&packet).unwrap()).unwrap();
                assert_eq!(decoded.r#type as u8, packet.r#type as u8);
                assert_eq!(decoded.key, packet.key);
                assert_eq!(decoded.data, packet.data);
            }

            // An independent scalar fixture, not generated by the encoder under test.
            assert_eq!(codec.encode_data(&7_u8).unwrap().as_ref(), &[7]);
            assert_eq!(codec.decode_data::<u8>(&[7]).unwrap(), 7);
        }
    }

    #[test]
    fn decoded_payload_shares_the_input_allocation() {
        for (codec, _, _, _) in fixtures() {
            let wire = codec
                .encode(&WsIoPacket::new_event("e", Some(Bytes::from_static(b"payload"))))
                .unwrap();

            let data = codec.decode(&wire).unwrap().data.unwrap();
            assert_eq!(data.as_ref(), b"payload");
            // ciborium only deserializes from readers, which cannot lend borrowed bytes.
            #[cfg(feature = "packet-codec-cbor")]
            if matches!(codec, WsIoPacketCodec::Cbor) {
                continue;
            }

            assert!(wire.as_ptr_range().contains(&data.as_ptr()), "{codec:?}");
        }
    }

    #[test]
    fn malformed_packets_and_every_truncated_fixture_are_rejected() {
        for (codec, type_index, absent, empty) in fixtures() {
            for fixture in [absent, empty] {
                for end in 0..fixture.len() {
                    assert!(
                        codec.decode(&Bytes::from_static(&fixture[..end])).is_err(),
                        "{codec:?}, prefix {end}"
                    );
                }
            }

            assert!(codec.decode(&Bytes::from_static(&[0xff])).is_err());
            assert!(codec.decode_data::<u64>(&[]).is_err());
            let payload = codec.encode_data(&"payload").unwrap();
            for end in 0..payload.len() {
                assert!(codec.decode_data::<String>(&payload[..end]).is_err());
            }

            for key in [None, Some("")] {
                let invalid = WsIoPacket::new(WsIoPacketType::Event, key, None);
                assert!(codec.decode(&codec.encode(&invalid).unwrap()).is_err());
            }

            let mut invalid_type = absent.to_vec();
            invalid_type[type_index] = 7;
            assert!(codec.decode(&invalid_type.into()).is_err());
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
        assert!(codec.decode_data::<String>(&[7]).is_err());
        let codec = WsIoPacketCodec::Custom(Arc::new(ScalarCustomCodec { fail: true }));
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
