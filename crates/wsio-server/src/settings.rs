use std::time::Duration;

use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::core::{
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
};

#[derive(Debug)]
pub(crate) struct WsIoServerConfig {
    pub(crate) request_path: String,
    pub(crate) settings: WsIoServerSettings,
}

#[derive(Debug, Clone)]
pub(crate) struct WsIoServerSettings {
    pub(crate) broadcast_concurrency_limit: usize,
    pub(crate) broadcast_send_timeout: Duration,
    pub(crate) channel_capacity: usize,
    pub(crate) connection_idle_timeout: Option<Duration>,
    pub(crate) disconnect_timeout: Duration,
    pub(crate) http_request_upgrade_timeout: Duration,
    pub(crate) init_request_handler_timeout: Duration,
    pub(crate) init_response_handler_timeout: Duration,
    pub(crate) init_response_timeout: Duration,
    pub(crate) max_outgoing_message_size: usize,
    pub(crate) max_pending_event_bytes: usize,
    pub(crate) middleware_execution_timeout: Duration,
    pub(crate) on_close_handler_timeout: Duration,
    pub(crate) on_connect_handler_timeout: Duration,
    pub(crate) packet_codec: WsIoPacketCodec,
    pub(crate) packet_transformer: WsIoPacketTransformer,
    pub(crate) websocket_config: WebSocketConfig,
}

impl Default for WsIoServerSettings {
    fn default() -> Self {
        Self {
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
            websocket_config: default_websocket_config(),
        }
    }
}

impl WsIoServerSettings {
    pub(crate) fn validate(&self) -> WsIoResult<()> {
        validate_transport_config(
            &self.websocket_config,
            self.channel_capacity,
            self.max_outgoing_message_size,
            self.max_pending_event_bytes,
        )
    }
}

macro_rules! builder_settings_setters {
    (@fields $(
        $(#[$doc:meta])*
        $name:ident($value:ident: $ty:ty);
    )+) => {
        $(
            $(#[$doc])*
            pub fn $name(mut self, $value: $ty) -> Self {
                self.config.settings.$name = $value;
                self
            }
        )+
    };
    () => {
        $crate::settings::builder_settings_setters! {
            @fields
            /// Sets the maximum number of concurrent sends per broadcast. Use `0` for no limit.
            broadcast_concurrency_limit(broadcast_concurrency_limit: usize);

            /// Sets how long a broadcast waits for a target whose outgoing queue is full; targets still full
            /// after it are closed so one peer that stops reading cannot stall every broadcast.
            broadcast_send_timeout(duration: Duration);

            /// Sets the message capacity of each per-connection queue (incoming events and outgoing messages).
            ///
            /// Must be between 1 and [`tokio::sync::Semaphore::MAX_PERMITS`]. Counts messages, not bytes.
            channel_capacity(channel_capacity: usize);
        }

        /// Sets how long a ready connection may wait for its next WebSocket message. Use `None` to disable it.
        ///
        /// Packet processing time is not counted, and `Some(Duration::ZERO)` does not disable the timeout.
        pub fn connection_idle_timeout(mut self, duration: impl Into<Option<Duration>>) -> Self {
            self.config.settings.connection_idle_timeout = duration.into();
            self
        }

        $crate::settings::builder_settings_setters! {
            @fields
            /// Sets the timeout for queueing the protocol Disconnect and for the subsequent wait
            /// for transport shutdown after cancellation.
            ///
            /// A disconnect may take up to two phases. Zero requests no grace period. Close handlers
            /// are limited separately by [`Self::on_close_handler_timeout`].
            disconnect_timeout(duration: Duration);

            /// Sets the timeout for the HTTP upgrade of a request accepted by the ws.io adapter.
            http_request_upgrade_timeout(duration: Duration);

            /// Sets the timeout for the namespace init-request handler (`with_init_request`).
            init_request_handler_timeout(duration: Duration);

            /// Sets the timeout for the namespace init-response handler (`with_init_response`).
            init_response_handler_timeout(duration: Duration);

            /// Sets how long to wait for the client init response before closing the connection.
            ///
            /// The timer starts before the server init packet is queued.
            init_response_timeout(duration: Duration);

            /// Sets the maximum outgoing Binary payload after encoding and transformation, excluding frame headers.
            ///
            /// Larger packets are rejected before queueing. Messages are not fragmented, so the peer must
            /// accept frames of this size. The write buffer must fit this limit plus its write threshold and
            /// [`OUTGOING_FRAME_OVERHEAD`](crate::core::transport::OUTGOING_FRAME_OVERHEAD). Large broadcasts
            /// can leave a buffer this large retained on each connection.
            max_outgoing_message_size(max_outgoing_message_size: usize);

            /// Sets the [per-connection byte budget](crate::core::transport::PendingEventBudget)
            /// for received events awaiting dispatch.
            ///
            /// Must be between 1 and `u32::MAX`.
            max_pending_event_bytes(max_pending_event_bytes: usize);

            /// Sets the timeout for namespace middleware (`with_middleware`).
            middleware_execution_timeout(duration: Duration);

            /// Sets the timeout for handlers registered with [`on_close`](crate::connection::WsIoServerConnection::on_close).
            on_close_handler_timeout(duration: Duration);

            /// Sets the timeout for the namespace on-connect handler (`on_connect`).
            on_connect_handler_timeout(duration: Duration);

            /// Sets the codec for protocol packets and payload data. Clients must use the same codec.
            packet_codec(packet_codec: WsIoPacketCodec);

            /// Sets the transformer applied to each complete encoded packet. Clients must use the same transformer.
            packet_transformer(packet_transformer: WsIoPacketTransformer);

            /// Replaces the Tungstenite WebSocket configuration.
            ///
            /// The server starts with [`default_websocket_config`](crate::core::transport::default_websocket_config).
            /// Namespaces inherit the server's configuration.
            websocket_config(websocket_config: WebSocketConfig);
        }

        /// Edits the current Tungstenite WebSocket configuration in place.
        pub fn websocket_config_mut<F: FnOnce(&mut WebSocketConfig)>(mut self, f: F) -> Self {
            f(&mut self.config.settings.websocket_config);
            self
        }
    };
}

pub(crate) use builder_settings_setters;
