use anyhow::Result;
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
pub struct WsIoPacketLz4TransformerConfig {
    /// The minimum work size for running compression or decompression on Tokio's
    /// blocking pool instead of inline.
    ///
    /// Encoding measures the input size; decoding the larger of the compressed
    /// payload (excluding the frame header) and original sizes. Work always runs inline without an active Tokio runtime.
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

pub(super) fn compress_frame(bytes: &[u8], header: WsIoPacketCompressionFrameHeader) -> Result<Vec<u8>> {
    let capacity = get_maximum_output_size(bytes.len());
    let mut output = header.allocate(capacity)?;
    output.resize(COMPRESSION_FRAME_HEADER_SIZE + capacity, 0);
    let compressed_length = compress_into(bytes, &mut output[COMPRESSION_FRAME_HEADER_SIZE..])?;
    output.truncate(COMPRESSION_FRAME_HEADER_SIZE + compressed_length);
    Ok(output)
}

pub(super) fn decompress(payload: &[u8], original_length: usize) -> Result<Bytes> {
    let mut output = vec![0; original_length];
    let decoded_length = decompress_into(payload, &mut output)?;
    output.truncate(decoded_length);
    Ok(output.into())
}

#[cfg(test)]
mod tests;
