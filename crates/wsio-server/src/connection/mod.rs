use std::{
    fmt,
    fmt::{
        Debug as FmtDebug,
        Formatter,
    },
    mem,
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        atomic::{
            AtomicU64,
            Ordering,
        },
    },
};

use anyhow::{
    Result,
    anyhow,
    bail,
};
use bytes::Bytes;
use foldhash::HashSet;
use futures_util::FutureExt;
use http::{
    HeaderMap,
    Uri,
};
use kikiutils::atomic::enum_cell::AtomicEnumCell;
use num_enum::{
    IntoPrimitive,
    TryFromPrimitive,
};
use serde::{
    Serialize,
    de::DeserializeOwned,
};
use tokio::{
    select,
    time::{
        sleep,
        timeout,
    },
};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

#[cfg(feature = "connection-extensions")]
mod extensions;

#[cfg(feature = "connection-extensions")]
use self::extensions::ConnectionExtensions;
use crate::{
    WsIoServer,
    core::{
        event::registry::WsIoEventRegistry,
        packet::{
            WsIoPacket,
            WsIoPacketType,
        },
        traits::task::spawner::TaskSpawner,
        types::BoxAsyncUnaryResultHandler,
        utils::task::abort_locked_task,
    },
    namespace::{
        WsIoServerNamespace,
        operators::broadcast::WsIoServerNamespaceBroadcastOperator,
    },
};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, IntoPrimitive, PartialEq, TryFromPrimitive)]
enum ConnectionState {
    Activating,
    AwaitingInit,
    Closed,
    Closing,
    Created,
    Initiating,
    Ready,
}

pub struct WsIoServerConnection {
    cancel_token: CancellationToken,
    event_dispatcher_task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    event_queue_tx: tokio::sync::mpsc::Sender<WsIoPacket>,
    event_registry: WsIoEventRegistry<WsIoServerConnection>,
    #[cfg(feature = "connection-extensions")]
    extensions: ConnectionExtensions,
    headers: HeaderMap,
    id: u64,
    init_timeout_task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    joined_rooms: parking_lot::Mutex<HashSet<String>>,
    message_tx: tokio::sync::mpsc::Sender<Arc<Message>>,
    namespace: Arc<WsIoServerNamespace>,
    on_close_handler: tokio::sync::Mutex<Option<BoxAsyncUnaryResultHandler<Self>>>,
    request_uri: Uri,
    state: AtomicEnumCell<ConnectionState>,
}

impl FmtDebug for WsIoServerConnection {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let event_dispatcher_task = match self.event_dispatcher_task.try_lock() {
            Ok(task) => {
                if task.is_some() {
                    "<task>"
                } else {
                    "<none>"
                }
            },
            Err(_) => "<locked>",
        };

        let init_timeout_task = match self.init_timeout_task.try_lock() {
            Ok(task) => {
                if task.is_some() {
                    "<task>"
                } else {
                    "<none>"
                }
            },
            Err(_) => "<locked>",
        };

        let on_close_handler = match self.on_close_handler.try_lock() {
            Ok(handler) => {
                if handler.is_some() {
                    "<handler>"
                } else {
                    "<none>"
                }
            },
            Err(_) => "<locked>",
        };

        let mut debug = f.debug_struct("WsIoServerConnection");
        debug
            .field("id", &self.id)
            .field("state", &self.state)
            .field("request_uri", &self.request_uri)
            .field("headers", &self.headers)
            .field("message_tx", &self.message_tx)
            .field("event_queue_tx", &self.event_queue_tx)
            .field("event_dispatcher_task", &event_dispatcher_task)
            .field("cancel_token", &"<cancel_token>")
            .field("namespace", &"<namespace>")
            .field("event_registry", &self.event_registry)
            .field("init_timeout_task", &init_timeout_task)
            .field("on_close_handler", &on_close_handler);

        match self.joined_rooms.try_lock() {
            Some(rooms) => debug.field("joined_rooms_len", &rooms.len()),
            None => debug.field("joined_rooms_len", &"<locked>"),
        };

        #[cfg(feature = "connection-extensions")]
        debug.field("extensions", &self.extensions);

        debug.finish()
    }
}

impl TaskSpawner for WsIoServerConnection {
    #[inline]
    fn cancel_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }
}

impl WsIoServerConnection {
    #[inline]
    pub(crate) fn new(
        headers: HeaderMap,
        namespace: Arc<WsIoServerNamespace>,
        request_uri: Uri,
    ) -> (
        Arc<Self>,
        tokio::sync::mpsc::Receiver<Arc<Message>>,
        tokio::sync::mpsc::Receiver<WsIoPacket>,
    ) {
        let channel_capacity = namespace.config.channel_capacity;
        let (event_queue_tx, event_queue_rx) = tokio::sync::mpsc::channel(channel_capacity);
        let (message_tx, message_rx) = tokio::sync::mpsc::channel(channel_capacity);
        let id = NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed);

        #[cfg(feature = "tracing")]
        tracing::debug!(
            connection_id = id,
            namespace = %namespace.path(),
            request_path = request_uri.path(),
            "creating server connection"
        );

        (
            Arc::new(Self {
                cancel_token: namespace.cancel_token.child_token(),
                event_dispatcher_task: tokio::sync::Mutex::new(None),
                event_queue_tx,
                event_registry: WsIoEventRegistry::new(),
                #[cfg(feature = "connection-extensions")]
                extensions: ConnectionExtensions::new(),
                headers,
                id,
                init_timeout_task: tokio::sync::Mutex::new(None),
                joined_rooms: parking_lot::Mutex::new(HashSet::default()),
                message_tx,
                namespace,
                on_close_handler: tokio::sync::Mutex::new(None),
                request_uri,
                state: AtomicEnumCell::new(ConnectionState::Created),
            }),
            message_rx,
            event_queue_rx,
        )
    }

    #[inline]
    async fn handle_event_packet(self: &Arc<Self>, packet: WsIoPacket) -> Result<()> {
        #[cfg(feature = "tracing")]
        tracing::trace!(
            connection_id = self.id,
            event = packet.key.as_deref().unwrap_or_default(),
            has_data = packet.data.is_some(),
            "received client event packet"
        );

        select! {
            biased;
            () = self.cancel_token.cancelled() => Ok(()),
            result = self.event_queue_tx.send(packet) => result.map_err(|_| anyhow!("event dispatcher is closed")),
        }
    }

    async fn handle_init_packet(self: &Arc<Self>, packet_data: Option<&[u8]>) -> Result<()> {
        self.state
            .try_transition(ConnectionState::AwaitingInit, ConnectionState::Initiating)
            .map_err(|error| {
                #[cfg(feature = "tracing")]
                tracing::debug!(
                    connection_id = self.id,
                    state = ?error.actual,
                    "received init packet in invalid server connection state"
                );

                anyhow!("Received init packet in invalid state: {:?}", error.actual)
            })?;

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "received client init packet");

        abort_locked_task(&self.init_timeout_task).await;

        if let Some(init_response_handler) = &self.namespace.config.init_response_handler {
            match timeout(
                self.namespace.config.init_response_handler_timeout,
                init_response_handler(Arc::clone(self), packet_data, &self.namespace.config.packet_codec),
            )
            .await
            {
                Ok(result) => result?,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(
                        connection_id = self.id,
                        error = %err,
                        "server init response handler timed out"
                    );

                    return Err(err.into());
                },
            }
        }

        self.state
            .try_transition(ConnectionState::Initiating, ConnectionState::Activating)?;

        if let Some(middleware) = &self.namespace.config.middleware {
            match timeout(
                self.namespace.config.middleware_execution_timeout,
                middleware(Arc::clone(self)),
            )
            .await
            {
                Ok(result) => result?,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(connection_id = self.id, error = %err, "server middleware timed out");
                    return Err(err.into());
                },
            }

            // Abort before on-connect if middleware closed the connection.
            self.state.ensure(ConnectionState::Activating, |state| {
                format!("Cannot activate connection in invalid state: {state:?}")
            })?;
        }

        if let Some(on_connect_handler) = &self.namespace.config.on_connect_handler {
            match timeout(
                self.namespace.config.on_connect_handler_timeout,
                on_connect_handler(Arc::clone(self)),
            )
            .await
            {
                Ok(result) => result?,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(connection_id = self.id, error = %err, "server on-connect handler timed out");
                    return Err(err.into());
                },
            }
        }

        // Queue Ready before allowing event sends or publishing the connection.
        self.state.ensure(ConnectionState::Activating, |state| {
            format!("Cannot activate connection in invalid state: {state:?}")
        })?;

        self.send_packet(&WsIoPacket::new_ready()).await?;

        self.state
            .try_transition(ConnectionState::Activating, ConnectionState::Ready)?;

        if !self.namespace.insert_connection(self) {
            bail!("Cannot initialize connection while namespace is shutting down");
        }

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "server connection is ready");

        if let Some(on_ready_handler) = self.namespace.config.on_ready_handler.clone() {
            self.spawn_task(on_ready_handler(Arc::clone(self)));
        }

        Ok(())
    }

    async fn send_packet(&self, packet: &WsIoPacket) -> Result<()> {
        self.send_message(self.namespace.encode_packet_to_message(packet).await?)
            .await
    }

    pub(super) async fn cleanup(self: &Arc<Self>) {
        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "cleaning up server connection");

        self.state.store(ConnectionState::Closing);

        // Revoke work immediately, including when the transport closed independently.
        self.cancel_token.cancel();

        // Stop event dispatch before mutating namespace and room membership.
        let event_dispatcher_task = self.event_dispatcher_task.lock().await.take();
        if let Some(event_dispatcher_task) = event_dispatcher_task {
            event_dispatcher_task.abort();
            let _ = event_dispatcher_task.await;
        }

        self.namespace.remove_connection(self.id);

        // Closing rejects new joins; taking the same lock also waits for accepted joins to finish both index updates.
        let joined_rooms = mem::take(&mut *self.joined_rooms.lock());
        for room_name in &joined_rooms {
            self.namespace.remove_connection_id_from_room(room_name, self.id);
        }

        abort_locked_task(&self.init_timeout_task).await;

        let on_close_handler = self.on_close_handler.lock().await.take();
        if let Some(on_close_handler) = on_close_handler
            && let Err(_err) = timeout(
                self.namespace.config.on_close_handler_timeout,
                on_close_handler(Arc::clone(self)),
            )
            .await
        {
            #[cfg(feature = "tracing")]
            tracing::warn!(connection_id = self.id, error = %_err, "server close handler timed out");
        }

        self.state.store(ConnectionState::Closed);

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "server connection closed");
    }

    pub(super) async fn emit_event_message(&self, message: Arc<Message>) -> Result<()> {
        self.state.ensure(ConnectionState::Ready, |state| {
            format!("Cannot emit in invalid state: {state:?}")
        })?;

        self.send_message(message).await
    }

    pub(super) async fn handle_incoming_packet(self: &Arc<Self>, encoded_packet: Bytes) -> Result<()> {
        let packet = {
            let encoded_packet = self.namespace.config.packet_transformer.decode(encoded_packet).await?;
            match self.namespace.config.packet_codec.decode(&encoded_packet) {
                Ok(packet) => packet,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(connection_id = self.id, error = %err, "failed to decode client packet");
                    return Err(err);
                },
            }
        };

        match &packet.r#type {
            WsIoPacketType::Event => {
                if self.is_ready() {
                    return self.handle_event_packet(packet).await;
                }

                Ok(())
            },
            WsIoPacketType::Init => self.handle_init_packet(packet.data.as_deref()).await,
            _ => Ok(()),
        }
    }

    pub(super) async fn init(self: &Arc<Self>) -> Result<()> {
        self.state.ensure(ConnectionState::Created, |state| {
            format!("Cannot init connection in invalid state: {state:?}")
        })?;

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "initializing server connection");

        let init_request_data = if let Some(init_request_handler) = &self.namespace.config.init_request_handler {
            match timeout(
                self.namespace.config.init_request_handler_timeout,
                init_request_handler(Arc::clone(self), &self.namespace.config.packet_codec),
            )
            .await
            {
                Ok(result) => result?,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(
                        connection_id = self.id,
                        error = %err,
                        "server init request handler timed out"
                    );

                    return Err(err.into());
                },
            }
        } else {
            None
        };

        self.state
            .try_transition(ConnectionState::Created, ConnectionState::AwaitingInit)?;

        let connection = Arc::clone(self);
        *self.init_timeout_task.lock().await = Some(tokio::task::spawn(async move {
            sleep(connection.namespace.config.init_response_timeout).await;
            if connection.state.is(ConnectionState::AwaitingInit) {
                #[cfg(feature = "tracing")]
                tracing::warn!(
                    connection_id = connection.id,
                    "timed out waiting for client init response packet"
                );

                connection.close();
            }
        }));

        self.send_packet(&WsIoPacket::new_init(init_request_data)).await
    }

    pub(super) async fn send_message(&self, message: Arc<Message>) -> Result<()> {
        Ok(self.message_tx.send(message).await?)
    }

    pub(super) async fn start_event_dispatcher(
        self: &Arc<Self>,
        mut event_queue_rx: tokio::sync::mpsc::Receiver<WsIoPacket>,
    ) {
        let cancel_token = self.cancel_token();
        let connection = Arc::clone(self);
        *self.event_dispatcher_task.lock().await = Some(tokio::task::spawn(async move {
            let dispatcher = async {
                loop {
                    let event_packet = select! {
                        biased;
                        () = cancel_token.cancelled() => break,
                        event_packet = event_queue_rx.recv() => event_packet,
                    };

                    let Some(event_packet) = event_packet else {
                        break;
                    };

                    if !connection.is_ready() {
                        break;
                    }

                    let Some(event) = event_packet.key else {
                        continue;
                    };

                    if let Err(_err) = connection
                        .event_registry
                        .dispatch_event_packet(
                            Arc::clone(&connection),
                            event,
                            &connection.namespace.config.packet_codec,
                            event_packet.data,
                            &cancel_token,
                        )
                        .await
                    {
                        #[cfg(feature = "tracing")]
                        tracing::warn!(
                            connection_id = connection.id,
                            error = %_err,
                            "server event dispatcher failed; closing connection"
                        );

                        connection.close();
                        break;
                    }
                }
            };

            if AssertUnwindSafe(dispatcher).catch_unwind().await.is_err() {
                #[cfg(feature = "tracing")]
                tracing::error!(
                    connection_id = connection.id,
                    "server event dispatcher panicked; closing connection"
                );

                connection.close();
            }
        }));
    }

    /// Requests transport closure without sending a ws.io protocol Disconnect.
    ///
    /// Unlike [`Self::disconnect`], this allows a running ws.io client to reconnect
    /// automatically. Event dispatch and managed tasks are signaled to stop immediately.
    /// This method does not wait for transport shutdown or connection cleanup.
    pub fn close(&self) {
        let Ok(_previous) = self.state.try_update(|state| match state {
            ConnectionState::Closed | ConnectionState::Closing => None,
            ConnectionState::Activating
            | ConnectionState::AwaitingInit
            | ConnectionState::Created
            | ConnectionState::Initiating
            | ConnectionState::Ready => Some(ConnectionState::Closing),
        }) else {
            return;
        };

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, state = ?_previous, "closing server connection");

        // Revoke event dispatch and managed tasks before waiting for transport shutdown.
        self.cancel_token.cancel();

        // Best effort: if the queue is full, cancellation still ends the transport after the grace period.
        let _ = self.message_tx.try_send(Arc::new(Message::Close(None)));
    }

    /// Attempts to queue a protocol Disconnect within `disconnect_timeout`, then requests closure.
    ///
    /// Packet transformation and queue backpressure share this timeout. Transport shutdown has
    /// a separate grace period of the same duration. Peer receipt is not guaranteed.
    pub async fn disconnect(&self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "disconnecting server connection");

        let disconnect_packet = WsIoPacket::new_disconnect();
        let cancel_token = self.cancel_token();
        select! {
            biased;
            () = cancel_token.cancelled() => {},
            _ = timeout(
                self.namespace.config.disconnect_timeout,
                self.send_packet(&disconnect_packet),
            ) => {},
        }

        self.close();
    }

    /// Encodes and queues an event without waiting for peer receipt.
    ///
    /// The transformed packet must fit the configured outgoing message limit.
    /// Success is not a delivery acknowledgement.
    pub async fn emit<D: Serialize>(&self, event: impl AsRef<str>, data: Option<&D>) -> Result<()> {
        self.emit_event_message(
            self.namespace
                .encode_packet_to_message(&WsIoPacket::new_event(
                    event.as_ref(),
                    data.map(|data| self.namespace.config.packet_codec.encode_data(data))
                        .transpose()?,
                ))
                .await?,
        )
        .await
    }

    #[inline]
    pub fn except(
        self: &Arc<Self>,
        room_names: impl IntoIterator<Item = impl Into<String>>,
    ) -> WsIoServerNamespaceBroadcastOperator {
        self.namespace.except(room_names).except_connection_ids([self.id])
    }

    #[cfg(feature = "connection-extensions")]
    pub fn extensions(&self) -> &ConnectionExtensions {
        &self.extensions
    }

    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn is_ready(&self) -> bool {
        self.state.is(ConnectionState::Ready)
    }

    /// Joins rooms unless the connection is closing or closed.
    #[inline]
    pub fn join(self: &Arc<Self>, room_names: impl IntoIterator<Item = impl Into<String>>) {
        for room_name in room_names {
            let room_name = room_name.into();

            #[cfg(feature = "tracing")]
            let logged_room_name = room_name.clone();

            {
                let mut joined_rooms = self.joined_rooms.lock();
                if matches!(self.state.get(), ConnectionState::Closing | ConnectionState::Closed) {
                    return;
                }

                // Keep the lock order consistent with leave: connection rooms, then namespace rooms.
                self.namespace.add_connection_id_to_room(&room_name, self.id);
                joined_rooms.insert(room_name);
            }

            #[cfg(feature = "tracing")]
            tracing::trace!(connection_id = self.id, room = %logged_room_name, "connection joined room");
        }
    }

    #[inline]
    pub fn leave(self: &Arc<Self>, room_names: impl IntoIterator<Item = impl Into<String>>) {
        for room_name in room_names {
            let room_name = room_name.into();
            {
                let mut joined_rooms = self.joined_rooms.lock();
                self.namespace.remove_connection_id_from_room(&room_name, self.id);
                joined_rooms.remove(&room_name);
            }

            #[cfg(feature = "tracing")]
            tracing::trace!(connection_id = self.id, room = %room_name, "connection left room");
        }
    }

    pub fn namespace(&self) -> Arc<WsIoServerNamespace> {
        Arc::clone(&self.namespace)
    }

    #[inline]
    pub fn off(&self, event: impl AsRef<str>) {
        self.event_registry.off(event.as_ref());
    }

    #[inline]
    pub fn off_by_handler_id(&self, event: impl AsRef<str>, handler_id: u32) {
        self.event_registry.off_by_handler_id(event.as_ref(), handler_id);
    }

    #[inline]
    pub fn on<H, Fut, D>(&self, event: impl AsRef<str>, handler: H) -> u32
    where
        H: Fn(Arc<WsIoServerConnection>, Arc<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
        D: DeserializeOwned + Send + Sync + 'static,
    {
        self.event_registry.on(event.as_ref(), handler)
    }

    pub async fn on_close<H, Fut>(&self, handler: H)
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        *self.on_close_handler.lock().await = Some(Box::new(move |connection| Box::pin(handler(connection))));
    }

    pub fn request_uri(&self) -> &Uri {
        &self.request_uri
    }

    /// Returns the server if its runtime is still alive.
    ///
    /// Holding a connection does not keep the server runtime alive.
    pub fn server(&self) -> Option<WsIoServer> {
        self.namespace.server()
    }

    #[inline]
    pub fn to(
        self: &Arc<Self>,
        room_names: impl IntoIterator<Item = impl Into<String>>,
    ) -> WsIoServerNamespaceBroadcastOperator {
        self.namespace.to(room_names).except_connection_ids([self.id])
    }
}

static NEXT_CONNECTION_ID: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        sync::atomic::AtomicUsize,
        time::Duration,
    };

    use async_trait::async_trait;
    use futures_util::poll;
    use tokio::{
        sync::Semaphore,
        time::advance,
    };

    use super::*;
    use crate::{
        core::packet::{
            codecs::WsIoPacketCodec,
            transformers::{
                WsIoPacketTransformer,
                custom::WsIoPacketCustomTransformer,
            },
        },
        namespace::builder::WsIoServerNamespaceBuilder,
        test_support::{
            TEST_TIMEOUT,
            park_until_dropped,
        },
    };

    #[derive(Debug, Clone, Copy)]
    enum SetupStage {
        InitRequest,
        InitResponse,
        Middleware,
        OnConnect,
    }

    struct ReadyGateTransformer {
        started_tx: tokio::sync::mpsc::UnboundedSender<()>,
        release: Arc<Semaphore>,
    }

    #[async_trait]
    impl WsIoPacketCustomTransformer for ReadyGateTransformer {
        async fn decode(&self, bytes: &[u8]) -> Result<Bytes> {
            Ok(Bytes::copy_from_slice(bytes))
        }

        async fn encode(&self, bytes: &[u8]) -> Result<Bytes> {
            if matches!(WsIoPacketCodec::Msgpack.decode(bytes)?.r#type, WsIoPacketType::Ready) {
                self.started_tx.send(()).unwrap();
                self.release.acquire().await?.forget();
            }

            Ok(Bytes::copy_from_slice(bytes))
        }
    }

    fn new_connection(
        configure: impl FnOnce(WsIoServerNamespaceBuilder) -> WsIoServerNamespaceBuilder,
    ) -> (
        WsIoServer,
        Arc<WsIoServerConnection>,
        tokio::sync::mpsc::Receiver<Arc<Message>>,
        tokio::sync::mpsc::Receiver<WsIoPacket>,
    ) {
        let server = WsIoServer::builder().channel_capacity(1).build().unwrap();
        let (connection, messages, events) = WsIoServerConnection::new(
            HeaderMap::new(),
            configure(server.new_namespace_builder("/test")).register().unwrap(),
            Uri::from_static("/ws.io"),
        );

        (server, connection, messages, events)
    }

    async fn incoming(connection: &Arc<WsIoServerConnection>, packet: WsIoPacket) -> Result<()> {
        let config = &connection.namespace.config;
        let encoded_packet = config
            .packet_transformer
            .encode(config.packet_codec.encode(&packet)?)
            .await?;

        connection.handle_incoming_packet(encoded_packet).await
    }

    async fn decode_message(connection: &WsIoServerConnection, message: &Message) -> WsIoPacket {
        let Message::Binary(bytes) = message else {
            panic!("expected a binary packet")
        };

        let config = &connection.namespace.config;
        let bytes = config.packet_transformer.decode(bytes.clone()).await.unwrap();
        config.packet_codec.decode(&bytes).unwrap()
    }

    async fn ready(connection: &Arc<WsIoServerConnection>, messages: &mut tokio::sync::mpsc::Receiver<Arc<Message>>) {
        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        incoming(connection, WsIoPacket::new_init(None)).await.unwrap();
        let packet = decode_message(connection, &messages.try_recv().unwrap()).await;
        assert!(matches!(packet.r#type, WsIoPacketType::Ready));
    }

    async fn stall_or_fail(stalls: bool, message: &'static str) -> Result<()> {
        if stalls {
            pending::<()>().await;
        }

        bail!(message)
    }

    #[tokio::test]
    async fn handshake_rejects_out_of_order_packets_and_gates_events_until_ready() {
        let (_server, connection, mut messages, mut events) = new_connection(|builder| builder);
        assert!(incoming(&connection, WsIoPacket::new_init(None)).await.is_err());
        // Ready is a server-to-client packet: receiving it must not activate a server connection.
        incoming(&connection, WsIoPacket::new_ready()).await.unwrap();
        assert_eq!(connection.state.get(), ConnectionState::Created);
        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        assert!(connection.init().await.is_err());
        incoming(&connection, WsIoPacket::new_event("early", None))
            .await
            .unwrap();

        assert!(events.try_recv().is_err());
        incoming(&connection, WsIoPacket::new_init(None)).await.unwrap();
        messages.try_recv().unwrap();
        assert!(connection.is_ready());
        assert_eq!(connection.namespace.connection_count(), 1);
        assert!(incoming(&connection, WsIoPacket::new_init(None)).await.is_err());
        incoming(&connection, WsIoPacket::new_event("accepted", None))
            .await
            .unwrap();

        assert_eq!(events.try_recv().unwrap().key.as_deref(), Some("accepted"));
        connection.close();
        assert!(connection.emit("e", None::<&()>).await.is_err());
        assert!(incoming(&connection, WsIoPacket::new_init(None)).await.is_err());
        connection.cleanup().await;
        assert_eq!(connection.namespace.connection_count(), 0);
        assert_eq!(connection.server().unwrap().connection_count(), 0);
    }

    #[tokio::test]
    async fn ready_is_queued_before_activation_and_broadcast_visibility() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(Semaphore::new(0));
        let (_server, connection, mut messages, _) = new_connection(|builder| {
            builder
                .packet_codec(WsIoPacketCodec::Msgpack)
                .packet_transformer(WsIoPacketTransformer::custom(Arc::new(ReadyGateTransformer {
                    started_tx,
                    release: Arc::clone(&release),
                })))
        });

        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        let connection_clone = Arc::clone(&connection);
        let handshake =
            tokio::task::spawn(async move { incoming(&connection_clone, WsIoPacket::new_init(None)).await });
        assert_eq!(timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap(), Some(()));

        assert_eq!(connection.state.get(), ConnectionState::Activating);
        assert_eq!(connection.namespace.connection_count(), 0);
        timeout(TEST_TIMEOUT, connection.namespace.emit::<()>("before-ready", None))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));

        release.add_permits(1);
        timeout(TEST_TIMEOUT, handshake).await.unwrap().unwrap().unwrap();
        assert!(connection.is_ready());
        assert_eq!(connection.namespace.connection_count(), 1);
        let ready = decode_message(&connection, &messages.try_recv().unwrap()).await;
        assert!(matches!(ready.r#type, WsIoPacketType::Ready));

        timeout(TEST_TIMEOUT, connection.namespace.emit::<()>("after-ready", None))
            .await
            .unwrap()
            .unwrap();

        let event = decode_message(&connection, &messages.try_recv().unwrap()).await;
        assert!(matches!(event.r#type, WsIoPacketType::Event));
        assert_eq!(event.key.as_deref(), Some("after-ready"));
        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));

        timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert_eq!(connection.namespace.connection_count(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn missing_init_response_expires_but_ready_disarms_watchdog() {
        let (_server, connection, mut messages, _) =
            new_connection(|builder| builder.init_response_timeout(Duration::from_secs(1)));

        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        timeout(TEST_TIMEOUT, connection.cancel_token.cancelled())
            .await
            .unwrap();

        assert_eq!(connection.state.get(), ConnectionState::Closing);
        connection.cleanup().await;
        let (_server, connection, mut messages, _) =
            new_connection(|builder| builder.init_response_timeout(Duration::from_secs(1)));

        ready(&connection, &mut messages).await;
        advance(Duration::from_secs(2)).await;
        tokio::task::yield_now().await;
        assert!(connection.is_ready());
        assert!(!connection.cancel_token.is_cancelled());
        assert!(connection.init_timeout_task.lock().await.is_none());
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    #[expect(
        closure_returning_async_block,
        reason = "an async closure would borrow its captures, which the `Fn -> Fut` bound rejects"
    )]
    async fn setup_errors_and_timeouts_do_not_register_connections() {
        // Every awaited setup phase has its own failure/timeout boundary.
        for stage in [
            SetupStage::InitRequest,
            SetupStage::InitResponse,
            SetupStage::Middleware,
            SetupStage::OnConnect,
        ] {
            for stalls in [false, true] {
                let (_server, connection, mut messages, _) = new_connection(|builder| {
                    let namespace_builder = builder
                        .init_request_handler_timeout(Duration::from_secs(1))
                        .init_response_handler_timeout(Duration::from_secs(1))
                        .middleware_execution_timeout(Duration::from_secs(1))
                        .on_connect_handler_timeout(Duration::from_secs(1));

                    match stage {
                        SetupStage::InitRequest => namespace_builder.with_init_request(move |_| async move {
                            stall_or_fail(stalls, "init request failed").await.map(|()| None::<()>)
                        }),
                        SetupStage::InitResponse => namespace_builder
                            .with_init_response(move |_, _: Option<()>| stall_or_fail(stalls, "init response failed")),
                        SetupStage::Middleware => {
                            namespace_builder.with_middleware(move |_| stall_or_fail(stalls, "middleware failed"))
                        },
                        SetupStage::OnConnect => {
                            namespace_builder.on_connect(move |_| stall_or_fail(stalls, "on connect failed"))
                        },
                    }
                });

                if matches!(stage, SetupStage::InitRequest) {
                    assert!(
                        timeout(TEST_TIMEOUT, connection.init()).await.unwrap().is_err(),
                        "{stage:?}, stalls: {stalls}"
                    );
                } else {
                    connection.init().await.unwrap();
                    messages.try_recv().unwrap();
                    assert!(
                        timeout(TEST_TIMEOUT, incoming(&connection, WsIoPacket::new_init(None)))
                            .await
                            .unwrap()
                            .is_err(),
                        "{stage:?}, stalls: {stalls}"
                    );
                }

                assert!(!connection.is_ready(), "{stage:?}, stalls: {stalls}");
                assert!(messages.try_recv().is_err(), "{stage:?}, stalls: {stalls}");
                assert_eq!(
                    connection.namespace.connection_count(),
                    0,
                    "{stage:?}, stalls: {stalls}"
                );

                assert_eq!(
                    connection.server().unwrap().connection_count(),
                    0,
                    "{stage:?}, stalls: {stalls}"
                );

                connection.cleanup().await;
            }
        }
    }

    #[tokio::test]
    async fn closing_inside_middleware_cannot_resurrect_connection() {
        let (_server, connection, mut messages, _) = new_connection(|builder| {
            builder.with_middleware(async move |connection| {
                connection.close();
                Ok(())
            })
        });

        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        assert!(incoming(&connection, WsIoPacket::new_init(None)).await.is_err());
        assert_eq!(connection.state.get(), ConnectionState::Closing);
        assert_eq!(connection.namespace.connection_count(), 0);
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn full_queues_do_not_block_disconnect_or_event_waiters() {
        let (_server, connection, mut messages, mut events) =
            new_connection(|builder| builder.disconnect_timeout(Duration::from_secs(1)));

        ready(&connection, &mut messages).await;
        connection
            .send_message(Arc::new(Message::Binary(Bytes::new())))
            .await
            .unwrap();

        incoming(&connection, WsIoPacket::new_event("first", None))
            .await
            .unwrap();

        let mut blocked = Box::pin(incoming(&connection, WsIoPacket::new_event("blocked", None)));
        assert!(poll!(&mut blocked).is_pending());
        timeout(TEST_TIMEOUT, connection.disconnect()).await.unwrap();
        timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert!(connection.cancel_token.is_cancelled());
        assert_eq!(events.try_recv().unwrap().key.as_deref(), Some("first"));
        assert!(events.try_recv().is_err());
        connection.cleanup().await;
    }

    #[tokio::test]
    async fn cleanup_stops_dispatch_and_removes_membership_before_close_hook() {
        let (_server, connection, mut messages, events) = new_connection(|builder| builder);
        ready(&connection, &mut messages).await;
        connection.join(["room"]);
        let closes = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&closes);
        connection
            .on_close(move |connection| {
                let observed = Arc::clone(&observed);
                async move {
                    assert_eq!(connection.namespace.connection_count(), 0);
                    assert!(connection.joined_rooms.lock().is_empty());
                    observed.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            })
            .await;

        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (alive_tx, mut alive_rx) = tokio::sync::mpsc::unbounded_channel();
        let id = connection.on("e", move |_, _: Arc<()>| {
            park_until_dropped(started_tx.clone(), alive_tx.clone())
        });

        connection.start_event_dispatcher(events).await;
        incoming(&connection, WsIoPacket::new_event("e", None)).await.unwrap();
        timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();

        connection.off_by_handler_id("e", id);
        // Transport failure can enter cleanup without close() running first.
        assert!(!connection.cancel_token.is_cancelled());
        timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert!(connection.cancel_token.is_cancelled());
        assert_eq!(
            alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );

        // Cleanup is idempotent: the close hook must not run twice.
        connection.cleanup().await;
        assert_eq!(closes.load(Ordering::SeqCst), 1);
        assert_eq!(connection.server().unwrap().connection_count(), 0);
        assert!(connection.event_dispatcher_task.lock().await.is_none());
        assert_eq!(connection.state.get(), ConnectionState::Closed);
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_close_hook_is_bounded_by_timeout() {
        let (_server, connection, _, _) =
            new_connection(|builder| builder.on_close_handler_timeout(Duration::from_secs(1)));

        connection
            .on_close(async |_| {
                pending::<()>().await;
                Ok(())
            })
            .await;

        timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert_eq!(connection.state.get(), ConnectionState::Closed);
    }

    #[tokio::test]
    async fn setup_hooks_run_in_order_and_ready_hook_observes_published_connection() {
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let init_order = Arc::clone(&order);
        let middleware_order = Arc::clone(&order);
        let connect_order = Arc::clone(&order);
        let (ready_tx, mut ready_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_server, connection, mut messages, _) = new_connection(|builder| {
            builder
                .with_init_request(async |_| Ok(Some(7_u32)))
                .with_init_response(move |_, data: Option<u32>| {
                    let order = Arc::clone(&init_order);
                    async move {
                        assert_eq!(data, Some(8));
                        order.lock().unwrap().push("init");
                        Ok(())
                    }
                })
                .with_middleware(move |_| {
                    let order = Arc::clone(&middleware_order);
                    async move {
                        order.lock().unwrap().push("middleware");
                        Ok(())
                    }
                })
                .on_connect(move |_| {
                    let order = Arc::clone(&connect_order);
                    async move {
                        order.lock().unwrap().push("connect");
                        Ok(())
                    }
                })
                .on_ready(move |connection| {
                    let ready_tx = ready_tx.clone();
                    async move {
                        ready_tx
                            .send((connection.is_ready(), connection.namespace.connection_count()))
                            .unwrap();

                        Ok(())
                    }
                })
        });

        connection.init().await.unwrap();
        let packet = decode_message(&connection, &messages.try_recv().unwrap()).await;
        assert_eq!(
            connection
                .namespace
                .config
                .packet_codec
                .decode_data::<u32>(&packet.data.unwrap())
                .unwrap(),
            7
        );

        incoming(
            &connection,
            WsIoPacket::new_init(Some(
                connection.namespace.config.packet_codec.encode_data(&8_u32).unwrap(),
            )),
        )
        .await
        .unwrap();

        messages.try_recv().unwrap();
        assert_eq!(
            timeout(TEST_TIMEOUT, ready_rx.recv()).await.unwrap().unwrap(),
            (true, 1)
        );

        assert_eq!(*order.lock().unwrap(), ["init", "middleware", "connect"]);
        assert!(incoming(&connection, WsIoPacket::new_init(None)).await.is_err());
        connection.cleanup().await;
        assert!(ready_rx.try_recv().is_err());
        assert_eq!(*order.lock().unwrap(), ["init", "middleware", "connect"]);
    }

    #[tokio::test]
    async fn close_cancels_managed_work_before_cleanup() {
        let (_server, connection, _, _) = new_connection(|builder| builder);
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (alive_tx, mut alive_rx) = tokio::sync::mpsc::unbounded_channel();
        connection.spawn_task(park_until_dropped(started_tx, alive_tx));
        timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        connection.close();
        assert!(timeout(TEST_TIMEOUT, alive_rx.recv()).await.unwrap().is_none());
        connection.cleanup().await;
    }

    #[tokio::test]
    async fn cleanup_aborts_pending_init_response_watchdog() {
        let (_server, connection, mut messages, _) = new_connection(|builder| builder);
        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        let watchdog = connection
            .init_timeout_task
            .lock()
            .await
            .as_ref()
            .unwrap()
            .abort_handle();

        assert!(!watchdog.is_finished());
        connection.cleanup().await;
        assert!(connection.init_timeout_task.lock().await.is_none());
        timeout(TEST_TIMEOUT, async {
            while !watchdog.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();

        assert_eq!(connection.state.get(), ConnectionState::Closed);
    }
}
