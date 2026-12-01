use std::sync::Arc;

use bytes::Bytes;
use derive_more::Debug;

#[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
mod compression;
pub mod custom;
#[cfg(feature = "packet-transformer-lz4")]
pub mod lz4;
#[cfg(feature = "packet-transformer-zstd")]
pub mod zstd;

#[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
use self::compression::WsIoPacketCompressionTransformer;
use self::custom::WsIoPacketCustomTransformer;
#[cfg(feature = "packet-transformer-lz4")]
use self::lz4::WsIoPacketLz4TransformerConfig;
#[cfg(feature = "packet-transformer-zstd")]
use self::zstd::WsIoPacketZstdTransformerConfig;
use crate::error::{
    WsIoError,
    WsIoResult,
    WsIoTransformerOperation,
};

#[derive(Clone, Debug, Default)]
enum WsIoPacketTransformerKind {
    #[default]
    #[debug("WsIoPacketTransformer::Noop")]
    Noop,

    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    #[debug("{_0:?}")]
    Compression(WsIoPacketCompressionTransformer),
    #[debug("WsIoPacketTransformer::Custom(<transformer>)")]
    Custom(Arc<dyn WsIoPacketCustomTransformer>),
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum PacketEncodeLimit {
    Outgoing(usize),
    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    Compression(usize),
}

impl PacketEncodeLimit {
    pub(crate) fn storage_limit(self) -> usize {
        match self {
            Self::Outgoing(max) => max,
            #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
            Self::Compression(max) => max.min(u32::MAX as usize),
        }
    }

    pub(crate) fn check(self, size: usize) -> WsIoResult<()> {
        match self {
            Self::Outgoing(limit) if size > limit => Err(WsIoError::MessageTooLarge {
                limit,
                limit_name: "max_outgoing_message_size",
                size,
            }),
            Self::Outgoing(_) => Ok(()),
            #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
            Self::Compression(max) => {
                compression::check_decompressed_size(max, size)?;
                compression::frame::check_original_length(size).map(drop)
            },
        }
    }
}

/// Both peers must select the same transformation.
///
/// Built-in compression and decompression run inline outside Tokio. Within Tokio, work at or above
/// `blocking_threshold` runs on the blocking pool, with `available_parallelism` slots shared by
/// clones. Submitted work continues if the caller drops the future. Encoding measures the input
/// length, and decoding measures the larger of the payload and original lengths.
#[derive(Clone, Debug, Default)]
#[debug("{kind:?}")]
pub struct WsIoPacketTransformer {
    kind: WsIoPacketTransformerKind,
}

impl WsIoPacketTransformer {
    pub(crate) fn packet_encode_limit(&self, max_outgoing: usize) -> Option<PacketEncodeLimit> {
        match &self.kind {
            WsIoPacketTransformerKind::Noop => Some(PacketEncodeLimit::Outgoing(max_outgoing)),
            #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
            WsIoPacketTransformerKind::Compression(transformer) => {
                Some(PacketEncodeLimit::Compression(transformer.max_decompressed_size()))
            },
            WsIoPacketTransformerKind::Custom(_) => None,
        }
    }

    pub fn custom(transformer: Arc<dyn WsIoPacketCustomTransformer>) -> Self {
        Self {
            kind: WsIoPacketTransformerKind::Custom(transformer),
        }
    }

    /// # Errors
    ///
    /// Built-in original lengths above `max_decompressed_size` are [`WsIoError::MessageTooLarge`];
    /// every other failure is [`WsIoError::Transformer`].
    pub async fn decode(&self, bytes: Bytes) -> WsIoResult<Bytes> {
        match &self.kind {
            WsIoPacketTransformerKind::Noop => Ok(bytes),

            #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
            WsIoPacketTransformerKind::Compression(transformer) => transformer.decode(bytes).await,
            WsIoPacketTransformerKind::Custom(transformer) => transformer
                .decode(&bytes)
                .await
                .map_err(WsIoError::transformer(WsIoTransformerOperation::Decode)),
        }
    }

    /// # Errors
    ///
    /// Built-in input above `max_decompressed_size` or `u32::MAX` bytes is
    /// [`WsIoError::MessageTooLarge`]; every other failure is [`WsIoError::Transformer`].
    pub async fn encode(&self, bytes: Bytes) -> WsIoResult<Bytes> {
        match &self.kind {
            WsIoPacketTransformerKind::Noop => Ok(bytes),

            #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
            WsIoPacketTransformerKind::Compression(transformer) => transformer.encode(bytes).await,
            WsIoPacketTransformerKind::Custom(transformer) => transformer
                .encode(&bytes)
                .await
                .map_err(WsIoError::transformer(WsIoTransformerOperation::Encode)),
        }
    }

    /// The compressed payload is a bare LZ4 block.
    #[cfg(feature = "packet-transformer-lz4")]
    pub fn lz4(config: WsIoPacketLz4TransformerConfig) -> Self {
        Self {
            kind: WsIoPacketTransformerKind::Compression(WsIoPacketCompressionTransformer::lz4(config)),
        }
    }

    /// The compressed payload is a zstd frame. Compression and decompression contexts are reused
    /// across calls and clones.
    #[cfg(feature = "packet-transformer-zstd")]
    pub fn zstd(config: WsIoPacketZstdTransformerConfig) -> Self {
        Self {
            kind: WsIoPacketTransformerKind::Compression(WsIoPacketCompressionTransformer::zstd(config)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::tagged_transformer;

    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    #[test]
    fn configured_compression_limit_takes_priority_over_frame_length() {
        let max_frame = u32::MAX as usize;
        let configured = max_frame + 1;
        let limit = PacketEncodeLimit::Compression(configured);
        assert_eq!(limit.storage_limit(), max_frame);
        assert!(limit.check(max_frame).is_ok());
        assert!(matches!(
            limit.check(configured),
            Err(WsIoError::MessageTooLarge {
                limit,
                limit_name: "the ws.io compression frame length limit",
                size,
            }) if limit == max_frame && size == configured
        ));

        assert!(matches!(
            limit.check(configured + 1),
            Err(WsIoError::MessageTooLarge { limit, limit_name: "max_decompressed_size", size })
                if limit == configured && size == configured + 1
        ));
    }

    #[tokio::test]
    async fn custom_transformer_round_trips_and_propagates_errors() {
        let transformer = tagged_transformer(4);
        assert_eq!(
            transformer.encode(Bytes::from_static(b"data")).await.unwrap().as_ref(),
            b"\xa5data"
        );

        assert_eq!(
            transformer
                .decode(Bytes::from_static(b"\xa5data"))
                .await
                .unwrap()
                .as_ref(),
            b"data"
        );

        for (result, expected_operation, expected_source) in [
            (
                transformer.encode(Bytes::from_static(b"large")).await,
                WsIoTransformerOperation::Encode,
                "custom input too large",
            ),
            (
                transformer.decode(Bytes::from_static(b"wrong")).await,
                WsIoTransformerOperation::Decode,
                "invalid custom tag",
            ),
        ] {
            let WsIoError::Transformer { operation, source } = result.unwrap_err() else {
                panic!("expected a transformer error")
            };

            assert_eq!(operation, expected_operation);
            assert_eq!(source.to_string(), expected_source);
        }
    }

    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    #[tokio::test]
    async fn public_compression_constructors_apply_config() {
        for (transformer, descriptor) in [
            #[cfg(feature = "packet-transformer-zstd")]
            (
                WsIoPacketTransformer::zstd(
                    WsIoPacketZstdTransformerConfig::default()
                        .compression_threshold(0)
                        .max_decompressed_size(128),
                ),
                0x23,
            ),
            #[cfg(feature = "packet-transformer-lz4")]
            (
                WsIoPacketTransformer::lz4(
                    WsIoPacketLz4TransformerConfig::default()
                        .compression_threshold(0)
                        .max_decompressed_size(128),
                ),
                0x25,
            ),
        ] {
            let input = Bytes::from_static(&[b'a'; 128]);
            let wire = transformer.encode(input.clone()).await.unwrap();
            assert_eq!(wire[0], descriptor);
            assert_eq!(transformer.decode(wire).await.unwrap(), input);
            assert!(matches!(
                transformer.encode(Bytes::from_static(&[b'a'; 129])).await,
                Err(WsIoError::MessageTooLarge {
                    limit: 128,
                    limit_name: "max_decompressed_size",
                    size: 129
                })
            ));
        }
    }

    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    #[tokio::test]
    async fn compression_defaults_bound_encoder_input_and_decoder_output() {
        const LIMIT: usize = 4 * 1024 * 1024;

        let oversized = Bytes::from(vec![0; LIMIT + 1]);
        for (transformer, permissive) in [
            #[cfg(feature = "packet-transformer-zstd")]
            (
                WsIoPacketTransformer::zstd(WsIoPacketZstdTransformerConfig::default()),
                WsIoPacketTransformer::zstd(
                    WsIoPacketZstdTransformerConfig::default().max_decompressed_size(LIMIT + 1),
                ),
            ),
            #[cfg(feature = "packet-transformer-lz4")]
            (
                WsIoPacketTransformer::lz4(WsIoPacketLz4TransformerConfig::default()),
                WsIoPacketTransformer::lz4(WsIoPacketLz4TransformerConfig::default().max_decompressed_size(LIMIT + 1)),
            ),
        ] {
            let data = oversized.slice(..LIMIT);
            let wire = transformer.encode(data.clone()).await.unwrap();
            assert_eq!(transformer.decode(wire).await.unwrap(), data);

            let wire = permissive.encode(oversized.clone()).await.unwrap();
            assert!(wire.len() < LIMIT);
            for result in [
                transformer.encode(oversized.clone()).await,
                transformer.decode(wire).await,
            ] {
                assert!(matches!(
                    result,
                    Err(WsIoError::MessageTooLarge { limit: LIMIT, limit_name: "max_decompressed_size", size })
                        if size == LIMIT + 1
                ));
            }
        }
    }
}
