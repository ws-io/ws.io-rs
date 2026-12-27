pub(super) mod context_pool;

super::compression::compression_config! {
    WsIoPacketZstdTransformerConfig {
        /// See [`WsIoPacketTransformer`](super::WsIoPacketTransformer) for how work size is measured.
        blocking_threshold: usize = 64 * 1024,

        /// `0` selects [zstd's default level](::zstd::DEFAULT_COMPRESSION_LEVEL). zstd clamps out-of-range levels.
        compression_level: i32 = 1,

        compression_threshold: usize = 256,

        max_decompressed_size: usize = crate::transport::DEFAULT_MAX_PAYLOAD_SIZE,
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::{
        super::compression::WsIoPacketCompressionTransformer,
        *,
    };
    use crate::error::{
        WsIoError,
        WsIoTransformerOperation,
    };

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
            for malformed in [
                Bytes::from_static(&[0x23, 0, 0, 0, 10, 0xff]),
                Bytes::from(wrong_length),
                valid.slice(..valid.len() - 1),
            ] {
                std::assert_matches!(
                    transformer.decode(malformed).await,
                    Err(WsIoError::Transformer {
                        operation: WsIoTransformerOperation::Decode,
                        ..
                    })
                );

                assert_eq!(
                    transformer.decode(valid.clone()).await.unwrap(),
                    Bytes::from(vec![b'a'; 128])
                );
            }
        }
    }
}
