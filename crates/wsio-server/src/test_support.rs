use std::{
    sync::Arc,
    time::Duration,
};

use http::{
    HeaderMap,
    Uri,
};
use tokio_tungstenite::tungstenite::Message;

use crate::{
    connection::WsIoServerConnection,
    core::packet::WsIoPacket,
    namespace::WsIoServerNamespace,
};

pub(crate) const TEST_TIMEOUT: Duration = Duration::from_secs(2);

const _: fn() = || {
    use crate::request_adapters::service::{
        EmptyBody,
        NotFoundService,
        WsIoServerService,
        WsIoUpgradeFuture,
    };

    fn shared<T: Send + Sync + 'static>() {}

    fn handle<T: Clone + Send + Sync + 'static>() {}

    fn service<
        T: hyper::service::Service<http::Request<()>>
            + tower_service::Service<http::Request<()>>
            + Clone
            + Send
            + Sync
            + 'static,
    >() {
    }

    fn upgrade<T: Future + Send + Sync + Unpin + 'static>() {}

    handle::<crate::WsIoServer>();
    shared::<crate::builder::WsIoServerBuilder>();
    shared::<WsIoServerNamespace>();
    shared::<crate::namespace::builder::WsIoServerNamespaceBuilder>();
    handle::<crate::namespace::operators::broadcast::WsIoServerNamespaceBroadcastOperator>();
    #[cfg(feature = "connection-extensions")]
    shared::<crate::connection::extensions::ConnectionExtensions>();
    handle::<crate::request_adapters::tower::layer::WsIoServerLayer>();
    shared::<EmptyBody>();
    service::<NotFoundService>();
    service::<WsIoServerService>();
    upgrade::<WsIoUpgradeFuture<std::marker::PhantomPinned, EmptyBody, std::convert::Infallible>>();
};

pub(crate) async fn ready_connection(
    namespace: &Arc<WsIoServerNamespace>,
) -> (Arc<WsIoServerConnection>, tokio::sync::mpsc::Receiver<Message>) {
    let (connection, mut messages) =
        WsIoServerConnection::new(HeaderMap::new(), Arc::clone(namespace), Uri::from_static("/ws.io"));

    connection.init().await.unwrap();
    messages.try_recv().unwrap();
    let settings = &namespace.config.settings;
    let response = settings.packet_codec.encode(&WsIoPacket::new_init(None)).unwrap();
    let response = settings.packet_transformer.encode(response).await.unwrap();
    connection.handle_incoming_packet(response, &mut None).await.unwrap();
    messages.try_recv().unwrap();
    (connection, messages)
}
