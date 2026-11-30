use std::time::Duration;

use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::{
    WsIoServer,
    core::{
        error::WsIoResult,
        packet::{
            codecs::WsIoPacketCodec,
            transformers::WsIoPacketTransformer,
        },
        utils::path::resolve_path,
    },
    runtime::WsIoServerRuntime,
    settings::{
        WsIoServerConfig,
        WsIoServerSettings,
        builder_settings_setters,
    },
};

/// Configures and builds a [`WsIoServer`].
///
/// Namespace builders start from these settings and can override all of them except
/// [`Self::request_path`].
#[derive(Debug)]
#[must_use]
pub struct WsIoServerBuilder {
    config: WsIoServerConfig,
}

impl WsIoServerBuilder {
    pub(crate) fn new() -> Self {
        Self {
            config: WsIoServerConfig {
                request_path: "/ws.io".to_owned(),
                settings: WsIoServerSettings::default(),
            },
        }
    }

    builder_settings_setters!();

    /// Builds a [`WsIoServer`] from this builder's configuration.
    ///
    /// # Errors
    ///
    /// Fails if [`validate_transport_config`](crate::core::transport::validate_transport_config)
    /// rejects the channel capacity, outgoing limit, pending event budget, or WebSocket configuration.
    pub fn build(self) -> WsIoResult<WsIoServer> {
        self.config.settings.validate()?;

        Ok(WsIoServer(WsIoServerRuntime::new(self.config)))
    }

    /// Sets the HTTP request path handled by the adapters, normalized and validated with [`resolve_path`].
    ///
    /// Other paths go to the inner service. Clients select a namespace with the `namespace` query parameter.
    pub fn request_path(mut self, request_path: impl AsRef<str>) -> WsIoResult<Self> {
        self.config.request_path = resolve_path(request_path.as_ref())?;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_path_is_resolved_before_building() {
        // ws.io-ts-client connects here by default.
        assert_eq!(WsIoServer::builder().config.request_path, "/ws.io");
        let builder = WsIoServer::builder().request_path("custom//ws/").unwrap();
        assert_eq!(builder.config.request_path, "/custom/ws");
        assert!(WsIoServer::builder().request_path("/a/../b").is_err());
    }
}
