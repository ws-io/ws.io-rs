use std::sync::Arc;

use serde::{
    Serialize,
    de::DeserializeOwned,
};
use tokio_util::sync::CancellationToken;
pub use wsio_core as core;

pub mod builder;
mod config;
mod runtime;
pub mod session;

#[cfg(test)]
mod test_support;

use self::{
    builder::WsIoClientBuilder,
    core::{
        error::WsIoResult,
        traits::task::spawner::TaskSpawner,
    },
    runtime::WsIoClientRuntime,
    session::WsIoClientSession,
};

/// A running client outlives its handles. Use [`Self::disconnect`] to stop it explicitly.
#[derive(Debug, Clone)]
pub struct WsIoClient(Arc<WsIoClientRuntime>);

impl WsIoClient {
    /// The path in `url` selects the namespace and replaces any `namespace` query parameter.
    /// The WebSocket request path defaults to `/ws.io`.
    ///
    /// # Errors
    ///
    /// Returns an error for a malformed URL, an unsupported scheme, or an invalid namespace path.
    /// `wss` requires a TLS feature.
    pub fn builder(url: impl AsRef<str>) -> WsIoResult<WsIoClientBuilder> {
        WsIoClientBuilder::new(url.as_ref())
    }

    /// Each [`Self::connect`] that starts a run creates a token cancelled when that run stops.
    /// Tokens obtained before the first run can only be cancelled by their holders.
    /// Cancelling the returned child token leaves the client running.
    pub fn cancel_token(&self) -> CancellationToken {
        self.0.cancel_token().child_token()
    }

    /// Starts the runtime without waiting for a session. It reconnects until [`Self::disconnect`]
    /// or a server disconnect packet stops it.
    pub async fn connect(&self) {
        self.0.connect().await;
    }

    /// Concurrent disconnects for the same run await one cleanup, including when the server
    /// requested the disconnect. Cleanup continues even if every caller drops its future.
    pub async fn disconnect(&self) {
        self.0.disconnect().await;
    }

    /// Success means the event was queued for delivery.
    ///
    /// Queued events not yet handed to a connection survive automatic reconnects; handed-off
    /// events are lost if that connection drops before writing them. Disconnecting discards them
    /// and cancels pending encoding and queue waits. Use [`WsIoClientSession::emit`] for events that must not
    /// outlive their session.
    ///
    /// # Errors
    ///
    /// The client must be running and `event` must be nonempty. The transformed packet must fit
    /// [`WsIoClientBuilder::max_outgoing_message_size`].
    pub async fn emit<D: Serialize>(&self, event: impl AsRef<str>, data: Option<&D>) -> WsIoResult<()> {
        self.0.emit(event.as_ref(), data).await
    }

    pub fn is_session_ready(&self) -> bool {
        self.0.is_session_ready()
    }

    #[inline]
    pub fn off(&self, event: impl AsRef<str>) {
        self.0.event_registry.off(event.as_ref());
    }

    #[inline]
    pub fn off_by_handler_id(&self, event: impl AsRef<str>, handler_id: u32) {
        self.0.event_registry.off_by_handler_id(event.as_ref(), handler_id);
    }

    /// # Panics
    ///
    /// Panics if `event` is empty or already has a handler with a different payload type.
    #[inline]
    pub fn on<H, Fut, D>(&self, event: impl AsRef<str>, handler: H) -> u32
    where
        H: Fn(Arc<WsIoClientSession>, Arc<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
        D: DeserializeOwned + Send + Sync + 'static,
    {
        self.0.event_registry.on(event.as_ref(), handler)
    }

    /// The ready session, if any. It may close at any time, after which its
    /// [`WsIoClientSession::emit`] fails.
    pub fn session(&self) -> Option<Arc<WsIoClientSession>> {
        self.0.ready_session()
    }

    /// Captures the current run token at spawn time. See [`Self::cancel_token`] for its lifetime.
    #[inline]
    pub fn spawn_task<F: Future<Output = anyhow::Result<()>> + Send + 'static>(&self, future: F) {
        self.0.spawn_task(future);
    }
}
