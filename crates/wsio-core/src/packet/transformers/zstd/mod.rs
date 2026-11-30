pub(super) mod context_pool;

/// Configuration for the built-in zstd packet transformer.
#[derive(Debug, Clone, Copy)]
pub struct WsIoPacketZstdTransformerConfig {
    /// The minimum work size for running compression or decompression on Tokio's
    /// blocking pool instead of inline.
    ///
    /// Encoding measures the input size; decoding the larger of the compressed
    /// payload (excluding the frame header) and original sizes. Work always runs inline without an active Tokio runtime.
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

#[cfg(test)]
mod tests;
