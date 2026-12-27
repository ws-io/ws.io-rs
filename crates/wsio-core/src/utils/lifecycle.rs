use std::sync::Arc;

use tokio_util::sync::CancellationToken;

#[derive(Debug, Default)]
pub struct WsIoLifecycleCompletionSlot {
    token: parking_lot::Mutex<Option<CancellationToken>>,
}

#[must_use]
struct LifecycleOperationGuard(Arc<WsIoLifecycleCompletionSlot>);

impl Drop for LifecycleOperationGuard {
    fn drop(&mut self) {
        let token = self.0.token.lock().take();
        token.expect("every lifecycle operation installs a token").cancel();
    }
}

impl WsIoLifecycleCompletionSlot {
    /// Overlapping calls drop their supplied operation and wait for the detached task already
    /// running. Dropping a waiter leaves the task running.
    pub async fn wait_or_spawn<F, Fut>(self: &Arc<Self>, operation: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (completion_token, start) = {
            let mut slot = self.token.lock();
            let start = slot.is_none();
            (slot.get_or_insert_with(CancellationToken::new).clone(), start)
        };

        if start {
            // Spawning on a shutting-down runtime can drop the task before it is polled.
            let completion_guard = LifecycleOperationGuard(Arc::clone(self));
            tokio::task::spawn(async move {
                let _completion_guard = completion_guard;
                operation().await;
            });
        } else {
            // A capture may own a resource that the running operation is waiting for.
            drop(operation);
        }

        completion_token.cancelled().await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{
        AtomicUsize,
        Ordering,
    };

    use futures_util::{
        FutureExt,
        poll,
    };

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
                slot.wait_or_spawn(async move || {
                    count.fetch_add(1, Ordering::SeqCst);
                    entered_tx.send(()).unwrap();
                    release_rx.await.unwrap();
                })
                .await;
            }
        });

        tokio::time::timeout(TEST_TIMEOUT, entered_rx).await.unwrap().unwrap();
        let (unused_tx, mut unused_rx) = tokio::sync::oneshot::channel::<()>();
        let mut second = Box::pin(slot.wait_or_spawn(async move || {
            drop(unused_tx);
            panic!("overlapping operation executed");
        }));

        assert!(poll!(&mut second).is_pending());
        assert_eq!(
            unused_rx.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        );

        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        assert!(poll!(&mut second).is_pending());
        release_tx.send(()).unwrap();
        tokio::time::timeout(TEST_TIMEOUT, second).await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let observed = Arc::clone(&count);
        tokio::time::timeout(
            TEST_TIMEOUT,
            slot.wait_or_spawn(async move || {
                observed.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .await
        .unwrap();

        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn panicked_operation_releases_waiters_and_allows_another_operation() {
        let slot = Arc::new(WsIoLifecycleCompletionSlot::default());
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let mut first = Box::pin(slot.wait_or_spawn(async move || {
            release_rx.await.unwrap();
            panic!("detached operation failed");
        }));

        assert!(poll!(&mut first).is_pending());
        let mut second = Box::pin(slot.wait_or_spawn(std::future::pending));
        assert!(poll!(&mut second).is_pending());
        release_tx.send(()).unwrap();
        tokio::time::timeout(TEST_TIMEOUT, first).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, second).await.unwrap();

        let (completed_tx, mut completed_rx) = tokio::sync::oneshot::channel();
        tokio::time::timeout(
            TEST_TIMEOUT,
            slot.wait_or_spawn(async move || completed_tx.send(()).unwrap()),
        )
        .await
        .unwrap();

        completed_rx.try_recv().unwrap();
    }

    #[test]
    fn dropping_the_runtime_releases_waiters_even_before_the_task_starts() {
        let slot = Arc::new(WsIoLifecycleCompletionSlot::default());
        let mut waiter = Box::pin(slot.wait_or_spawn(std::future::pending));
        {
            let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
            // Entering lets us spawn the task without ever polling it.
            let _entered = runtime.enter();
            assert!(waiter.as_mut().now_or_never().is_none());
        }

        assert!(waiter.now_or_never().is_some());
    }
}
