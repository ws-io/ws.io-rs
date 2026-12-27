use anyhow::{
    bail,
    ensure,
};
use bytes::Bytes;
use num_enum::TryFromPrimitive;

use crate::error::{
    WsIoError,
    WsIoResult,
};

const COMPRESSION_ALGORITHM_MASK: u8 = 0x1e;
const COMPRESSION_ALGORITHM_SHIFT: u8 = 1;
const COMPRESSED_FLAG_MASK: u8 = 1;
const COMPRESSION_FRAME_VERSION: u8 = 1;
const COMPRESSION_FRAME_VERSION_SHIFT: u8 = 5;
pub(in super::super) const COMPRESSION_FRAME_HEADER_SIZE: usize = size_of::<u8>() + size_of::<u32>();

pub(in super::super) fn check_original_length(size: usize) -> WsIoResult<u32> {
    u32::try_from(size).map_err(|_| WsIoError::MessageTooLarge {
        limit: u32::MAX as usize,
        limit_name: "the ws.io compression frame length limit",
        size,
    })
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, TryFromPrimitive)]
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
    pub(super) fn new(algorithm: WsIoPacketCompressionAlgorithm, original_length: usize) -> WsIoResult<Self> {
        Ok(Self {
            algorithm,
            compressed: false,
            original_length: check_original_length(original_length)?,
        })
    }

    #[inline]
    pub(in super::super) fn to_bytes(self) -> [u8; COMPRESSION_FRAME_HEADER_SIZE] {
        let descriptor = (COMPRESSION_FRAME_VERSION << COMPRESSION_FRAME_VERSION_SHIFT)
            | ((self.algorithm as u8) << COMPRESSION_ALGORITHM_SHIFT)
            | u8::from(self.compressed);

        let [a, b, c, d] = self.original_length.to_be_bytes();
        [descriptor, a, b, c, d]
    }

    #[inline]
    pub(in super::super) fn to_vec_with_payload_capacity(self, payload_capacity: usize) -> Vec<u8> {
        let mut output = Vec::with_capacity(COMPRESSION_FRAME_HEADER_SIZE + payload_capacity);
        output.extend_from_slice(&self.to_bytes());
        output
    }

    #[inline]
    pub(super) fn decode(bytes: &[u8]) -> anyhow::Result<Self> {
        let Some(&[descriptor, original_length @ ..]) = bytes.first_chunk::<COMPRESSION_FRAME_HEADER_SIZE>() else {
            bail!("ws.io compression frame is too short");
        };

        ensure!(
            descriptor >> COMPRESSION_FRAME_VERSION_SHIFT == COMPRESSION_FRAME_VERSION,
            "unsupported ws.io compression frame version"
        );

        let algorithm_id = (descriptor & COMPRESSION_ALGORITHM_MASK) >> COMPRESSION_ALGORITHM_SHIFT;
        let Ok(algorithm) = WsIoPacketCompressionAlgorithm::try_from(algorithm_id) else {
            bail!("unsupported ws.io compression algorithm: {algorithm_id}");
        };

        Ok(Self {
            algorithm,
            compressed: descriptor & COMPRESSED_FLAG_MASK != 0,
            original_length: u32::from_be_bytes(original_length),
        })
    }

    #[inline]
    pub(super) fn encode_payload(self, payload: &[u8]) -> Bytes {
        let mut output = self.to_vec_with_payload_capacity(payload.len());
        output.extend_from_slice(payload);
        output.into()
    }

    #[inline]
    pub(super) fn mark_compressed(output: &mut [u8]) {
        output[0] |= COMPRESSED_FLAG_MASK;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_wire_layout_is_exact() {
        let header = WsIoPacketCompressionFrameHeader::new(WsIoPacketCompressionAlgorithm::Zstd, 0x0102_0304).unwrap();

        let mut bytes = header.encode_payload(&[9, 8]).to_vec();
        assert_eq!(bytes, [0x22, 1, 2, 3, 4, 9, 8]);
        WsIoPacketCompressionFrameHeader::mark_compressed(&mut bytes);
        assert_eq!(bytes, [0x23, 1, 2, 3, 4, 9, 8]);
        let decoded = WsIoPacketCompressionFrameHeader::decode(&bytes).unwrap();
        assert!(decoded.compressed);
        assert_eq!(decoded.original_length, 0x0102_0304);
        assert_eq!(decoded.algorithm, WsIoPacketCompressionAlgorithm::Zstd);
    }

    #[test]
    fn invalid_headers_are_rejected() {
        let error = |bytes: &[u8]| WsIoPacketCompressionFrameHeader::decode(bytes).unwrap_err().to_string();
        for length in 0..5 {
            assert_eq!(error(&[0x22; 5][..length]), "ws.io compression frame is too short");
        }

        for descriptor in [0x02, 0x42, 0xe2] {
            assert_eq!(
                error(&[descriptor, 0, 0, 0, 0]),
                "unsupported ws.io compression frame version"
            );
        }

        for (descriptor, algorithm) in [(0x20, 0), (0x26, 3), (0x3e, 15)] {
            assert_eq!(
                error(&[descriptor, 0, 0, 0, 0]),
                format!("unsupported ws.io compression algorithm: {algorithm}")
            );
        }
    }

    #[test]
    fn original_length_must_fit_the_wire_field() {
        let limit = u32::MAX as usize;
        let algorithm = WsIoPacketCompressionAlgorithm::Zstd;
        let header = WsIoPacketCompressionFrameHeader::new(algorithm, limit).unwrap();
        assert_eq!(header.to_bytes(), [0x22, 0xff, 0xff, 0xff, 0xff]);

        let size = limit + 1;
        std::assert_matches!(
            WsIoPacketCompressionFrameHeader::new(algorithm, size),
            Err(WsIoError::MessageTooLarge { limit: actual_limit, size: actual_size, .. })
                if actual_limit == limit && actual_size == size
        );
    }
}
