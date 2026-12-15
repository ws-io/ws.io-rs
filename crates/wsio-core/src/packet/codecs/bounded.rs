use std::io::{
    self,
    Write,
};

use bytes::{
    Buf,
    Bytes,
};

use crate::error::WsIoResult;

const INLINE_PAYLOAD: usize = 32;
const BULK_WRITE_THRESHOLD: usize = 64 * 1024;
const METADATA_HEADROOM: usize = 256;

pub(super) struct BoundedPayloadWriter {
    head: [u8; INLINE_PAYLOAD],
    buffer: Vec<u8>,
    // The heap cursor is buffer.len(). Inline and over-limit writes use counted_len.
    writable_end: usize,
    counted_len: usize,
    pub(super) payload_limit: usize,
    payload_offset: usize,
    deferred_payloads: usize,
    grew_for_bulk_write: bool,
}

impl Write for BoundedPayloadWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_all(bytes)?;
        Ok(bytes.len())
    }

    #[inline]
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        // Ciborium writes an empty continuation after each single-byte header.
        if bytes.is_empty() {
            Ok(())
        } else {
            self.write_parts(&[], bytes)
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl BoundedPayloadWriter {
    #[expect(
        clippy::inline_always,
        reason = "specializes the heap and inline copies for fixed-size wire fields"
    )]
    #[inline(always)]
    pub(super) fn write_parts(&mut self, header: &[u8], bytes: &[u8]) -> io::Result<()> {
        let len = header.len() + bytes.len();
        let start = self.buffer.len();
        let end = start.saturating_add(len);
        if end <= self.writable_end {
            let dest = self.buffer.as_mut_ptr().wrapping_add(start);
            // SAFETY: The header fits in the reserved append and cannot alias the buffer.
            unsafe { dest.copy_from_nonoverlapping(header.as_ptr(), header.len()) };
            // SAFETY: The body follows the header, ends within capacity, and cannot alias the buffer.
            unsafe {
                dest.wrapping_add(header.len())
                    .copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            }

            // SAFETY: Both copies initialized the entire range from start to end.
            unsafe { self.buffer.set_len(end) };

            return Ok(());
        }

        if self.writable_end == 0 {
            let start = self.counted_len;
            let end = start.saturating_add(len);
            if end > self.payload_limit {
                // Once over budget, count the rest without touching a deferred prefix.
                self.counted_len = end;
                return Ok(());
            }

            if let Some(head) = self.head.get_mut(start..end) {
                let (prefix, data) = head.split_at_mut(header.len());
                prefix.copy_from_slice(header);
                data.copy_from_slice(bytes);
                self.counted_len = end;
                return Ok(());
            }
        }

        self.write_slow(header, bytes)
    }

    pub(super) fn payload_size(&self) -> usize {
        if self.writable_end == 0 {
            self.counted_len
        } else {
            self.buffer.len() - self.payload_offset
        }
    }

    fn count_without_storing(&mut self, size: usize) {
        self.counted_len = size;
        self.writable_end = 0;
        if self.deferred_payloads == 0 {
            self.buffer = Vec::new();
        }
    }

    /// A nonzero omission must put the full payload over the limit so the packet is rejected before `finish`.
    #[cfg(feature = "packet-codec-cbor")]
    pub(super) fn count_omitted(&mut self, omitted: usize) {
        if omitted != 0 {
            self.count_without_storing(self.payload_size().saturating_add(omitted));
        }
    }

    #[cold]
    fn write_slow(&mut self, header: &[u8], bytes: &[u8]) -> io::Result<()> {
        let previous_size = self.payload_size();
        let size = previous_size.saturating_add(header.len() + bytes.len());
        if size > self.payload_limit {
            self.count_without_storing(size);
            return Ok(());
        }

        let required = self.payload_offset.saturating_add(size);
        let capacity_limit = self.payload_offset.saturating_add(self.payload_limit);
        let geometric = self.buffer.capacity().saturating_mul(2).max(64);
        // An exact bulk allocation often only needs room for trailing fields.
        let grow_to = if self.grew_for_bulk_write && !self.buffer.is_empty() && bytes.len() <= METADATA_HEADROOM {
            required.saturating_add(METADATA_HEADROOM)
        } else {
            geometric.max(required)
        };

        self.buffer
            .try_reserve_exact(grow_to.min(capacity_limit) - self.buffer.len())
            .map_err(|_| io::ErrorKind::OutOfMemory)?;

        self.writable_end = self.buffer.capacity().min(capacity_limit);
        self.grew_for_bulk_write = bytes.len() >= BULK_WRITE_THRESHOLD && required > geometric;

        if self.buffer.is_empty() {
            self.buffer.resize(self.payload_offset, 0);
            self.buffer.extend_from_slice(&self.head[..previous_size]);
        }

        self.buffer.extend_from_slice(header);
        self.buffer.extend_from_slice(bytes);
        Ok(())
    }

    pub(super) fn new(payload_limit: usize, payload_offset: usize) -> Self {
        Self {
            head: [0; INLINE_PAYLOAD],
            buffer: Vec::new(),
            counted_len: 0,
            writable_end: 0,
            payload_limit,
            payload_offset,
            deferred_payloads: 0,
            grew_for_bulk_write: false,
        }
    }

    pub(super) fn defer_header(&mut self) -> io::Result<DeferredPayload<'_>> {
        self.deferred_payloads += 1;
        let payload = DeferredPayload {
            start: Some(self.payload_size()),
            writer: self,
        };

        // A one-byte header is enough for short strings, maps, and sequences.
        payload.writer.write_all(&[0])?;
        Ok(payload)
    }

    fn end_deferred_payload(&mut self) {
        self.deferred_payloads -= 1;
        if self.deferred_payloads == 0 && self.payload_size() > self.payload_limit {
            self.buffer = Vec::new();
        }
    }

    pub(super) fn finish(
        self,
        prefix_size: usize,
        write_prefix: impl FnOnce(&mut [u8]) -> WsIoResult<()>,
    ) -> WsIoResult<Bytes> {
        let (mut buffer, padding) = if let Some(payload) = self.head.get(..self.payload_size()) {
            let mut buffer = Vec::with_capacity(prefix_size + payload.len());
            buffer.resize(prefix_size, 0);
            buffer.extend_from_slice(payload);
            (buffer, 0)
        } else {
            let mut buffer = self.buffer;
            let spare = buffer.capacity() - buffer.len();
            // Queued frames can outlive serialization, so reclaim large gaps left by incremental writes.
            if spare > 8 * 1024 && spare > buffer.len() / 4 {
                buffer.shrink_to_fit();
            }

            (buffer, self.payload_offset - prefix_size)
        };

        write_prefix(&mut buffer[padding..padding + prefix_size])?;
        let mut bytes = Bytes::from(buffer);
        bytes.advance(padding);
        Ok(bytes)
    }
}

#[must_use]
pub(super) struct DeferredPayload<'a> {
    start: Option<usize>,
    writer: &'a mut BoundedPayloadWriter,
}

impl DeferredPayload<'_> {
    pub(super) fn writer(&mut self) -> &mut BoundedPayloadWriter {
        self.writer
    }

    pub(super) fn len(&self) -> usize {
        (self.writer.payload_size() - self.start.expect("pending payload")).saturating_sub(1)
    }

    pub(super) fn finish(mut self, header: &[u8]) -> io::Result<()> {
        let start = self.start.expect("pending payload");
        self.writer.write_all(&header[1..])?;
        let size = self.writer.payload_size();
        if size <= self.writer.payload_limit {
            let payload = if self.writer.buffer.is_empty() {
                &mut self.writer.head[start..size]
            } else {
                &mut self.writer.buffer[self.writer.payload_offset + start..]
            };

            payload[0] = header[0];
            payload[1..].rotate_right(header.len() - 1);
        }

        self.start = None;
        self.writer.end_deferred_payload();
        Ok(())
    }
}

impl Drop for DeferredPayload<'_> {
    fn drop(&mut self) {
        let Some(start) = self.start else {
            return;
        };

        // A custom serializer can recover from a failed child whose header was never committed.
        let writer = &mut *self.writer;
        if start <= writer.payload_limit && start > INLINE_PAYLOAD {
            writer.buffer.truncate(writer.payload_offset + start);
            writer.writable_end = writer
                .buffer
                .capacity()
                .min(writer.payload_offset.saturating_add(writer.payload_limit));
        } else {
            if start <= INLINE_PAYLOAD && start <= writer.payload_limit && !writer.buffer.is_empty() {
                writer.head[..start]
                    .copy_from_slice(&writer.buffer[writer.payload_offset..writer.payload_offset + start]);

                writer.buffer = Vec::new();
            }

            writer.counted_len = start;
            writer.writable_end = 0;
        }

        writer.end_deferred_payload();
    }
}
