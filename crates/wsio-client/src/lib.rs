use std::sync::Arc;

use serde::{
    Serialize,
    de::DeserializeOwned,
};
use tokio_util::sync::CancellationToken;
use url::Url;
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
        error::{
            WsIoError,
            WsIoResult,
        },
        traits::task::spawner::TaskSpawner,
    },
    runtime::WsIoClientRuntime,
    session::WsIoClientSession,
};

/// Dropping every handle does not stop the runtime; call [`Self::disconnect`].
#[derive(Debug, Clone)]
pub struct WsIoClient(Arc<WsIoClientRuntime>);

impl WsIoClient {
    /// The path in `url` selects the namespace; the WebSocket request path defaults
    /// to `/ws.io`. An existing `namespace` query parameter is replaced.
    ///
    /// # Errors
    ///
    /// Returns an error if `url` cannot be parsed, its scheme is not `ws` or `wss`,
    /// its scheme is `wss` without an enabled TLS feature, or its namespace path is invalid.
    pub fn builder(url: impl AsRef<str>) -> WsIoResult<WsIoClientBuilder> {
        let url = Url::parse(url.as_ref()).map_err(|err| WsIoError::InvalidConfig {
            message: "Invalid URL".to_owned(),
            source: Some(err.into()),
        })?;

        if url.scheme() == "wss"
            && !cfg!(any(
                feature = "tls-native",
                feature = "tls-rustls-native",
                feature = "tls-rustls-webpki",
            ))
        {
            return Err(WsIoError::invalid_config(
                "TLS is required for wss:// URLs, but no TLS feature is enabled",
            ));
        }

        WsIoClientBuilder::new(url)
    }

    /// [`Self::connect`] on a stopped client starts a new token, which [`Self::disconnect`]
    /// cancels; a token taken before the first `connect` is never cancelled. The returned token is a
    /// child, so cancelling it does not stop the client.
    pub fn cancel_token(&self) -> CancellationToken {
        self.0.cancel_token().child_token()
    }

    /// Starts the runtime without waiting for a session. It reconnects until [`Self::disconnect`]
    /// or a server disconnect packet stops it.
    pub async fn connect(&self) {
        self.0.connect().await;
    }

    /// Stops the current run and waits for its cleanup. Overlapping disconnects for that run
    /// share the same cleanup, including a disconnect requested by the server.
    pub async fn disconnect(&self) {
        self.0.disconnect().await;
    }

    /// Encodes and queues an event; success is not a delivery acknowledgement.
    ///
    /// The event name must be nonempty. The transformed packet must fit
    /// [`WsIoClientBuilder::max_outgoing_message_size`].
    /// Queued events survive automatic reconnects; disconnecting discards them and cancels
    /// pending encoding and queue waits.
    pub async fn emit<D: Serialize>(&self, event: impl AsRef<str>, data: Option<&D>) -> WsIoResult<()> {
        self.0.emit(event.as_ref(), data).await
    }

    pub fn is_session_ready(&self) -> bool {
        self.0.is_session_ready()
    }

    #[inline]
    pub fn off(&self, event: impl AsRef<str>) {
        self.0.off(event.as_ref());
    }

    #[inline]
    pub fn off_by_handler_id(&self, event: impl AsRef<str>, handler_id: u32) {
        self.0.off_by_handler_id(event.as_ref(), handler_id);
    }

    /// Registers an event handler and returns its ID.
    ///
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
        self.0.on(event.as_ref(), handler)
    }

    /// Dropped once [`Self::disconnect`] cancels the current [`Self::cancel_token`]; cancelling a
    /// token returned by that method does not drop it.
    #[inline]
    pub fn spawn_task<F: Future<Output = anyhow::Result<()>> + Send + 'static>(&self, future: F) {
        self.0.spawn_task(future);
    }
}
