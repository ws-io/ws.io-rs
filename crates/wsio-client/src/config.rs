use std::{
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use anyhow::Result;
use bytes::Bytes;
use derive_more::Debug;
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
        types::BoxAsyncUnaryResultHandler,
    },
    session::WsIoClientSession,
};

type InitHandler = Box<
    dyn for<'a> Fn(
            Arc<WsIoClientSession>,
            Option<&'a [u8]>,
            &'a WsIoPacketCodec,
        ) -> Pin<Box<dyn Future<Output = WsIoResult<Option<Bytes>>> + Send + 'a>>
        + Send
        + Sync
        + 'static,
>;

type RequestModifier =
    Box<dyn Fn(Request<()>) -> Pin<Box<dyn Future<Output = Result<Request<()>>> + Send>> + Send + Sync + 'static>;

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
    pub(crate) websocket_config: WebSocketConfig,
}
