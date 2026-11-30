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
use url::Url;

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

/// Registering a callback replaces the previous callback of that kind. A timeout drops
/// unfinished callback work without rolling back completed side effects.
///
/// `Duration` timeouts cannot be disabled; only [`Self::connect_timeout`] accepts `None`.
#[derive(Debug)]
#[must_use]
pub struct WsIoClientBuilder {
    config: WsIoClientConfig,
    connect_url: Url,
}

impl WsIoClientBuilder {
    pub(crate) fn new(mut url: Url) -> WsIoResult<Self> {
        if !matches!(url.scheme(), "ws" | "wss") {
            return Err(WsIoError::invalid_config(format!(
                "Invalid URL scheme: {}",
                url.scheme()
            )));
        }

        let query_pairs = url
            .query_pairs()
            .filter(|(key, _)| key != "namespace")
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();

        let namespace = resolve_path(url.path())?;
        url.query_pairs_mut()
            .clear()
            .extend_pairs(query_pairs)
            .append_pair("namespace", &namespace);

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

    /// # Errors
    ///
    /// Returns the [`validate_transport_config`] error for the transport settings.
    pub fn build(self) -> WsIoResult<WsIoClient> {
        validate_transport_config(
            &self.config.websocket_config,
            self.config.channel_capacity,
            self.config.max_outgoing_message_size,
            self.config.max_pending_event_bytes,
        )?;

        Ok(WsIoClient(WsIoClientRuntime::new(self.config, self.connect_url)))
    }

    /// Sets the message capacity of each internal channel.
    ///
    /// Must be between 1 and [`tokio::sync::Semaphore::MAX_PERMITS`].
    /// This limits message count, not bytes, and is independent of WebSocket buffer sizes.
    pub fn channel_capacity(mut self, channel_capacity: usize) -> Self {
        self.config.channel_capacity = channel_capacity;
        self
    }

    /// Sets the maximum duration for a WebSocket connection attempt.
    ///
    /// This covers the transport connection and HTTP upgrade, not ws.io protocol
    /// initialization.
    pub fn connect_timeout(mut self, duration: impl Into<Option<Duration>>) -> Self {
        self.config.connect_timeout = duration.into();
        self
    }

    /// Sets the maximum duration for graceful WebSocket shutdown.
    ///
    /// If the read/write tasks do not finish within this duration, they are
    /// aborted.
    pub fn disconnect_timeout(mut self, duration: Duration) -> Self {
        self.config.disconnect_timeout = duration;
        self
    }

    /// Sets the maximum duration for the [`Self::with_init_handler`] handler.
    pub fn init_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.init_handler_timeout = duration;
        self
    }

    /// Sets the maximum duration for waiting for the server init packet.
    ///
    /// This starts after the WebSocket connection is established. If the packet
    /// is not received in time, the session closes and the runtime may reconnect
    /// after [`Self::reconnect_delay`] (see [`Self::max_reconnect_delay`]).
    pub fn init_packet_timeout(mut self, duration: Duration) -> Self {
        self.config.init_packet_timeout = duration;
        self
    }

    /// Sets the maximum outgoing Binary payload size after packet transformation, excluding frame headers.
    ///
    /// Zero is rejected. The limit applies after codec encoding
    /// and transformation, before queueing. The write buffer must fit this limit
    /// plus its configured write threshold and [`OUTGOING_FRAME_OVERHEAD`](crate::core::transport::OUTGOING_FRAME_OVERHEAD) bytes.
    /// Messages are not fragmented; the peer must accept a frame of this size.
    /// Large messages can leave a large retained write buffer on the connection.
    pub fn max_outgoing_message_size(mut self, max_outgoing_message_size: usize) -> Self {
        self.config.max_outgoing_message_size = max_outgoing_message_size;
        self
    }

    /// Sets the per-session byte budget of received events awaiting dispatch; see
    /// [`PendingEventBudget`](crate::core::transport::PendingEventBudget).
    ///
    /// Must be between 1 and `u32::MAX`.
    pub fn max_pending_event_bytes(mut self, max_pending_event_bytes: usize) -> Self {
        self.config.max_pending_event_bytes = max_pending_event_bytes;
        self
    }

    /// Registers a handler that runs once when a client session closes.
    ///
    /// Session cleanup awaits it within [`Self::on_session_close_handler_timeout`];
    /// returned errors are ignored.
    pub fn on_session_close<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoClientSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_session_close_handler = Some(Box::new(move |session| Box::pin(handler(session))));
        self
    }

    /// Sets the maximum duration for the session-close handler.
    pub fn on_session_close_handler_timeout(mut self, duration: Duration) -> Self {
        self.config.on_session_close_handler_timeout = duration;
        self
    }

    /// Registers a handler that runs once in a background task after a client session becomes ready.
    ///
    /// Session cancellation drops unfinished work. Returned errors do not fail the session.
    pub fn on_session_ready<H, Fut>(mut self, handler: H) -> Self
    where
        H: Fn(Arc<WsIoClientSession>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.config.on_session_ready_handler = Some(Box::new(move |session| Box::pin(handler(session))));
        self
    }

    /// Sets the packet codec for ws.io protocol packets.
    ///
    /// The codec must match the server namespace codec.
    pub fn packet_codec(mut self, packet_codec: WsIoPacketCodec) -> Self {
        self.config.packet_codec = packet_codec;
        self
    }

    /// Sets the packet transformer for all client protocol packets.
    pub fn packet_transformer(mut self, packet_transformer: WsIoPacketTransformer) -> Self {
        self.config.packet_transformer = packet_transformer;
        self
    }

    /// Sets the interval between client heartbeat frames.
    ///
    /// After session initialization starts, the client periodically sends a
    /// one-byte binary WebSocket frame. The server treats these frames as
    /// heartbeats: they are skipped before packet decoding but keep the server's
    /// connection idle timeout (90 seconds by default) from expiring, so keep
    /// this interval well below it.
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

    /// Sets the delay before reconnecting.
    ///
    /// The delay applies after a connection attempt or session ends while the
    /// client runtime is still running.
    pub fn reconnect_delay(mut self, delay: Duration) -> Self {
        self.config.reconnect_delay = delay;
        self
    }

    /// Enables reconnect backoff up to `delay`.
    ///
    /// After `n` consecutive attempts that end without a ready session, the delay is picked at random
    /// between [`Self::reconnect_delay`] and `reconnect_delay × 2^(n-1)`, capped at `delay`, so the
    /// first reconnect still waits only `reconnect_delay` and peers retrying together spread out.
    /// A session that becomes ready resets the count. Unset, or not above `reconnect_delay`, every
    /// reconnect waits exactly `reconnect_delay`.
    pub fn max_reconnect_delay(mut self, delay: Duration) -> Self {
        self.config.max_reconnect_delay = Some(delay);
        self
    }

    /// Registers an async modifier for the WebSocket HTTP request.
    ///
    /// The modifier runs once per connection attempt, before the
    /// [`Self::connect_timeout`] starts. An error ends the attempt and the runtime
    /// retries after [`Self::reconnect_delay`] (see [`Self::max_reconnect_delay`]). Disconnecting drops an in-flight
    /// modifier future without undoing completed side effects.
    pub fn request_modifier<M, Fut>(mut self, modifier: M) -> Self
    where
        M: Fn(Request<()>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<Request<()>>> + Send + 'static,
    {
        self.config.request_modifier = Some(Box::new(move |request| Box::pin(modifier(request))));
        self
    }

    /// Sets the WebSocket HTTP request path, normalized with [`resolve_path`].
    ///
    /// This does not change the namespace derived from the input URL.
    ///
    /// # Errors
    ///
    /// Returns the [`resolve_path`] error for an invalid path.
    pub fn request_path(mut self, request_path: impl AsRef<str>) -> WsIoResult<Self> {
        self.connect_url.set_path(&resolve_path(request_path.as_ref())?);

        Ok(self)
    }

    /// Replaces the full Tungstenite WebSocket configuration.
    ///
    /// The configuration controls transport limits and buffer sizes independently
    /// of [`Self::channel_capacity`].
    pub fn websocket_config(mut self, websocket_config: WebSocketConfig) -> Self {
        self.config.websocket_config = websocket_config;
        self
    }

    /// Mutates the current Tungstenite WebSocket configuration in place.
    pub fn websocket_config_mut<F: FnOnce(&mut WebSocketConfig)>(mut self, f: F) -> Self {
        f(&mut self.config.websocket_config);
        self
    }

    /// Registers the client-side init handler.
    ///
    /// The handler receives the server init payload decoded as `D` and returns the
    /// init response payload; `None` means no payload on either side. It is awaited
    /// within [`Self::init_handler_timeout`]. Payload decoding, handler, or response
    /// encoding errors fail session setup.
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
    fn builder_url_carries_normalized_namespace_and_request_path() {
        for (path, expected) in [("/", "/"), ("//a///b//", "/a/b")] {
            let builder = WsIoClient::builder(format!("ws://localhost{path}?namespace=ignored&token=a%26b"))
                .unwrap()
                .request_path("/transport/")
                .unwrap();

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
    fn builder_rejects_invalid_scheme_namespace_or_request_path() {
        for (url, request_path) in [
            ("http://localhost/test", "/ws.io"),
            // `Url` percent-encodes this path, and percent-encodings are not valid namespaces.
            ("ws://localhost/世界", "/ws.io"),
            ("ws://localhost/test", "/a/../b"),
        ] {
            assert!(
                WsIoClient::builder(url)
                    .and_then(|builder| builder.request_path(request_path))
                    .is_err(),
                "{url:?} {request_path:?}"
            );
        }
    }
}
