use std::time::Duration;

use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::{
    WsIoServer,
    config::WsIoServerConfig,
    core::{
        error::WsIoResult,
        packet::{
            codecs::WsIoPacketCodec,
            transformers::WsIoPacketTransformer,
        },
        transport::{
            DEFAULT_CHANNEL_CAPACITY,
            DEFAULT_MAX_OUTGOING_MESSAGE_SIZE,
            DEFAULT_MAX_PENDING_EVENT_BYTES,
            default_websocket_config,
            validate_transport_config,
        },
        utils::path::resolve_path,
    },
    runtime::WsIoServerRuntime,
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
                broadcast_concurrency_limit: 512,
                broadcast_send_timeout: Duration::from_secs(5),
                channel_capacity: DEFAULT_CHANNEL_CAPACITY,
                connection_idle_timeout: Some(Duration::from_secs(90)),
                disconnect_timeout: Duration::from_secs(5),
                http_request_upgrade_timeout: Duration::from_secs(3),
                init_request_handler_timeout: Duration::from_secs(3),
                init_response_handler_timeout: Duration::from_secs(3),
                init_response_timeout: Duration::from_secs(5),
                max_outgoing_message_size: DEFAULT_MAX_OUTGOING_MESSAGE_SIZE,
                max_pending_event_bytes: DEFAULT_MAX_PENDING_EVENT_BYTES,
                middleware_execution_timeout: Duration::from_secs(2),
                on_close_handler_timeout: Duration::from_secs(2),
                on_connect_handler_timeout: Duration::from_secs(3),
                packet_codec: WsIoPacketCodec::Msgpack,
                packet_transformer: WsIoPacketTransformer::default(),
                request_path: "/ws.io".to_owned(),
                websocket_config: default_websocket_config(),
            },
        }
    }

    /// Sets the maximum number of concurrent sends per broadcast; `0` means unlimited.
    pub fn broadcast_concurrency_limit(mut self, broadcast_concurrency_limit: usize) -> Self {
        self.config.broadcast_concurrency_limit = broadcast_concurrency_limit;
        self
    }

    /// Sets how long a broadcast waits for a target whose outgoing queue is full; targets still full
    /// after it are closed so one peer that stops reading cannot stall every broadcast.
    pub fn broadcast_send_timeout(mut self, duration: Duration) -> Self {
        self.config.broadcast_send_timeout = duration;
        self
    }

    /// Builds a [`WsIoServer`] from this builder's configuration.
    ///
    /// # Errors
    ///
    /// Fails if [`validate_transport_config`] rejects the channel capacity, outgoing
    /// limit, pending event budget, or WebSocket configuration.
    pub fn build(self) -> WsIoResult<WsIoServer> {
        validate_transport_config(
            &self.config.websocket_config,
            self.config.channel_capacity,
            self.config.max_outgoing_message_size,
            self.config.max_pending_event_bytes,
        )?;

        Ok(WsIoServer(WsIoServerRuntime::new(self.config)))
    }

    /// Sets the message capacity of each per-connection queue (incoming events and outgoing messages).
    ///
    /// Must be between 1 and [`tokio::sync::Semaphore::MAX_PERMITS`]. Counts messages, not bytes.
    pub fn channel_capacity(mut self, channel_capacity: usize) -> Self {
        self.config.channel_capacity = channel_capacity;
        self
    }

    /// Sets how long a ready connection may wait for its next WebSocket message; `None` disables it.
    ///
    /// Packet processing time is not counted, and `Some(Duration::ZERO)` does not disable the timeout.
    pub fn connection_idle_timeout(mut self, duration: Option<Duration>) -> Self {
        self.config.connection_idle_timeout = duration;
        self
    }

    /// Sets the timeout of each disconnect phase: queueing the protocol Disconnect, then waiting
    /// for transport shutdown after cancellation.
    ///
    /// A disconnect may take up to two phases; zero requests no grace period. Close handlers
    /// are limited separately by [`Self::on_close_handler_timeout`].
    pub fn disconnect_timeout(mut self, duration: Duration) -> Self {
        self.config.disconnect_timeout = duration;
        self
    }

    /// Sets the timeout for the HTTP upgrade of a request accepted by the ws.io adapter.
    pub fn http_request_upgrade_timeout(mut self, duration: Duration) -> Self {
        self.config.http_request_upgrade_timeout = duration;
        self
    }

    /// Sets the timeout for the namespace init-request handler (`with_init_request`).
    pub fn init_request_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.init_request_handler_timeout = duration;
        self
    }

    /// Sets the timeout for the namespace init-response handler (`with_init_response`).
    pub fn init_response_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.init_response_handler_timeout = duration;
        self
    }

    /// Sets how long to wait for the client init response before closing the connection.
    ///
    /// The timer starts before the server init packet is queued.
    pub fn init_response_timeout(mut self, duration: Duration) -> Self {
        self.config.init_response_timeout = duration;
        self
    }

    /// Sets the maximum outgoing Binary payload after encoding and transformation, excluding frame headers.
    ///
    /// Larger packets are rejected before queueing. Messages are not fragmented, so the peer must
    /// accept frames of this size. The write buffer must fit this limit plus its write threshold and
    /// [`OUTGOING_FRAME_OVERHEAD`](crate::core::transport::OUTGOING_FRAME_OVERHEAD); large broadcasts
    /// can leave a buffer this large retained on each connection.
    pub fn max_outgoing_message_size(mut self, max_outgoing_message_size: usize) -> Self {
        self.config.max_outgoing_message_size = max_outgoing_message_size;
        self
    }

    /// Sets the per-connection byte budget of received events awaiting dispatch; see
    /// [`PendingEventBudget`](crate::core::transport::PendingEventBudget).
    ///
    /// Must be between 1 and `u32::MAX`.
    pub fn max_pending_event_bytes(mut self, max_pending_event_bytes: usize) -> Self {
        self.config.max_pending_event_bytes = max_pending_event_bytes;
        self
    }

    /// Sets the timeout for namespace middleware (`with_middleware`).
    pub fn middleware_execution_timeout(mut self, duration: Duration) -> Self {
        self.config.middleware_execution_timeout = duration;
        self
    }

    /// Sets the timeout for handlers registered with [`on_close`](crate::connection::WsIoServerConnection::on_close).
    pub fn on_close_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.on_close_handler_timeout = duration;
        self
    }

    /// Sets the timeout for the namespace on-connect handler (`on_connect`).
    pub fn on_connect_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.on_connect_handler_timeout = duration;
        self
    }

    /// Sets the codec for protocol packets and payload data; clients must use the same codec.
    pub fn packet_codec(mut self, packet_codec: WsIoPacketCodec) -> Self {
        self.config.packet_codec = packet_codec;
        self
    }

    /// Sets the transformer applied to each complete encoded packet; clients must use the same transformer.
    pub fn packet_transformer(mut self, packet_transformer: WsIoPacketTransformer) -> Self {
        self.config.packet_transformer = packet_transformer;
        self
    }

    /// Sets the HTTP request path handled by the adapters, normalized and validated with [`resolve_path`].
    ///
    /// Other paths go to the inner service. Clients select a namespace with the `namespace` query parameter.
    pub fn request_path(mut self, request_path: impl AsRef<str>) -> WsIoResult<Self> {
        self.config.request_path = resolve_path(request_path.as_ref())?;
        Ok(self)
    }

    /// Replaces the Tungstenite WebSocket configuration, which defaults to [`default_websocket_config`].
    pub fn websocket_config(mut self, websocket_config: WebSocketConfig) -> Self {
        self.config.websocket_config = websocket_config;
        self
    }

    /// Edits the current Tungstenite WebSocket configuration in place.
    pub fn websocket_config_mut<F: FnOnce(&mut WebSocketConfig)>(mut self, f: F) -> Self {
        f(&mut self.config.websocket_config);
        self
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
