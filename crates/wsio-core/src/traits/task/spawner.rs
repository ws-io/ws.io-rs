use tokio::select;
use tokio_util::sync::CancellationToken;

pub trait TaskSpawner: Send + Sync + 'static {
    fn cancel_token(&self) -> CancellationToken;

    /// Cancellation via [`Self::cancel_token`] takes priority over polling `future`. Failures are
    /// logged when `tracing` is enabled.
    ///
    /// # Panics
    ///
    /// Panics if called outside a Tokio runtime.
    #[inline]
    fn spawn_task<F: Future<Output = anyhow::Result<()>> + Send + 'static>(&self, future: F) {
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
