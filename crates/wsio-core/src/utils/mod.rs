use std::panic::AssertUnwindSafe;

use futures_util::FutureExt;

pub mod lifecycle;
pub mod path;

/// Runs an async callback under one unwind boundary.
///
/// # Errors
///
/// Returns the panic payload if calling the callback to create its future or polling that future unwinds.
pub async fn call_catching_unwind<Fut: Future>(callback: impl FnOnce() -> Fut) -> std::thread::Result<Fut::Output> {
    AssertUnwindSafe(async move { callback().await }).catch_unwind().await
}
