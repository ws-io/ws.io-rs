use std::mem;

use anyhow::Result;
use http::{
    HeaderName,
    HeaderValue,
    Method,
    Request,
    Response,
    StatusCode,
    Version,
    header::CONNECTION,
};
use hyper::upgrade::OnUpgrade;
use tokio_tungstenite::tungstenite::handshake::server::create_response;
use url::form_urlencoded;

use crate::runtime::WsIoServerRuntime;

#[inline]
fn check_header_token<ReqBody>(request: &Request<ReqBody>, name: HeaderName, expected_token: &str) -> bool {
    request.headers().get_all(name).iter().any(|value| {
        value.to_str().is_ok_and(|value| {
            value
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case(expected_token))
        })
    })
}

pub(super) fn dispatch_request<ReqBody, ResBody: Default, E: Send>(
    request: &mut Request<ReqBody>,
    runtime: &WsIoServerRuntime,
) -> Result<Response<ResBody>, E> {
    if request.method() != Method::GET {
        #[cfg(feature = "tracing")]
        tracing::trace!(
            method = %request.method(),
            path = request.uri().path(),
            "rejecting WebSocket request with unsupported method"
        );

        return respond(StatusCode::METHOD_NOT_ALLOWED);
    }

    // Traditional WebSocket upgrades use HTTP/1.1. HTTP/2 requires the
    // extended CONNECT protocol, which this server does not implement.
    if request.version() != Version::HTTP_11 {
        #[cfg(feature = "tracing")]
        tracing::trace!(
            path = request.uri().path(),
            version = ?request.version(),
            "rejecting WebSocket request with unsupported HTTP version"
        );

        return respond(StatusCode::BAD_REQUEST);
    }

    // Tungstenite reads one Connection value, while HTTP permits the token
    // across repeated fields. Validate all values before normalizing them.
    if !check_header_token(request, CONNECTION, "upgrade") {
        #[cfg(feature = "tracing")]
        tracing::trace!(
            path = request.uri().path(),
            "rejecting invalid WebSocket Connection header"
        );

        return respond(StatusCode::BAD_REQUEST);
    }

    // Preserve the original handshake metadata and headers, normalizing only
    // the Connection field already validated above.
    let mut handshake_request = Request::new(());
    *handshake_request.method_mut() = request.method().clone();
    *handshake_request.uri_mut() = request.uri().clone();
    *handshake_request.version_mut() = request.version();
    *handshake_request.headers_mut() = request.headers().clone();
    handshake_request
        .headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("Upgrade"));

    let Ok(response) = create_response(&handshake_request) else {
        #[cfg(feature = "tracing")]
        tracing::trace!(path = request.uri().path(), "rejecting invalid WebSocket handshake");
        return respond(StatusCode::BAD_REQUEST);
    };

    let Some((_, namespace_path)) = request
        .uri()
        .query()
        .and_then(|q| form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "namespace"))
    else {
        #[cfg(feature = "tracing")]
        tracing::trace!(
            path = request.uri().path(),
            "rejecting WebSocket request without namespace"
        );

        return respond(StatusCode::BAD_REQUEST);
    };

    let Some(namespace) = runtime.get_namespace(&namespace_path) else {
        #[cfg(feature = "tracing")]
        tracing::trace!(namespace = %namespace_path, "rejecting WebSocket request for unknown namespace");
        return respond(StatusCode::NOT_FOUND);
    };

    let Some(on_upgrade) = request.extensions_mut().remove::<OnUpgrade>() else {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = namespace.path(),
            "rejecting WebSocket request without upgrade extension"
        );
        return respond(StatusCode::INTERNAL_SERVER_ERROR);
    };

    namespace.handle_on_upgrade_request(
        mem::take(request.headers_mut()),
        on_upgrade,
        mem::take(request.uri_mut()),
    );

    #[cfg(feature = "tracing")]
    tracing::debug!(namespace = namespace.path(), "accepted WebSocket upgrade request");
    Ok(response.map(|()| ResBody::default()))
}

#[inline]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the adapter response must preserve the wrapped service error type"
)]
fn respond<ResBody: Default, E: Send>(status: StatusCode) -> Result<Response<ResBody>, E> {
    let mut response = Response::new(ResBody::default());
    *response.status_mut() = status;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use std::{
        convert::Infallible,
        sync::Arc,
        time::Duration,
    };

    use http::header::{
        SEC_WEBSOCKET_ACCEPT,
        SEC_WEBSOCKET_KEY,
        SEC_WEBSOCKET_VERSION,
        UPGRADE,
    };
    use hyper::{
        body::Incoming,
        server::conn::http1,
        service::service_fn,
    };
    use hyper_util::rt::TokioIo;
    use tokio::{
        io::AsyncWriteExt,
        time::timeout,
    };

    use super::*;
    use crate::{
        WsIoServer,
        request_adapters::service::EmptyBody,
        test_support::TEST_TIMEOUT,
    };

    fn new_request() -> Request<()> {
        Request::builder()
            .uri("/ws.io?namespace=/test")
            .header(CONNECTION, "Upgrade")
            .header(UPGRADE, "websocket")
            .header(SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
            .header(SEC_WEBSOCKET_VERSION, "13")
            .body(())
            .unwrap()
    }

    #[test]
    fn connection_tokens_match_whole_values_across_repeated_fields() {
        for (values, expected) in [
            (&[][..], false),
            (&["Upgrade"][..], true),
            (&["keep-alive", "close, \tUpGrAdE\t"][..], true),
            (&["UpGrAdE", "keep-alive"][..], true),
            (&["keep-alive, \tUPGRADE\t, close"][..], true),
            (&["keep-alive"][..], false),
            (&["x-upgrade, upgrade-extra"][..], false),
            (&["up grade"][..], false),
            (&[" ,\t, "][..], false),
        ] {
            let mut request = Request::new(());
            for value in values {
                request
                    .headers_mut()
                    .append(CONNECTION, HeaderValue::from_str(value).unwrap());
            }

            assert_eq!(
                check_header_token(&request, CONNECTION, "upgrade"),
                expected,
                "{values:?}"
            );
        }

        let mut request = Request::new(());
        request
            .headers_mut()
            .insert(CONNECTION, HeaderValue::from_bytes(b"\xff").unwrap());

        assert!(!check_header_token(&request, CONNECTION, "upgrade"));
    }

    #[test]
    fn rejected_requests_do_not_consume_upgrade_or_request_metadata() {
        let server = WsIoServer::builder().build().unwrap();
        server.new_namespace_builder("/test").register().unwrap();
        // No Tokio runtime: a rejected request must not spawn an upgrade task.
        for (name, configure, expected_status) in [
            (
                "method",
                (|request: &mut Request<()>| *request.method_mut() = Method::POST) as fn(&mut Request<()>),
                StatusCode::METHOD_NOT_ALLOWED,
            ),
            (
                "HTTP/1.0",
                |request| *request.version_mut() = Version::HTTP_10,
                StatusCode::BAD_REQUEST,
            ),
            (
                "HTTP/2",
                |request| *request.version_mut() = Version::HTTP_2,
                StatusCode::BAD_REQUEST,
            ),
            (
                "missing Connection",
                |request| {
                    request.headers_mut().remove(CONNECTION);
                },
                StatusCode::BAD_REQUEST,
            ),
            (
                "missing Upgrade",
                |request| {
                    request.headers_mut().remove(UPGRADE);
                },
                StatusCode::BAD_REQUEST,
            ),
            (
                "missing namespace",
                |request| *request.uri_mut() = "/ws.io?trace=1".parse().unwrap(),
                StatusCode::BAD_REQUEST,
            ),
            (
                "unknown namespace",
                |request| *request.uri_mut() = "/ws.io?namespace=/missing".parse().unwrap(),
                StatusCode::NOT_FOUND,
            ),
            (
                "invalid namespace",
                |request| *request.uri_mut() = "/ws.io?namespace=%2F..%2Ftest".parse().unwrap(),
                StatusCode::NOT_FOUND,
            ),
            (
                "missing upgrade extension",
                |request| {
                    request.extensions_mut().remove::<OnUpgrade>();
                },
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ] {
            let mut request = new_request();
            request.extensions_mut().insert(hyper::upgrade::on(Request::new(())));
            configure(&mut request);
            let headers = request.headers().clone();
            let uri = request.uri().clone();
            let method = request.method().clone();
            let version = request.version();
            let has_upgrade = request.extensions().get::<OnUpgrade>().is_some();
            let response = dispatch_request::<_, (), Infallible>(&mut request, &server.0).unwrap();

            assert_eq!(response.status(), expected_status, "{name}");
            assert_eq!(request.headers(), &headers, "{name}");
            assert_eq!(request.uri(), &uri, "{name}");
            assert_eq!(request.method(), &method, "{name}");
            assert_eq!(request.version(), version, "{name}");
            assert_eq!(request.extensions().get::<OnUpgrade>().is_some(), has_upgrade, "{name}");
        }

        assert_eq!(server.connection_count(), 0);
    }

    #[tokio::test]
    async fn handshake_normalization_preserves_headers_and_uri_for_connection() {
        let (metadata_tx, mut metadata_rx) = tokio::sync::mpsc::unbounded_channel();
        let server = WsIoServer::builder()
            .disconnect_timeout(Duration::ZERO)
            .build()
            .unwrap();

        server
            .new_namespace_builder("/test")
            .with_init_request(move |connection| {
                metadata_tx
                    .send((connection.headers().clone(), connection.request_uri().clone()))
                    .unwrap();

                async { Ok(None::<()>) }
            })
            .register()
            .unwrap();

        let (server_io, mut client_io) = tokio::io::duplex(4096);
        let runtime = Arc::clone(&server.0);
        let http_task = tokio::task::spawn(async move {
            http1::Builder::new()
                .serve_connection(
                    TokioIo::new(server_io),
                    service_fn(move |mut request: Request<Incoming>| {
                        let response = dispatch_request::<_, EmptyBody, Infallible>(&mut request, &runtime).unwrap();
                        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
                        assert_eq!(response.headers()[SEC_WEBSOCKET_ACCEPT], "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
                        async { Ok::<_, Infallible>(response) }
                    }),
                )
                .with_upgrades()
                .await
                .unwrap();
        });

        // Write raw HTTP: the normal WebSocket client may normalize repeated headers itself.
        timeout(
            TEST_TIMEOUT,
            client_io.write_all(
                concat!(
                    "GET /ws.io?trace=one%2Btwo&namespace=%2F%2Ftest%2F%2F&keep=1 HTTP/1.1\r\n",
                    "Host: localhost\r\n",
                    "Connection: keep-alive\r\n",
                    "Connection: close, UpGrAdE\r\n",
                    "Upgrade: websocket\r\n",
                    "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
                    "Sec-WebSocket-Version: 13\r\n",
                    "Origin: https://example.test\r\n",
                    "X-Trace-Id: first\r\n",
                    "X-Trace-Id: second\r\n\r\n",
                )
                .as_bytes(),
            ),
        )
        .await
        .unwrap()
        .unwrap();

        let (headers, uri) = timeout(TEST_TIMEOUT, metadata_rx.recv()).await.unwrap().unwrap();
        let mut expected_headers = new_request().into_parts().0.headers;
        expected_headers.insert("host", HeaderValue::from_static("localhost"));
        expected_headers.insert(CONNECTION, HeaderValue::from_static("keep-alive"));
        expected_headers.append(CONNECTION, HeaderValue::from_static("close, UpGrAdE"));
        expected_headers.insert("origin", HeaderValue::from_static("https://example.test"));
        expected_headers.append("x-trace-id", HeaderValue::from_static("first"));
        expected_headers.append("x-trace-id", HeaderValue::from_static("second"));
        assert_eq!(headers, expected_headers);
        assert_eq!(uri, "/ws.io?trace=one%2Btwo&namespace=%2F%2Ftest%2F%2F&keep=1");

        timeout(TEST_TIMEOUT, server.shutdown()).await.unwrap();
        drop(client_io);
        timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
        assert_eq!(server.connection_count(), 0);
    }
}
