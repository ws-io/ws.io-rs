use std::{
    sync::Arc,
    time::Duration,
};

use serde::{
    Serialize,
    de::DeserializeOwned,
};
#[cfg(any(
    feature = "tls-native",
    feature = "tls-rustls",
    feature = "tls-rustls-native",
    feature = "tls-rustls-webpki",
))]
pub use tokio_tungstenite::Connector;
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
            prepare_init_packet,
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

macro_rules! config_setters {
    ($($(#[$doc:meta])* $name:ident($value:ident: $ty:ty);)+) => {
        $(
            $(#[$doc])*
            pub fn $name(mut self, $value: $ty) -> Self {
                self.config.$name = $value;
                self
            }
        )+
    };
}

impl WsIoClientBuilder {
    pub(crate) fn new(url: &str) -> WsIoResult<Self> {
        let mut url = Url::parse(url).map_err(|err| WsIoError::InvalidConfig {
            message: "Invalid URL".to_owned(),
            source: Some(err.into()),
        })?;

        let tls_enabled = cfg!(any(
            feature = "tls-native",
            feature = "tls-rustls",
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
                tcp_user_timeout: Some(Duration::from_secs(30)),
                #[cfg(any(
                    feature = "tls-native",
                    feature = "tls-rustls",
                    feature = "tls-rustls-native",
                    feature = "tls-rustls-webpki",
                ))]
                tls_connector: None,
                websocket_config: default_websocket_config(),
            },
            connect_url: url,
        })
    }

    /// # Errors
    ///
    /// Rejects invalid queue or message limits and a write buffer too small for a maximum-size
    /// frame plus buffered data. `wss` rejects `Connector::Plain` and, with only `tls-rustls` enabled
    /// for TLS, requires a custom connector.
    pub fn build(self) -> WsIoResult<WsIoClient> {
        #[cfg(any(
            feature = "tls-native",
            feature = "tls-rustls",
            feature = "tls-rustls-native",
            feature = "tls-rustls-webpki",
        ))]
        if self.connect_url.scheme() == "wss" {
            match self.config.tls_connector {
                Some(Connector::Plain) => {
                    return Err(WsIoError::invalid_config("wss:// URLs cannot use Connector::Plain"));
                },
                None if cfg!(not(any(
                    feature = "tls-native",
                    feature = "tls-rustls-native",
                    feature = "tls-rustls-webpki",
                ))) =>
                {
                    return Err(WsIoError::invalid_config(
                        "The tls-rustls feature has no root certificates; set a connector with tls_connector",
                    ));
                },
                _ => {},
            }
        }

        validate_transport_config(
            &self.config.websocket_config,
            self.config.channel_capacity,
            self.config.max_outgoing_message_size,
            self.config.max_pending_event_bytes,
        )?;

        Ok(WsIoClient(WsIoClientRuntime::new(self.config, self.connect_url)))
    }

    config_setters! {
        channel_capacity(channel_capacity: usize);

        /// The WebSocket read and write tasks share this shutdown deadline.
        disconnect_timeout(duration: Duration);

        init_handler_timeout(duration: Duration);

        /// Expiry closes a connected WebSocket session still waiting for the server init packet.
        init_packet_timeout(duration: Duration);

        /// Each transformed packet occupies one WebSocket frame. The peer must accept frames up to
        /// this size, and large sends can grow the retained WebSocket write buffer.
        max_outgoing_message_size(max_outgoing_message_size: usize);

        /// Each session has its own budget, from 1 through `u32::MAX`. An event larger than the budget
        /// waits for earlier events and blocks later ones.
        max_pending_event_bytes(max_pending_event_bytes: usize);

        on_session_close_handler_timeout(duration: Duration);

        /// Must match the server namespace codec.
        packet_codec(packet_codec: WsIoPacketCodec);

        /// Must match the server namespace transformer.
        packet_transformer(packet_transformer: WsIoPacketTransformer);

        /// Heartbeats can be sent during the ws.io handshake. Set the interval below the server's
        /// connection idle timeout.
        ping_interval(duration: Duration);

        /// Starts after the client handles the server init packet, before queueing the response.
        ready_packet_timeout(duration: Duration);

        reconnect_delay(delay: Duration);

        websocket_config(websocket_config: WebSocketConfig);
    }

    /// Bounds each attempt's transport connection and HTTP upgrade. The ws.io handshake has
    /// separate deadlines.
    pub fn connect_timeout(mut self, duration: impl Into<Option<Duration>>) -> Self {
        self.config.connect_timeout = duration.into();
        self
    }

    /// Cleanup awaits this handler within [`Self::on_session_close_handler_timeout`] and continues
    /// after errors or unwinding panics.
    ///
    /// Use `tokio::spawn` to call [`WsIoClient::disconnect`] from this handler. Awaiting it directly
    /// stalls cleanup until the handler times out, and session-managed tasks are already cancelled.
    pub fn on_session_close<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoClientSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_session_close_handler = Some(Box::new(move |session| Box::pin(handler(session))));
        self
    }

    /// The read task calls the handler after the session becomes ready.
    /// [`TaskSpawner::spawn_task`](crate::core::traits::task::spawner::TaskSpawner::spawn_task)
    /// polls the returned future in the background.
    pub fn on_session_ready<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoClientSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_session_ready_handler = Some(Box::new(move |session| Box::pin(handler(session))));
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
    /// Tungstenite logs the full upgrade request, including query parameters and authorization
    /// headers, when the `tungstenite::handshake::client` log target is enabled at TRACE.
    pub fn request_modifier<M, Fut>(mut self, modifier: M) -> Self
    where
        M: Fn(Request<()>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<Request<()>>> + Send + 'static,
    {
        self.config.request_modifier = Some(Box::new(move |request| Box::pin(modifier(request))));
        self
    }

    /// Changes the upgrade path while preserving the namespace from the original URL.
    pub fn request_path(mut self, request_path: impl AsRef<str>) -> WsIoResult<Self> {
        self.connect_url.set_path(&resolve_path(request_path.as_ref())?);

        Ok(self)
    }

    /// Closes and reconnects a connection whose sent data stays unacknowledged this long, such as
    /// after the network drops, or whose peer keeps its receive window closed this long. Without it,
    /// Linux gives up only after about 15 minutes. [`Self::ping_interval`] sends the data that
    /// detects this on an idle connection. `None` keeps the system default.
    ///
    /// Linux only (`TCP_USER_TIMEOUT`); ignored elsewhere.
    pub fn tcp_user_timeout(mut self, duration: impl Into<Option<Duration>>) -> Self {
        self.config.tcp_user_timeout = duration.into();
        self
    }

    /// Replaces the TLS setup the enabled TLS feature would build for `wss://` URLs, e.g. to
    /// trust a private CA.
    #[cfg(any(
        feature = "tls-native",
        feature = "tls-rustls",
        feature = "tls-rustls-native",
        feature = "tls-rustls-webpki",
    ))]
    pub fn tls_connector(mut self, connector: Connector) -> Self {
        self.config.tls_connector = Some(connector);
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
        self.config.init_handler = Some(Box::new(move |session, bytes, config| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                let packet_codec = &config.packet_codec;
                let request = bytes.map(|bytes| packet_codec.decode_data(bytes)).transpose()?;
                let response = handler(session, request).await.map_err(|source| WsIoError::Handler {
                    handler: "init",
                    source: source.into(),
                })?;

                prepare_init_packet(
                    packet_codec,
                    &config.packet_transformer,
                    config.max_outgoing_message_size,
                    response.as_ref(),
                )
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
        for (url, request_path) in [
            ("", "/ws.io"),
            ("http://localhost/test", "/ws.io"),
            ("ws://localhost/世界", "/ws.io"),
            ("ws://localhost/test", "/a/../b"),
        ] {
            let result = WsIoClient::builder(url).and_then(|builder| builder.request_path(request_path));
            assert!(
                matches!(result, Err(WsIoError::InvalidConfig { .. })),
                "{url:?} {request_path:?}"
            );
        }
    }

    #[test]
    fn wss_requires_a_tls_backend_and_a_connector_for_bare_rustls() {
        let builder = WsIoClient::builder("wss://example.test/secure");
        if cfg!(any(
            feature = "tls-native",
            feature = "tls-rustls-native",
            feature = "tls-rustls-webpki"
        )) {
            let builder = builder.unwrap();
            assert_eq!(
                builder.connect_url.as_str(),
                "wss://example.test/ws.io?namespace=%2Fsecure"
            );

            builder.build().unwrap();
        } else if cfg!(feature = "tls-rustls") {
            assert!(matches!(builder.unwrap().build(), Err(WsIoError::InvalidConfig { .. })));
        } else {
            assert!(matches!(builder, Err(WsIoError::InvalidConfig { .. })));
        }

        // Tokio-tungstenite fails every wss:// connection attempt through a plain connector.
        #[cfg(any(
            feature = "tls-native",
            feature = "tls-rustls",
            feature = "tls-rustls-native",
            feature = "tls-rustls-webpki",
        ))]
        {
            let plain = |url| {
                WsIoClient::builder(url)
                    .unwrap()
                    .tls_connector(Connector::Plain)
                    .build()
            };

            assert!(matches!(
                plain("wss://example.test/secure"),
                Err(WsIoError::InvalidConfig { .. })
            ));

            plain("ws://example.test/insecure").unwrap();
        }
    }
}
