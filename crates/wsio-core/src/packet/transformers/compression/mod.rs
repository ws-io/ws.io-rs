use std::{
    sync::Arc,
    thread,
};

use anyhow::{
    anyhow,
    ensure,
};
use bytes::Bytes;
use tokio::{
    runtime::Handle,
    sync::{
        OwnedSemaphorePermit,
        Semaphore,
    },
};

pub(super) mod frame;

use self::frame::{
    COMPRESSION_FRAME_HEADER_SIZE,
    WsIoPacketCompressionAlgorithm,
    WsIoPacketCompressionFrameHeader,
};
#[cfg(feature = "packet-transformer-lz4")]
use super::lz4::{
    self,
    WsIoPacketLz4TransformerConfig,
};
#[cfg(feature = "packet-transformer-zstd")]
use super::zstd::{
    WsIoPacketZstdTransformerConfig,
    context_pool::WsIoPacketZstdContextPool,
};
use crate::error::{
    WsIoBoxError,
    WsIoError,
    WsIoResult,
    WsIoTransformerOperation,
};

const MIN_FRAME_CAPACITY_SAVINGS: usize = 4 * 1024;

#[inline]
fn decode_error(error: impl Into<WsIoBoxError>) -> WsIoError {
    WsIoError::transformer(WsIoTransformerOperation::Decode)(error)
}

#[inline]
fn encode_error(error: impl Into<WsIoBoxError>) -> WsIoError {
    WsIoError::transformer(WsIoTransformerOperation::Encode)(error)
}

enum WsIoPacketCompressionBackend {
    #[cfg(feature = "packet-transformer-lz4")]
    Lz4,

    #[cfg(feature = "packet-transformer-zstd")]
    Zstd(WsIoPacketZstdContextPool),
}

impl WsIoPacketCompressionBackend {
    fn algorithm(&self) -> WsIoPacketCompressionAlgorithm {
        match self {
            #[cfg(feature = "packet-transformer-lz4")]
            Self::Lz4 => WsIoPacketCompressionAlgorithm::Lz4,

            #[cfg(feature = "packet-transformer-zstd")]
            Self::Zstd(_) => WsIoPacketCompressionAlgorithm::Zstd,
        }
    }

    fn compress_frame(&self, bytes: &[u8], header: WsIoPacketCompressionFrameHeader) -> anyhow::Result<Vec<u8>> {
        match self {
            #[cfg(feature = "packet-transformer-lz4")]
            Self::Lz4 => lz4::compress_frame(bytes, header),

            #[cfg(feature = "packet-transformer-zstd")]
            Self::Zstd(context_pool) => context_pool.compress_frame(bytes, header),
        }
    }

    fn decompress(&self, payload: &[u8], original_length: usize) -> anyhow::Result<Bytes> {
        match self {
            #[cfg(feature = "packet-transformer-lz4")]
            Self::Lz4 => lz4::decompress(payload, original_length),
            #[cfg(feature = "packet-transformer-zstd")]
            Self::Zstd(context_pool) => context_pool.decompress(payload, original_length),
        }
    }
}

struct WsIoPacketCompressionState {
    backend: WsIoPacketCompressionBackend,
    blocking_semaphore: Arc<Semaphore>,
    blocking_threshold: usize,
    compression_threshold: usize,
    max_decompressed_size: usize,
}

#[derive(Clone)]
pub(super) struct WsIoPacketCompressionTransformer(Arc<WsIoPacketCompressionState>);

impl WsIoPacketCompressionTransformer {
    fn new(
        backend: WsIoPacketCompressionBackend,
        blocking_threshold: usize,
        compression_threshold: usize,
        max_decompressed_size: usize,
    ) -> Self {
        Self(Arc::new(WsIoPacketCompressionState {
            backend,
            blocking_semaphore: Arc::new(Semaphore::new(thread::available_parallelism().map_or(1, usize::from))),
            blocking_threshold,
            compression_threshold,
            max_decompressed_size,
        }))
    }

    pub(super) async fn acquire_blocking_permit(&self) -> anyhow::Result<OwnedSemaphorePermit> {
        Ok(Arc::clone(&self.0.blocking_semaphore).acquire_owned().await?)
    }

    pub(super) fn debug_name(&self) -> &'static str {
        match &self.0.backend {
            #[cfg(feature = "packet-transformer-lz4")]
            WsIoPacketCompressionBackend::Lz4 => "WsIoPacketTransformer::Lz4(<config>)",
            #[cfg(feature = "packet-transformer-zstd")]
            WsIoPacketCompressionBackend::Zstd(_) => "WsIoPacketTransformer::Zstd(<config>)",
        }
    }

    pub(super) async fn decode(&self, mut bytes: Bytes) -> WsIoResult<Bytes> {
        let header = WsIoPacketCompressionFrameHeader::decode(&bytes).map_err(decode_error)?;
        if header.algorithm != self.0.backend.algorithm() {
            return Err(decode_error(anyhow!("invalid compression transformer algorithm")));
        }

        let original_length = usize::try_from(header.original_length).map_err(decode_error)?;
        self.check_size_limit(original_length)?;
        let payload = bytes.split_off(COMPRESSION_FRAME_HEADER_SIZE);
        drop(bytes);

        if !header.compressed {
            if payload.len() != original_length {
                return Err(decode_error(anyhow!(
                    "invalid raw compression transformer payload length"
                )));
            }

            return Ok(payload);
        }

        self.process(payload.len().max(original_length), move |backend| {
            let output = backend.decompress(&payload, original_length)?;
            ensure!(
                output.len() == original_length,
                "compression transformer decoded length does not match the frame"
            );

            Ok(output)
        })
        .await
        .map_err(decode_error)
    }

    pub(super) async fn encode(&self, bytes: Bytes) -> WsIoResult<Bytes> {
        self.check_size_limit(bytes.len())?;
        let raw_header = WsIoPacketCompressionFrameHeader::new(self.0.backend.algorithm(), false, bytes.len())?;
        if bytes.len() < self.0.compression_threshold {
            return raw_header.encode_payload(&bytes).map_err(encode_error);
        }

        self.process(bytes.len(), move |backend| {
            let mut output = backend.compress_frame(&bytes, raw_header.with_compressed(true))?;
            if output.len() - COMPRESSION_FRAME_HEADER_SIZE >= bytes.len() {
                output.truncate(COMPRESSION_FRAME_HEADER_SIZE);
                output.extend_from_slice(&bytes);
                WsIoPacketCompressionFrameHeader::set_compressed_flag(&mut output, false);
            }

            // Queued frames retain the compressor's allocation for as long as any sender holds a clone.
            let spare = output.capacity() - output.len();
            if spare >= MIN_FRAME_CAPACITY_SAVINGS {
                return Ok(output.into_boxed_slice().into());
            }

            Ok(output.into())
        })
        .await
        .map_err(encode_error)
    }

    #[inline]
    fn check_size_limit(&self, size: usize) -> WsIoResult<()> {
        if size > self.0.max_decompressed_size {
            return Err(WsIoError::MessageTooLarge {
                limit: self.0.max_decompressed_size,
                limit_name: "max_decompressed_size",
                size,
            });
        }

        Ok(())
    }

    async fn process(
        &self,
        work_size: usize,
        operation: impl FnOnce(&WsIoPacketCompressionBackend) -> anyhow::Result<Bytes> + Send + 'static,
    ) -> anyhow::Result<Bytes> {
        if work_size >= self.0.blocking_threshold && Handle::try_current().is_ok() {
            let permit = self.acquire_blocking_permit().await?;
            let state = Arc::clone(&self.0);
            return tokio::task::spawn_blocking(move || {
                let result = operation(&state.backend);
                drop(permit);
                result
            })
            .await?;
        }

        operation(&self.0.backend)
    }

    #[cfg(feature = "packet-transformer-lz4")]
    pub(super) fn lz4(config: WsIoPacketLz4TransformerConfig) -> Self {
        Self::new(
            WsIoPacketCompressionBackend::Lz4,
            config.blocking_threshold,
            config.compression_threshold,
            config.max_decompressed_size,
        )
    }

    #[cfg(feature = "packet-transformer-zstd")]
    pub(super) fn zstd(config: WsIoPacketZstdTransformerConfig) -> Self {
        Self::new(
            WsIoPacketCompressionBackend::Zstd(WsIoPacketZstdContextPool::new(config.compression_level)),
            config.blocking_threshold,
            config.compression_threshold,
            config.max_decompressed_size,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::task::Poll;

    use futures_util::poll;
    use tokio::{
        runtime::Builder,
        time::timeout,
    };

    use super::*;
    use crate::test_support::TEST_TIMEOUT;

    #[tokio::test]
    async fn wire_layout_threshold_and_raw_fallback_are_exact() {
        for blocking_threshold in [0, usize::MAX] {
            // Transformer, raw descriptor, and an independent reference compressor.
            let backends = [
                #[cfg(feature = "packet-transformer-lz4")]
                (
                    WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                        blocking_threshold,
                        compression_threshold: 128,
                        max_decompressed_size: 1024,
                    }),
                    0x24,
                    lz4_flex::block::compress as fn(&[u8]) -> Vec<u8>,
                ),
                #[cfg(feature = "packet-transformer-zstd")]
                (
                    WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                        blocking_threshold,
                        compression_threshold: 128,
                        max_decompressed_size: 1024,
                        ..WsIoPacketZstdTransformerConfig::default()
                    }),
                    0x22,
                    |input: &[u8]| {
                        zstd::bulk::compress(input, WsIoPacketZstdTransformerConfig::default().compression_level)
                            .unwrap()
                    },
                ),
            ];

            for (transformer, raw_descriptor, compress) in backends {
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
                    let mut expected = vec![raw_descriptor | u8::from(use_compressed)];
                    expected.extend_from_slice(&u32::try_from(input.len()).unwrap().to_be_bytes());
                    expected.extend_from_slice(if use_compressed { &compressed } else { &input });
                    let encoded = transformer.encode(input.clone()).await.unwrap();
                    assert_eq!(encoded.as_ref(), expected.as_slice(), "{raw_descriptor:#x}");
                    assert_eq!(transformer.decode(encoded).await.unwrap(), input);
                }
            }
        }
    }

    #[tokio::test]
    async fn payloads_over_the_size_limit_are_rejected_on_encode_and_decode() {
        for compression_threshold in [0, usize::MAX] {
            let transformers = [
                #[cfg(feature = "packet-transformer-lz4")]
                (
                    WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                        compression_threshold,
                        ..WsIoPacketLz4TransformerConfig::default()
                    }),
                    WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                        compression_threshold,
                        max_decompressed_size: 128,
                        ..WsIoPacketLz4TransformerConfig::default()
                    }),
                ),
                #[cfg(feature = "packet-transformer-zstd")]
                (
                    WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                        compression_threshold,
                        ..WsIoPacketZstdTransformerConfig::default()
                    }),
                    WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                        compression_threshold,
                        max_decompressed_size: 128,
                        ..WsIoPacketZstdTransformerConfig::default()
                    }),
                ),
            ];

            for (permissive, strict) in transformers {
                let input = Bytes::from(vec![b'a'; 129]);
                let encoded = permissive.encode(input.clone()).await.unwrap();
                assert_eq!(encoded[0] & 1 != 0, compression_threshold == 0);
                assert_eq!(permissive.decode(encoded.clone()).await.unwrap(), input);
                for result in [strict.decode(encoded).await, strict.encode(input).await] {
                    assert!(matches!(
                        result,
                        Err(WsIoError::MessageTooLarge {
                            limit: 128,
                            size: 129,
                            ..
                        })
                    ));
                }
            }
        }
    }

    #[tokio::test]
    async fn zero_size_limit_accepts_only_empty_payloads() {
        let transformers = [
            #[cfg(feature = "packet-transformer-lz4")]
            WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                compression_threshold: 0,
                max_decompressed_size: 0,
                ..WsIoPacketLz4TransformerConfig::default()
            }),
            #[cfg(feature = "packet-transformer-zstd")]
            WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                compression_threshold: 0,
                max_decompressed_size: 0,
                ..WsIoPacketZstdTransformerConfig::default()
            }),
        ];

        for transformer in transformers {
            assert!(transformer.encode(Bytes::from_static(b"x")).await.is_err());
            let encoded = transformer.encode(Bytes::new()).await.unwrap();
            assert_eq!(transformer.decode(encoded).await.unwrap(), Bytes::new());
        }
    }

    #[tokio::test]
    async fn blocking_uses_original_size_and_cancelled_waits_release_capacity() {
        let transformers = [
            #[cfg(feature = "packet-transformer-lz4")]
            WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                blocking_threshold: 128,
                compression_threshold: 0,
                max_decompressed_size: 1024,
            }),
            #[cfg(feature = "packet-transformer-zstd")]
            WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                blocking_threshold: 128,
                compression_threshold: 0,
                max_decompressed_size: 1024,
                ..WsIoPacketZstdTransformerConfig::default()
            }),
        ];

        for transformer in transformers {
            let input = Bytes::from(vec![b'a'; 128]);
            let encoded = transformer.encode(input.clone()).await.unwrap();
            assert!(encoded.len() < 128);
            // Occupy every blocking slot so choosing the blocking path is observable.
            let mut permits = Vec::new();
            while let Poll::Ready(permit) = poll!(Box::pin(transformer.acquire_blocking_permit())) {
                permits.push(permit.unwrap());
            }

            let small = Bytes::from(vec![b'a'; 127]);
            let small_encoded = timeout(TEST_TIMEOUT, transformer.encode(small.clone()))
                .await
                .unwrap()
                .unwrap();

            assert_eq!(
                timeout(TEST_TIMEOUT, transformer.decode(small_encoded))
                    .await
                    .unwrap()
                    .unwrap(),
                small
            );

            let mut encoding = Box::pin(transformer.encode(input.clone()));
            assert!(poll!(&mut encoding).is_pending());
            drop(encoding);
            let mut decoding = Box::pin(transformer.decode(encoded));
            assert!(
                poll!(&mut decoding).is_pending(),
                "decode must use original length, not just compressed size"
            );

            drop(decoding);
            drop(permits);
            let mut tasks = tokio::task::JoinSet::new();
            for _ in 0..8 {
                let transformer = transformer.clone();
                let input = input.clone();
                tasks.spawn(async move {
                    let encoded = transformer.encode(input.clone()).await.unwrap();
                    assert_eq!(transformer.decode(encoded).await.unwrap(), input);
                });
            }

            timeout(TEST_TIMEOUT, async {
                while let Some(result) = tasks.join_next().await {
                    result.unwrap();
                }
            })
            .await
            .unwrap();
        }
    }

    #[test]
    fn dropping_encoding_keeps_queued_blocking_permits_until_completion() {
        let transformers = [
            #[cfg(feature = "packet-transformer-lz4")]
            WsIoPacketCompressionTransformer::lz4(WsIoPacketLz4TransformerConfig {
                blocking_threshold: 0,
                compression_threshold: 0,
                ..WsIoPacketLz4TransformerConfig::default()
            }),
            #[cfg(feature = "packet-transformer-zstd")]
            WsIoPacketCompressionTransformer::zstd(WsIoPacketZstdTransformerConfig {
                blocking_threshold: 0,
                compression_threshold: 0,
                ..WsIoPacketZstdTransformerConfig::default()
            }),
        ];

        let runtime = Builder::new_current_thread()
            .enable_time()
            .max_blocking_threads(1)
            .build()
            .unwrap();

        for transformer in transformers {
            let (started_tx, started_rx) = tokio::sync::oneshot::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let blocker = runtime.spawn_blocking(move || {
                started_tx.send(()).unwrap();
                // Dropping the sender also releases this worker if an assertion fails.
                let _ = release_rx.recv();
            });

            runtime.block_on(async move {
                timeout(TEST_TIMEOUT, started_rx).await.unwrap().unwrap();
                let capacity = transformer.0.blocking_semaphore.available_permits();
                let mut encoding = Box::pin(transformer.encode(Bytes::from(vec![b'a'; 1024])));
                assert!(poll!(&mut encoding).is_pending());
                drop(encoding);
                assert_eq!(transformer.0.blocking_semaphore.available_permits(), capacity - 1);

                release_tx.send(()).unwrap();
                timeout(TEST_TIMEOUT, blocker).await.unwrap().unwrap();
                let permits = timeout(
                    TEST_TIMEOUT,
                    Arc::clone(&transformer.0.blocking_semaphore).acquire_many_owned(u32::try_from(capacity).unwrap()),
                )
                .await
                .unwrap()
                .unwrap();

                drop(permits);
                assert_eq!(transformer.0.blocking_semaphore.available_permits(), capacity);
            });
        }
    }
}
