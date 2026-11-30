use std::{
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use bytes::Bytes;
use derive_more::Debug;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::{
    connection::WsIoServerConnection,
    core::{
        error::WsIoResult,
        packet::{
            codecs::WsIoPacketCodec,
            transformers::WsIoPacketTransformer,
        },
        types::{
            ArcAsyncUnaryResultHandler,
            BoxAsyncUnaryResultHandler,
        },
    },
};

type InitRequestHandler = Box<
    dyn for<'a> Fn(
            Arc<WsIoServerConnection>,
            &'a WsIoPacketCodec,
        ) -> Pin<Box<dyn Future<Output = WsIoResult<Option<Bytes>>> + Send + 'a>>
        + Send
        + Sync
        + 'static,
>;

type InitResponseHandler = Box<
    dyn for<'a> Fn(
            Arc<WsIoServerConnection>,
            Option<&'a [u8]>,
            &'a WsIoPacketCodec,
        ) -> Pin<Box<dyn Future<Output = WsIoResult<()>> + Send + 'a>>
        + Send
        + Sync
        + 'static,
>;

#[derive(Debug)]
pub(crate) struct WsIoServerNamespaceConfig {
    pub(crate) broadcast_concurrency_limit: usize,
    pub(crate) broadcast_send_timeout: Duration,
    pub(crate) channel_capacity: usize,
    pub(super) connection_idle_timeout: Option<Duration>,
    pub(crate) disconnect_timeout: Duration,
    pub(super) http_request_upgrade_timeout: Duration,
    #[debug("{:?}", init_request_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) init_request_handler: Option<InitRequestHandler>,
    pub(crate) init_request_handler_timeout: Duration,
    #[debug("{:?}", init_response_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) init_response_handler: Option<InitResponseHandler>,
    pub(crate) init_response_handler_timeout: Duration,
    pub(crate) init_response_timeout: Duration,
    pub(crate) max_outgoing_message_size: usize,
    pub(crate) max_pending_event_bytes: usize,
    #[debug("{:?}", middleware.as_ref().map(|_| "<handler>"))]
    pub(crate) middleware: Option<BoxAsyncUnaryResultHandler<WsIoServerConnection>>,
    pub(crate) middleware_execution_timeout: Duration,
    pub(crate) on_close_handler_timeout: Duration,
    #[debug("{:?}", on_connect_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) on_connect_handler: Option<BoxAsyncUnaryResultHandler<WsIoServerConnection>>,
    pub(crate) on_connect_handler_timeout: Duration,
    #[debug("{:?}", on_ready_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) on_ready_handler: Option<ArcAsyncUnaryResultHandler<WsIoServerConnection>>,
    pub(crate) packet_codec: WsIoPacketCodec,
    #[debug("{:?}", "<transformer>")]
    pub(crate) packet_transformer: WsIoPacketTransformer,
    pub(super) path: String,
    pub(crate) websocket_config: WebSocketConfig,
}
