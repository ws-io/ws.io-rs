use std::task::Poll;

use futures_util::poll;
use tokio::{
    runtime::Builder,
    time::timeout,
};

use super::*;
use crate::test_support::TEST_TIMEOUT;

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
            assert!(strict.decode(encoded).await.is_err());
            assert!(strict.encode(input).await.is_err());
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
