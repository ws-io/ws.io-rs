use std::time::Duration;

use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::core::packet::{
    codecs::WsIoPacketCodec,
    transformers::WsIoPacketTransformer,
};

#[derive(Debug)]
pub(crate) struct WsIoServerConfig {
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
    pub(crate) request_path: String,
    pub(crate) websocket_config: WebSocketConfig,
}
