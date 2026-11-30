use std::sync::{
    Arc,
    Weak,
};

use anyhow::{
    Error as AnyhowError,
    Result,
    anyhow,
};
use dashmap::DashMap;
use foldhash::fast::RandomState;
use futures_util::{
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
use kikiutils::atomic::enum_cell::AtomicEnumCell;
use num_enum::{
    IntoPrimitive,
    TryFromPrimitive,
};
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

pub(crate) mod builder;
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
        packet::WsIoPacket,
        traits::task::spawner::TaskSpawner,
        transport::{
            encode_packet_to_message,
            shutdown_websocket_stream_tasks,
        },
        utils::lifecycle::WsIoLifecycleCompletionSlot,
    },
    runtime::{
        WsIoServerRuntime,
        WsIoServerRuntimeStatus,
    },
};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, IntoPrimitive, PartialEq, TryFromPrimitive)]
enum NamespaceStatus {
    Running,
    Stopped,
    Stopping,
}

#[derive(Debug)]
pub struct WsIoServerNamespace {
    pub(crate) cancel_token: CancellationToken,
    pub(crate) config: WsIoServerNamespaceConfig,
    connections: DashMap<u64, Arc<WsIoServerConnection>, RandomState>,
    connection_task_tracker: parking_lot::Mutex<TaskTracker>,
    rooms: DashMap<String, RoaringTreemap, RandomState>,
    runtime: Weak<WsIoServerRuntime>,
    shutdown_completion: Arc<WsIoLifecycleCompletionSlot>,
    status: AtomicEnumCell<NamespaceStatus>,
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
            status: AtomicEnumCell::new(NamespaceStatus::Running),
        })
    }

    async fn handle_upgraded_request(
        self: &Arc<Self>,
        headers: HeaderMap,
        request_uri: Uri,
        upgraded: Upgraded,
    ) -> Result<()> {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.config.path,
            request_path = request_uri.path(),
            "handling upgraded WebSocket request"
        );

        let mut ws_stream =
            WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, Some(self.config.websocket_config))
                .await;

        let runtime_status = self.runtime.upgrade().map(|runtime| runtime.status.get());
        if runtime_status != Some(WsIoServerRuntimeStatus::Running) || !self.status.is(NamespaceStatus::Running) {
            #[cfg(feature = "tracing")]
            tracing::debug!(
                namespace = self.config.path,
                runtime_status = ?runtime_status,
                namespace_status = ?self.status.get(),
                "rejecting upgraded request because server or namespace is not running"
            );

            select! {
                biased;
                () = self.cancel_token.cancelled() => {},
                result = timeout(self.config.disconnect_timeout, async {
                    ws_stream
                        .send((*self.encode_packet_to_message(&WsIoPacket::new_disconnect()).await?).clone())
                        .await?;

                    let _ = ws_stream.close(None).await;
                    Ok::<(), AnyhowError>(())
                }) => {
                    if let Ok(result) = result {
                        result?;
                    }
                },
            }

            return Ok(());
        }

        let (connection, mut message_rx, event_queue_rx) =
            WsIoServerConnection::new(headers, Arc::clone(self), request_uri);

        connection.start_event_dispatcher(event_queue_rx).await;

        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.config.path,
            connection_id = connection.id(),
            "accepted WebSocket connection"
        );

        let (mut ws_stream_writer, mut ws_stream_reader) = ws_stream.split();
        let connection_clone = Arc::clone(&connection);
        let connection_idle_timeout = self.config.connection_idle_timeout;
        let mut read_ws_stream_task = tokio::task::spawn(async move {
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
                    Ok(Message::Text(_)) => Err(anyhow!("text WebSocket frames are not supported")),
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

        let mut write_ws_stream_task = tokio::task::spawn(async move {
            while let Some(message) = message_rx.recv().await {
                let message = (*message).clone();
                let is_close = matches!(message, Message::Close(_));
                if ws_stream_writer.send(message).await.is_err() {
                    #[cfg(feature = "tracing")]
                    tracing::debug!("server write task failed to send message");
                    break;
                }

                if is_close {
                    #[cfg(feature = "tracing")]
                    tracing::debug!("server write task sent close frame");
                    let _ = ws_stream_writer.close().await;
                    break;
                }
            }
        });

        // Supervise transport tasks throughout initialization and the ready lifetime.
        let cancel_token = connection.cancel_token();
        let connection_lifecycle = async {
            let init_result = select! {
                biased;
                () = cancel_token.cancelled() => return,
                result = connection.init() => result,
            };

            if let Err(_err) = init_result {
                #[cfg(feature = "tracing")]
                tracing::debug!(connection_id = connection.id(), error = %_err, "server connection initialization failed");
                connection.close();
            } else {
                #[cfg(feature = "tracing")]
                tracing::debug!(connection_id = connection.id(), "server connection initialized");
            }

            cancel_token.cancelled().await;
        };

        select! {
            biased;
            () = connection_lifecycle => {
                connection.close();
                shutdown_websocket_stream_tasks(
                    read_ws_stream_task,
                    write_ws_stream_task,
                    self.config.disconnect_timeout,
                ).await;
            },
            _ = &mut read_ws_stream_task => {
                #[cfg(feature = "tracing")]
                tracing::debug!(connection_id = connection.id(), "server read task finished; aborting write task");
                write_ws_stream_task.abort();
                let _ = write_ws_stream_task.await;
            },
            _ = &mut write_ws_stream_task => {
                #[cfg(feature = "tracing")]
                tracing::debug!(connection_id = connection.id(), "server write task finished; aborting read task");
                read_ws_stream_task.abort();
                let _ = read_ws_stream_task.await;
            },
        }

        connection.cleanup().await;

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = connection.id(), "server connection stopped");
        Ok(())
    }

    async fn shutdown_inner(self: &Arc<Self>) {
        let connection_task_tracker = {
            let connection_task_tracker = self.connection_task_tracker.lock();
            match self.status.get() {
                NamespaceStatus::Stopped => return,
                NamespaceStatus::Running => {
                    #[cfg(feature = "tracing")]
                    tracing::info!(namespace = self.config.path, "shutting down namespace");
                    self.status.store(NamespaceStatus::Stopping);
                },
                NamespaceStatus::Stopping => unreachable!(),
            }

            connection_task_tracker.close();
            connection_task_tracker.clone()
        };

        self.cancel_token.cancel();
        self.close_all().await;
        connection_task_tracker.wait().await;

        self.status.store(NamespaceStatus::Stopped);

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
    pub(crate) async fn encode_packet_to_message(&self, packet: &WsIoPacket) -> Result<Arc<Message>> {
        encode_packet_to_message(
            &self.config.packet_codec,
            &self.config.packet_transformer,
            self.config.max_outgoing_message_size,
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

        // Serialize task admission with the transition to Stopping.
        let connection_task_tracker = self.connection_task_tracker.lock();
        if !self.status.is(NamespaceStatus::Running) {
            return;
        }

        let namespace = Arc::clone(self);
        connection_task_tracker.spawn(async move {
            let upgrade_result = select! {
                biased;
                () = namespace.cancel_token.cancelled() => return,
                result = timeout(namespace.config.http_request_upgrade_timeout, on_upgrade) => result,
            };

            match upgrade_result {
                Ok(Ok(upgraded)) => {
                    if let Err(_err) = namespace.handle_upgraded_request(headers, request_uri, upgraded).await {
                        #[cfg(feature = "tracing")]
                        tracing::debug!(namespace = namespace.config.path, error = %_err, "upgraded request handling failed");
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
                        timeout_ms = u64::try_from(namespace.config.http_request_upgrade_timeout.as_millis())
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

        if !runtime.status.is(WsIoServerRuntimeStatus::Running) || !self.status.is(NamespaceStatus::Running) {
            return false;
        }

        self.connections.entry(connection.id()).or_insert_with(|| {
            // Count the connection before publishing it, while the entry's write lock excludes removal.
            runtime.increment_connection_count();
            Arc::clone(connection)
        });

        // Shutdown may have taken its close_all() snapshot while this connection
        // was being registered. Remove it and let initialization close it if so.
        if self.status.is(NamespaceStatus::Running) {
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

    pub async fn close_all(self: &Arc<Self>) {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self))
            .close()
            .await;
    }

    pub fn connection_count(&self) -> usize {
        self.connections.len()
    }

    pub async fn disconnect_all(self: &Arc<Self>) -> Result<()> {
        WsIoServerNamespaceBroadcastOperator::new(Arc::clone(self))
            .disconnect()
            .await
    }

    pub async fn emit<D: Serialize>(self: &Arc<Self>, event: impl AsRef<str>, data: Option<&D>) -> Result<()> {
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
    use tokio::sync::mpsc;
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
        started_tx: mpsc::UnboundedSender<mpsc::UnboundedReceiver<()>>,
    }

    #[async_trait]
    impl WsIoPacketCustomTransformer for StalledInitTransformer {
        async fn decode(&self, bytes: &[u8]) -> Result<Bytes> {
            Ok(Bytes::copy_from_slice(bytes))
        }

        async fn encode(&self, bytes: &[u8]) -> Result<Bytes> {
            if matches!(WsIoPacketCodec::Msgpack.decode(bytes)?.r#type, WsIoPacketType::Init) {
                let (alive_tx, alive_rx) = mpsc::unbounded_channel::<()>();
                self.started_tx.send(alive_rx).unwrap();
                let _alive = alive_tx;
                pending::<()>().await;
            }

            Ok(Bytes::copy_from_slice(bytes))
        }
    }

    #[test]
    fn registration_rejects_namespace_outside_whitelist() {
        let server = WsIoServer::builder().build().unwrap();
        for path in ["/世界", "/a b", "/a/../b"] {
            assert!(server.new_namespace_builder(path).register().is_err(), "{path:?}");
        }

        assert_eq!(server.namespace_count(), 0);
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
                // Remove through a spelling different from the registered one.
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

    #[tokio::test]
    async fn init_response_failure_drops_pending_init_and_allows_shutdown() {
        let (started_tx, mut started_rx) = mpsc::unbounded_channel();
        let (init_response_tx, mut init_response_rx) = mpsc::unbounded_channel();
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

        let (mut client, response) = timeout(
            TEST_TIMEOUT,
            client_async("ws://localhost/ws.io?namespace=/test", client_io),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        let mut init_alive_rx = timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        assert_eq!(init_alive_rx.try_recv(), Err(mpsc::error::TryRecvError::Empty));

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
