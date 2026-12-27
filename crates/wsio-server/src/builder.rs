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

    /// # Errors
    ///
    /// Rejects an out-of-range channel capacity or byte limit, or a `max_write_buffer_size` that cannot
    /// hold `write_buffer_size` plus one maximum outgoing message and frame overhead.
    pub fn build(self) -> WsIoResult<WsIoServer> {
        self.config.settings.validate()?;

        Ok(WsIoServer(WsIoServerRuntime::new(self.config)))
    }

    /// Uses the [namespace path rules](crate::namespace::builder::WsIoServerNamespaceBuilder::register).
    /// Adapters match the normalized path exactly.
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
        std::assert_matches!(
            WsIoServer::builder().request_path("/a/../b"),
            Err(crate::core::error::WsIoError::InvalidConfig { .. })
        );
    }
}
