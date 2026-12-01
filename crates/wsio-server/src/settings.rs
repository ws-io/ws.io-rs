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
            /// Use `0` to allow unlimited concurrent sends.
            broadcast_concurrency_limit(broadcast_concurrency_limit: usize);

            /// Applies when
            /// [a broadcast](crate::namespace::operators::broadcast::WsIoServerNamespaceBroadcastOperator::emit)
            /// encounters a full outgoing queue.
            broadcast_send_timeout(duration: Duration);

            /// Capacity in messages for each incoming event queue and outgoing message queue,
            /// from 1 through [`tokio::sync::Semaphore::MAX_PERMITS`].
            channel_capacity(channel_capacity: usize);
        }

        /// Times only the wait for the next WebSocket message on a ready connection.
        /// Use `None` to disable it; `Some(Duration::ZERO)` does not.
        pub fn connection_idle_timeout(mut self, duration: impl Into<Option<Duration>>) -> Self {
            self.config.settings.connection_idle_timeout = duration.into();
            self
        }

        $crate::settings::builder_settings_setters! {
            @fields
            /// Bounds queueing the protocol Disconnect and subsequent transport shutdown separately.
            /// Zero allows no grace period. [`Self::on_close_handler_timeout`] bounds close handlers.
            disconnect_timeout(duration: Duration);

            http_request_upgrade_timeout(duration: Duration);

            init_request_handler_timeout(duration: Duration);

            init_response_handler_timeout(duration: Duration);

            /// Sets how long to wait for the client init response before closing the connection.
            ///
            /// The timer starts before the server init packet is queued.
            init_response_timeout(duration: Duration);

            /// Caps transformed Binary payloads before framing at 4 MiB by default. The peer must
            /// accept frames this large because messages are sent unfragmented. Large sends can leave
            /// a buffer this large retained per connection.
            max_outgoing_message_size(max_outgoing_message_size: usize);

            /// Per-connection budget for received events awaiting dispatch, from 1 through `u32::MAX`;
            /// an event larger than the budget waits for earlier events and blocks later ones.
            max_pending_event_bytes(max_pending_event_bytes: usize);

            middleware_execution_timeout(duration: Duration);

            on_close_handler_timeout(duration: Duration);

            on_connect_handler_timeout(duration: Duration);

            /// Clients must use the same codec for packets and payloads.
            packet_codec(packet_codec: WsIoPacketCodec);

            /// Applies to complete encoded packets. Clients must use the same transformer.
            packet_transformer(packet_transformer: WsIoPacketTransformer);

            /// Defaults to 8 KiB read and write buffers, 4 MiB limits for each incoming frame and
            /// message, and a write buffer limit that fits the default outgoing message size.
            websocket_config(websocket_config: WebSocketConfig);
        }

        pub fn websocket_config_mut<F: FnOnce(&mut WebSocketConfig)>(mut self, f: F) -> Self {
            f(&mut self.config.settings.websocket_config);
            self
        }
    };
}

pub(crate) use builder_settings_setters;
