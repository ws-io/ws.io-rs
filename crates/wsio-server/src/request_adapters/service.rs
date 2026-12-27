use std::{
    convert::Infallible,
    future::{
        Ready,
        ready,
    },
    marker::PhantomData,
    pin::Pin,
    sync::Arc,
    task::{
        Context,
        Poll,
    },
};

use bytes::Bytes;
use futures_util::future::Either;
use http::{
    Request,
    Response,
    StatusCode,
};
use hyper::{
    body::{
        Body,
        Frame,
        SizeHint,
    },
    service::Service as HyperService,
};

use crate::{
    request,
    runtime::WsIoServerRuntime,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct EmptyBody;

impl Body for EmptyBody {
    type Data = Bytes;
    type Error = Infallible;

    fn is_end_stream(&self) -> bool {
        true
    }

    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<anyhow::Result<Frame<Bytes>, Self::Error>>> {
        Poll::Ready(None)
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NotFoundService;

impl<ReqBody> HyperService<Request<ReqBody>> for NotFoundService {
    type Error = Infallible;
    type Future = Ready<anyhow::Result<Self::Response, Self::Error>>;
    type Response = Response<EmptyBody>;

    #[inline]
    fn call(&self, _: Request<ReqBody>) -> Self::Future {
        ready(Ok(request::respond(StatusCode::NOT_FOUND)))
    }
}

/// Clients select a namespace with the `namespace` query parameter. Hyper connections
/// must enable `.with_upgrades()` for WebSocket upgrades to complete.
#[derive(Debug, Clone)]
pub struct WsIoServerService<S = NotFoundService> {
    pub(super) inner: S,
    pub(super) runtime: Arc<WsIoServerRuntime>,
}

/// Defers upgrade task creation until the first poll because `Service::call` can run outside Tokio.
#[derive(derive_more::Debug)]
#[debug("WsIoUpgradeFuture {{ pending: {} }}", request.is_some())]
#[debug(bounds(ReqBody: std::fmt::Debug, ResBody: std::fmt::Debug, E: std::fmt::Debug))]
pub struct WsIoUpgradeFuture<ReqBody, ResBody, E> {
    request: Option<(Request<ReqBody>, Arc<WsIoServerRuntime>)>,
    _output: PhantomData<fn() -> (ResBody, E)>,
}

// No field is structurally pinned: the request is moved out before use.
impl<ReqBody, ResBody, E> Unpin for WsIoUpgradeFuture<ReqBody, ResBody, E> {}

impl<ReqBody, ResBody, E> WsIoUpgradeFuture<ReqBody, ResBody, E> {
    pub(super) fn route<F>(
        request: Request<ReqBody>,
        runtime: &Arc<WsIoServerRuntime>,
        forward: impl FnOnce(Request<ReqBody>) -> F,
    ) -> Either<Self, F> {
        if request.uri().path() == runtime.config.request_path {
            Either::Left(Self {
                request: Some((request, Arc::clone(runtime))),
                _output: PhantomData,
            })
        } else {
            Either::Right(forward(request))
        }
    }
}

impl<ReqBody, ResBody: Default, E> Future for WsIoUpgradeFuture<ReqBody, ResBody, E> {
    type Output = anyhow::Result<Response<ResBody>, E>;

    #[expect(clippy::expect_used, reason = "futures must not be polled after completion")]
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        let (mut request, runtime) = self.request.take().expect("WsIoUpgradeFuture polled after completion");
        Poll::Ready(Ok(request::dispatch(&mut request, &runtime)))
    }
}

impl<S, ReqBody, ResBody> HyperService<Request<ReqBody>> for WsIoServerService<S>
where
    ResBody: Default,
    S: HyperService<Request<ReqBody>, Response = Response<ResBody>>,
{
    type Error = S::Error;
    type Future = Either<WsIoUpgradeFuture<ReqBody, ResBody, S::Error>, S::Future>;
    type Response = S::Response;

    #[inline]
    fn call(&self, request: Request<ReqBody>) -> Self::Future {
        WsIoUpgradeFuture::route(request, &self.runtime, |request| self.inner.call(request))
    }
}

impl<S> WsIoServerService<S> {
    pub(crate) fn new(inner: S, runtime: Arc<WsIoServerRuntime>) -> Self {
        Self { inner, runtime }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::{
        SinkExt,
        StreamExt,
    };
    use http::{
        Method,
        Version,
    };
    use hyper::server::conn::http1;
    use hyper_util::rt::TokioIo;
    use tokio_tungstenite::{
        WebSocketStream,
        client_async,
        tungstenite::Message,
    };

    use super::*;
    use crate::{
        WsIoServer,
        core::packet::{
            WsIoPacket,
            WsIoPacketType,
            codecs::WsIoPacketCodec,
        },
        test_support::TEST_TIMEOUT,
    };

    // Intentionally not Clone: native Hyper forwarding must use the supplied service.
    struct InnerService {
        requests_tx: tokio::sync::mpsc::UnboundedSender<Request<String>>,
    }

    impl HyperService<Request<String>> for InnerService {
        type Error = &'static str;
        type Future = Ready<anyhow::Result<Self::Response, Self::Error>>;
        type Response = Response<String>;

        fn call(&self, request: Request<String>) -> Self::Future {
            self.requests_tx.send(request).unwrap();
            ready(Ok(Response::builder()
                .status(StatusCode::CREATED)
                .header("x-inner", "response")
                .body("inner response".to_owned())
                .unwrap()))
        }
    }

    async fn next_packet(client: &mut WebSocketStream<tokio::io::DuplexStream>) -> WsIoPacket {
        let message = tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        let Message::Binary(bytes) = message else {
            panic!("expected a binary packet")
        };

        WsIoPacketCodec::Msgpack.decode(&bytes).unwrap()
    }

    #[tokio::test]
    async fn hyper_service_routes_requests_and_forwards_them_unchanged() {
        let server = WsIoServer::builder().request_path("/socket").unwrap().build().unwrap();

        let (requests_tx, mut requests_rx) = tokio::sync::mpsc::unbounded_channel();
        let service = server.service_with_inner(InnerService { requests_tx });
        let request = Request::builder()
            .method(Method::POST)
            .uri("/socket?namespace=/test&token=private-query")
            .header("cookie", "private-cookie")
            .body("private-body".to_owned())
            .unwrap();

        let pending = service.call(request);
        let debug = format!("{pending:?}");
        for private in ["private-query", "private-cookie", "private-body"] {
            assert!(!debug.contains(private));
        }

        let response = tokio::time::timeout(TEST_TIMEOUT, pending).await.unwrap().unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            requests_rx.try_recv().unwrap_err(),
            tokio::sync::mpsc::error::TryRecvError::Empty
        );

        for uri in ["/socket-extra", "/socket/", "/ws.io", "/other?namespace=/test"] {
            let mut request = Request::builder()
                .method(Method::PATCH)
                .version(Version::HTTP_2)
                .uri(uri)
                .header("x-request-id", "original")
                .body("request payload".to_owned())
                .unwrap();

            request.extensions_mut().insert(42_u64);
            let response = tokio::time::timeout(TEST_TIMEOUT, service.call(request))
                .await
                .unwrap()
                .unwrap();

            assert_eq!(response.status(), StatusCode::CREATED);
            assert_eq!(response.headers()["x-inner"], "response");
            assert_eq!(response.body(), "inner response");

            let forwarded = requests_rx.try_recv().unwrap();
            assert_eq!(forwarded.uri(), uri);
            assert_eq!(forwarded.method(), Method::PATCH);
            assert_eq!(forwarded.version(), Version::HTTP_2);
            assert_eq!(forwarded.headers().len(), 1);
            assert_eq!(forwarded.headers()["x-request-id"], "original");
            assert_eq!(forwarded.body(), "request payload");
            assert_eq!(forwarded.extensions().get::<u64>(), Some(&42));
            assert_eq!(
                requests_rx.try_recv().unwrap_err(),
                tokio::sync::mpsc::error::TryRecvError::Empty
            );
        }
    }

    #[tokio::test]
    async fn upgrades_to_a_stopped_server_or_namespace_return_service_unavailable() {
        for stop_server in [true, false] {
            let server = WsIoServer::builder().build().unwrap();
            let namespace = server.new_namespace_builder("/test").register().unwrap();
            let service = server.service();
            if stop_server {
                server.shutdown().await;
            } else {
                namespace.shutdown().await;
            }

            let (server_io, client_io) = tokio::io::duplex(4096);
            let http_task = tokio::task::spawn(async move {
                http1::Builder::new()
                    .serve_connection(TokioIo::new(server_io), service)
                    .with_upgrades()
                    .await
                    .unwrap();
            });

            let result = tokio::time::timeout(
                TEST_TIMEOUT,
                client_async("ws://localhost/ws.io?namespace=/test", client_io),
            )
            .await
            .unwrap();

            std::assert_matches!(
                result,
                Err(tokio_tungstenite::tungstenite::Error::Http(response))
                    if response.status() == StatusCode::SERVICE_UNAVAILABLE
            );

            tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn standalone_hyper_service_supports_fallback_and_websocket_upgrade() {
        let server = WsIoServer::builder()
            .request_path("/socket")
            .unwrap()
            .disconnect_timeout(Duration::ZERO)
            .build()
            .unwrap();

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let service = server.service();
        let request = Request::builder().uri("/other").body(EmptyBody).unwrap();
        let response = tokio::time::timeout(TEST_TIMEOUT, service.call(request))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(response.body().is_end_stream());
        assert_eq!(response.body().size_hint().exact(), Some(0));

        let (server_io, client_io) = tokio::io::duplex(4096);
        let http_task = tokio::task::spawn(async move {
            http1::Builder::new()
                .serve_connection(TokioIo::new(server_io), service)
                .with_upgrades()
                .await
                .unwrap();
        });

        let (mut client, response) = tokio::time::timeout(
            TEST_TIMEOUT,
            client_async("ws://localhost/socket?namespace=/test", client_io),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        std::assert_matches!(next_packet(&mut client).await.r#type, WsIoPacketType::Init);

        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.send(Message::Binary(init)))
            .await
            .unwrap()
            .unwrap();

        std::assert_matches!(next_packet(&mut client).await.r#type, WsIoPacketType::Ready);

        tokio::time::timeout(TEST_TIMEOUT, namespace.emit::<()>("hello", None))
            .await
            .unwrap()
            .unwrap();

        let event = next_packet(&mut client).await;
        std::assert_matches!(event.r#type, WsIoPacketType::Event);
        assert_eq!(event.key.as_deref(), Some("hello"));

        tokio::time::timeout(TEST_TIMEOUT, server.shutdown()).await.unwrap();
        drop(client);
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
        assert_eq!(server.connection_count(), 0);
    }
}
