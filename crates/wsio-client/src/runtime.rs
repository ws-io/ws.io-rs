use std::{
    hash::{
        BuildHasher,
        RandomState,
    },
    sync::{
        Arc,
        OnceLock,
    },
    time::Duration,
};

use arc_swap::{
    ArcSwap,
    ArcSwapOption,
};
use futures_util::StreamExt;
use serde::Serialize;
use tokio::{
    select,
    sync::Notify,
};
use tokio_tungstenite::tungstenite::{
    Message,
    client::IntoClientRequest,
};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::{
    config::WsIoClientConfig,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        event::{
            registry::WsIoEventRegistry,
            validate_event_name,
        },
        packet::WsIoPacket,
        traits::task::spawner::TaskSpawner,
        transport::{
            encode_event_to_message,
            encode_packet_to_message,
            shutdown_websocket_stream_tasks,
            write_websocket_messages,
        },
        utils::{
            call_catching_unwind,
            lifecycle::WsIoLifecycleCompletionSlot,
        },
    },
    session::WsIoClientSession,
};

#[derive(Debug)]
struct LifecycleTasks {
    connection_loop: tokio::task::JoinHandle<()>,
    send_event_message: tokio::task::JoinHandle<()>,
}

#[derive(Debug, Default)]
pub(crate) struct WsIoClientRun {
    cancel_token: CancellationToken,
    disconnect_completion: OnceLock<CancellationToken>,
}

impl WsIoClientRun {
    pub(crate) fn request_disconnect(self: &Arc<Self>, runtime: &Arc<WsIoClientRuntime>) -> &CancellationToken {
        self.disconnect_completion.get_or_init(|| {
            let completed = CancellationToken::new();
            let on_exit = completed.clone().drop_guard();
            let run = Arc::clone(self);
            let runtime = Arc::clone(runtime);
            tokio::task::spawn(async move {
                let _on_exit = on_exit;
                runtime.disconnect_inner(&run).await;
            });

            completed
        })
    }
}

#[derive(derive_more::Debug)]
pub(crate) struct WsIoClientRuntime {
    pub(crate) current_run: ArcSwap<WsIoClientRun>,
    pub(crate) config: WsIoClientConfig,
    #[debug("{:?}", connect_url.origin().ascii_serialization())]
    connect_url: Url,
    connect_completion: Arc<WsIoLifecycleCompletionSlot>,
    pub(crate) event_registry: WsIoEventRegistry<WsIoClientSession>,
    lifecycle_lock: tokio::sync::Mutex<Option<LifecycleTasks>>,
    send_event_message_tx: ArcSwapOption<tokio::sync::mpsc::Sender<Message>>,
    // The session holds this runtime, so formatting it here would recurse.
    #[debug("{:?}", session.load().as_ref().map(|_| "<session>"))]
    session: ArcSwapOption<WsIoClientSession>,
    pub(crate) session_ready: Notify,
}

impl TaskSpawner for WsIoClientRuntime {
    #[inline]
    fn cancel_token(&self) -> CancellationToken {
        self.current_run.load().cancel_token.clone()
    }
}

impl WsIoClientRuntime {
    pub(crate) fn new(config: WsIoClientConfig, connect_url: Url) -> Arc<Self> {
        Arc::new(Self {
            current_run: ArcSwap::from_pointee(WsIoClientRun::default()),
            config,
            connect_url,
            connect_completion: Arc::new(WsIoLifecycleCompletionSlot::default()),
            event_registry: WsIoEventRegistry::new(),
            lifecycle_lock: tokio::sync::Mutex::new(None),
            send_event_message_tx: ArcSwapOption::new(None),
            session: ArcSwapOption::new(None),
            session_ready: Notify::new(),
        })
    }

    async fn connect_inner(self: &Arc<Self>) {
        let mut lifecycle_tasks = self.lifecycle_lock.lock().await;

        if lifecycle_tasks.is_some() {
            #[cfg(feature = "tracing")]
            tracing::trace!("connect request ignored because client is already running");
            return;
        }

        #[cfg(feature = "tracing")]
        tracing::info!("starting client runtime");

        let run = Arc::new(WsIoClientRun::default());
        self.current_run.store(Arc::clone(&run));

        let (tx, rx) = tokio::sync::mpsc::channel(self.config.channel_capacity);
        let send_event_message = tokio::task::spawn(Arc::clone(self).forward_events(rx));
        self.send_event_message_tx.store(Some(Arc::new(tx)));

        // Publish the queue before starting connections and their ready callbacks.
        *lifecycle_tasks = Some(LifecycleTasks {
            connection_loop: tokio::task::spawn(Arc::clone(self).connection_loop(run)),
            send_event_message,
        });
    }

    async fn forward_events(self: Arc<Self>, mut messages: tokio::sync::mpsc::Receiver<Message>) {
        while let Some(message) = messages.recv().await {
            #[cfg(feature = "tracing")]
            tracing::trace!("dequeued client event message for delivery");
            loop {
                if let Some(session) = self.session.load_full()
                    && let Some(permit) = session.reserve_event_slot().await
                {
                    permit.send(message);
                    break;
                }

                self.session_ready.notified().await;
            }
        }
    }

    async fn connection_loop(self: Arc<Self>, run: Arc<WsIoClientRun>) {
        let mut failures = 0_u32;
        while !run.cancel_token.is_cancelled() {
            let reached_ready = self
                .run_connection(&run)
                .await
                .inspect_err(|_err| {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(
                        error = _err as &(dyn std::error::Error + 'static),
                        "client connection attempt failed"
                    );
                })
                .unwrap_or(false);

            failures = if reached_ready { 0 } else { failures.saturating_add(1) };

            let delay = reconnect_delay(self.config.reconnect_delay, self.config.max_reconnect_delay, failures);

            #[cfg(feature = "tracing")]
            tracing::trace!(
                reconnect_delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                failures,
                "waiting before reconnect"
            );

            select! {
                biased;
                () = run.cancel_token.cancelled() => break,
                () = tokio::time::sleep(delay) => {},
            }
        }
    }

    async fn disconnect_inner(&self, run: &Arc<WsIoClientRun>) {
        let mut lifecycle_tasks = self.lifecycle_lock.lock().await;

        if !Arc::ptr_eq(run, &self.current_run.load()) {
            #[cfg(feature = "tracing")]
            tracing::trace!("disconnect request ignored because its client run already stopped");
            return;
        }

        let Some(tasks) = lifecycle_tasks.take() else {
            #[cfg(feature = "tracing")]
            tracing::trace!("disconnect request ignored because client is already stopped");
            return;
        };

        #[cfg(feature = "tracing")]
        tracing::debug!("stopping client runtime");

        self.send_event_message_tx.store(None);

        run.cancel_token.cancel();

        // Keep the lifecycle lock until the old event queue closes for pending emitters.
        tasks.send_event_message.abort();
        let _ = tasks.send_event_message.await;
        let _ = tasks.connection_loop.await;

        #[cfg(feature = "tracing")]
        tracing::info!("client runtime stopped");
    }

    async fn run_connection(self: &Arc<Self>, run: &Arc<WsIoClientRun>) -> WsIoResult<bool> {
        let cancel_token = &run.cancel_token;

        #[cfg(feature = "tracing")]
        tracing::debug!(
            scheme = self.connect_url.scheme(),
            host = self.connect_url.host_str(),
            port = self.connect_url.port(),
            path = self.connect_url.path(),
            connect_timeout_ms = self
                .config
                .connect_timeout
                .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)),
            "starting WebSocket connection"
        );

        let mut request = self.connect_url.as_str().into_client_request()?;
        if let Some(modifier) = &self.config.request_modifier {
            #[cfg(feature = "tracing")]
            tracing::trace!("applying WebSocket request modifier");
            let result = select! {
                biased;
                () = cancel_token.cancelled() => return Ok(false),
                result = call_catching_unwind(|| modifier(request)) => result,
            };

            let Ok(result) = result else {
                #[cfg(feature = "tracing")]
                tracing::error!("WebSocket request modifier panicked");
                return Ok(false);
            };

            request = result.map_err(|source| WsIoError::Handler {
                handler: "request modifier",
                source: source.into(),
            })?;
        }

        #[cfg(not(any(
            feature = "tls-native",
            feature = "tls-rustls",
            feature = "tls-rustls-native",
            feature = "tls-rustls-webpki",
        )))]
        let websocket_handshake =
            tokio_tungstenite::connect_async_with_config(request, Some(self.config.websocket_config), false);

        #[cfg(any(
            feature = "tls-native",
            feature = "tls-rustls",
            feature = "tls-rustls-native",
            feature = "tls-rustls-webpki",
        ))]
        let websocket_handshake = tokio_tungstenite::connect_async_tls_with_config(
            request,
            Some(self.config.websocket_config),
            false,
            self.config.tls_connector.clone(),
        );

        let connection_attempt = async {
            let result = match self.config.connect_timeout {
                Some(duration) => {
                    tokio::time::timeout(duration, websocket_handshake)
                        .await
                        .map_err(|_| WsIoError::Timeout {
                            operation: "WebSocket connection",
                            timeout: duration,
                        })?
                },
                None => websocket_handshake.await,
            };

            result.map_err(WsIoError::from)
        };

        let (ws_stream, _) = select! {
            biased;
            () = cancel_token.cancelled() => return Ok(false),
            // Boxed so its handshake state is freed here instead of staying in this future until the connection ends.
            result = Box::pin(connection_attempt) => result?,
        };

        #[cfg(target_os = "linux")]
        socket2::SockRef::from(ws_stream.get_ref().get_ref())
            .set_tcp_user_timeout(self.config.tcp_user_timeout)
            .map_err(tokio_tungstenite::tungstenite::Error::Io)?;

        #[cfg(feature = "tracing")]
        tracing::debug!("WebSocket connection established");

        let (session, message_rx) = WsIoClientSession::new(Arc::clone(self), Arc::clone(run));
        session.start_init_timeout();

        // Publish the session before transport tasks can signal readiness.
        self.session.store(Some(Arc::clone(&session)));

        let (ws_stream_writer, mut ws_stream_reader) = ws_stream.split();
        let session_clone = Arc::clone(&session);
        // Created before spawning so the guard fires even if the task panics or never starts.
        let cancel_on_read_exit = session.cancel_token().drop_guard();
        let read_ws_stream_task = tokio::task::spawn(async move {
            let mut event_queue = None;
            let _cancel_on_read_exit = cancel_on_read_exit;
            while let Some(message) = ws_stream_reader.next().await {
                let result = match message {
                    Ok(Message::Binary(bytes)) => session_clone.handle_incoming_packet(bytes, &mut event_queue).await,
                    Ok(Message::Text(_)) => Err(WsIoError::Protocol("Received text message".to_owned())),
                    Ok(Message::Close(_)) => {
                        session_clone.close();
                        #[cfg(feature = "tracing")]
                        tracing::debug!("WebSocket read task received close frame");
                        // Keep reading so tungstenite can flush its Close reply.
                        continue;
                    },
                    Err(_err) => {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(error = %_err, "WebSocket read task failed");
                        break;
                    },
                    _ => continue,
                };

                if let Err(_err) = result {
                    // Packets still in flight when the session closes are expected to fail.
                    #[cfg(feature = "tracing")]
                    if !session_clone.cancel_token().is_cancelled() {
                        tracing::warn!(
                            error = &_err as &(dyn std::error::Error + 'static),
                            "failed to handle server packet; closing session"
                        );
                    }

                    break;
                }
            }
        });

        let write_ws_stream_task = tokio::task::spawn(write_websocket_messages(
            message_rx,
            ws_stream_writer,
            session.cancel_token(),
        ));

        let session_cancel_token = session.cancel_token();
        select! {
            biased;
            () = cancel_token.cancelled() => {},
            () = session_cancel_token.cancelled() => {},
            () = session.send_heartbeats() => {},
        }

        session.close();
        shutdown_websocket_stream_tasks(
            read_ws_stream_task,
            write_ws_stream_task,
            self.config.disconnect_timeout,
        )
        .await;

        self.session.store(None);
        session.cleanup().await;

        #[cfg(feature = "tracing")]
        tracing::debug!("client connection stopped");
        Ok(session.reached_ready())
    }

    pub(crate) async fn connect(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        self.connect_completion
            .wait_or_spawn(async move || runtime.connect_inner().await)
            .await;
    }

    pub(crate) async fn disconnect(self: &Arc<Self>) {
        let run = self.current_run.load_full();
        run.request_disconnect(self).cancelled().await;
    }

    pub(crate) async fn emit<D: Serialize>(&self, event: &str, data: Option<&D>) -> WsIoResult<()> {
        validate_event_name(event)?;
        let send_event_message_tx = self
            .send_event_message_tx
            .load_full()
            .ok_or_else(|| WsIoError::InvalidState {
                action: "emit",
                state: "not running".to_owned(),
            })?;

        let disconnected = || WsIoError::InvalidState {
            action: "emit",
            state: "disconnected".to_owned(),
        };

        select! {
            biased;
            () = send_event_message_tx.closed() => return Err(disconnected()),
            result = async {
                let message = encode_event_to_message(
                    &self.config.packet_codec,
                    &self.config.packet_transformer,
                    self.config.max_outgoing_message_size,
                    event,
                    data,
                ).await?;

                send_event_message_tx.send(message).await.map_err(|_| disconnected())
            } => result?,
        }

        #[cfg(feature = "tracing")]
        tracing::trace!(event, has_data = data.is_some(), "queued client event message");
        Ok(())
    }

    #[inline]
    pub(crate) async fn encode_packet_to_message(&self, packet: &WsIoPacket) -> WsIoResult<Message> {
        encode_packet_to_message(
            &self.config.packet_codec,
            &self.config.packet_transformer,
            self.config.max_outgoing_message_size,
            packet,
        )
        .await
    }

    #[inline]
    pub(crate) fn is_session_ready(&self) -> bool {
        self.session.load().as_ref().is_some_and(|session| session.is_ready())
    }

    #[inline]
    pub(crate) fn ready_session(&self) -> Option<Arc<WsIoClientSession>> {
        self.session.load_full().filter(|session| session.is_ready())
    }
}

fn reconnect_delay(base: Duration, max: Option<Duration>, failures: u32) -> Duration {
    let Some(max) = max.filter(|max| *max > base) else {
        return base;
    };

    let multiplier = 1_u32.checked_shl(failures.saturating_sub(1)).unwrap_or(u32::MAX);
    let upper = base.saturating_mul(multiplier).min(max);
    let spread = u64::try_from(upper.saturating_sub(base).as_nanos()).unwrap_or(u64::MAX);
    if spread == 0 {
        return base;
    }

    // Only spreads retries out; `RandomState` keys are random per process and per instance.
    let random = RandomState::new().hash_one(failures);
    base + Duration::from_nanos(random % spread.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        sync::atomic::{
            AtomicUsize,
            Ordering,
        },
        time::Duration,
    };

    use anyhow::bail;
    use async_trait::async_trait;
    use bytes::Bytes;
    use futures_util::{
        SinkExt,
        poll,
    };
    use tokio::{
        io::AsyncReadExt,
        net::{
            TcpListener,
            TcpStream,
        },
    };
    use tokio_tungstenite::WebSocketStream;

    use super::*;
    use crate::{
        WsIoClient,
        builder::WsIoClientBuilder,
        core::packet::{
            WsIoPacketType,
            codecs::WsIoPacketCodec,
            transformers::{
                WsIoPacketTransformer,
                custom::WsIoPacketCustomTransformer,
            },
        },
        test_support::TEST_TIMEOUT,
    };

    struct StalledEventTransformer {
        started_tx: tokio::sync::mpsc::UnboundedSender<tokio::sync::mpsc::UnboundedReceiver<()>>,
    }

    #[async_trait]
    impl WsIoPacketCustomTransformer for StalledEventTransformer {
        async fn decode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
            Ok(Bytes::copy_from_slice(bytes))
        }

        async fn encode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
            if matches!(
                WsIoPacketCodec::Msgpack.decode(&Bytes::copy_from_slice(bytes))?.r#type,
                WsIoPacketType::Event
            ) {
                let (alive_tx, alive_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
                self.started_tx.send(alive_rx).unwrap();
                let _alive = alive_tx;
                pending::<()>().await;
            }

            Ok(Bytes::copy_from_slice(bytes))
        }
    }

    #[test]
    fn reconnect_delay_backs_off_within_bounds() {
        let base = Duration::from_millis(125);
        for (max, failures, lower, upper) in [
            (None, 9, base, base),
            (Some(base), 9, base, base),
            (Some(Duration::from_millis(100)), 9, base, base),
            (Some(Duration::from_secs(5)), 0, base, base),
            (Some(Duration::from_secs(5)), 1, base, base),
            (Some(Duration::from_secs(5)), 2, base, base * 2),
            (Some(Duration::from_secs(5)), 4, base, base * 8),
            (Some(Duration::from_secs(5)), 40, base, Duration::from_secs(5)),
            (Some(Duration::MAX), u32::MAX, base, Duration::MAX),
        ] {
            for _ in 0..32 {
                let delay = reconnect_delay(base, max, failures);
                assert!((lower..=upper).contains(&delay), "{max:?} {failures}: {delay:?}");
            }
        }
    }

    fn new_client(configure: impl FnOnce(WsIoClientBuilder) -> WsIoClientBuilder) -> WsIoClient {
        let builder = WsIoClient::builder("ws://localhost/test")
            .unwrap()
            .channel_capacity(1)
            .disconnect_timeout(Duration::ZERO)
            .packet_codec(WsIoPacketCodec::Msgpack)
            .reconnect_delay(Duration::ZERO)
            .request_modifier(|_| pending());

        configure(builder).build().unwrap()
    }

    async fn accept(listener: &TcpListener) -> WebSocketStream<TcpStream> {
        let (stream, _) = tokio::time::timeout(TEST_TIMEOUT, listener.accept())
            .await
            .unwrap()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, tokio_tungstenite::accept_async(stream))
            .await
            .unwrap()
            .unwrap()
    }

    async fn send_packet(server: &mut WebSocketStream<TcpStream>, client: &WsIoClient, packet: &WsIoPacket) {
        let message = client.0.encode_packet_to_message(packet).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, server.send(message))
            .await
            .unwrap()
            .unwrap();
    }

    async fn recv_packet(server: &mut WebSocketStream<TcpStream>, client: &WsIoClient) -> WsIoPacket {
        let message = tokio::time::timeout(TEST_TIMEOUT, server.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        let Message::Binary(bytes) = message else {
            panic!("expected a binary packet, got {message:?}")
        };

        let config = &client.0.config;
        let bytes = config.packet_transformer.decode(bytes).await.unwrap();
        config.packet_codec.decode(&bytes).unwrap()
    }

    #[tokio::test]
    async fn request_modifier_panics_are_retried() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let attempts = AtomicUsize::new(0);
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .reconnect_delay(Duration::ZERO)
            .request_modifier(move |request| {
                let attempt = attempts.fetch_add(1, Ordering::Relaxed);
                assert_ne!(attempt, 0, "panic while creating the modifier future");
                async move {
                    assert_ne!(attempt, 1, "panic while polling the modifier future");
                    Ok(request)
                }
            })
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        drop(accept(&listener).await);
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    #[tokio::test]
    async fn disconnect_drops_a_running_request_modifier() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let client = new_client(|builder| {
            builder.request_modifier(move |_| {
                let started_tx = started_tx.clone();
                async move {
                    let (_alive, dropped) = tokio::sync::oneshot::channel::<()>();
                    started_tx.send(dropped).unwrap();
                    pending().await
                }
            })
        });

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let dropped = tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        assert!(tokio::time::timeout(TEST_TIMEOUT, dropped).await.unwrap().is_err());
    }

    #[tokio::test]
    async fn disconnect_closes_the_socket_during_an_unbounded_upgrade() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .connect_timeout(None)
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let (mut socket, _) = tokio::time::timeout(TEST_TIMEOUT, listener.accept())
            .await
            .unwrap()
            .unwrap();

        let mut request_start = [0];
        tokio::time::timeout(TEST_TIMEOUT, socket.read_exact(&mut request_start))
            .await
            .unwrap()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, socket.read_to_end(&mut Vec::new()))
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn event_queued_without_a_session_is_delivered_after_reconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .reconnect_delay(Duration::ZERO)
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        std::assert_matches!(client.emit::<()>("", None).await, Err(WsIoError::EmptyEventName));
        tokio::time::timeout(TEST_TIMEOUT, client.emit("queued", Some(&7_u8)))
            .await
            .unwrap()
            .unwrap();

        // The first connection ends before the handshake, so the event must wait for the next session.
        drop(accept(&listener).await);
        let mut server = accept(&listener).await;
        send_packet(&mut server, &client, &WsIoPacket::new_init(None)).await;
        std::assert_matches!(recv_packet(&mut server, &client).await.r#type, WsIoPacketType::Init);
        send_packet(&mut server, &client, &WsIoPacket::new_ready()).await;
        let packet = recv_packet(&mut server, &client).await;
        std::assert_matches!(packet.r#type, WsIoPacketType::Event);
        assert_eq!(packet.key.as_deref(), Some("queued"));
        assert_eq!(
            client
                .0
                .config
                .packet_codec
                .decode_data::<u8>(&packet.data.unwrap())
                .unwrap(),
            7
        );

        drop(server);
        drop(listener);
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        std::assert_matches!(client.emit::<()>("", None).await, Err(WsIoError::EmptyEventName));
    }

    /// A peer that never reads closes its receive window, which stalls the connection like a dead
    /// network does.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn stalled_connection_is_replaced_after_the_tcp_user_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .disconnect_timeout(Duration::ZERO)
            .reconnect_delay(Duration::ZERO)
            .tcp_user_timeout(Duration::from_millis(500))
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let mut stalled = accept(&listener).await;
        send_packet(&mut stalled, &client, &WsIoPacket::new_init(None)).await;
        std::assert_matches!(recv_packet(&mut stalled, &client).await.r#type, WsIoPacketType::Init);
        send_packet(&mut stalled, &client, &WsIoPacket::new_ready()).await;
        let payload = "x".repeat(1024 * 1024);
        for _ in 0..32 {
            tokio::time::timeout(TEST_TIMEOUT, client.emit("flood", Some(&payload)))
                .await
                .unwrap()
                .unwrap();
        }

        // Held open, so only the timeout can end it. The kernel checks it at backed-off probes.
        tokio::time::timeout(Duration::from_secs(10), listener.accept())
            .await
            .unwrap()
            .unwrap();

        drop(stalled);
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    #[tokio::test]
    async fn cancelling_the_public_token_keeps_the_session_running() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let mut server = accept(&listener).await;
        send_packet(&mut server, &client, &WsIoPacket::new_init(None)).await;
        recv_packet(&mut server, &client).await;
        send_packet(&mut server, &client, &WsIoPacket::new_ready()).await;

        client.cancel_token().cancel();
        tokio::time::timeout(TEST_TIMEOUT, client.emit::<()>("after", None))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(recv_packet(&mut server, &client).await.key.as_deref(), Some("after"));
        drop(server);
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    #[tokio::test]
    async fn disconnect_during_packet_shutdown_leaves_the_queued_reconnect_running() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let release_close = CancellationToken::new();
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .on_session_close({
                let release_close = release_close.clone();
                move |_| {
                    let release_close = release_close.clone();
                    async move {
                        release_close.cancelled().await;
                        Ok(())
                    }
                }
            })
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let stopping = client.cancel_token();
        let mut server = accept(&listener).await;
        send_packet(&mut server, &client, &WsIoPacket::new_disconnect()).await;
        let drain = tokio::task::spawn(async move { while let Some(Ok(_)) = server.next().await {} });
        tokio::time::timeout(TEST_TIMEOUT, stopping.cancelled()).await.unwrap();

        // Queue the restart while the packet-triggered shutdown still owns the lifecycle lock.
        let mut restart = Box::pin(client.0.connect_inner());
        assert!(poll!(&mut restart).is_pending());
        let mut stop = Box::pin(client.disconnect());
        assert!(poll!(&mut stop).is_pending());
        release_close.cancel();
        tokio::time::timeout(TEST_TIMEOUT, async { tokio::join!(restart, stop) })
            .await
            .unwrap();

        let mut restarted = accept(&listener).await;
        send_packet(&mut restarted, &client, &WsIoPacket::new_init(None)).await;
        recv_packet(&mut restarted, &client).await;
        send_packet(&mut restarted, &client, &WsIoPacket::new_ready()).await;
        client.emit::<()>("after_restart", None).await.unwrap();
        assert_eq!(
            recv_packet(&mut restarted, &client).await.key.as_deref(),
            Some("after_restart")
        );

        drop(restarted);
        drop(listener);
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, drain).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn dropping_the_disconnect_waiter_still_stops_the_run() {
        let client = new_client(|builder| builder);
        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let stopping = client.cancel_token();

        let mut disconnect = Box::pin(client.disconnect());
        assert!(poll!(&mut disconnect).is_pending());
        drop(disconnect);

        tokio::time::timeout(TEST_TIMEOUT, stopping.cancelled()).await.unwrap();
        std::assert_matches!(
            client.emit::<()>("stopped", None).await,
            Err(WsIoError::InvalidState { action: "emit", state }) if state == "not running"
        );

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let restarted = client.cancel_token();
        assert!(!restarted.is_cancelled());
        client.emit::<()>("restarted", None).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        assert!(restarted.is_cancelled());
    }

    #[tokio::test]
    async fn server_disconnect_packet_stops_the_runtime() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .ping_interval(Duration::from_millis(20))
            .reconnect_delay(Duration::ZERO)
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let mut server = accept(&listener).await;
        for _ in 0..2 {
            let heartbeat = tokio::time::timeout(TEST_TIMEOUT, server.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();

            assert_eq!(heartbeat, Message::Binary(Bytes::from_static(&[0x01])));
        }

        assert!(!client.is_session_ready());

        send_packet(&mut server, &client, &WsIoPacket::new_disconnect()).await;
        // Continue reading after Close to flush Tungstenite's reply.
        let drain = tokio::task::spawn(async move {
            let mut received_close = false;
            while let Some(Ok(message)) = server.next().await {
                received_close |= message.is_close();
            }

            received_close
        });

        tokio::time::timeout(TEST_TIMEOUT, client.cancel_token().cancelled())
            .await
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        std::assert_matches!(
            client.emit::<()>("after", None).await,
            Err(WsIoError::InvalidState { action: "emit", state }) if state == "not running"
        );

        assert!(tokio::time::timeout(TEST_TIMEOUT, drain).await.unwrap().unwrap());
    }

    #[tokio::test]
    async fn server_initiated_close_replies_and_queues_events_for_reconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = WsIoClient::builder(format!("ws://{address}/test"))
            .unwrap()
            .disconnect_timeout(Duration::from_secs(60))
            .reconnect_delay(Duration::ZERO)
            .build()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let mut server = accept(&listener).await;
        send_packet(&mut server, &client, &WsIoPacket::new_init(None)).await;
        recv_packet(&mut server, &client).await;
        send_packet(&mut server, &client, &WsIoPacket::new_ready()).await;
        client.emit::<()>("before_close", None).await.unwrap();
        assert_eq!(
            recv_packet(&mut server, &client).await.key.as_deref(),
            Some("before_close")
        );

        let original = client.session().unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        assert!(Arc::ptr_eq(&original, &client.session().unwrap()));

        tokio::time::timeout(TEST_TIMEOUT, server.send(Message::Close(None)))
            .await
            .unwrap()
            .unwrap();

        // Keep TCP open so EOF cannot be what clears readiness.
        let reply = tokio::time::timeout(TEST_TIMEOUT, server.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        std::assert_matches!(reply, Message::Close(_), "{reply:?}");
        assert!(!client.is_session_ready());
        assert!(client.session().is_none());
        tokio::time::timeout(TEST_TIMEOUT, client.emit::<()>("after_close", None))
            .await
            .unwrap()
            .unwrap();

        drop(server);

        let mut replacement = accept(&listener).await;
        send_packet(&mut replacement, &client, &WsIoPacket::new_init(None)).await;
        recv_packet(&mut replacement, &client).await;
        send_packet(&mut replacement, &client, &WsIoPacket::new_ready()).await;
        assert_eq!(
            recv_packet(&mut replacement, &client).await.key.as_deref(),
            Some("after_close")
        );

        std::assert_matches!(
            original.emit::<()>("stale", None).await,
            Err(WsIoError::InvalidState { action: "emit", .. })
        );

        let current = client.session().unwrap();
        current.emit::<()>("current", None).await.unwrap();
        assert_eq!(
            recv_packet(&mut replacement, &client).await.key.as_deref(),
            Some("current")
        );

        drop(replacement);
        drop(listener);
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    #[tokio::test]
    async fn disconnect_cancels_pending_event_encoding_across_reconnect() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let client = new_client(|builder| {
            builder.packet_transformer(WsIoPacketTransformer::custom(Arc::new(StalledEventTransformer {
                started_tx,
            })))
        });

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let mut pending_emit = Box::pin(client.emit::<()>("pending", None));
        assert!(poll!(&mut pending_emit).is_pending());
        let mut event_alive_rx = tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            event_alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        );

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        std::assert_matches!(
            tokio::time::timeout(TEST_TIMEOUT, pending_emit)
                .await
                .expect("old emit must not wait for its transformer after disconnect"),
            Err(WsIoError::InvalidState { action: "emit", state }) if state == "disconnected"
        );

        assert_eq!(
            event_alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    #[tokio::test]
    async fn disconnect_discards_queued_events_and_rejects_old_pending_sends() {
        let client = new_client(|builder| builder);
        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();

        // The forwarder holds the first event while no session exists; the second fills the queue.
        for event in ["held", "queued"] {
            tokio::time::timeout(TEST_TIMEOUT, client.emit::<()>(event, None))
                .await
                .unwrap()
                .unwrap();
        }

        let mut pending_emit = Box::pin(client.emit::<()>("pending", None));
        assert!(poll!(&mut pending_emit).is_pending());
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();

        // Resume the old producer only after the next lifecycle has started.
        std::assert_matches!(
            tokio::time::timeout(TEST_TIMEOUT, pending_emit).await.unwrap(),
            Err(WsIoError::InvalidState { action: "emit", state }) if state == "disconnected"
        );

        // The new forwarder and queue must have room for two fresh events, not old buffered work.
        for event in ["new-held", "new-queued"] {
            tokio::time::timeout(TEST_TIMEOUT, client.emit::<()>(event, None))
                .await
                .unwrap()
                .unwrap();
        }

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    #[tokio::test]
    async fn automatic_reconnect_preserves_queue_backpressure() {
        let (attempt_tx, mut attempt_rx) = tokio::sync::mpsc::unbounded_channel();
        let client = new_client(|builder| {
            builder.request_modifier(move |_| {
                let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
                attempt_tx.send(release_tx).unwrap();
                async move {
                    release_rx.await?;
                    bail!("connection attempt rejected")
                }
            })
        });

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let first_attempt = tokio::time::timeout(TEST_TIMEOUT, attempt_rx.recv())
            .await
            .unwrap()
            .unwrap();

        for event in ["held", "queued"] {
            tokio::time::timeout(TEST_TIMEOUT, client.emit::<()>(event, None))
                .await
                .unwrap()
                .unwrap();
        }

        let mut pending_emit = Box::pin(client.emit::<()>("pending", None));
        assert!(poll!(&mut pending_emit).is_pending());
        first_attempt.send(()).unwrap();
        let _second_attempt = tokio::time::timeout(TEST_TIMEOUT, attempt_rx.recv())
            .await
            .unwrap()
            .unwrap();

        // A real retry occurred, but the buffered events still occupy this lifecycle's queue.
        assert!(poll!(&mut pending_emit).is_pending());
        drop(pending_emit);
        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }
}
