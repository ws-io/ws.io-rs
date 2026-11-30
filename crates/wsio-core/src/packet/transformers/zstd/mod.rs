pub(super) mod context_pool;

/// Configuration for the built-in zstd packet transformer.
#[derive(Debug, Clone, Copy)]
#[must_use]
#[non_exhaustive]
pub struct WsIoPacketZstdTransformerConfig {
    /// The minimum work size for running compression or decompression on Tokio's
    /// blocking pool instead of inline.
    ///
    /// Encoding measures the input size; decoding the larger of the compressed payload (excluding
    /// the frame header) and original sizes. Work always runs inline without an active Tokio runtime.
    pub blocking_threshold: usize,

    /// zstd clamps out-of-range levels instead of rejecting them, and treats `0` as its
    /// default level (3).
    pub compression_level: i32,

    /// The minimum packet size for attempting compression.
    pub compression_threshold: usize,

    /// Maximum uncompressed packet size accepted during encoding and decoding.
    ///
    /// The frame also limits input to `u32::MAX` bytes.
    pub max_decompressed_size: usize,
}

impl Default for WsIoPacketZstdTransformerConfig {
    fn default() -> Self {
        Self {
            blocking_threshold: 64 * 1024,
            compression_level: 3,
            compression_threshold: 256,
            max_decompressed_size: 16 * 1024 * 1024,
        }
    }
}

impl WsIoPacketZstdTransformerConfig {
    pub const fn blocking_threshold(mut self, blocking_threshold: usize) -> Self {
        self.blocking_threshold = blocking_threshold;
        self
    }

    pub const fn compression_level(mut self, compression_level: i32) -> Self {
        self.compression_level = compression_level;
        self
    }

    pub const fn compression_threshold(mut self, compression_threshold: usize) -> Self {
        self.compression_threshold = compression_threshold;
        self
    }

    pub const fn max_decompressed_size(mut self, max_decompressed_size: usize) -> Self {
        self.max_decompressed_size = max_decompressed_size;
        self
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use tokio::time::timeout;
    use zstd::bulk::compress;

    use super::{
        super::compression::WsIoPacketCompressionTransformer,
        *,
    };
    use crate::test_support::TEST_TIMEOUT;

    #[tokio::test]
    async fn wire_layout_threshold_and_raw_fallback_are_exact() {
        for blocking_threshold in [0, usize::MAX] {
            let transformer = WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                blocking_threshold,
                compression_threshold: 128,
                max_decompressed_size: 1024,
                ..WsIoPacketZstdTransformerConfig::default()
            });

            for input in [
                Bytes::new(),
                Bytes::from_static(b"x"),
                Bytes::from(vec![b'a'; 127]),
                Bytes::from(vec![b'a'; 128]),
                Bytes::from(vec![b'a'; 129]),
                Bytes::from((0..=255).collect::<Vec<u8>>()),
                Bytes::from(vec![b'a'; 1024]),
            ] {
                let compressed =
                    compress(&input, WsIoPacketZstdTransformerConfig::default().compression_level).unwrap();

                let use_compressed = input.len() >= 128 && compressed.len() < input.len();
                let mut expected = vec![if use_compressed { 0x23 } else { 0x22 }];
                expected.extend_from_slice(&u32::try_from(input.len()).unwrap().to_be_bytes());
                expected.extend_from_slice(if use_compressed { &compressed } else { &input });

                let encoded = transformer.encode(input.clone()).await.unwrap();
                assert_eq!(encoded.as_ref(), expected.as_slice());
                assert_eq!(transformer.decode(encoded).await.unwrap(), input);
            }
        }
    }

    #[tokio::test]
    async fn corruption_is_rejected_without_poisoning_reused_contexts() {
        for blocking_threshold in [0, usize::MAX] {
            let transformer = WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                blocking_threshold,
                compression_threshold: 0,
                max_decompressed_size: 128,
                ..WsIoPacketZstdTransformerConfig::default()
            });

            let valid = transformer.encode(Bytes::from(vec![b'a'; 128])).await.unwrap();
            let mut wrong_length = valid.to_vec();
            wrong_length[4] = 127;
            let mut excessive_length = valid.to_vec();
            excessive_length[1..5].copy_from_slice(&129_u32.to_be_bytes());
            for malformed in [
                Bytes::from_static(&[0x22, 0, 0, 0, 2, 1]),
                Bytes::from_static(&[0x23, 0, 0, 0, 10, 0xff]),
                Bytes::from(wrong_length),
                Bytes::from(excessive_length),
                valid.slice(..valid.len() - 1),
            ] {
                assert!(transformer.decode(malformed).await.is_err());
                assert_eq!(
                    transformer.decode(valid.clone()).await.unwrap(),
                    Bytes::from(vec![b'a'; 128])
                );

                assert_eq!(
                    transformer
                        .decode(transformer.encode(Bytes::from_static(b"ok")).await.unwrap())
                        .await
                        .unwrap()
                        .as_ref(),
                    b"ok"
                );
            }
        }
    }

    #[tokio::test]
    async fn cloned_transformers_can_share_contexts_concurrently() {
        let transformer = WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
            blocking_threshold: 0,
            compression_threshold: 0,
            max_decompressed_size: 4096,
            ..WsIoPacketZstdTransformerConfig::default()
        });

        let mut tasks = tokio::task::JoinSet::new();
        for byte in 0..16 {
            let transformer = transformer.clone();
            tasks.spawn(async move {
                let input = Bytes::from(vec![byte; 4096]);
                let encoded = transformer.encode(input.clone()).await.unwrap();
                assert_eq!(transformer.decode(encoded).await.unwrap(), input);
            });
        }

        timeout(TEST_TIMEOUT, async {
            while let Some(result) = tasks.join_next().await {
                result.unwrap();
            }
        })
        .await
        .unwrap();
    }
}
