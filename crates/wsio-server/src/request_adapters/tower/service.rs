use std::{
    convert::Infallible,
    future::Ready,
    task::{
        Context,
        Poll,
    },
};

use futures_util::future::Either;
use http::{
    Request,
    Response,
};
use hyper::service::Service as HyperService;
use tower_service::Service as TowerService;

use super::super::service::{
    EmptyBody,
    NotFoundService,
    WsIoServerService,
    WsIoUpgradeFuture,
};

impl<ReqBody> TowerService<Request<ReqBody>> for NotFoundService {
    type Error = Infallible;
    type Future = Ready<anyhow::Result<Self::Response, Self::Error>>;
    type Response = Response<EmptyBody>;

    #[inline]
    fn call(&mut self, request: Request<ReqBody>) -> Self::Future {
        HyperService::call(self, request)
    }

    #[inline]
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<anyhow::Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
}

impl<S, ReqBody, ResBody> TowerService<Request<ReqBody>> for WsIoServerService<S>
where
    ResBody: Default,
    S: TowerService<Request<ReqBody>, Response = Response<ResBody>>,
{
    type Error = S::Error;
    type Future = Either<WsIoUpgradeFuture<ReqBody, ResBody, S::Error>, S::Future>;
    type Response = S::Response;

    #[inline]
    fn call(&mut self, request: Request<ReqBody>) -> Self::Future {
        if request.uri().path() == self.runtime.config.request_path {
            Either::Left(WsIoUpgradeFuture::new(request, &self.runtime))
        } else {
            Either::Right(self.inner.call(request))
        }
    }

    #[inline]
    fn poll_ready(&mut self, ctx: &mut Context<'_>) -> Poll<anyhow::Result<(), Self::Error>> {
        self.inner.poll_ready(ctx)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::{
            poll_fn,
            ready,
        },
        mem,
        sync::Arc,
    };

    use bytes::Bytes;
    use http::{
        Method,
        StatusCode,
        Version,
    };
    use tokio::time::timeout;
    use tower_layer::Layer;

    use super::*;
    use crate::{
        WsIoServer,
        test_support::{
            TEST_TIMEOUT,
            TestBody,
        },
    };

    struct TestService {
        ready_rx: Arc<parking_lot::Mutex<tokio::sync::mpsc::UnboundedReceiver<anyhow::Result<(), &'static str>>>>,
        requests_tx: tokio::sync::mpsc::UnboundedSender<Request<TestBody>>,
        ready: bool,
    }

    impl TestService {
        fn new(
            ready_rx: tokio::sync::mpsc::UnboundedReceiver<anyhow::Result<(), &'static str>>,
            requests_tx: tokio::sync::mpsc::UnboundedSender<Request<TestBody>>,
        ) -> Self {
            Self {
                ready_rx: Arc::new(parking_lot::Mutex::new(ready_rx)),
                requests_tx,
                ready: false,
            }
        }
    }

    impl Clone for TestService {
        fn clone(&self) -> Self {
            Self {
                ready_rx: Arc::clone(&self.ready_rx),
                requests_tx: self.requests_tx.clone(),
                // Readiness belongs to the polled instance, not its clones.
                ready: false,
            }
        }
    }

    impl TowerService<Request<TestBody>> for TestService {
        type Error = &'static str;
        type Future = Ready<anyhow::Result<Response<TestBody>, Self::Error>>;
        type Response = Response<TestBody>;

        fn poll_ready(&mut self, ctx: &mut Context<'_>) -> Poll<anyhow::Result<(), Self::Error>> {
            if self.ready {
                return Poll::Ready(Ok(()));
            }

            match self.ready_rx.lock().poll_recv(ctx) {
                Poll::Ready(Some(result)) => {
                    self.ready = result.is_ok();
                    Poll::Ready(result)
                },
                Poll::Ready(None) => panic!("readiness control channel closed"),
                Poll::Pending => Poll::Pending,
            }
        }

        fn call(&mut self, request: Request<TestBody>) -> Self::Future {
            assert!(
                mem::take(&mut self.ready),
                "call must use the instance that acquired readiness"
            );

            self.requests_tx.send(request).unwrap();
            ready(Ok(Response::builder()
                .status(StatusCode::CREATED)
                .header("x-inner", "response")
                .body(TestBody(Some(Bytes::from_static(b"inner response"))))
                .unwrap()))
        }
    }

    #[tokio::test]
    async fn request_paths_dispatch_or_forward_without_altering_requests() {
        let server = WsIoServer::builder().request_path("/socket").unwrap().build().unwrap();
        let (ready_tx, ready_rx) = tokio::sync::mpsc::unbounded_channel();
        let (requests_tx, mut requests_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut service = server.layer().layer(TestService::new(ready_rx, requests_tx));
        ready_tx.send(Ok(())).unwrap();
        timeout(TEST_TIMEOUT, poll_fn(|ctx| service.poll_ready(ctx)))
            .await
            .unwrap()
            .unwrap();

        // Only path matching belongs here; handshake validation is covered in request::tests.
        let response = timeout(
            TEST_TIMEOUT,
            service.call(
                Request::builder()
                    .method(Method::POST)
                    .uri("/socket?namespace=/test")
                    .body(TestBody::default())
                    .unwrap(),
            ),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            requests_rx.try_recv().unwrap_err(),
            tokio::sync::mpsc::error::TryRecvError::Empty
        );

        for uri in ["/socket-extra", "/socket/", "/ws.io", "/other?namespace=/test"] {
            ready_tx.send(Ok(())).unwrap();
            timeout(TEST_TIMEOUT, poll_fn(|ctx| service.poll_ready(ctx)))
                .await
                .unwrap()
                .unwrap();

            let mut request = Request::builder()
                .method(Method::PATCH)
                .version(Version::HTTP_2)
                .uri(uri)
                .header("x-request-id", "original")
                .body(TestBody(Some(Bytes::from_static(b"request payload"))))
                .unwrap();

            request.extensions_mut().insert(42_u64);
            let response = timeout(TEST_TIMEOUT, service.call(request)).await.unwrap().unwrap();
            assert_eq!(response.status(), StatusCode::CREATED);
            assert_eq!(response.headers()["x-inner"], "response");
            assert_eq!(response.body().0.as_deref(), Some(b"inner response".as_slice()));

            let forwarded = requests_rx.try_recv().unwrap();
            assert_eq!(forwarded.uri(), uri);
            assert_eq!(forwarded.method(), Method::PATCH);
            assert_eq!(forwarded.version(), Version::HTTP_2);
            assert_eq!(forwarded.headers().len(), 1);
            assert_eq!(forwarded.headers()["x-request-id"], "original");
            assert_eq!(forwarded.body().0.as_deref(), Some(b"request payload".as_slice()));
            assert_eq!(forwarded.extensions().get::<u64>(), Some(&42));
            assert_eq!(
                requests_rx.try_recv().unwrap_err(),
                tokio::sync::mpsc::error::TryRecvError::Empty
            );
        }
    }

    #[tokio::test]
    async fn readiness_wakes_waiters_and_call_uses_the_ready_instance() {
        let server = WsIoServer::builder().build().unwrap();
        let (ready_tx, ready_rx) = tokio::sync::mpsc::unbounded_channel();
        let (requests_tx, mut requests_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut service = server.layer().layer(TestService::new(ready_rx, requests_tx));

        for uri in ["/first", "/second"] {
            let (pending_tx, pending_rx) = tokio::sync::oneshot::channel();
            let readiness_task = tokio::task::spawn(async move {
                let mut pending_tx = Some(pending_tx);
                let result = poll_fn(|ctx| {
                    let result = service.poll_ready(ctx);
                    if result.is_pending()
                        && let Some(pending_tx) = pending_tx.take()
                    {
                        pending_tx.send(()).unwrap();
                    }

                    result
                })
                .await;

                (service, result)
            });

            timeout(TEST_TIMEOUT, pending_rx).await.unwrap().unwrap();
            ready_tx.send(Ok(())).unwrap();
            let (ready_service, result) = timeout(TEST_TIMEOUT, readiness_task).await.unwrap().unwrap();
            result.unwrap();
            service = ready_service;
            let request = Request::builder().uri(uri).body(TestBody::default()).unwrap();
            let response = timeout(TEST_TIMEOUT, service.call(request)).await.unwrap().unwrap();
            assert_eq!(response.status(), StatusCode::CREATED);
            assert_eq!(requests_rx.try_recv().unwrap().uri(), uri);
            assert_eq!(
                requests_rx.try_recv().unwrap_err(),
                tokio::sync::mpsc::error::TryRecvError::Empty
            );
        }
    }

    #[tokio::test]
    async fn standalone_service_dispatches_wsio_and_returns_not_found_for_other_paths() {
        let server = WsIoServer::builder().build().unwrap();
        let mut service = server.service();

        for (uri, expected_status) in [
            ("/ws.io?namespace=/test", StatusCode::METHOD_NOT_ALLOWED),
            ("/other", StatusCode::NOT_FOUND),
        ] {
            timeout(
                TEST_TIMEOUT,
                poll_fn(|ctx| TowerService::<Request<TestBody>>::poll_ready(&mut service, ctx)),
            )
            .await
            .unwrap()
            .unwrap();

            let request = Request::builder()
                .method(Method::POST)
                .uri(uri)
                .body(TestBody::default())
                .unwrap();

            let response = timeout(TEST_TIMEOUT, TowerService::call(&mut service, request))
                .await
                .unwrap()
                .unwrap();

            assert_eq!(response.status(), expected_status);
        }
    }
}
