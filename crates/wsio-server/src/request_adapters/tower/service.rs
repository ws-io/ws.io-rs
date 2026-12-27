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
        WsIoUpgradeFuture::route(request, &self.runtime, |request| self.inner.call(request))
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
    };

    use http::{
        Method,
        StatusCode,
        Version,
    };
    use tower_layer::Layer;

    use super::*;
    use crate::{
        WsIoServer,
        test_support::TEST_TIMEOUT,
    };

    struct TestService {
        ready_rx: tokio::sync::mpsc::UnboundedReceiver<anyhow::Result<(), &'static str>>,
        requests_tx: tokio::sync::mpsc::UnboundedSender<Request<String>>,
        ready: bool,
    }

    impl TowerService<Request<String>> for TestService {
        type Error = &'static str;
        type Future = Ready<anyhow::Result<Response<String>, Self::Error>>;
        type Response = Response<String>;

        fn poll_ready(&mut self, ctx: &mut Context<'_>) -> Poll<anyhow::Result<(), Self::Error>> {
            if self.ready {
                return Poll::Ready(Ok(()));
            }

            match self.ready_rx.poll_recv(ctx) {
                Poll::Ready(Some(result)) => {
                    self.ready = result.is_ok();
                    Poll::Ready(result)
                },
                Poll::Ready(None) => panic!("readiness control channel closed"),
                Poll::Pending => Poll::Pending,
            }
        }

        fn call(&mut self, request: Request<String>) -> Self::Future {
            assert!(
                mem::take(&mut self.ready),
                "call must use the instance that acquired readiness"
            );

            self.requests_tx.send(request).unwrap();
            ready(Ok(Response::builder()
                .status(StatusCode::CREATED)
                .header("x-inner", "response")
                .body("inner response".to_owned())
                .unwrap()))
        }
    }

    #[tokio::test]
    async fn request_paths_dispatch_or_forward_without_altering_requests() {
        let server = WsIoServer::builder().request_path("/socket").unwrap().build().unwrap();
        let (ready_tx, ready_rx) = tokio::sync::mpsc::unbounded_channel();
        let (requests_tx, mut requests_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut service = server.layer().layer(TestService {
            ready_rx,
            requests_tx,
            ready: false,
        });

        ready_tx.send(Ok(())).unwrap();
        tokio::time::timeout(TEST_TIMEOUT, poll_fn(|ctx| service.poll_ready(ctx)))
            .await
            .unwrap()
            .unwrap();

        let response = tokio::time::timeout(
            TEST_TIMEOUT,
            service.call(
                Request::builder()
                    .method(Method::POST)
                    .uri("/socket?namespace=/test")
                    .body(String::new())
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
            tokio::time::timeout(TEST_TIMEOUT, poll_fn(|ctx| service.poll_ready(ctx)))
                .await
                .unwrap()
                .unwrap();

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
}
