use std::io::Cursor;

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

fn with_context<Context, Output>(
    cache: &parking_lot::Mutex<Vec<Context>>,
    max_contexts: usize,
    create: impl FnOnce() -> anyhow::Result<Context>,
    operation: impl FnOnce(&mut Context) -> anyhow::Result<Output>,
) -> anyhow::Result<Output> {
    let cached = cache.lock().pop();
    let mut context = cached.map_or_else(create, Ok)?;
    let result = operation(&mut context);

    let mut contexts = cache.lock();
    if contexts.len() < max_contexts {
        contexts.push(context);
    }

    result
}

pub(in super::super) struct WsIoPacketZstdContextPool {
    compression_level: i32,
    compressors: parking_lot::Mutex<Vec<Compressor<'static>>>,
    decompressors: parking_lot::Mutex<Vec<Decompressor<'static>>>,
    max_contexts: usize,
}

impl WsIoPacketZstdContextPool {
    #[inline]
    pub(in super::super) fn new(compression_level: i32, max_contexts: usize) -> Self {
        Self {
            compression_level,
            compressors: parking_lot::Mutex::default(),
            decompressors: parking_lot::Mutex::default(),
            max_contexts,
        }
    }

    #[inline]
    pub(in super::super) fn compress_frame(
        &self,
        bytes: &[u8],
        header: WsIoPacketCompressionFrameHeader,
    ) -> anyhow::Result<Vec<u8>> {
        with_context(
            &self.compressors,
            self.max_contexts,
            || Ok(Compressor::new(self.compression_level)?),
            |compressor| {
                let mut output = header.to_vec_with_payload_capacity(compress_bound(bytes.len()));
                let mut cursor = Cursor::new(&mut output);
                cursor.set_position(COMPRESSION_FRAME_HEADER_SIZE as u64);
                compressor.compress_to_buffer(bytes, &mut cursor)?;

                Ok(output)
            },
        )
    }

    #[inline]
    pub(in super::super) fn decompress(&self, payload: &[u8], original_length: usize) -> anyhow::Result<Vec<u8>> {
        with_context(
            &self.decompressors,
            self.max_contexts,
            || Ok(Decompressor::new()?),
            |decompressor| Ok(decompressor.decompress(payload, original_length)?),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use anyhow::bail;

    use super::*;

    #[test]
    fn operation_errors_return_context_but_creation_errors_do_not_cache() {
        let cache = parking_lot::Mutex::<Vec<usize>>::default();
        let error = with_context(&cache, 1, || bail!("creation failed"), |_| Ok(())).unwrap_err();
        assert_eq!(error.to_string(), "creation failed");

        let result: anyhow::Result<()> = with_context(
            &cache,
            1,
            || Ok(7),
            |context| {
                *context += 1;
                bail!("operation failed")
            },
        );

        assert_eq!(result.unwrap_err().to_string(), "operation failed");
        assert_eq!(
            with_context(&cache, 1, || panic!("should reuse context"), |context| Ok(*context)).unwrap(),
            8
        );
    }

    #[test]
    fn creation_and_nested_use_do_not_hold_the_cache_lock() {
        let cache = parking_lot::Mutex::<Vec<usize>>::default();
        with_context(
            &cache,
            1,
            || {
                assert!(cache.try_lock().is_some(), "creation must not hold the cache lock");

                Ok(1)
            },
            |outer| {
                assert!(cache.try_lock().is_some(), "operation must not hold the cache lock");

                with_context(
                    &cache,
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
        for max_contexts in [0, 1, 2] {
            let cache = parking_lot::Mutex::<Vec<()>>::default();
            with_context(
                &cache,
                max_contexts,
                || Ok(()),
                |()| with_context(&cache, max_contexts, || Ok(()), |()| Ok(())),
            )
            .unwrap();

            let creations = Cell::new(0);
            let create = || {
                creations.set(creations.get() + 1);
                Ok(())
            };

            with_context(&cache, max_contexts, create, |()| {
                with_context(&cache, max_contexts, create, |()| Ok(()))
            })
            .unwrap();

            assert_eq!(creations.get(), 2 - max_contexts);
        }
    }
}
