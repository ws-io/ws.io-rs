use std::{
    io::Cursor,
    thread,
};

use bytes::Bytes;
use zstd::{
    bulk::{
        Compressor,
        Decompressor,
    },
    zstd_safe::compress_bound,
};

use super::super::compression::frame::{
    COMPRESSION_FRAME_HEADER_SIZE,
    WsIoPacketCompressionFrameHeader,
};

struct WsIoPacketContextCache<Context> {
    contexts: parking_lot::Mutex<Vec<Context>>,
}

impl<Context> WsIoPacketContextCache<Context> {
    #[inline]
    fn new() -> Self {
        Self {
            contexts: parking_lot::Mutex::new(Vec::new()),
        }
    }

    #[inline]
    fn with_context<Output>(
        &self,
        max_contexts: usize,
        create: impl FnOnce() -> anyhow::Result<Context>,
        operation: impl FnOnce(&mut Context) -> anyhow::Result<Output>,
    ) -> anyhow::Result<Output> {
        let cached_context = self.contexts.lock().pop();
        let mut context = cached_context.map_or_else(create, Ok)?;
        let result = operation(&mut context);

        let mut contexts = self.contexts.lock();
        if contexts.len() < max_contexts {
            contexts.push(context);
        }

        result
    }
}

pub(in super::super) struct WsIoPacketZstdContextPool {
    compression_level: i32,
    compressors: WsIoPacketContextCache<Compressor<'static>>,
    decompressors: WsIoPacketContextCache<Decompressor<'static>>,
    max_contexts: usize,
}

impl WsIoPacketZstdContextPool {
    #[inline]
    pub(in super::super) fn new(compression_level: i32) -> Self {
        Self {
            compression_level,
            compressors: WsIoPacketContextCache::new(),
            decompressors: WsIoPacketContextCache::new(),
            max_contexts: thread::available_parallelism().map_or(1, usize::from),
        }
    }

    #[inline]
    pub(in super::super) fn compress_frame(
        &self,
        bytes: &[u8],
        header: WsIoPacketCompressionFrameHeader,
    ) -> anyhow::Result<Vec<u8>> {
        self.compressors.with_context(
            self.max_contexts,
            || Ok(Compressor::new(self.compression_level)?),
            |compressor| {
                let payload_capacity = compress_bound(bytes.len()).max(bytes.len());
                let mut output = header.allocate(payload_capacity)?;
                {
                    let mut cursor = Cursor::new(&mut output);
                    cursor.set_position(COMPRESSION_FRAME_HEADER_SIZE as u64);
                    compressor.compress_to_buffer(bytes, &mut cursor)?;
                }

                Ok(output)
            },
        )
    }

    #[inline]
    pub(in super::super) fn decompress(&self, payload: &[u8], original_length: usize) -> anyhow::Result<Bytes> {
        self.decompressors.with_context(
            self.max_contexts,
            || Ok(Decompressor::new()?),
            |decompressor| Ok(decompressor.decompress(payload, original_length)?.into()),
        )
    }
}

#[cfg(test)]
mod tests {
    use anyhow::bail;

    use super::*;

    #[test]
    fn operation_errors_return_context_but_creation_errors_do_not_cache() {
        let cache = WsIoPacketContextCache::<usize>::new();
        assert!(cache.with_context(1, || bail!("creation failed"), |_| Ok(())).is_err());

        assert!(cache.contexts.lock().is_empty());
        let result: anyhow::Result<()> = cache.with_context(
            1,
            || Ok(7),
            |context| {
                *context += 1;
                bail!("operation failed")
            },
        );

        assert!(result.is_err());
        assert_eq!(
            cache
                .with_context(1, || panic!("should reuse context"), |context| Ok(*context))
                .unwrap(),
            8
        );
    }

    #[test]
    fn creation_and_nested_use_do_not_hold_the_cache_lock() {
        let cache = WsIoPacketContextCache::<usize>::new();
        cache
            .with_context(
                1,
                || {
                    assert!(
                        cache.contexts.try_lock().is_some(),
                        "creation must not hold the cache lock"
                    );

                    Ok(1)
                },
                |outer| {
                    cache.with_context(
                        1,
                        || Ok(2),
                        |inner| {
                            assert_ne!(*outer, *inner);
                            Ok(())
                        },
                    )
                },
            )
            .unwrap();
    }

    #[test]
    fn returned_contexts_are_bounded_by_max_contexts() {
        let cache = WsIoPacketContextCache::<usize>::new();
        cache
            .with_context(1, || Ok(1), |_| cache.with_context(1, || Ok(2), |_| Ok(())))
            .unwrap();

        assert_eq!(cache.contexts.lock().len(), 1);
        let uncached = WsIoPacketContextCache::<()>::new();
        uncached.with_context(0, || Ok(()), |()| Ok(())).unwrap();
        assert!(uncached.contexts.lock().is_empty());
    }
}
