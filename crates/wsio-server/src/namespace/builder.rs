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
        utils::path::resolve_path,
    },
    runtime::WsIoServerRuntime,
};

/// Configures and registers a namespace.
///
/// Settings start from the server's values. Setters named like those on
/// [`WsIoServerBuilder`](crate::builder::WsIoServerBuilder) override them for this
/// namespace only and are documented there.
///
/// Registering a callback replaces the previous one of that kind. Callbacks may run
/// concurrently for different connections, with no ordering across connections. A timeout or
/// connection close drops unfinished callback work without rolling back completed side effects.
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

    pub fn broadcast_concurrency_limit(mut self, broadcast_concurrency_limit: usize) -> Self {
        self.config.settings.broadcast_concurrency_limit = broadcast_concurrency_limit;
        self
    }

    pub fn broadcast_send_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.broadcast_send_timeout = duration;
        self
    }

    pub fn channel_capacity(mut self, channel_capacity: usize) -> Self {
        self.config.settings.channel_capacity = channel_capacity;
        self
    }

    pub fn connection_idle_timeout(mut self, duration: impl Into<Option<Duration>>) -> Self {
        self.config.settings.connection_idle_timeout = duration.into();
        self
    }

    pub fn disconnect_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.disconnect_timeout = duration;
        self
    }

    pub fn http_request_upgrade_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.http_request_upgrade_timeout = duration;
        self
    }

    pub fn init_request_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.init_request_handler_timeout = duration;
        self
    }

    pub fn init_response_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.init_response_handler_timeout = duration;
        self
    }

    pub fn init_response_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.init_response_timeout = duration;
        self
    }

    pub fn max_outgoing_message_size(mut self, max_outgoing_message_size: usize) -> Self {
        self.config.settings.max_outgoing_message_size = max_outgoing_message_size;
        self
    }

    pub fn max_pending_event_bytes(mut self, max_pending_event_bytes: usize) -> Self {
        self.config.settings.max_pending_event_bytes = max_pending_event_bytes;
        self
    }

    pub fn middleware_execution_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.middleware_execution_timeout = duration;
        self
    }

    pub fn on_close_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.on_close_handler_timeout = duration;
        self
    }

    /// Registers the on-connect handler, awaited within [`Self::on_connect_handler_timeout`]
    /// after middleware and before the Ready packet is queued.
    ///
    /// An error or timeout aborts connection setup.
    pub fn on_connect<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_connect_handler = Some(Box::new(move |connection| Box::pin(handler(connection))));
        self
    }

    pub fn on_connect_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.settings.on_connect_handler_timeout = duration;
        self
    }

    /// Registers the on-ready handler, run with
    /// [`TaskSpawner::spawn_task`](crate::core::traits::task::spawner::TaskSpawner::spawn_task)
    /// after the Ready packet is queued and the connection is inserted into the namespace.
    ///
    /// Setup does not wait for it, and its errors do not undo setup.
    pub fn on_ready<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_ready_handler = Some(Arc::new(move |connection| Box::pin(handler(connection))));
        self
    }

    pub fn packet_codec(mut self, packet_codec: WsIoPacketCodec) -> Self {
        self.config.settings.packet_codec = packet_codec;
        self
    }

    pub fn packet_transformer(mut self, packet_transformer: WsIoPacketTransformer) -> Self {
        self.config.settings.packet_transformer = packet_transformer;
        self
    }

    /// Normalizes the path and registers the namespace with its server.
    ///
    /// # Errors
    ///
    /// Fails if [`resolve_path`] or [`validate_transport_config`](crate::core::transport::validate_transport_config)
    /// rejects the settings, the path is already registered, or the server has shut down.
    pub fn register(mut self) -> WsIoResult<Arc<WsIoServerNamespace>> {
        self.config.path = resolve_path(&self.config.path)?;
        self.config.settings.validate()?;

        let namespace = WsIoServerNamespace::new(self.config, &self.runtime);
        self.runtime.insert_namespace(Arc::clone(&namespace))?;
        Ok(namespace)
    }

    pub fn websocket_config(mut self, websocket_config: WebSocketConfig) -> Self {
        self.config.settings.websocket_config = websocket_config;
        self
    }

    pub fn websocket_config_mut<F: FnOnce(&mut WebSocketConfig)>(mut self, f: F) -> Self {
        f(&mut self.config.settings.websocket_config);
        self
    }

    /// Registers middleware, awaited within [`Self::middleware_execution_timeout`] after the
    /// init-response handler and before the on-connect handler.
    ///
    /// An error or timeout aborts connection setup.
    pub fn with_middleware<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.middleware = Some(Box::new(move |connection| Box::pin(handler(connection))));
        self
    }

    /// Registers the init-request handler, awaited within [`Self::init_request_handler_timeout`]
    /// before the server init packet is queued.
    ///
    /// Returned data is encoded with the namespace codec into that packet. A handler error,
    /// unwinding panic, encoding error, or timeout aborts connection setup.
    pub fn with_init_request<H, Fut, D>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<Option<D>>> + Send + 'static,
        D: Serialize + Send + 'static,
    {
        let handler = Arc::new(handler);
        self.config.init_request_handler = Some(Box::new(move |connection, packet_codec| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                handler(connection)
                    .await
                    .map_err(|source| WsIoError::Handler {
                        handler: "init request",
                        source: source.into(),
                    })?
                    .map(|data| packet_codec.encode_data(&data))
                    .transpose()
            })
        }));

        self
    }

    /// Registers the handler for the client init response, awaited within
    /// [`Self::init_response_handler_timeout`] before middleware.
    ///
    /// The payload is decoded as `D`, or `None` when absent. A decoding error, handler error, or
    /// timeout aborts connection setup.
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
