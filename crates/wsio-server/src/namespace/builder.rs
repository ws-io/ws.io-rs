use std::{
    sync::Arc,
    time::Duration,
};

use serde::{
    Serialize,
    de::DeserializeOwned,
};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::{
    WsIoServerNamespace,
    config::WsIoServerNamespaceConfig,
};
use crate::{
    connection::WsIoServerConnection,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        packet::{
            codecs::WsIoPacketCodec,
            transformers::WsIoPacketTransformer,
        },
        transport::prepare_init_packet,
        utils::path::resolve_path,
    },
    runtime::WsIoServerRuntime,
    settings::builder_settings_setters,
};

/// Inherits the server's transport settings when created.
///
/// Setting a callback replaces the previous one of that kind. Callbacks may run concurrently
/// across connections. Cancellation drops pending futures and leaves completed side effects in place.
#[derive(Debug)]
#[must_use]
pub struct WsIoServerNamespaceBuilder {
    config: WsIoServerNamespaceConfig,
    runtime: Arc<WsIoServerRuntime>,
}

impl WsIoServerNamespaceBuilder {
    pub(crate) fn new(path: &str, runtime: Arc<WsIoServerRuntime>) -> Self {
        Self {
            config: WsIoServerNamespaceConfig {
                init_request_handler: None,
                init_response_handler: None,
                middleware: None,
                on_connect_handler: None,
                on_ready_handler: None,
                path: path.to_owned(),
                settings: runtime.config.settings.clone(),
            },
            runtime,
        }
    }

    builder_settings_setters!();

    /// Runs before Ready is queued. An error or timeout aborts setup.
    pub fn on_connect<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_connect_handler = Some(Box::new(move |connection| Box::pin(handler(connection))));
        self
    }

    /// The read task calls the handler after Ready is queued and the connection is published.
    /// [`TaskSpawner::spawn_task`](crate::core::traits::task::spawner::TaskSpawner::spawn_task)
    /// polls the returned future in the background.
    pub fn on_ready<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_ready_handler = Some(Box::new(move |connection| Box::pin(handler(connection))));
        self
    }

    /// Normalizes the path: segments may contain only ASCII letters, digits, `-`, `_`, and `.`,
    /// excluding `.` and `..`; empty segments are dropped.
    ///
    /// # Errors
    ///
    /// Rejects invalid paths, transport settings that [`WsIoServerBuilder::build`](crate::WsIoServerBuilder::build)
    /// would reject, duplicate registrations, and registrations on a stopped server.
    pub fn register(mut self) -> WsIoResult<Arc<WsIoServerNamespace>> {
        self.config.path = resolve_path(&self.config.path)?;
        self.config.settings.validate()?;

        let namespace = WsIoServerNamespace::new(self.config, &self.runtime);
        self.runtime.insert_namespace(&namespace)?;
        Ok(namespace)
    }

    /// Runs after the init-response handler and before the on-connect handler.
    /// An error or timeout aborts setup.
    pub fn with_middleware<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.middleware = Some(Box::new(move |connection| Box::pin(handler(connection))));
        self
    }

    /// The peer may receive this payload before [`Self::with_middleware`] authorizes the connection.
    /// A handler error, unwinding panic, encoding error, or timeout aborts setup.
    pub fn with_init_request<H, Fut, D>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<Option<D>>> + Send + 'static,
        D: Serialize + Send + 'static,
    {
        let handler = Arc::new(handler);
        self.config.init_request_handler = Some(Box::new(move |connection, settings| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                let data = handler(connection).await.map_err(|source| WsIoError::Handler {
                    handler: "init request",
                    source: source.into(),
                })?;

                prepare_init_packet(
                    &settings.packet_codec,
                    &settings.packet_transformer,
                    settings.max_outgoing_message_size,
                    data.as_ref(),
                )
            })
        }));

        self
    }

    /// An error decoding the init response, a handler error, or a timeout aborts setup.
    pub fn with_init_response<H, Fut, D>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>, Option<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
        D: DeserializeOwned + Send + 'static,
    {
        let handler = Arc::new(handler);
        self.config.init_response_handler = Some(Box::new(move |connection, bytes, packet_codec| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                handler(
                    connection,
                    bytes.map(|bytes| packet_codec.decode_data(bytes)).transpose()?,
                )
                .await
                .map_err(|source| WsIoError::Handler {
                    handler: "init response",
                    source: source.into(),
                })
            })
        }));

        self
    }
}
