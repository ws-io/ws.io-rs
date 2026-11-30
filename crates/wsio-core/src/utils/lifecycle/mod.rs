use std::{
    future::Future,
    sync::Arc,
};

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
mod tests;
