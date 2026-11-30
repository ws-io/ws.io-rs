use anyhow::Result;
use tokio::select;
use tokio_util::sync::CancellationToken;

pub trait TaskSpawner: Send + Sync + 'static {
    fn cancel_token(&self) -> CancellationToken;

    /// Spawns `future` on the current Tokio runtime, dropping it once
    /// [`Self::cancel_token`] is canceled, which wins when both are ready. Errors
    /// are only logged, with the `tracing` feature.
    ///
    /// # Panics
    ///
    /// Panics if called outside a Tokio runtime.
    #[inline]
    fn spawn_task<F: Future<Output = Result<()>> + Send + 'static>(&self, future: F) {
        let cancel_token = self.cancel_token();
        tokio::task::spawn(async move {
            select! {
                biased;
                () = cancel_token.cancelled() => {},
                result = future => {
                    if let Err(_err) = result {
                        #[cfg(feature = "tracing")]
                        tracing::warn!(error = %_err, "managed background task failed");
                    }
                },
            }
        });
    }
}
