use std::{
    sync::Arc,
    time::Duration,
};

use derive_more::Debug;
use futures_util::future::BoxFuture;
#[cfg(any(
    feature = "tls-native",
    feature = "tls-rustls",
    feature = "tls-rustls-native",
    feature = "tls-rustls-webpki",
))]
use tokio_tungstenite::Connector;
use tokio_tungstenite::tungstenite::{
    http::Request,
    protocol::WebSocketConfig,
};

use crate::{
    core::{
        error::WsIoResult,
        packet::{
            codecs::WsIoPacketCodec,
            transformers::WsIoPacketTransformer,
        },
        transport::PreparedInitPacket,
        types::BoxAsyncUnaryResultHandler,
    },
    session::WsIoClientSession,
};

type InitHandler = Box<
    dyn for<'a> Fn(
            Arc<WsIoClientSession>,
            Option<&'a [u8]>,
            &'a WsIoClientConfig,
        ) -> BoxFuture<'a, WsIoResult<PreparedInitPacket>>
        + Send
        + Sync
        + 'static,
>;

type RequestModifier =
    Box<dyn Fn(Request<()>) -> BoxFuture<'static, anyhow::Result<Request<()>>> + Send + Sync + 'static>;

#[derive(Debug)]
pub(crate) struct WsIoClientConfig {
    pub(crate) channel_capacity: usize,
    pub(crate) connect_timeout: Option<Duration>,
    pub(crate) disconnect_timeout: Duration,
    #[debug("{:?}", init_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) init_handler: Option<InitHandler>,
    pub(crate) init_handler_timeout: Duration,
    pub(crate) init_packet_timeout: Duration,
    pub(crate) max_outgoing_message_size: usize,
    pub(crate) max_pending_event_bytes: usize,
    #[debug("{:?}", on_session_close_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) on_session_close_handler: Option<BoxAsyncUnaryResultHandler<WsIoClientSession>>,
    pub(crate) on_session_close_handler_timeout: Duration,
    #[debug("{:?}", on_session_ready_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) on_session_ready_handler: Option<BoxAsyncUnaryResultHandler<WsIoClientSession>>,
    pub(crate) packet_codec: WsIoPacketCodec,
    #[debug("{:?}", "<transformer>")]
    pub(crate) packet_transformer: WsIoPacketTransformer,
    pub(crate) ping_interval: Duration,
    pub(crate) ready_packet_timeout: Duration,
    pub(crate) max_reconnect_delay: Option<Duration>,
    pub(crate) reconnect_delay: Duration,
    #[debug("{:?}", request_modifier.as_ref().map(|_| "<modifier>"))]
    pub(crate) request_modifier: Option<RequestModifier>,
    pub(crate) tcp_user_timeout: Option<Duration>,
    #[cfg(any(
        feature = "tls-native",
        feature = "tls-rustls",
        feature = "tls-rustls-native",
        feature = "tls-rustls-webpki",
    ))]
    #[debug("{:?}", tls_connector.as_ref().map(|_| "<connector>"))]
    pub(crate) tls_connector: Option<Connector>,
    pub(crate) websocket_config: WebSocketConfig,
}
