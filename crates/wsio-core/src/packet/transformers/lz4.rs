use bytes::Bytes;
use lz4_flex::block::{
    compress_into,
    decompress_into,
    get_maximum_output_size,
};

use super::compression::frame::{
    COMPRESSION_FRAME_HEADER_SIZE,
    WsIoPacketCompressionFrameHeader,
};

/// Configuration for the built-in LZ4 block packet transformer.
#[derive(Debug, Clone, Copy)]
#[must_use]
#[non_exhaustive]
pub struct WsIoPacketLz4TransformerConfig {
    /// The minimum work size for running compression or decompression on Tokio's
    /// blocking pool instead of inline.
    ///
    /// Encoding measures the input size; decoding the larger of the compressed payload (excluding
    /// the frame header) and original sizes. Work always runs inline without an active Tokio runtime.
    pub blocking_threshold: usize,

    /// The minimum packet size for attempting compression.
    pub compression_threshold: usize,

    /// Maximum uncompressed packet size accepted during encoding and decoding.
    ///
    /// The frame also limits input to `u32::MAX` bytes.
    pub max_decompressed_size: usize,
}

impl Default for WsIoPacketLz4TransformerConfig {
    fn default() -> Self {
        Self {
            blocking_threshold: 64 * 1024,
            compression_threshold: 256,
            max_decompressed_size: 16 * 1024 * 1024,
        }
    }
}

impl WsIoPacketLz4TransformerConfig {
    pub const fn blocking_threshold(mut self, blocking_threshold: usize) -> Self {
        self.blocking_threshold = blocking_threshold;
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

pub(super) fn compress_frame(bytes: &[u8], header: WsIoPacketCompressionFrameHeader) -> anyhow::Result<Vec<u8>> {
    let capacity = get_maximum_output_size(bytes.len());
    let mut output = header.allocate(capacity)?;
    output.resize(COMPRESSION_FRAME_HEADER_SIZE + capacity, 0);
    let compressed_length = compress_into(bytes, &mut output[COMPRESSION_FRAME_HEADER_SIZE..])?;
    output.truncate(COMPRESSION_FRAME_HEADER_SIZE + compressed_length);
    Ok(output)
}

pub(super) fn decompress(payload: &[u8], original_length: usize) -> anyhow::Result<Bytes> {
    let mut output = vec![0; original_length];
    let decoded_length = decompress_into(payload, &mut output)?;
    output.truncate(decoded_length);
    Ok(output.into())
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;
    use lz4_flex::block::compress;

    use super::{
        super::compression::WsIoPacketCompressionTransformer,
        *,
    };

    #[tokio::test]
    async fn wire_layout_threshold_and_raw_fallback_are_exact() {
        for blocking_threshold in [0, usize::MAX] {
            let transformer = WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                blocking_threshold,
                compression_threshold: 128,
                max_decompressed_size: 1024,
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
                let compressed = compress(&input);
                let use_compressed = input.len() >= 128 && compressed.len() < input.len();
                let mut expected = vec![if use_compressed { 0x25 } else { 0x24 }];
                expected.extend_from_slice(&u32::try_from(input.len()).unwrap().to_be_bytes());
                expected.extend_from_slice(if use_compressed { &compressed } else { &input });
                let encoded = transformer.encode(input.clone()).await.unwrap();
                assert_eq!(encoded.as_ref(), expected.as_slice());
                assert_eq!(transformer.decode(encoded).await.unwrap(), input);
            }
        }
    }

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
            let mut too_long = valid.to_vec();
            too_long[4] = 129;
            let mut shorter_output = transformer.encode(Bytes::from(vec![b'a'; 127])).await.unwrap().to_vec();
            shorter_output[4] = 128;
            for malformed in [
                Bytes::from_static(&[0x22, 0, 0, 0, 0]),
                Bytes::from_static(&[0x24, 0, 0, 0, 2, 1]),
                Bytes::from_static(&[0x25, 0, 0, 0, 10, 0xff]),
                Bytes::from_static(&[0x25, 0, 0, 0, 8, 0, 0, 0]),
                Bytes::from(too_short),
                Bytes::from(too_long),
                Bytes::from(shorter_output),
                valid.slice(..valid.len() - 1),
            ] {
                assert!(transformer.decode(malformed).await.is_err());
                assert_eq!(transformer.decode(valid.clone()).await.unwrap(), input);
            }
        }
    }
}
