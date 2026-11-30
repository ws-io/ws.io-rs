use std::{
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        Weak,
        atomic::{
            AtomicBool,
            Ordering,
        },
    },
};

use dashmap::DashMap;
use foldhash::fast::RandomState;
use futures_util::{
    FutureExt,
    SinkExt,
    StreamExt,
};
use http::{
    HeaderMap,
    Uri,
};
use hyper::upgrade::{
    OnUpgrade,
    Upgraded,
};
use hyper_util::rt::TokioIo;
use roaring::RoaringTreemap;
use serde::Serialize;
use tokio::{
    select,
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        protocol::Role,
    },
};
use tokio_util::{
    sync::CancellationToken,
    task::TaskTracker,
};

pub mod builder;
mod config;
pub mod operators;

use self::{
    config::WsIoServerNamespaceConfig,
    operators::broadcast::WsIoServerNamespaceBroadcastOperator,
};
use crate::{
    WsIoServer,
    connection::WsIoServerConnection,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        packet::WsIoPacket,
        traits::task::spawner::TaskSpawner,
        transport::{
            encode_packet_to_message,
            shutdown_websocket_stream_tasks,
            write_websocket_messages,
        },
        utils::lifecycle::WsIoLifecycleCompletionSlot,
    },
    runtime::WsIoServerRuntime,
};

#[derive(Debug)]
pub struct WsIoServerNamespace {
    pub(crate) cancel_token: CancellationToken,
    pub(crate) config: WsIoServerNamespaceConfig,
    connections: DashMap<u64, Arc<WsIoServerConnection>, RandomState>,
    connection_task_tracker: parking_lot::Mutex<TaskTracker>,
    rooms: DashMap<String, RoaringTreemap, RandomState>,
    runtime: Weak<WsIoServerRuntime>,
    shutdown_completion: Arc<WsIoLifecycleCompletionSlot>,
    running: AtomicBool,
}

impl WsIoServerNamespace {
    fn new(config: WsIoServerNamespaceConfig, runtime: &Arc<WsIoServerRuntime>) -> Arc<Self> {
        Arc::new(Self {
            cancel_token: CancellationToken::new(),
            config,
            connections: DashMap::default(),
            connection_task_tracker: parking_lot::Mutex::new(TaskTracker::new()),
            rooms: DashMap::default(),
            runtime: Arc::downgrade(runtime),
            shutdown_completion: Arc::new(WsIoLifecycleCompletionSlot::default()),
            running: AtomicBool::new(true),
        })
    }

    async fn handle_upgraded_request(
        self: &Arc<Self>,
        headers: HeaderMap,
        request_uri: Uri,
        upgraded: Upgraded,
    ) -> WsIoResult<()> {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.config.path,
            request_path = request_uri.path(),
            "handling upgraded WebSocket request"
        );

        let mut ws_stream = WebSocketStream::from_raw_socket(
            TokioIo::new(upgraded),
            Role::Server,
            Some(self.config.settings.websocket_config),
        )
        .await;

        let runtime_running = self.runtime.upgrade().is_some_and(|runtime| runtime.is_running());
        if !runtime_running || !self.is_running() {
            #[cfg(feature = "tracing")]
            tracing::debug!(
                namespace = self.config.path,
                runtime_running,
                namespace_running = self.is_running(),
                "rejecting upgraded request because server or namespace is not running"
            );

            select! {
                biased;
                () = self.cancel_token.cancelled() => {},
                result = timeout(self.config.settings.disconnect_timeout, async {
                    ws_stream
                        .send(self.encode_packet_to_message(&WsIoPacket::new_disconnect()).await?)
                        .await?;

                    let _ = ws_stream.close(None).await;
                    Ok::<(), WsIoError>(())
                }) => {
                    if let Ok(result) = result {
                        result?;
                    }
                },
            }

            return Ok(());
        }

        let (connection, message_rx, event_queue_rx) =
            WsIoServerConnection::new(headers, Arc::clone(self), request_uri);

        connection.start_event_dispatcher(event_queue_rx);

        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.config.path,
            connection_id = connection.id(),
            "accepted WebSocket connection"
        );

        let (ws_stream_writer, mut ws_stream_reader) = ws_stream.split();
        let connection_clone = Arc::clone(&connection);
        let connection_idle_timeout = self.config.settings.connection_idle_timeout;
        // Created before spawning so the guard fires even if the task panics or never starts.
        let cancel_on_read_exit = connection.cancel_token().drop_guard();
        let read_ws_stream_task = tokio::task::spawn(async move {
            let _cancel_on_read_exit = cancel_on_read_exit;
            loop {
                let message = if let Some(idle_timeout) = connection_idle_timeout
                    && connection_clone.is_ready()
                {
                    if let Ok(message) = timeout(idle_timeout, ws_stream_reader.next()).await {
                        message
                    } else {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(connection_id = connection_clone.id(), "server connection idle timeout");
                        break;
                    }
                } else {
                    ws_stream_reader.next().await
                };

                let Some(message) = message else {
                    break;
                };

                if match message {
                    Ok(Message::Binary(bytes)) => {
                        // Treat any single-byte binary frame as a client heartbeat and ignore it;
                        // receiving it still refreshes the idle timeout
                        if bytes.len() == 1 {
                            continue;
                        }

                        connection_clone.handle_incoming_packet(bytes).await
                    },
                    Ok(Message::Close(_)) => {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(connection_id = connection_clone.id(), "server read task received close frame");
                        break;
                    },
                    Err(_err) => {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(connection_id = connection_clone.id(), error = %_err, "server read task failed");
                        break;
                    },
                    Ok(Message::Text(_)) => Err(WsIoError::Protocol(
                        "text WebSocket frames are not supported".to_owned(),
                    )),
                    _ => Ok(()),
                }
                .is_err()
                {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(
                        connection_id = connection_clone.id(),
                        "server read task stopped after packet handling error"
                    );

                    break;
                }
            }
        });

        let write_ws_stream_task = tokio::task::spawn(write_websocket_messages(
            message_rx,
            ws_stream_writer,
            connection.cancel_token(),
        ));

        let cancel_token = connection.cancel_token();
        select! {
            biased;
            () = cancel_token.cancelled() => {},
            result = AssertUnwindSafe(connection.init()).catch_unwind() => match result {
                Ok(Ok(())) => {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(connection_id = connection.id(), "server connection initialized");

                    cancel_token.cancelled().await;
                },
                Ok(Err(_err)) => {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(
                        connection_id = connection.id(),
                        error = &_err as &(dyn std::error::Error + 'static),
                        "server connection initialization failed"
                    );
                },
                Err(_) => {
                    #[cfg(feature = "tracing")]
                    tracing::error!(connection_id = connection.id(), "server connection initialization panicked");
                },
            },
        }

        connection.close();
        shutdown_websocket_stream_tasks(
            read_ws_stream_task,
            write_ws_stream_task,
            self.config.settings.disconnect_timeout,
        )
        .await;

        connection.cleanup().await;

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = connection.id(), "server connection stopped");
        Ok(())
    }

    async fn shutdown_inner(self: &Arc<Self>) {
        let connection_task_tracker = {
            let connection_task_tracker = self.connection_task_tracker.lock();
            if !self.running.swap(false, Ordering::SeqCst) {
                return;
            }

            #[cfg(feature = "tracing")]
            tracing::info!(namespace = self.config.path, "shutting down namespace");

            connection_task_tracker.close();
            connection_task_tracker.clone()
        };

        self.cancel_token.cancel();
        self.close_all();
        connection_task_tracker.wait().await;

        #[cfg(feature = "tracing")]
        tracing::info!(namespace = self.config.path, "namespace stopped");
    }

    #[inline]
    pub(crate) fn add_connection_id_to_room(&self, room_name: &str, connection_id: u64) {
        if let Some(mut room) = self.rooms.get_mut(room_name) {
            room.insert(connection_id);
            return;
        }

        self.rooms
            .entry(room_name.to_owned())
            .or_default()
            .insert(connection_id);
    }

    #[inline]
    pub(crate) async fn encode_packet_to_message(&self, packet: &WsIoPacket) -> WsIoResult<Message> {
        encode_packet_to_message(
            &self.config.settings.packet_codec,
            &self.config.settings.packet_transformer,
            self.config.settings.max_outgoing_message_size,
            packet,
        )
        .await
    }

    #[inline]
    pub(crate) fn handle_on_upgrade_request(
        self: &Arc<Self>,
        headers: HeaderMap,
        on_upgrade: OnUpgrade,
        request_uri: Uri,
    ) {
        #[cfg(feature = "tracing")]
        tracing::trace!(
            namespace = self.config.path,
            request_path = request_uri.path(),
            "spawning WebSocket upgrade task"
        );

        // Serialize task admission with the start of shutdown.
        let connection_task_tracker = self.connection_task_tracker.lock();
        if !self.is_running() {
            return;
        }

        let namespace = Arc::clone(self);
        connection_task_tracker.spawn(async move {
            let upgrade_result = select! {
                biased;
                () = namespace.cancel_token.cancelled() => return,
                result = timeout(namespace.config.settings.http_request_upgrade_timeout, on_upgrade) => result,
            };

            match upgrade_result {
                Ok(Ok(upgraded)) => {
                    if let Err(_err) = namespace.handle_upgraded_request(headers, request_uri, upgraded).await {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(
                            namespace = namespace.config.path,
                            error = &_err as &(dyn std::error::Error + 'static),
                            "upgraded request handling failed"
                        );
                    }
                },
                Ok(Err(_err)) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(namespace = namespace.config.path, error = %_err, "HTTP upgrade failed");
                },
                Err(_err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(
                        namespace = namespace.config.path,
                        error = %_err,
                        timeout_ms = u64::try_from(namespace.config.settings.http_request_upgrade_timeout.as_millis())
                            .unwrap_or(u64::MAX),
                        "HTTP upgrade timed out"
                    );
                },
            }
        });
    }

    #[inline]
    pub(crate) fn insert_connection(&self, connection: &Arc<WsIoServerConnection>) -> bool {
        let Some(runtime) = self.runtime.upgrade() else {
            return false;
        };

        if !runtime.is_running() || !self.is_running() {
            return false;
        }

        self.connections.entry(connection.id()).or_insert_with(|| {
            // Count the connection before publishing it, while the entry's write lock excludes removal.
            runtime.increment_connection_count();
            Arc::clone(connection)
        });

        // Shutdown may have taken its close_all() snapshot while this connection
        // was being registered. Remove it and let initialization close it if so.
        if self.is_running() {
            true
        } else {
            self.remove_connection(connection.id());
            false
        }
    }

    #[inline]
    pub(crate) fn remove_connection(&self, id: u64) {
        if self.connections.remove(&id).is_some()
            && let Some(runtime) = self.runtime.upgrade()
        {
            runtime.decrement_connection_count();
        }
    }

    #[inline]
    pub(crate) fn remove_connection_id_from_room(&self, room_name: &str, connection_id: u64) {
        if let Some(mut entry) = self.rooms.get_mut(room_name) {
            entry.remove(connection_id);
        }

        self.rooms.remove_if(room_name, |_, entry| entry.is_empty());
    }

    pub fn close_all(self: &Arc<Self>) {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self)).close();
    }

    #[inline]
    pub(crate) fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn connection_count(&self) -> usize {
        self.connections.len()
    }

    pub async fn disconnect_all(self: &Arc<Self>) {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self))
            .disconnect()
            .await;
    }

    pub async fn emit<D: Serialize>(self: &Arc<Self>, event: impl AsRef<str>, data: Option<&D>) -> WsIoResult<()> {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self))
            .emit(event, data)
            .await
    }

    #[inline]
    pub fn except(
        self: &Arc<Self>,
        room_names: impl IntoIterator<Item = impl Into<String>>,
    ) -> WsIoServerNamespaceBroadcastOperator {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self)).except(room_names)
    }

    pub fn path(&self) -> &str {
        &self.config.path
    }

    #[inline]
    pub fn room_connection_count(&self, room_name: impl AsRef<str>) -> u64 {
        self.rooms.get(room_name.as_ref()).map_or(0, |room| room.len())
    }

    /// Returns the server if its runtime is still alive.
    ///
    /// Holding a namespace does not keep the server runtime alive.
    pub fn server(&self) -> Option<WsIoServer> {
        self.runtime.upgrade().map(WsIoServer)
    }

    pub async fn shutdown(self: &Arc<Self>) {
        let namespace = Arc::clone(self);
        self.shutdown_completion
            .wait_or_spawn(async move || namespace.shutdown_inner().await)
            .await;
    }

    #[inline]
    pub fn to(
        self: &Arc<Self>,
        room_names: impl IntoIterator<Item = impl Into<String>>,
    ) -> WsIoServerNamespaceBroadcastOperator {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self)).to(room_names)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        convert::Infallible,
        future::pending,
        time::Duration,
    };

    use anyhow::bail;
    use async_trait::async_trait;
    use bytes::Bytes;
    use http::{
        Request,
        StatusCode,
    };
    use hyper::{
        body::Incoming,
        server::conn::http1,
        service::service_fn,
    };
    use tokio_tungstenite::client_async;

    use super::*;
    use crate::{
        core::packet::{
            WsIoPacketType,
            codecs::WsIoPacketCodec,
            transformers::{
                WsIoPacketTransformer,
                custom::WsIoPacketCustomTransformer,
            },
        },
        request::dispatch_request,
        request_adapters::service::EmptyBody,
        test_support::{
            TEST_TIMEOUT,
            ready_connection,
        },
    };

    /// Reports a receiver that closes when the pending Init encoding future is dropped.
    struct StalledInitTransformer {
        started_tx: tokio::sync::mpsc::UnboundedSender<tokio::sync::mpsc::UnboundedReceiver<()>>,
    }

    #[async_trait]
    impl WsIoPacketCustomTransformer for StalledInitTransformer {
        async fn decode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
            Ok(Bytes::copy_from_slice(bytes))
        }

        async fn encode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
            if matches!(
                WsIoPacketCodec::Msgpack.decode(&Bytes::copy_from_slice(bytes))?.r#type,
                WsIoPacketType::Init
            ) {
                let (alive_tx, alive_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
                self.started_tx.send(alive_rx).unwrap();
                let _alive = alive_tx;
                pending::<()>().await;
            }

            Ok(Bytes::copy_from_slice(bytes))
        }
    }

    #[tokio::test]
    async fn namespace_path_spellings_share_one_identity() {
        let server = WsIoServer::builder().build().unwrap();
        for (variants, expected) in [
            (["", "/", "///"], "/"),
            (["test", "/test/", "//test//"], "/test"),
            (["a/b", "/a//b/", "//a///b//"], "/a/b"),
        ] {
            for registered in variants {
                let namespace = server.new_namespace_builder(registered).register().unwrap();
                assert_eq!(namespace.path(), expected);
                for lookup in variants {
                    assert!(Arc::ptr_eq(&namespace, &server.of(lookup).unwrap()));
                    assert!(server.new_namespace_builder(lookup).register().is_err());
                }

                assert_eq!(server.namespace_count(), 1);
                let removal = variants.into_iter().find(|&lookup| lookup != registered).unwrap();
                server.remove_namespace(removal).await;
                assert_eq!(server.namespace_count(), 0);
                for lookup in variants {
                    assert!(server.of(lookup).is_none());
                }
            }
        }
    }

    #[tokio::test]
    async fn room_membership_survives_duplicate_join_leave_and_cleanup() {
        let server = WsIoServer::builder().build().unwrap();
        let first_namespace = server.new_namespace_builder("/first").register().unwrap();
        let second_namespace = server.new_namespace_builder("/second").register().unwrap();
        let (first, _first_messages) = ready_connection(&first_namespace).await;
        let (second, _second_messages) = ready_connection(&first_namespace).await;
        let (third, _third_messages) = ready_connection(&second_namespace).await;
        let only_second = [second.id()].into_iter().collect::<RoaringTreemap>();

        first.join(["shared", "shared", "solo"]);
        second.join(["shared"]);
        third.join(["shared"]);
        assert_eq!(first_namespace.room_connection_count("shared"), 2);
        assert_eq!(second_namespace.room_connection_count("shared"), 1);
        assert_eq!(server.room_connection_count("shared"), 3);
        assert_eq!(server.room_connection_count("solo"), 1);
        assert_eq!(server.room_connection_count("missing"), 0);

        first.leave(["shared", "shared", "missing"]);
        assert_eq!(*first_namespace.rooms.get("shared").unwrap(), only_second);
        assert_eq!(server.room_connection_count("shared"), 2);
        first.leave(["solo"]);
        assert!(!first_namespace.rooms.contains_key("solo"));

        // Joins after close must not survive cleanup.
        first.join(["shared", "solo"]);
        first.close();
        first.join(["late"]);
        first.cleanup().await;
        assert!(!first_namespace.rooms.contains_key("late"));
        assert!(!first_namespace.rooms.contains_key("solo"));
        assert_eq!(*first_namespace.rooms.get("shared").unwrap(), only_second);
        assert_eq!(first_namespace.connection_count(), 1);

        second.cleanup().await;
        assert!(first_namespace.rooms.is_empty());
        assert_eq!(server.room_connection_count("shared"), 1);
        third.cleanup().await;
        assert_eq!(server.room_connection_count("shared"), 0);
        assert_eq!(server.connection_count(), 0);
    }

    /// Serves one HTTP connection for `server` and upgrades a client on `/test` through it.
    async fn connect_client(
        server: &WsIoServer,
    ) -> (
        tokio_tungstenite::WebSocketStream<tokio::io::DuplexStream>,
        tokio::task::JoinHandle<()>,
    ) {
        let (server_io, client_io) = tokio::io::duplex(4096);
        let runtime = Arc::clone(&server.0);
        let http_task = tokio::task::spawn(async move {
            http1::Builder::new()
                .serve_connection(
                    TokioIo::new(server_io),
                    service_fn(move |mut request: Request<Incoming>| {
                        let runtime = Arc::clone(&runtime);
                        async move { dispatch_request::<_, EmptyBody, Infallible>(&mut request, &runtime) }
                    }),
                )
                .with_upgrades()
                .await
                .unwrap();
        });

        let (client, response) = timeout(
            TEST_TIMEOUT,
            client_async("ws://localhost/ws.io?namespace=/test", client_io),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        (client, http_task)
    }

    #[tokio::test]
    async fn server_shutdown_waits_for_removed_namespaces_and_rejects_later_registrations() {
        let server = WsIoServer::builder().build().unwrap();
        let connected = CancellationToken::new();
        let release_close = CancellationToken::new();
        let (on_connected, on_release) = (connected.clone(), release_close.clone());
        server
            .new_namespace_builder("/test")
            .with_init_request::<_, _, ()>(move |connection| {
                let on_release = on_release.clone();
                connection.on_close(move |_| {
                    let on_release = on_release.clone();
                    async move {
                        on_release.cancelled().await;
                        Ok(())
                    }
                });

                on_connected.cancel();
                async { Ok(None) }
            })
            .register()
            .unwrap();

        let (mut client, _http_task) = connect_client(&server).await;
        // Reading lets the server's close handshake finish instead of waiting for the disconnect timeout.
        let drain = tokio::task::spawn(async move { while let Some(Ok(_)) = client.next().await {} });
        timeout(TEST_TIMEOUT, connected.cancelled()).await.unwrap();
        let removing = server.clone();
        let removal = tokio::task::spawn(async move { removing.remove_namespace("/test").await });
        while server.namespace_count() != 0 {
            tokio::task::yield_now().await;
        }

        let stopping = server.clone();
        let mut shutdown = tokio::task::spawn(async move { stopping.shutdown().await });
        assert!(timeout(Duration::from_millis(50), &mut shutdown).await.is_err());
        assert!(server.new_namespace_builder("/late").register().is_err());

        release_close.cancel();
        timeout(TEST_TIMEOUT, shutdown).await.unwrap().unwrap();
        timeout(TEST_TIMEOUT, removal).await.unwrap().unwrap();
        timeout(TEST_TIMEOUT, drain).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn panicking_init_request_closes_the_websocket_and_runs_cleanup() {
        for panic_on_call in [true, false] {
            let server = WsIoServer::builder().build().unwrap();
            let closed = CancellationToken::new();
            let on_close = closed.clone();
            server
                .new_namespace_builder("/test")
                .with_init_request::<_, _, ()>(move |connection| {
                    let on_close = on_close.clone();
                    connection.on_close(move |_| {
                        on_close.cancel();
                        async { Ok(()) }
                    });

                    assert!(!panic_on_call, "panic creating the init request future");
                    async { panic!("panic polling the init request future") }
                })
                .register()
                .unwrap();

            let (mut client, http_task) = connect_client(&server).await;
            let message = timeout(TEST_TIMEOUT, client.next()).await.unwrap().unwrap().unwrap();
            assert!(matches!(message, Message::Close(_)), "{message:?}");
            client.flush().await.unwrap();
            timeout(TEST_TIMEOUT, closed.cancelled()).await.unwrap();
            timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn panicking_reader_handler_still_closes_the_websocket() {
        let server = WsIoServer::builder()
            .disconnect_timeout(Duration::from_secs(60))
            .build()
            .unwrap();

        let (closed_tx, mut closed_rx) = tokio::sync::mpsc::unbounded_channel();
        server
            .new_namespace_builder("/test")
            .packet_codec(WsIoPacketCodec::Msgpack)
            .on_connect(move |connection| {
                let closed_tx = closed_tx.clone();
                connection.on_close(move |_| {
                    closed_tx.send(()).unwrap();
                    async { Ok(()) }
                });

                async { panic!("on_connect handler panicked") }
            })
            .register()
            .unwrap();

        let (mut client, http_task) = connect_client(&server).await;
        let server_init = timeout(TEST_TIMEOUT, client.next()).await.unwrap().unwrap().unwrap();
        assert!(matches!(server_init, Message::Binary(_)));

        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        timeout(TEST_TIMEOUT, client.send(Message::Binary(init)))
            .await
            .unwrap()
            .unwrap();

        // Well before the 60-second grace period, so the writer ended the WebSocket itself.
        let close = timeout(TEST_TIMEOUT, client.next()).await.unwrap().unwrap().unwrap();
        assert!(matches!(close, Message::Close(_)), "{close:?}");
        assert_eq!(
            timeout(TEST_TIMEOUT, closed_rx.recv()).await.unwrap(),
            Some(()),
            "connection cleanup must run"
        );

        drop(client);
        timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn server_disconnect_completes_the_close_handshake() {
        let server = WsIoServer::builder()
            .disconnect_timeout(Duration::from_secs(60))
            .build()
            .unwrap();

        let namespace = server
            .new_namespace_builder("/test")
            .packet_codec(WsIoPacketCodec::Msgpack)
            .register()
            .unwrap();

        async fn next_packet_type(
            client: &mut tokio_tungstenite::WebSocketStream<tokio::io::DuplexStream>,
        ) -> WsIoPacketType {
            let message = timeout(TEST_TIMEOUT, client.next()).await.unwrap().unwrap().unwrap();
            let Message::Binary(bytes) = message else {
                panic!("expected a ws.io packet, got {message:?}");
            };

            WsIoPacketCodec::Msgpack.decode(&bytes).unwrap().r#type
        }

        let (mut client, http_task) = connect_client(&server).await;

        assert!(matches!(next_packet_type(&mut client).await, WsIoPacketType::Init));
        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        timeout(TEST_TIMEOUT, client.send(Message::Binary(init)))
            .await
            .unwrap()
            .unwrap();

        assert!(matches!(next_packet_type(&mut client).await, WsIoPacketType::Ready));
        timeout(TEST_TIMEOUT, namespace.disconnect_all()).await.unwrap();
        assert!(matches!(
            next_packet_type(&mut client).await,
            WsIoPacketType::Disconnect
        ));

        let close = timeout(TEST_TIMEOUT, client.next()).await.unwrap().unwrap().unwrap();
        assert!(matches!(close, Message::Close(_)), "{close:?}");

        // Reading flushes our Close reply; the server waits for it instead of dropping the TCP
        // connection first, so the stream ends cleanly well before the 60-second grace period.
        let end = timeout(TEST_TIMEOUT, client.next()).await.unwrap();
        assert!(end.is_none(), "{end:?}");
        drop(client);
        timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn init_response_failure_drops_pending_init_and_allows_shutdown() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (init_response_tx, mut init_response_rx) = tokio::sync::mpsc::unbounded_channel();
        let server = WsIoServer::builder()
            .disconnect_timeout(Duration::ZERO)
            .build()
            .unwrap();

        let namespace = server
            .new_namespace_builder("/test")
            .init_response_timeout(Duration::from_secs(60))
            .packet_codec(WsIoPacketCodec::Msgpack)
            .packet_transformer(WsIoPacketTransformer::custom(Arc::new(StalledInitTransformer {
                started_tx,
            })))
            .with_init_response(move |_, _: Option<()>| {
                init_response_tx.send(()).unwrap();
                async { bail!("init response rejected") }
            })
            .register()
            .unwrap();

        let (mut client, http_task) = connect_client(&server).await;
        let mut init_alive_rx = timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        assert_eq!(
            init_alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        );

        assert_eq!(namespace.connection_count(), 0);

        // An early Init disarms the watchdog and fails the reader while server Init is still pending.
        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        timeout(TEST_TIMEOUT, client.send(Message::Binary(init)))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(timeout(TEST_TIMEOUT, init_response_rx.recv()).await.unwrap(), Some(()));

        // Prove the reader failure drops initialization, without shutdown cancellation masking the bug.
        assert_eq!(
            timeout(TEST_TIMEOUT, init_alive_rx.recv())
                .await
                .expect("reader failure must drop pending Init before shutdown"),
            None
        );

        timeout(TEST_TIMEOUT, namespace.shutdown()).await.unwrap();
        assert_eq!(namespace.connection_count(), 0);
        assert_eq!(server.connection_count(), 0);

        drop(client);
        timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }
}
