use std::{
    sync::Arc,
    time::Duration,
};

use serde::{
    Serialize,
    de::DeserializeOwned,
};
use tokio_tungstenite::tungstenite::{
    http::Request,
    protocol::WebSocketConfig,
};
use url::{
    Url,
    form_urlencoded,
};

use crate::{
    WsIoClient,
    config::WsIoClientConfig,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        packet::{
            codecs::WsIoPacketCodec,
            transformers::WsIoPacketTransformer,
        },
        transport::{
            DEFAULT_CHANNEL_CAPACITY,
            DEFAULT_MAX_OUTGOING_MESSAGE_SIZE,
            DEFAULT_MAX_PENDING_EVENT_BYTES,
            default_websocket_config,
            validate_transport_config,
        },
        utils::path::resolve_path,
    },
    runtime::WsIoClientRuntime,
    session::WsIoClientSession,
};

/// Setting a callback replaces the previous one of that kind.
#[derive(derive_more::Debug)]
#[must_use]
pub struct WsIoClientBuilder {
    config: WsIoClientConfig,
    #[debug("{:?}", connect_url.origin().ascii_serialization())]
    connect_url: Url,
}

impl WsIoClientBuilder {
    pub(crate) fn new(url: &str) -> WsIoResult<Self> {
        let mut url = Url::parse(url).map_err(|err| WsIoError::InvalidConfig {
            message: "Invalid URL".to_owned(),
            source: Some(err.into()),
        })?;

        let tls_enabled = cfg!(any(
            feature = "tls-native",
            feature = "tls-rustls-native",
            feature = "tls-rustls-webpki",
        ));

        match url.scheme() {
            "wss" if !tls_enabled => {
                return Err(WsIoError::invalid_config(
                    "TLS is required for wss:// URLs, but no TLS feature is enabled",
                ));
            },
            "ws" | "wss" => {},
            scheme => return Err(WsIoError::invalid_config(format!("Invalid URL scheme: {scheme}"))),
        }

        let namespace = resolve_path(url.path())?;
        let query = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(url.query_pairs().filter(|(key, _)| key != "namespace"))
            .append_pair("namespace", &namespace)
            .finish();

        url.set_query(Some(&query));
        url.set_path("ws.io");
        Ok(Self {
            config: WsIoClientConfig {
                channel_capacity: DEFAULT_CHANNEL_CAPACITY,
                connect_timeout: Some(Duration::from_secs(10)),
                disconnect_timeout: Duration::from_secs(5),
                init_handler: None,
                init_handler_timeout: Duration::from_secs(3),
                init_packet_timeout: Duration::from_secs(5),
                max_outgoing_message_size: DEFAULT_MAX_OUTGOING_MESSAGE_SIZE,
                max_pending_event_bytes: DEFAULT_MAX_PENDING_EVENT_BYTES,
                on_session_close_handler: None,
                on_session_close_handler_timeout: Duration::from_secs(2),
                on_session_ready_handler: None,
                packet_codec: WsIoPacketCodec::Msgpack,
                packet_transformer: WsIoPacketTransformer::default(),
                ping_interval: Duration::from_secs(25),
                ready_packet_timeout: Duration::from_secs(5),
                max_reconnect_delay: None,
                reconnect_delay: Duration::from_secs(1),
                request_modifier: None,
                websocket_config: default_websocket_config(),
            },
            connect_url: url,
        })
    }

    /// Validates the limits with [`validate_transport_config`].
    pub fn build(self) -> WsIoResult<WsIoClient> {
        validate_transport_config(
            &self.config.websocket_config,
            self.config.channel_capacity,
            self.config.max_outgoing_message_size,
            self.config.max_pending_event_bytes,
        )?;

        Ok(WsIoClient(WsIoClientRuntime::new(self.config, self.connect_url)))
    }

    pub fn channel_capacity(mut self, channel_capacity: usize) -> Self {
        self.config.channel_capacity = channel_capacity;
        self
    }

    /// Bounds each attempt's transport connection and HTTP upgrade. The ws.io handshake has
    /// separate deadlines.
    pub fn connect_timeout(mut self, duration: impl Into<Option<Duration>>) -> Self {
        self.config.connect_timeout = duration.into();
        self
    }

    /// The WebSocket read and write tasks share this shutdown deadline.
    pub fn disconnect_timeout(mut self, duration: Duration) -> Self {
        self.config.disconnect_timeout = duration;
        self
    }

    pub fn init_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.init_handler_timeout = duration;
        self
    }

    /// Expiry closes a connected WebSocket session still waiting for the server init packet.
    pub fn init_packet_timeout(mut self, duration: Duration) -> Self {
        self.config.init_packet_timeout = duration;
        self
    }

    /// The limit applies to encoded, transformed payloads before queueing. Each packet occupies one
    /// WebSocket frame, so the peer must accept frames of this size. Sending large packets can grow
    /// the connection's retained WebSocket write buffer.
    pub fn max_outgoing_message_size(mut self, max_outgoing_message_size: usize) -> Self {
        self.config.max_outgoing_message_size = max_outgoing_message_size;
        self
    }

    /// Each session has its own budget, from 1 through `u32::MAX`; an event larger than the budget
    /// waits for earlier events and blocks later ones.
    pub fn max_pending_event_bytes(mut self, max_pending_event_bytes: usize) -> Self {
        self.config.max_pending_event_bytes = max_pending_event_bytes;
        self
    }

    /// Cleanup awaits this handler within [`Self::on_session_close_handler_timeout`], then continues
    /// after errors or unwinding panics. Awaiting [`WsIoClient::disconnect`] here waits for this
    /// cleanup and stalls until the handler times out. Use `tokio::spawn` for that call because
    /// session-managed tasks have already been cancelled.
    pub fn on_session_close<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoClientSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_session_close_handler = Some(Box::new(move |session| Box::pin(handler(session))));
        self
    }

    pub fn on_session_close_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.on_session_close_handler_timeout = duration;
        self
    }

    /// Runs in a session-managed task, so session cancellation drops unfinished work and errors
    /// only produce logs with the `tracing` feature.
    pub fn on_session_ready<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoClientSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_session_ready_handler = Some(Box::new(move |session| Box::pin(handler(session))));
        self
    }

    /// Must match the server namespace codec.
    pub fn packet_codec(mut self, packet_codec: WsIoPacketCodec) -> Self {
        self.config.packet_codec = packet_codec;
        self
    }

    /// Must match the server namespace transformer.
    pub fn packet_transformer(mut self, packet_transformer: WsIoPacketTransformer) -> Self {
        self.config.packet_transformer = packet_transformer;
        self
    }

    /// Heartbeats can be sent during the ws.io handshake. Set the interval below the server's
    /// connection idle timeout.
    pub fn ping_interval(mut self, duration: Duration) -> Self {
        self.config.ping_interval = duration;
        self
    }

    /// Sets the maximum duration for waiting for the server ready packet.
    ///
    /// This starts after the client handles the server init packet, before its
    /// init response is queued for sending.
    pub fn ready_packet_timeout(mut self, duration: Duration) -> Self {
        self.config.ready_packet_timeout = duration;
        self
    }

    pub fn reconnect_delay(mut self, delay: Duration) -> Self {
        self.config.reconnect_delay = delay;
        self
    }

    /// With `delay` above [`Self::reconnect_delay`], retries use random delays between the base
    /// delay and an upper bound that doubles per consecutive failed attempt, capped by `delay`.
    /// The first failure and any session that reaches ready use the base delay.
    pub fn max_reconnect_delay(mut self, delay: Duration) -> Self {
        self.config.max_reconnect_delay = Some(delay);
        self
    }

    /// Runs before [`Self::connect_timeout`] starts. Errors and unwinding panics end the attempt and
    /// enter the reconnect loop. Disconnecting drops the in-flight modifier future.
    pub fn request_modifier<M, Fut>(mut self, modifier: M) -> Self
    where
        M: Fn(Request<()>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<Request<()>>> + Send + 'static,
    {
        self.config.request_modifier = Some(Box::new(move |request| Box::pin(modifier(request))));
        self
    }

    /// Sets the WebSocket HTTP request path; the namespace still comes from the original URL.
    /// Segments may contain only ASCII letters, digits, `-`, `_`, and `.`, excluding `.` and `..`;
    /// empty segments are dropped.
    pub fn request_path(mut self, request_path: impl AsRef<str>) -> WsIoResult<Self> {
        self.connect_url.set_path(&resolve_path(request_path.as_ref())?);

        Ok(self)
    }

    pub fn websocket_config(mut self, websocket_config: WebSocketConfig) -> Self {
        self.config.websocket_config = websocket_config;
        self
    }

    pub fn websocket_config_mut<F: FnOnce(&mut WebSocketConfig)>(mut self, f: F) -> Self {
        f(&mut self.config.websocket_config);
        self
    }

    /// Session setup fails if payload decoding, the handler, or response encoding fails.
    /// The read task awaits the handler within [`Self::init_handler_timeout`], which delays
    /// reading a peer Close frame. Local session cancellation drops the handler.
    pub fn with_init_handler<H, Fut, D, R>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoClientSession>, Option<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<Option<R>>> + Send + 'static,
        D: DeserializeOwned + Send + 'static,
        R: Serialize + Send + 'static,
    {
        let handler = Arc::new(handler);
        self.config.init_handler = Some(Box::new(move |session, bytes, packet_codec| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                handler(session, bytes.map(|bytes| packet_codec.decode_data(bytes)).transpose()?)
                    .await
                    .map_err(|source| WsIoError::Handler {
                        handler: "init",
                        source: source.into(),
                    })?
                    .map(|data| packet_codec.encode_data(&data))
                    .transpose()
            })
        }));

        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_and_client_debug_only_show_the_connection_origin() {
        let builder = WsIoClient::builder(
            "ws://test-user:test-password@example.test:8080/test-namespace?test-query=test-token#test-fragment",
        )
        .unwrap()
        .request_path("/test-request-path")
        .unwrap();

        let builder_debug = format!("{builder:?}");
        let client = builder.build().unwrap();

        for debug in [builder_debug, format!("{client:?}")] {
            assert!(debug.contains("ws://example.test:8080"));
            for component in [
                "test-user",
                "test-password",
                "test-namespace",
                "test-request-path",
                "test-query",
                "test-token",
                "test-fragment",
            ] {
                assert!(!debug.contains(component), "Debug exposed {component}");
            }
        }
    }

    #[test]
    fn builder_url_carries_normalized_namespace_and_request_path() {
        for (path, expected) in [("/", "/"), ("//a///b//", "/a/b")] {
            let builder = WsIoClient::builder(format!("ws://localhost{path}?namespace=ignored&token=a%26b")).unwrap();
            assert_eq!(builder.connect_url.path(), "/ws.io");
            let builder = builder.request_path("/transport/").unwrap();

            let query_value = |name: &str| {
                builder
                    .connect_url
                    .query_pairs()
                    .filter(|(key, _)| key == name)
                    .map(|(_, value)| value.into_owned())
                    .collect::<Vec<_>>()
            };

            assert_eq!(builder.connect_url.path(), "/transport");
            assert_eq!(query_value("namespace"), [expected], "{path:?}");
            assert_eq!(query_value("token"), ["a&b"]);
        }
    }

    #[test]
    fn builder_validates_url_scheme_namespace_and_request_path() {
        let tls_enabled = cfg!(any(
            feature = "tls-native",
            feature = "tls-rustls-native",
            feature = "tls-rustls-webpki",
        ));

        for (url, request_path, expected_valid) in [
            ("", "/ws.io", false),
            ("http://localhost/test", "/ws.io", false),
            ("wss://localhost/test", "/ws.io", tls_enabled),
            // `Url` percent-encodes this path, and percent-encodings are not valid namespaces.
            ("ws://localhost/世界", "/ws.io", false),
            ("ws://localhost/test", "/a/../b", false),
        ] {
            let result = WsIoClient::builder(url).and_then(|builder| builder.request_path(request_path));
            assert_eq!(result.is_ok(), expected_valid, "{url:?} {request_path:?}");
        }
    }
}
