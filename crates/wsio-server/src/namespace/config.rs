use std::sync::Arc;

use derive_more::Debug;
use futures_util::future::BoxFuture;

use crate::{
    connection::WsIoServerConnection,
    core::{
        error::WsIoResult,
        packet::codecs::WsIoPacketCodec,
        transport::PreparedInitPacket,
        types::BoxAsyncUnaryResultHandler,
    },
    settings::WsIoServerSettings,
};

type InitRequestHandler = Box<
    dyn for<'a> Fn(Arc<WsIoServerConnection>, &'a WsIoServerSettings) -> BoxFuture<'a, WsIoResult<PreparedInitPacket>>
        + Send
        + Sync
        + 'static,
>;

type InitResponseHandler = Box<
    dyn for<'a> Fn(Arc<WsIoServerConnection>, Option<&'a [u8]>, &'a WsIoPacketCodec) -> BoxFuture<'a, WsIoResult<()>>
        + Send
        + Sync
        + 'static,
>;

#[derive(Debug)]
pub(crate) struct WsIoServerNamespaceConfig {
    #[debug("{:?}", init_request_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) init_request_handler: Option<InitRequestHandler>,
    #[debug("{:?}", init_response_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) init_response_handler: Option<InitResponseHandler>,
    #[debug("{:?}", middleware.as_ref().map(|_| "<handler>"))]
    pub(crate) middleware: Option<BoxAsyncUnaryResultHandler<WsIoServerConnection>>,
    #[debug("{:?}", on_connect_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) on_connect_handler: Option<BoxAsyncUnaryResultHandler<WsIoServerConnection>>,
    #[debug("{:?}", on_ready_handler.as_ref().map(|_| "<handler>"))]
    pub(crate) on_ready_handler: Option<BoxAsyncUnaryResultHandler<WsIoServerConnection>>,
    pub(super) path: String,
    pub(crate) settings: WsIoServerSettings,
}
