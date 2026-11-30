use anyhow::{
    anyhow,
    bail,
    ensure,
};
use bytes::Bytes;

use crate::error::{
    WsIoError,
    WsIoResult,
};

const COMPRESSION_ALGORITHM_MASK: u8 = 0x1e;
const COMPRESSION_ALGORITHM_SHIFT: u8 = 1;
const COMPRESSED_FLAG_MASK: u8 = 1;
const COMPRESSION_FRAME_VERSION: u8 = 1;
const COMPRESSION_FRAME_VERSION_SHIFT: u8 = 5;
const ORIGINAL_LENGTH_OFFSET: usize = size_of::<u8>();
const ORIGINAL_LENGTH_SIZE: usize = size_of::<u32>();
pub(in super::super) const COMPRESSION_FRAME_HEADER_SIZE: usize = ORIGINAL_LENGTH_OFFSET + ORIGINAL_LENGTH_SIZE;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WsIoPacketCompressionAlgorithm {
    Zstd = 1,
    Lz4 = 2,
}

#[derive(Debug, Clone, Copy)]
pub(in super::super) struct WsIoPacketCompressionFrameHeader {
    pub(super) algorithm: WsIoPacketCompressionAlgorithm,
    pub(super) compressed: bool,
    pub(super) original_length: u32,
}

impl WsIoPacketCompressionFrameHeader {
    #[inline]
    pub(super) fn new(
        algorithm: WsIoPacketCompressionAlgorithm,
        compressed: bool,
        original_length: usize,
    ) -> WsIoResult<Self> {
        Ok(Self {
            algorithm,
            compressed,
            original_length: u32::try_from(original_length).map_err(|_| WsIoError::MessageTooLarge {
                limit: u32::MAX as usize,
                limit_name: "the ws.io compression frame length limit",
                size: original_length,
            })?,
        })
    }

    #[inline]
    pub(in super::super) fn allocate(self, payload_capacity: usize) -> anyhow::Result<Vec<u8>> {
        let capacity = COMPRESSION_FRAME_HEADER_SIZE
            .checked_add(payload_capacity)
            .ok_or_else(|| anyhow!("ws.io compression frame size overflow"))?;

        let mut output = Vec::with_capacity(capacity);
        self.append_to(&mut output);
        Ok(output)
    }

    #[inline]
    fn append_to(self, output: &mut Vec<u8>) {
        output.push(
            (COMPRESSION_FRAME_VERSION << COMPRESSION_FRAME_VERSION_SHIFT)
                | ((self.algorithm as u8) << COMPRESSION_ALGORITHM_SHIFT)
                | u8::from(self.compressed),
        );

        output.extend_from_slice(&self.original_length.to_be_bytes());
    }

    #[inline]
    pub(super) fn decode(bytes: &[u8]) -> anyhow::Result<Self> {
        ensure!(
            bytes.len() >= COMPRESSION_FRAME_HEADER_SIZE,
            "ws.io compression frame is too short"
        );

        let descriptor = bytes[0];
        ensure!(
            descriptor >> COMPRESSION_FRAME_VERSION_SHIFT == COMPRESSION_FRAME_VERSION,
            "unsupported ws.io compression frame version"
        );

        let algorithm = match (descriptor & COMPRESSION_ALGORITHM_MASK) >> COMPRESSION_ALGORITHM_SHIFT {
            1 => WsIoPacketCompressionAlgorithm::Zstd,
            2 => WsIoPacketCompressionAlgorithm::Lz4,
            algorithm => bail!("unsupported ws.io compression algorithm: {algorithm}"),
        };

        let original_length = u32::from_be_bytes(
            bytes[ORIGINAL_LENGTH_OFFSET..ORIGINAL_LENGTH_OFFSET + ORIGINAL_LENGTH_SIZE]
                .try_into()
                .map_err(|_| anyhow!("invalid ws.io compression frame length"))?,
        );

        Ok(Self {
            algorithm,
            compressed: descriptor & COMPRESSED_FLAG_MASK != 0,
            original_length,
        })
    }

    #[inline]
    pub(super) fn encode_payload(self, payload: &[u8]) -> anyhow::Result<Bytes> {
        let mut output = self.allocate(payload.len())?;
        output.extend_from_slice(payload);
        Ok(output.into())
    }

    #[inline]
    pub(super) fn set_compressed_flag(output: &mut [u8], compressed: bool) {
        output[0] = (output[0] & !COMPRESSED_FLAG_MASK) | u8::from(compressed);
    }

    #[inline]
    pub(super) fn with_compressed(mut self, compressed: bool) -> Self {
        self.compressed = compressed;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_wire_layout_and_flag_updates_are_exact() {
        let header =
            WsIoPacketCompressionFrameHeader::new(WsIoPacketCompressionAlgorithm::Zstd, false, 0x0102_0304).unwrap();

        let mut bytes = header.encode_payload(&[9, 8]).unwrap().to_vec();
        assert_eq!(bytes, [0x22, 1, 2, 3, 4, 9, 8]);
        WsIoPacketCompressionFrameHeader::set_compressed_flag(&mut bytes, true);
        assert_eq!(bytes, [0x23, 1, 2, 3, 4, 9, 8]);
        let decoded = WsIoPacketCompressionFrameHeader::decode(&bytes).unwrap();
        assert!(decoded.compressed);
        assert_eq!(decoded.original_length, 0x0102_0304);
        assert_eq!(decoded.algorithm, WsIoPacketCompressionAlgorithm::Zstd);
        WsIoPacketCompressionFrameHeader::set_compressed_flag(&mut bytes, false);
        assert_eq!(bytes[0], 0x22);
    }

    #[test]
    fn invalid_headers_and_capacity_overflow_are_rejected() {
        for length in 0..5 {
            assert!(WsIoPacketCompressionFrameHeader::decode(&[0x22; 5][..length]).is_err());
        }

        for descriptor in [0x02, 0x42, 0xe2, 0x20, 0x26, 0x3e] {
            assert!(WsIoPacketCompressionFrameHeader::decode(&[descriptor, 0, 0, 0, 0]).is_err());
        }

        let header = WsIoPacketCompressionFrameHeader::new(WsIoPacketCompressionAlgorithm::Zstd, false, 0).unwrap();
        assert!(header.allocate(usize::MAX).is_err());
        assert!(
            WsIoPacketCompressionFrameHeader::new(WsIoPacketCompressionAlgorithm::Zstd, false, u32::MAX as usize + 1)
                .is_err()
        );
    }
}
