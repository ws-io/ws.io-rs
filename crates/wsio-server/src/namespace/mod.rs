use std::{
    fmt,
    mem,
    sync::{
        Arc,
        LazyLock,
        Weak,
    },
};

use dashmap::{
    DashMap,
    mapref::one::Ref,
};
use foldhash::{
    HashMap,
    fast::RandomState,
};
use futures_util::StreamExt;
use http::{
    HeaderMap,
    HeaderValue,
    Request,
    StatusCode,
    Uri,
};
use hyper::upgrade::{
    OnUpgrade,
    Upgraded,
};
use hyper_util::rt::TokioIo;
use roaring::RoaringTreemap;
use serde::Serialize;
use tokio::select;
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
    runtime::WsIoServerRuntime,
};

pub struct WsIoServerNamespace {
    pub(crate) cancel_token: CancellationToken,
    pub(crate) config: WsIoServerNamespaceConfig,
    connections: parking_lot::RwLock<HashMap<u64, Arc<WsIoServerConnection>>>,
    connection_task_tracker: TaskTracker,
    rooms: LazyLock<DashMap<Arc<str>, RoaringTreemap, RandomState>>,
    runtime: Weak<WsIoServerRuntime>,
    shutdown_completion: Arc<WsIoLifecycleCompletionSlot>,
}

impl fmt::Debug for WsIoServerNamespace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("WsIoServerNamespace");
        debug
            .field("cancel_token", &self.cancel_token)
            .field("config", &self.config)
            .field(
                "connections",
                &fmt::from_fn(|f| {
                    // A formatter can block while writing each connection to its destination.
                    let connections: Vec<_> = self.connections.read().values().cloned().collect();
                    f.debug_map()
                        .entries(connections.into_iter().map(|connection| (connection.id(), connection)))
                        .finish()
                }),
            )
            .field("connection_task_tracker", &self.connection_task_tracker);

        match LazyLock::get(&self.rooms) {
            Some(rooms) => debug.field("rooms", rooms),
            None => debug.field("rooms", &format_args!("{{}}")),
        };

        debug
            .field("runtime", &self.runtime)
            .field("shutdown_completion", &self.shutdown_completion)
            .finish()
    }
}

impl WsIoServerNamespace {
    fn new(config: WsIoServerNamespaceConfig, runtime: &Arc<WsIoServerRuntime>) -> Arc<Self> {
        Arc::new(Self {
            cancel_token: CancellationToken::new(),
            config,
            connections: parking_lot::RwLock::default(),
            connection_task_tracker: TaskTracker::new(),
            rooms: LazyLock::new(DashMap::default),
            runtime: Arc::downgrade(runtime),
            shutdown_completion: Arc::new(WsIoLifecycleCompletionSlot::default()),
        })
    }

    async fn handle_upgraded_request(self: &Arc<Self>, headers: HeaderMap, request_uri: Uri, upgraded: Upgraded) {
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
                // Without a Disconnect packet, which would stop the client from reconnecting after a restart.
                _ = tokio::time::timeout(self.config.settings.disconnect_timeout, ws_stream.close(None)) => {},
            }

            return;
        }

        let (connection, message_rx) = WsIoServerConnection::new(headers, Arc::clone(self), request_uri);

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
            let mut event_queue = None;
            let _cancel_on_read_exit = cancel_on_read_exit;
            loop {
                let message = if let Some(idle_timeout) = connection_idle_timeout
                    && connection_clone.is_ready()
                {
                    let Ok(message) = tokio::time::timeout(idle_timeout, ws_stream_reader.next()).await else {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(connection_id = connection_clone.id(), "server connection idle timeout");
                        break;
                    };

                    message
                } else {
                    ws_stream_reader.next().await
                };

                let Some(message) = message else {
                    break;
                };

                let result = match message {
                    // Single-byte client heartbeats refresh the idle timeout.
                    Ok(Message::Binary(bytes)) if bytes.len() != 1 => {
                        connection_clone.handle_incoming_packet(bytes, &mut event_queue).await
                    },
                    Ok(Message::Close(_)) => {
                        connection_clone.close();
                        #[cfg(feature = "tracing")]
                        tracing::debug!(
                            connection_id = connection_clone.id(),
                            "server read task received close frame"
                        );

                        // Keep reading so tungstenite can flush its Close reply.
                        continue;
                    },
                    Err(_err) => {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(connection_id = connection_clone.id(), error = %_err, "server read task failed");
                        break;
                    },
                    Ok(Message::Text(_)) => Err(WsIoError::Protocol("Received text message".to_owned())),
                    _ => Ok(()),
                };

                if let Err(_err) = result {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(
                        connection_id = connection_clone.id(),
                        error = &_err as &(dyn std::error::Error + 'static),
                        "failed to handle client packet; closing connection"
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
            result = call_catching_unwind(|| connection.init()) => match result {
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
    }

    async fn shutdown_inner(self: &Arc<Self>) {
        if !self.connection_task_tracker.close() {
            return;
        }

        #[cfg(feature = "tracing")]
        tracing::info!(namespace = self.config.path, "shutting down namespace");
        self.cancel_token.cancel();
        self.close_all();
        self.connection_task_tracker.wait().await;

        #[cfg(feature = "tracing")]
        tracing::info!(namespace = self.config.path, "namespace stopped");
    }

    #[inline]
    pub(crate) fn add_connection_id_to_room(&self, room_name: &str, connection_id: u64) -> Arc<str> {
        let mut room = match self.rooms.get_mut(room_name) {
            Some(room) => room,
            None => self.rooms.entry(Arc::from(room_name)).or_default(),
        };

        room.insert(connection_id);
        Arc::clone(room.key())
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

    pub(crate) async fn encode_event_message<D: Serialize>(
        &self,
        event: &str,
        data: Option<&D>,
    ) -> WsIoResult<Message> {
        encode_event_to_message(
            &self.config.settings.packet_codec,
            &self.config.settings.packet_transformer,
            self.config.settings.max_outgoing_message_size,
            event,
            data,
        )
        .await
    }

    #[inline]
    pub(crate) fn try_spawn_upgrade<B>(self: &Arc<Self>, request: &mut Request<B>) -> anyhow::Result<(), StatusCode> {
        // A closed tracker still issues tokens. Reserve before checking so shutdown waits for accepted upgrades.
        let token = self.connection_task_tracker.token();
        if !self.is_running() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }

        let Some(on_upgrade) = request.extensions_mut().remove::<OnUpgrade>() else {
            #[cfg(feature = "tracing")]
            tracing::debug!(
                namespace = self.path(),
                "rejecting WebSocket request without upgrade extension"
            );

            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        };

        let (headers, request_uri) =
            detach_request_metadata(mem::take(request.headers_mut()), mem::take(request.uri_mut()));

        #[cfg(feature = "tracing")]
        tracing::trace!(
            namespace = self.config.path,
            request_path = request_uri.path(),
            "spawning WebSocket upgrade task"
        );

        let namespace = Arc::clone(self);
        tokio::task::spawn(async move {
            let _token = token;
            let upgrade_result = select! {
                biased;
                () = namespace.cancel_token.cancelled() => return,
                result = tokio::time::timeout(namespace.config.settings.http_request_upgrade_timeout, on_upgrade) => result,
            };

            match upgrade_result {
                Ok(Ok(upgraded)) => {
                    namespace.handle_upgraded_request(headers, request_uri, upgraded).await;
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

        Ok(())
    }

    #[inline]
    pub(crate) fn insert_connection(&self, connection: &Arc<WsIoServerConnection>) -> bool {
        let Some(runtime) = self.runtime.upgrade() else {
            return false;
        };

        if !runtime.is_running() || !self.is_running() {
            return false;
        }

        self.connections.write().entry(connection.id()).or_insert_with(|| {
            // Count the connection before publishing it, while the write lock excludes removal.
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
        let removed = self.connections.write().remove(&id);
        if removed.is_some()
            && let Some(runtime) = self.runtime.upgrade()
        {
            runtime.decrement_connection_count();
        }
    }

    #[inline]
    pub(crate) fn remove_connection_id_from_room(&self, room_name: &str, connection_id: u64) {
        if let Some(rooms) = LazyLock::get(&self.rooms) {
            rooms.remove_if_mut(room_name, |_, members| {
                members.remove(connection_id);
                members.is_empty()
            });
        }
    }

    fn room(&self, name: &str) -> Option<Ref<'_, Arc<str>, RoaringTreemap>> {
        LazyLock::get(&self.rooms)?.get(name)
    }

    pub fn close_all(self: &Arc<Self>) {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self)).close();
    }

    #[inline]
    pub(crate) fn is_running(&self) -> bool {
        !self.connection_task_tracker.is_closed()
    }

    pub fn connection_count(&self) -> usize {
        self.connections.read().len()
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
        self.room(room_name.as_ref()).map_or(0, |room| room.len())
    }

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

/// Hyper parses a request into slices of its read buffer, so keeping them would hold the whole buffer for as long as the
/// connection lives.
fn detach_request_metadata(mut headers: HeaderMap, uri: Uri) -> (HeaderMap, Uri) {
    for value in headers.values_mut() {
        if let Ok(mut detached) = HeaderValue::from_bytes(value.as_bytes()) {
            detached.set_sensitive(value.is_sensitive());
            *value = detached;
        }
    }

    let uri = uri.to_string().parse().unwrap_or(uri);
    (headers, uri)
}

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        pin::pin,
        time::Duration,
    };

    use anyhow::bail;
    use async_trait::async_trait;
    use bytes::Bytes;
    use futures_util::{
        SinkExt,
        poll,
    };
    use http::StatusCode;
    use hyper::{
        body::Incoming,
        server::conn::http1,
        service::{
            Service,
            service_fn,
        },
    };
    use tokio_tungstenite::client_async;

    use super::*;
    use crate::{
        core::{
            error::WsIoError,
            packet::{
                WsIoPacketType,
                codecs::WsIoPacketCodec,
                transformers::{
                    WsIoPacketTransformer,
                    custom::WsIoPacketCustomTransformer,
                },
            },
        },
        test_support::{
            self,
            TEST_TIMEOUT,
        },
    };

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
                    std::assert_matches!(
                        server.new_namespace_builder(lookup).register(),
                        Err(WsIoError::InvalidConfig { .. })
                    );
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

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        for invalid in ["/test/.", "/test//.", "./test", "/test/../test", "/%74est", "/test\0"] {
            std::assert_matches!(
                server.new_namespace_builder(invalid).register(),
                Err(WsIoError::InvalidConfig { .. })
            );

            assert!(server.of(invalid).is_none(), "{invalid:?}");
            server.remove_namespace(invalid).await;
            assert!(Arc::ptr_eq(&namespace, &server.of("/test").unwrap()), "{invalid:?}");
        }
    }

    #[tokio::test]
    async fn room_membership_survives_duplicate_join_leave_and_cleanup() {
        let server = WsIoServer::builder().build().unwrap();
        let first_namespace = server.new_namespace_builder("/first").register().unwrap();
        let second_namespace = server.new_namespace_builder("/second").register().unwrap();
        let (first, _first_messages) = test_support::ready_connection(&first_namespace).await;
        let (second, _second_messages) = test_support::ready_connection(&first_namespace).await;
        let (third, _third_messages) = test_support::ready_connection(&second_namespace).await;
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

    async fn connect_client(
        server: &WsIoServer,
    ) -> (
        tokio_tungstenite::WebSocketStream<tokio::io::DuplexStream>,
        tokio::task::JoinHandle<()>,
    ) {
        let (server_io, client_io) = tokio::io::duplex(4096);
        let service = server.service();
        let http_task = tokio::task::spawn(async move {
            http1::Builder::new()
                .serve_connection(TokioIo::new(server_io), service)
                .with_upgrades()
                .await
                .unwrap();
        });

        let (client, response) = tokio::time::timeout(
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
        let server = WsIoServer::builder()
            .on_close_handler_timeout(Duration::from_secs(60))
            .build()
            .unwrap();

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

        let (mut client, http_task) = connect_client(&server).await;
        // Reading lets the server's close handshake finish instead of waiting for the disconnect timeout.
        let drain = tokio::task::spawn(async move { while let Some(Ok(_)) = client.next().await {} });
        tokio::time::timeout(TEST_TIMEOUT, connected.cancelled()).await.unwrap();
        {
            let mut removal = pin!(server.remove_namespace("/test"));
            assert!(poll!(&mut removal).is_pending());
        }

        assert_eq!(server.namespace_count(), 0);
        let mut shutdown = pin!(server.shutdown());
        assert!(poll!(&mut shutdown).is_pending());
        tokio::time::timeout(TEST_TIMEOUT, async {
            while server.0.is_running() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();

        assert!(poll!(&mut shutdown).is_pending());
        std::assert_matches!(
            server.new_namespace_builder("/late").register(),
            Err(WsIoError::InvalidState {
                action: "register namespace",
                ..
            })
        );

        release_close.cancel();
        tokio::time::timeout(TEST_TIMEOUT, shutdown).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, drain).await.unwrap().unwrap();
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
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
            let message = tokio::time::timeout(TEST_TIMEOUT, client.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();

            std::assert_matches!(message, Message::Close(_), "{message:?}");
            client.flush().await.unwrap();
            tokio::time::timeout(TEST_TIMEOUT, closed.cancelled()).await.unwrap();
            tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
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
        let server_init = tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        std::assert_matches!(server_init, Message::Binary(_));

        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.send(Message::Binary(init)))
            .await
            .unwrap()
            .unwrap();

        // Well before the 60-second grace period, so the writer ended the WebSocket itself.
        let close = tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        std::assert_matches!(close, Message::Close(_), "{close:?}");
        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, closed_rx.recv()).await.unwrap(),
            Some(()),
            "connection cleanup must run"
        );

        drop(client);
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn server_disconnect_completes_the_close_handshake() {
        let server = WsIoServer::builder()
            .disconnect_timeout(Duration::from_secs(60))
            .build()
            .unwrap();

        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (closed_tx, mut closed_rx) = tokio::sync::mpsc::unbounded_channel();
        let handler_dropped = CancellationToken::new();
        let namespace = server
            .new_namespace_builder("/test")
            .packet_codec(WsIoPacketCodec::Msgpack)
            .on_connect(move |connection| {
                connection.join(["room"]);
                let dropped = handler_dropped.clone();
                let started = started_tx.clone();
                connection.on("inflight", move |_, _: Arc<()>| {
                    let dropped = dropped.clone().drop_guard();
                    let started = started.clone();
                    async move {
                        let _dropped = dropped;
                        started.send(()).unwrap();
                        pending().await
                    }
                });

                let dropped = handler_dropped.clone();
                let closed = closed_tx.clone();
                connection.on_close(move |connection| {
                    let namespace = connection.namespace();
                    closed
                        .send((dropped.is_cancelled(), namespace.room_connection_count("room")))
                        .unwrap();

                    async { Ok(()) }
                });

                async { Ok(()) }
            })
            .register()
            .unwrap();

        async fn next_packet_type(
            client: &mut tokio_tungstenite::WebSocketStream<tokio::io::DuplexStream>,
        ) -> WsIoPacketType {
            let message = tokio::time::timeout(TEST_TIMEOUT, client.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();

            let Message::Binary(bytes) = message else {
                panic!("expected a ws.io packet, got {message:?}");
            };

            WsIoPacketCodec::Msgpack.decode(&bytes).unwrap().r#type
        }

        let (mut client, http_task) = connect_client(&server).await;

        std::assert_matches!(next_packet_type(&mut client).await, WsIoPacketType::Init);
        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.send(Message::Binary(init)))
            .await
            .unwrap()
            .unwrap();

        std::assert_matches!(next_packet_type(&mut client).await, WsIoPacketType::Ready);
        let event = WsIoPacketCodec::Msgpack
            .encode(&WsIoPacket::new_event("inflight", None))
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.send(Message::Binary(event)))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap(),
            Some(())
        );

        tokio::time::timeout(TEST_TIMEOUT, namespace.disconnect_all())
            .await
            .unwrap();

        std::assert_matches!(next_packet_type(&mut client).await, WsIoPacketType::Disconnect);
        let close = tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        std::assert_matches!(close, Message::Close(_), "{close:?}");

        // Reading flushes our Close reply; the server waits for it instead of dropping the TCP
        // connection first, so the stream ends cleanly well before the 60-second grace period.
        let end = tokio::time::timeout(TEST_TIMEOUT, client.next()).await.unwrap();
        assert!(end.is_none(), "{end:?}");
        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, closed_rx.recv()).await.unwrap(),
            Some((true, 0))
        );

        drop(client);
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }

    // Clients never reconnect after a Disconnect packet, so a restart would strand the ones that were connecting.
    #[tokio::test]
    async fn upgrade_finishing_during_shutdown_is_closed_without_a_disconnect_packet() {
        let server = WsIoServer::builder().build().unwrap();
        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (server_io, client_io) = tokio::io::duplex(4096);
        let service = server.service();
        let stopping_namespace = Arc::clone(&namespace);
        let http_task = tokio::task::spawn(async move {
            http1::Builder::new()
                .serve_connection(
                    TokioIo::new(server_io),
                    service_fn(move |request: Request<Incoming>| {
                        let response = service.call(request);
                        let namespace = Arc::clone(&stopping_namespace);
                        async move {
                            let response = response.await;
                            // Shutdown closes the tracker before it cancels the token; stop between the two.
                            assert!(namespace.connection_task_tracker.close());
                            response
                        }
                    }),
                )
                .with_upgrades()
                .await
                .unwrap();
        });

        let (mut client, _) = tokio::time::timeout(
            TEST_TIMEOUT,
            client_async("ws://localhost/ws.io?namespace=/test", client_io),
        )
        .await
        .unwrap()
        .unwrap();

        let message = tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        std::assert_matches!(message, Message::Close(_), "{message:?}");
        assert_eq!(namespace.connection_count(), 0);
        drop(client);
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }

    #[test]
    fn detached_request_metadata_releases_the_read_buffer() {
        let buffer = Bytes::from(b"/ws.io?namespace=/test secret \xE9t\xE9".to_vec());
        let mut secret = HeaderValue::from_maybe_shared(buffer.slice(23..29)).unwrap();
        secret.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert("authorization", secret);
        headers.append("x-name", HeaderValue::from_maybe_shared(buffer.slice(30..)).unwrap());
        headers.append("x-name", HeaderValue::from_static(""));
        let uri = Uri::from_maybe_shared(buffer.slice(..22)).unwrap();
        let (expected_headers, expected_uri) = (headers.clone(), uri.to_string());

        let (headers, uri) = detach_request_metadata(headers, uri);
        assert_eq!(headers, expected_headers);
        assert!(headers["authorization"].is_sensitive());
        assert!(!headers["x-name"].is_sensitive());
        assert_eq!(uri, expected_uri.as_str());
        drop(expected_headers);
        assert!(buffer.is_unique());

        for uri in ["*", "/", "http://localhost/ws.io?a=%2F", "localhost:80"] {
            let (_, detached) = detach_request_metadata(HeaderMap::new(), uri.parse().unwrap());
            assert_eq!(detached, uri.parse::<Uri>().unwrap());
        }
    }

    #[tokio::test]
    async fn client_initiated_close_receives_the_close_reply() {
        let server = WsIoServer::builder()
            .disconnect_timeout(Duration::from_secs(60))
            .build()
            .unwrap();

        server
            .new_namespace_builder("/test")
            .packet_codec(WsIoPacketCodec::Msgpack)
            .register()
            .unwrap();

        let (mut client, http_task) = connect_client(&server).await;
        tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        client.send(Message::Binary(init)).await.unwrap();
        // Ready leaves the server's outgoing queue empty.
        tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        client.close(None).await.unwrap();
        let reply = tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        std::assert_matches!(reply, Message::Close(None), "{reply:?}");
        let end = tokio::time::timeout(TEST_TIMEOUT, client.next()).await.unwrap();
        assert!(end.is_none(), "{end:?}");
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn heartbeats_refresh_the_idle_timeout_until_the_peer_goes_silent() {
        let idle_timeout = Duration::from_secs(10);
        let server = WsIoServer::builder()
            .connection_idle_timeout(idle_timeout)
            .build()
            .unwrap();

        let namespace = server
            .new_namespace_builder("/test")
            .packet_codec(WsIoPacketCodec::Msgpack)
            .register()
            .unwrap();

        let (mut client, http_task) = connect_client(&server).await;
        tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        client.send(Message::Binary(init)).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        for _ in 0..3 {
            tokio::time::sleep(idle_timeout * 3 / 5).await;
            client.send(Message::Binary(Bytes::from_static(&[0x01]))).await.unwrap();
        }

        assert_eq!(namespace.connection_count(), 1);
        let silent_since = tokio::time::Instant::now();
        let close = tokio::time::timeout(idle_timeout * 2, client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        std::assert_matches!(close, Message::Close(_), "{close:?}");
        assert_eq!(silent_since.elapsed(), idle_timeout);

        drop(client);
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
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
        let mut init_alive_rx = tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            init_alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        );

        assert_eq!(namespace.connection_count(), 0);

        // An early Init disarms the watchdog and fails the reader while server Init is still pending.
        let init = WsIoPacketCodec::Msgpack.encode(&WsIoPacket::new_init(None)).unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.send(Message::Binary(init)))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, init_response_rx.recv())
                .await
                .unwrap(),
            Some(())
        );

        // Checked before shutdown, whose cancellation would also drop initialization.
        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, init_alive_rx.recv())
                .await
                .expect("reader failure must drop pending Init before shutdown"),
            None
        );

        tokio::time::timeout(TEST_TIMEOUT, namespace.shutdown()).await.unwrap();
        assert_eq!(namespace.connection_count(), 0);
        assert_eq!(server.connection_count(), 0);

        drop(client);
        tokio::time::timeout(TEST_TIMEOUT, http_task).await.unwrap().unwrap();
    }
}
