use std::{
    fmt,
    fmt::{
        Debug as FmtDebug,
        Formatter,
    },
    sync::Arc,
};

use bytes::Bytes;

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

#[derive(Clone, Default)]
enum WsIoPacketTransformerKind {
    #[default]
    Noop,

    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    Compression(WsIoPacketCompressionTransformer),
    Custom(Arc<dyn WsIoPacketCustomTransformer>),
}

/// Both peers must select the same transformation.
///
/// Built-in compression and decompression run inline outside Tokio. Within Tokio, work at or above
/// `blocking_threshold` runs on the blocking pool, with `available_parallelism` slots shared by
/// clones. Submitted work continues if the caller drops the future. Encoding measures the input
/// length, and decoding measures the larger of the payload and original lengths.
#[derive(Clone, Default)]
pub struct WsIoPacketTransformer {
    kind: WsIoPacketTransformerKind,
}

impl FmtDebug for WsIoPacketTransformer {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match &self.kind {
            WsIoPacketTransformerKind::Noop => f.write_str("WsIoPacketTransformer::Noop"),

            #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
            WsIoPacketTransformerKind::Compression(transformer) => f.write_str(transformer.debug_name()),
            WsIoPacketTransformerKind::Custom(_) => f.write_str("WsIoPacketTransformer::Custom(<transformer>)"),
        }
    }
}

impl WsIoPacketTransformer {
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
                        .compression_threshold(usize::MAX)
                        .max_decompressed_size(4),
                ),
                0x22,
            ),
            #[cfg(feature = "packet-transformer-lz4")]
            (
                WsIoPacketTransformer::lz4(
                    WsIoPacketLz4TransformerConfig::default()
                        .compression_threshold(usize::MAX)
                        .max_decompressed_size(4),
                ),
                0x24,
            ),
        ] {
            let wire = Bytes::from(vec![descriptor, 0, 0, 0, 4, b'd', b'a', b't', b'a']);
            assert_eq!(transformer.encode(Bytes::from_static(b"data")).await.unwrap(), wire);
            assert_eq!(transformer.decode(wire).await.unwrap().as_ref(), b"data");
            assert!(transformer.encode(Bytes::from_static(b"large")).await.is_err());
        }
    }
}
