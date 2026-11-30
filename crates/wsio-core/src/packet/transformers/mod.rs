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

/// A packet transformation strategy for a client or server; peers must select the same one.
///
/// [`Default::default`] is a no-op that returns the input allocation unchanged.
///
/// The built-in compression strategies frame each packet as a one-byte descriptor
/// (bits 5-7: version `1`, bits 1-4: algorithm, bit 0: compressed), a big-endian
/// `u32` original length, and the raw or compressed payload. Packets below the
/// compression threshold, or that compression does not shrink, are sent raw.
/// With a Tokio runtime, compression and decompression at or above the blocking threshold run
/// on Tokio's blocking pool, at most
/// `available_parallelism` tasks at a time per transformer and its clones; dropping
/// a [`Self::decode`] or [`Self::encode`] future does not stop work already submitted
/// there. zstd contexts are reused across calls and clones.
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

    /// Decodes one complete transformed WebSocket packet.
    ///
    /// # Errors
    ///
    /// Custom transformer errors and malformed built-in frames or other algorithms are
    /// [`WsIoError::Transformer`]; built-in original lengths above `max_decompressed_size` are
    /// [`WsIoError::MessageTooLarge`].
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

    /// Encodes one complete codec packet for WebSocket transmission.
    ///
    /// # Errors
    ///
    /// Custom transformer errors are [`WsIoError::Transformer`]; built-in input above
    /// `max_decompressed_size` or `u32::MAX` bytes is [`WsIoError::MessageTooLarge`].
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

    /// Creates a built-in LZ4 transformer: frame algorithm `2`, with a bare LZ4 block
    /// payload (no LZ4 frame or length prefix).
    #[cfg(feature = "packet-transformer-lz4")]
    pub fn lz4(config: WsIoPacketLz4TransformerConfig) -> Self {
        Self {
            kind: WsIoPacketTransformerKind::Compression(WsIoPacketCompressionTransformer::lz4(config)),
        }
    }

    /// Creates a built-in zstd transformer: frame algorithm `1`, with a zstd frame payload.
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

    #[cfg(feature = "packet-transformer-zstd")]
    #[tokio::test]
    async fn public_zstd_transformer_applies_config() {
        let transformer = WsIoPacketTransformer::zstd(WsIoPacketZstdTransformerConfig {
            compression_threshold: usize::MAX,
            max_decompressed_size: 4,
            ..WsIoPacketZstdTransformerConfig::default()
        });

        let wire = Bytes::from_static(&[0x22, 0, 0, 0, 4, b'd', b'a', b't', b'a']);
        assert_eq!(transformer.encode(Bytes::from_static(b"data")).await.unwrap(), wire);
        assert_eq!(transformer.decode(wire).await.unwrap().as_ref(), b"data");
        assert!(transformer.encode(Bytes::from_static(b"large")).await.is_err());
    }

    #[cfg(feature = "packet-transformer-lz4")]
    #[tokio::test]
    async fn public_lz4_transformer_applies_config() {
        let transformer = WsIoPacketTransformer::lz4(WsIoPacketLz4TransformerConfig {
            compression_threshold: usize::MAX,
            max_decompressed_size: 4,
            ..WsIoPacketLz4TransformerConfig::default()
        });

        let wire = Bytes::from_static(&[0x24, 0, 0, 0, 4, b'd', b'a', b't', b'a']);
        assert_eq!(transformer.encode(Bytes::from_static(b"data")).await.unwrap(), wire);
        assert_eq!(transformer.decode(wire).await.unwrap().as_ref(), b"data");
        assert!(transformer.encode(Bytes::from_static(b"large")).await.is_err());
    }

    #[cfg(all(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    #[tokio::test]
    async fn built_in_compression_algorithms_do_not_silently_accept_each_other() {
        let lz4 = WsIoPacketTransformer::lz4(WsIoPacketLz4TransformerConfig::default());
        let zstd = WsIoPacketTransformer::zstd(WsIoPacketZstdTransformerConfig::default());
        for input in [Bytes::from_static(b"x"), Bytes::from(vec![b'a'; 1024])] {
            assert!(lz4.decode(zstd.encode(input.clone()).await.unwrap()).await.is_err());
            assert!(zstd.decode(lz4.encode(input).await.unwrap()).await.is_err());
        }
    }
}
