use lz4_flex::block::{
    compress_into,
    get_maximum_output_size,
};

use super::compression::frame::{
    COMPRESSION_FRAME_HEADER_SIZE,
    WsIoPacketCompressionFrameHeader,
};

super::compression::compression_config! {
    WsIoPacketLz4TransformerConfig {
        /// See [`WsIoPacketTransformer`](super::WsIoPacketTransformer) for how work size is measured.
        blocking_threshold: usize = 64 * 1024,

        compression_threshold: usize = 256,

        max_decompressed_size: usize = crate::transport::DEFAULT_MAX_PAYLOAD_SIZE,
    }
}

pub(super) fn compress_frame(bytes: &[u8], header: WsIoPacketCompressionFrameHeader) -> anyhow::Result<Vec<u8>> {
    let capacity = get_maximum_output_size(bytes.len());
    // A zeroed allocation lets the allocator leave unused output pages untouched.
    let mut output = vec![0; COMPRESSION_FRAME_HEADER_SIZE + capacity];
    output[..COMPRESSION_FRAME_HEADER_SIZE].copy_from_slice(&header.to_bytes());
    let compressed_length = compress_into(bytes, &mut output[COMPRESSION_FRAME_HEADER_SIZE..])?;
    output.truncate(COMPRESSION_FRAME_HEADER_SIZE + compressed_length);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use futures_util::FutureExt;

    use super::{
        super::compression::WsIoPacketCompressionTransformer,
        *,
    };
    use crate::error::{
        WsIoError,
        WsIoTransformerOperation,
    };

    #[test]
    fn independent_block_fixture_and_runtime_free_processing_work() {
        let transformer = WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
            blocking_threshold: 0,
            compression_threshold: 0,
            ..WsIoPacketLz4TransformerConfig::default()
        });

        // One literal, an 18-byte match at offset 1, then five final literals.
        let wire = Bytes::from_static(&[0x25, 0, 0, 0, 24, 0x1e, b'a', 1, 0, 0x50, b'a', b'a', b'a', b'a', b'a']);
        assert_eq!(
            transformer.decode(wire).now_or_never().unwrap().unwrap(),
            Bytes::from(vec![b'a'; 24])
        );

        let input = Bytes::from(vec![b'a'; 128]);
        let encoded = transformer.encode(input.clone()).now_or_never().unwrap().unwrap();
        assert_eq!(transformer.decode(encoded).now_or_never().unwrap().unwrap(), input);
    }

    #[tokio::test]
    async fn corrupt_frames_and_algorithm_mismatches_are_rejected() {
        for blocking_threshold in [0, usize::MAX] {
            let transformer = WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                blocking_threshold,
                compression_threshold: 0,
                max_decompressed_size: 128,
            });

            let input = Bytes::from(vec![b'a'; 128]);
            let valid = transformer.encode(input.clone()).await.unwrap();
            let mut too_short = valid.to_vec();
            too_short[4] = 127;
            let mut shorter_output = transformer.encode(Bytes::from(vec![b'a'; 127])).await.unwrap().to_vec();
            shorter_output[4] = 128;
            for malformed in [
                Bytes::from_static(&[0x22, 0, 0, 0, 0]),
                Bytes::from_static(&[0x24, 0, 0, 0, 2, 1]),
                Bytes::from_static(&[0x25, 0, 0, 0, 10, 0xff]),
                Bytes::from_static(&[0x25, 0, 0, 0, 8, 0, 0, 0]),
                Bytes::from(too_short),
                Bytes::from(shorter_output),
                valid.slice(..valid.len() - 1),
            ] {
                std::assert_matches!(
                    transformer.decode(malformed).await,
                    Err(WsIoError::Transformer {
                        operation: WsIoTransformerOperation::Decode,
                        ..
                    })
                );

                assert_eq!(transformer.decode(valid.clone()).await.unwrap(), input);
            }
        }
    }
}
