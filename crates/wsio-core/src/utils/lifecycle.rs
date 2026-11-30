use std::sync::Arc;

use tokio_util::sync::CancellationToken;

#[derive(Debug, Default)]
pub struct WsIoLifecycleCompletionSlot {
    token: tokio::sync::Mutex<Option<CancellationToken>>,
}

impl WsIoLifecycleCompletionSlot {
    /// Waits for the running operation, or spawns `operation` as a detached task and
    /// waits for it. Overlapping calls drop their own `operation`; dropping a waiter
    /// does not cancel the running one.
    pub async fn wait_or_spawn<F, Fut>(self: &Arc<Self>, operation: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let completion_token = {
            let mut token_slot = self.token.lock().await;

            if let Some(token) = token_slot.as_ref() {
                token.clone()
            } else {
                let token = CancellationToken::new();
                *token_slot = Some(token.clone());

                let slot = Arc::clone(self);
                let completion_token = token.clone();
                drop(tokio::task::spawn(async move {
                    operation().await;
                    slot.token.lock().await.take();
                    completion_token.cancel();
                }));

                token
            }
        };

        completion_token.cancelled().await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{
        AtomicUsize,
        Ordering,
    };

    use futures_util::poll;
    use tokio::time::timeout;

    use super::*;
    use crate::test_support::TEST_TIMEOUT;

    #[tokio::test]
    async fn overlapping_waiters_share_work_and_cancellation_does_not_cancel_operation() {
        let slot = Arc::new(WsIoLifecycleCompletionSlot::default());
        let count = Arc::new(AtomicUsize::new(0));
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let first = tokio::task::spawn({
            let slot = Arc::clone(&slot);
            let count = Arc::clone(&count);
            async move {
                slot.wait_or_spawn(move || async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    entered_tx.send(()).unwrap();
                    release_rx.await.unwrap();
                })
                .await;
            }
        });

        timeout(TEST_TIMEOUT, entered_rx).await.unwrap().unwrap();
        let mut second = Box::pin(slot.wait_or_spawn(|| async { panic!("overlapping operation executed") }));
        assert!(poll!(&mut second).is_pending());
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        assert!(poll!(&mut second).is_pending());
        release_tx.send(()).unwrap();
        timeout(TEST_TIMEOUT, second).await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let observed = Arc::clone(&count);
        timeout(
            TEST_TIMEOUT,
            slot.wait_or_spawn(move || async move {
                observed.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .await
        .unwrap();

        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert!(slot.token.lock().await.is_none());
    }
}
