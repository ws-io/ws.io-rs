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
    time::Duration,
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
        timeout_at,
    },
};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

#[cfg(feature = "connection-extensions")]
pub mod extensions;

#[cfg(feature = "connection-extensions")]
use self::extensions::ConnectionExtensions;
use crate::{
    WsIoServer,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        event::registry::WsIoEventRegistry,
        packet::{
            WsIoPacket,
            WsIoPacketType,
        },
        traits::task::spawner::TaskSpawner,
        transport::{
            PendingEvent,
            PendingEventBudget,
        },
        types::BoxAsyncUnaryResultHandler,
        utils::call_catching_unwind,
    },
    namespace::{
        WsIoServerNamespace,
        operators::broadcast::WsIoServerNamespaceBroadcastOperator,
    },
};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, IntoPrimitive, PartialEq, TryFromPrimitive)]
enum ConnectionState {
    AwaitingInit,
    Closed,
    Closing,
    Created,
    Initiating,
    Ready,
}

pub struct WsIoServerConnection {
    cancel_token: CancellationToken,
    event_dispatcher_task: parking_lot::Mutex<Option<tokio::task::JoinHandle<()>>>,
    event_queue_tx: tokio::sync::mpsc::Sender<PendingEvent>,
    event_registry: WsIoEventRegistry<WsIoServerConnection>,
    #[cfg(feature = "connection-extensions")]
    extensions: ConnectionExtensions,
    headers: HeaderMap,
    id: u64,
    init_timeout_task: parking_lot::Mutex<Option<tokio::task::JoinHandle<()>>>,
    joined_rooms: parking_lot::Mutex<HashSet<String>>,
    message_tx: tokio::sync::mpsc::Sender<Message>,
    namespace: Arc<WsIoServerNamespace>,
    on_close_handler: parking_lot::Mutex<Option<BoxAsyncUnaryResultHandler<Self>>>,
    pending_event_budget: PendingEventBudget,
    request_uri: Uri,
    state: AtomicEnumCell<ConnectionState>,
}

impl FmtDebug for WsIoServerConnection {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        fn describe<T>(slot: &parking_lot::Mutex<Option<T>>, present: &'static str) -> &'static str {
            match slot.try_lock() {
                Some(value) if value.is_some() => present,
                Some(_) => "<none>",
                None => "<locked>",
            }
        }

        let event_dispatcher_task = describe(&self.event_dispatcher_task, "<task>");
        let init_timeout_task = describe(&self.init_timeout_task, "<task>");
        let on_close_handler = describe(&self.on_close_handler, "<handler>");

        let mut debug = f.debug_struct("WsIoServerConnection");
        debug
            .field("id", &self.id)
            .field("state", &self.state)
            .field("request_path", &self.request_uri.path())
            .field("header_count", &self.headers.len())
            .field("message_tx", &self.message_tx)
            .field("event_queue_tx", &self.event_queue_tx)
            .field("pending_event_budget", &self.pending_event_budget)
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
        tokio::sync::mpsc::Receiver<Message>,
        tokio::sync::mpsc::Receiver<PendingEvent>,
    ) {
        let channel_capacity = namespace.config.settings.channel_capacity;
        let (event_queue_tx, event_queue_rx) = tokio::sync::mpsc::channel(channel_capacity);
        let (message_tx, message_rx) = tokio::sync::mpsc::channel(channel_capacity);
        let id = NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed);
        let pending_event_budget = PendingEventBudget::new(namespace.config.settings.max_pending_event_bytes);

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
                event_dispatcher_task: parking_lot::Mutex::new(None),
                event_queue_tx,
                event_registry: WsIoEventRegistry::new(),
                #[cfg(feature = "connection-extensions")]
                extensions: ConnectionExtensions::new(),
                headers,
                id,
                init_timeout_task: parking_lot::Mutex::new(None),
                joined_rooms: parking_lot::Mutex::new(HashSet::default()),
                message_tx,
                namespace,
                on_close_handler: parking_lot::Mutex::new(None),
                pending_event_budget,
                request_uri,
                state: AtomicEnumCell::new(ConnectionState::Created),
            }),
            message_rx,
            event_queue_rx,
        )
    }

    #[inline]
    async fn handle_event_packet(&self, packet: WsIoPacket, decoded_len: usize) -> WsIoResult<()> {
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
            result = async {
                let permit = self.pending_event_budget.acquire(decoded_len).await;
                self.event_queue_tx.send((packet, permit)).await
            } => result.map_err(|_| WsIoError::invalid_state("dispatch event", ConnectionState::Closed)),
        }
    }

    async fn handle_init_packet(self: &Arc<Self>, packet_data: Option<&[u8]>) -> WsIoResult<()> {
        self.state
            .try_transition(ConnectionState::AwaitingInit, ConnectionState::Initiating)
            .map_err(|error| {
                #[cfg(feature = "tracing")]
                tracing::debug!(
                    connection_id = self.id,
                    state = ?error.actual,
                    "received init packet in invalid server connection state"
                );

                WsIoError::Protocol(format!("Received init packet in invalid state: {:?}", error.actual))
            })?;

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "received client init packet");

        let init_timeout_task = self.init_timeout_task.lock().take();
        if let Some(init_timeout_task) = init_timeout_task {
            init_timeout_task.abort();
        }

        if let Some(init_response_handler) = &self.namespace.config.init_response_handler {
            self.with_timeout(
                "init response handler",
                self.namespace.config.settings.init_response_handler_timeout,
                init_response_handler(
                    Arc::clone(self),
                    packet_data,
                    &self.namespace.config.settings.packet_codec,
                ),
            )
            .await?;
        }

        self.ensure_state(ConnectionState::Initiating, "activate connection")?;

        if let Some(middleware) = &self.namespace.config.middleware {
            self.with_timeout(
                "middleware",
                self.namespace.config.settings.middleware_execution_timeout,
                async {
                    middleware(Arc::clone(self)).await.map_err(|source| WsIoError::Handler {
                        handler: "middleware",
                        source: source.into(),
                    })
                },
            )
            .await?;

            // Abort before on-connect if middleware closed the connection.
            self.ensure_state(ConnectionState::Initiating, "activate connection")?;
        }

        if let Some(on_connect_handler) = &self.namespace.config.on_connect_handler {
            self.with_timeout(
                "on_connect handler",
                self.namespace.config.settings.on_connect_handler_timeout,
                async {
                    on_connect_handler(Arc::clone(self))
                        .await
                        .map_err(|source| WsIoError::Handler {
                            handler: "on_connect",
                            source: source.into(),
                        })
                },
            )
            .await?;
        }

        // Queue Ready before allowing event sends or publishing the connection.
        self.ensure_state(ConnectionState::Initiating, "activate connection")?;
        self.send_packet(&WsIoPacket::new_ready()).await?;
        self.state
            .try_transition(ConnectionState::Initiating, ConnectionState::Ready)
            .map_err(|error| WsIoError::invalid_state("activate connection", error.actual))?;

        if !self.namespace.insert_connection(self) {
            return Err(WsIoError::InvalidState {
                action: "initialize connection",
                state: "namespace shutting down".to_owned(),
            });
        }

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "server connection is ready");

        if let Some(on_ready_handler) = &self.namespace.config.on_ready_handler {
            self.spawn_task(on_ready_handler(Arc::clone(self)));
        }

        Ok(())
    }

    async fn with_timeout<T>(
        &self,
        operation: &'static str,
        duration: Duration,
        future: impl Future<Output = WsIoResult<T>>,
    ) -> WsIoResult<T> {
        // Init-response, middleware, and on-connect run in the read task, which nothing else aborts
        // until `disconnect_timeout` expires, so closing must drop them here.
        let result = select! {
            biased;
            () = self.cancel_token.cancelled() => return Err(WsIoError::invalid_state(operation, self.state.get())),
            result = timeout(duration, future) => result,
        };

        result.unwrap_or_else(|_| {
            #[cfg(feature = "tracing")]
            tracing::warn!(connection_id = self.id, operation, "server setup callback timed out");
            Err(WsIoError::Timeout {
                operation,
                timeout: duration,
            })
        })
    }

    #[inline]
    fn ensure_state(&self, expected: ConnectionState, action: &'static str) -> WsIoResult<()> {
        let state = self.state.get();
        if state != expected {
            return Err(WsIoError::invalid_state(action, state));
        }

        Ok(())
    }

    async fn send_packet(&self, packet: &WsIoPacket) -> WsIoResult<()> {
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
        let event_dispatcher_task = self.event_dispatcher_task.lock().take();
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

        let init_timeout_task = self.init_timeout_task.lock().take();
        if let Some(init_timeout_task) = init_timeout_task {
            init_timeout_task.abort();
        }

        let on_close_handler = self.on_close_handler.lock().take();
        if let Some(on_close_handler) = on_close_handler {
            match timeout(
                self.namespace.config.settings.on_close_handler_timeout,
                call_catching_unwind(|| on_close_handler(Arc::clone(self))),
            )
            .await
            {
                Ok(Ok(_)) => {},
                Ok(Err(_)) => {
                    #[cfg(feature = "tracing")]
                    tracing::error!(connection_id = self.id, "server close handler panicked");
                },
                Err(_err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(connection_id = self.id, error = %_err, "server close handler timed out");
                },
            }
        }

        // Handlers may capture this connection; dropping them breaks the reference cycle.
        self.event_registry.close();
        self.state.store(ConnectionState::Closed);
        let unused_close_handler = self.on_close_handler.lock().take();
        drop(unused_close_handler);

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "server connection closed");
    }

    pub(super) async fn emit_event_message(&self, message: Message) -> WsIoResult<()> {
        self.ensure_state(ConnectionState::Ready, "emit")?;

        self.send_message(message).await
    }

    /// Queues an event without waiting; a connection that is not ready reports `Closed`.
    pub(crate) fn try_emit_event_message(
        &self,
        message: &Message,
    ) -> anyhow::Result<(), tokio::sync::mpsc::error::TrySendError<()>> {
        if !self.is_ready() {
            return Err(tokio::sync::mpsc::error::TrySendError::Closed(()));
        }

        self.message_tx.try_reserve()?.send(message.clone());
        Ok(())
    }

    pub(super) async fn handle_incoming_packet(self: &Arc<Self>, encoded_packet: Bytes) -> WsIoResult<()> {
        let (packet, decoded_len) = {
            let settings = &self.namespace.config.settings;
            let decoded_packet = settings.packet_transformer.decode(encoded_packet).await?;
            let packet = settings.packet_codec.decode(&decoded_packet).inspect_err(|_err| {
                #[cfg(feature = "tracing")]
                tracing::debug!(
                    connection_id = self.id,
                    error = _err as &(dyn std::error::Error + 'static),
                    "failed to decode client packet"
                );
            })?;

            (packet, decoded_packet.len())
        };

        match &packet.r#type {
            WsIoPacketType::Event if self.is_ready() => self.handle_event_packet(packet, decoded_len).await,
            WsIoPacketType::Init => self.handle_init_packet(packet.data.as_deref()).await,
            _ => Ok(()),
        }
    }

    pub(super) async fn init(self: &Arc<Self>) -> WsIoResult<()> {
        self.ensure_state(ConnectionState::Created, "init connection")?;

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "initializing server connection");

        let init_request_data = if let Some(init_request_handler) = &self.namespace.config.init_request_handler {
            self.with_timeout(
                "init request handler",
                self.namespace.config.settings.init_request_handler_timeout,
                init_request_handler(Arc::clone(self), &self.namespace.config.settings.packet_codec),
            )
            .await?
        } else {
            None
        };

        self.state
            .try_transition(ConnectionState::Created, ConnectionState::AwaitingInit)
            .map_err(|error| WsIoError::invalid_state("init connection", error.actual))?;

        let connection = Arc::clone(self);
        let init_timeout_task = tokio::task::spawn(async move {
            sleep(connection.namespace.config.settings.init_response_timeout).await;
            // Excludes `handle_init_packet`, which leaves AwaitingInit through the same atomic transition.
            if connection
                .state
                .try_transition(ConnectionState::AwaitingInit, ConnectionState::Closing)
                .is_ok()
            {
                #[cfg(feature = "tracing")]
                tracing::warn!(
                    connection_id = connection.id,
                    "timed out waiting for client init response packet"
                );

                connection.close_transport(ConnectionState::AwaitingInit);
            }
        });

        *self.init_timeout_task.lock() = Some(init_timeout_task);

        self.send_packet(&WsIoPacket::new_init(init_request_data)).await
    }

    pub(super) async fn send_message(&self, message: Message) -> WsIoResult<()> {
        self.message_tx
            .send(message)
            .await
            .map_err(|_| WsIoError::invalid_state("send message", ConnectionState::Closed))
    }

    pub(super) fn start_event_dispatcher(
        self: &Arc<Self>,
        mut event_queue_rx: tokio::sync::mpsc::Receiver<PendingEvent>,
    ) {
        let connection = Arc::clone(self);
        let task = tokio::task::spawn(async move {
            let dispatcher = connection.event_registry.dispatch_queued_events(
                &connection,
                &mut event_queue_rx,
                &connection.namespace.config.settings.packet_codec,
                &connection.cancel_token,
                Self::is_ready,
            );

            match AssertUnwindSafe(dispatcher).catch_unwind().await {
                Ok(Ok(())) => return,
                Ok(Err(_err)) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(
                        connection_id = connection.id,
                        error = &_err as &(dyn std::error::Error + 'static),
                        "server event dispatcher failed; closing connection"
                    );
                },
                Err(_) => {
                    #[cfg(feature = "tracing")]
                    tracing::error!(
                        connection_id = connection.id,
                        "server event dispatcher panicked; closing connection"
                    );
                },
            }

            connection.close();
        });

        *self.event_dispatcher_task.lock() = Some(task);
    }

    /// Requests transport closure without sending a ws.io protocol Disconnect.
    ///
    /// Unlike [`Self::disconnect`], this allows a running ws.io client to reconnect
    /// automatically. Event dispatch and managed tasks are signaled to stop immediately.
    /// This method does not wait for transport shutdown or connection cleanup.
    pub fn close(&self) {
        let Ok(_previous) = self.state.try_update(|state| match state {
            ConnectionState::Closed | ConnectionState::Closing => None,
            ConnectionState::AwaitingInit
            | ConnectionState::Created
            | ConnectionState::Initiating
            | ConnectionState::Ready => Some(ConnectionState::Closing),
        }) else {
            return;
        };

        self.close_transport(_previous);
    }

    /// Runs the side effects of entering Closing; the caller must have performed that transition.
    fn close_transport(&self, _previous: ConnectionState) {
        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, state = ?_previous, "closing server connection");

        // Revokes event dispatch and managed tasks; the write task then flushes the queue and sends Close.
        self.cancel_token.cancel();
    }

    /// Attempts to queue a protocol Disconnect within `disconnect_timeout`, then requests closure.
    ///
    /// Packet transformation and queue backpressure share this timeout. Peer receipt is not guaranteed.
    pub async fn disconnect(&self) {
        self.disconnect_after(
            self.send_packet(&WsIoPacket::new_disconnect()),
            tokio::time::Instant::now().checked_add(self.namespace.config.settings.disconnect_timeout),
        )
        .await;
    }

    /// Same as [`Self::disconnect`] with an already encoded Disconnect packet, queued before `deadline`.
    pub(crate) async fn disconnect_with_message(&self, message: Message, deadline: Option<tokio::time::Instant>) {
        self.disconnect_after(self.send_message(message), deadline).await;
    }

    async fn disconnect_after(
        &self,
        send_disconnect: impl Future<Output = WsIoResult<()>>,
        deadline: Option<tokio::time::Instant>,
    ) {
        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "disconnecting server connection");

        select! {
            biased;
            () = self.cancel_token.cancelled() => {},
            _ = until_deadline(deadline, send_disconnect) => {},
        }

        self.close();
    }

    /// Encodes and queues an event, waiting for queue space; success does not mean the peer received it.
    ///
    /// # Errors
    ///
    /// Fails if the event name is empty, encoding fails, the connection is not ready,
    /// or the transformed packet exceeds `max_outgoing_message_size`.
    pub async fn emit<D: Serialize>(&self, event: impl AsRef<str>, data: Option<&D>) -> WsIoResult<()> {
        let message = self.namespace.encode_event_message(event.as_ref(), data).await?;
        self.emit_event_message(message).await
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
    pub fn leave(self: &Arc<Self>, room_names: impl IntoIterator<Item = impl AsRef<str>>) {
        for room_name in room_names {
            let room_name = room_name.as_ref();
            {
                let mut joined_rooms = self.joined_rooms.lock();
                self.namespace.remove_connection_id_from_room(room_name, self.id);
                joined_rooms.remove(room_name);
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

    /// Registers an event handler and returns its ID.
    ///
    /// # Panics
    ///
    /// Panics if `event` is empty or already has a handler with a different payload type.
    #[inline]
    pub fn on<H, Fut, D>(&self, event: impl AsRef<str>, handler: H) -> u32
    where
        H: Fn(Arc<WsIoServerConnection>, Arc<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
        D: DeserializeOwned + Send + Sync + 'static,
    {
        self.event_registry.on(event.as_ref(), handler)
    }

    /// Registers a close handler. Cleanup continues if the handler unwinds or times out.
    ///
    /// Cleanup takes the handler once and drops registrations made after that point.
    /// Namespace and server shutdown wait for close handlers, so a handler that awaits
    /// shutting down its own namespace or server waits for itself until the handler timeout;
    /// use [`tokio::spawn`] for that shutdown. The connection's managed tasks are already cancelled here.
    pub fn on_close<H, Fut>(&self, handler: H)
    where
        H: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let handler: BoxAsyncUnaryResultHandler<Self> = Box::new(move |connection| Box::pin(handler(connection)));
        // Handler captures may re-enter on_close while being dropped.
        let _previous = {
            let mut close_handler = self.on_close_handler.lock();
            if self.state.is(ConnectionState::Closed) {
                return;
            }

            close_handler.replace(handler)
        };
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

/// Runs `future` until `deadline`, or without a limit when the deadline overflowed (for example a
/// `Duration::MAX` timeout); returns `None` if the deadline passed first.
pub(crate) async fn until_deadline<F: Future>(deadline: Option<tokio::time::Instant>, future: F) -> Option<F::Output> {
    match deadline {
        Some(deadline) => timeout_at(deadline, future).await.ok(),
        None => Some(future.await),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::pending,
        sync::atomic::AtomicUsize,
        time::Duration,
    };

    use anyhow::bail;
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
        async fn decode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
            Ok(Bytes::copy_from_slice(bytes))
        }

        async fn encode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
            if matches!(
                WsIoPacketCodec::Msgpack.decode(&Bytes::copy_from_slice(bytes))?.r#type,
                WsIoPacketType::Ready
            ) {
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
        tokio::sync::mpsc::Receiver<Message>,
        tokio::sync::mpsc::Receiver<PendingEvent>,
    ) {
        let server = WsIoServer::builder().channel_capacity(1).build().unwrap();
        let (connection, messages, events) = WsIoServerConnection::new(
            HeaderMap::new(),
            configure(server.new_namespace_builder("/test")).register().unwrap(),
            Uri::from_static("/ws.io"),
        );

        (server, connection, messages, events)
    }

    async fn incoming(connection: &Arc<WsIoServerConnection>, packet: WsIoPacket) -> WsIoResult<()> {
        let settings = &connection.namespace.config.settings;
        let encoded_packet = settings
            .packet_transformer
            .encode(settings.packet_codec.encode(&packet)?)
            .await?;

        connection.handle_incoming_packet(encoded_packet).await
    }

    async fn decode_message(connection: &WsIoServerConnection, message: &Message) -> WsIoPacket {
        let Message::Binary(bytes) = message else {
            panic!("expected a binary packet")
        };

        let settings = &connection.namespace.config.settings;
        let bytes = settings.packet_transformer.decode(bytes.clone()).await.unwrap();
        settings.packet_codec.decode(&bytes).unwrap()
    }

    async fn ready(connection: &Arc<WsIoServerConnection>, messages: &mut tokio::sync::mpsc::Receiver<Message>) {
        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        incoming(connection, WsIoPacket::new_init(None)).await.unwrap();
        let packet = decode_message(connection, &messages.try_recv().unwrap()).await;
        assert!(matches!(packet.r#type, WsIoPacketType::Ready));
    }

    async fn stall_or_fail(stalls: bool, message: &'static str) -> anyhow::Result<()> {
        if stalls {
            pending::<()>().await;
        }

        bail!(message)
    }

    #[test]
    fn replacing_a_close_handler_releases_its_captures_outside_the_lock() {
        struct Capture(Arc<WsIoServerConnection>);

        impl Drop for Capture {
            fn drop(&mut self) {
                assert!(self.0.on_close_handler.try_lock().is_some());
            }
        }

        let (_server, connection, _, _) = new_connection(|builder| builder);
        let capture = Capture(Arc::clone(&connection));
        connection.on_close(move |_| {
            let _ = &capture;
            std::future::ready(Ok(()))
        });

        connection.on_close(async |_| Ok(()));
        assert_eq!(Arc::strong_count(&connection), 1);
    }

    #[test]
    fn debug_omits_request_credentials() {
        let server = WsIoServer::builder().build().unwrap();
        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let headers = HeaderMap::from_iter([
            (
                http::header::COOKIE,
                http::HeaderValue::from_static("session=fake-cookie"),
            ),
            (
                http::header::AUTHORIZATION,
                http::HeaderValue::from_static("Bearer fake-bearer"),
            ),
        ]);

        let uri = Uri::from_static("/ws.io?token=fake-query-token");
        let (connection, _, _) = WsIoServerConnection::new(headers.clone(), namespace, uri.clone());

        let debug = format!("{connection:?}");
        for credential in ["fake-cookie", "fake-bearer", "fake-query-token"] {
            assert!(!debug.contains(credential));
        }

        assert_eq!(connection.headers(), &headers);
        assert_eq!(connection.request_uri(), &uri);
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

        assert_eq!(events.try_recv().unwrap().0.key.as_deref(), Some("accepted"));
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

        assert_eq!(connection.state.get(), ConnectionState::Initiating);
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
        assert!(connection.init_timeout_task.lock().is_none());
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    #[expect(
        closure_returning_async_block,
        reason = "an async closure would borrow its captures, which the `Fn -> Fut` bound rejects"
    )]
    async fn setup_errors_and_timeouts_do_not_register_connections() {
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

                let error = if matches!(stage, SetupStage::InitRequest) {
                    timeout(TEST_TIMEOUT, connection.init()).await.unwrap().unwrap_err()
                } else {
                    connection.init().await.unwrap();
                    messages.try_recv().unwrap();
                    timeout(TEST_TIMEOUT, incoming(&connection, WsIoPacket::new_init(None)))
                        .await
                        .unwrap()
                        .unwrap_err()
                };

                assert!(
                    if stalls {
                        matches!(error, WsIoError::Timeout { .. })
                    } else {
                        matches!(error, WsIoError::Handler { .. })
                    },
                    "{stage:?}, stalls: {stalls}: {error:?}"
                );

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

    #[tokio::test]
    async fn close_drops_a_running_setup_handler() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_server, connection, mut messages, _) = new_connection(|builder| {
            builder
                .on_connect_handler_timeout(Duration::from_secs(60))
                .on_connect(move |_| {
                    let (alive_tx, alive_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
                    started_tx.send(alive_rx).unwrap();
                    async move {
                        let _alive = alive_tx;
                        pending::<anyhow::Result<()>>().await
                    }
                })
        });

        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        let mut handshake = Box::pin(incoming(&connection, WsIoPacket::new_init(None)));
        assert!(poll!(&mut handshake).is_pending());
        let mut alive_rx = started_rx.try_recv().unwrap();
        connection.close();
        assert!(timeout(TEST_TIMEOUT, handshake).await.unwrap().is_err());
        assert_eq!(
            alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );

        assert!(messages.try_recv().is_err());
        assert_eq!(connection.namespace.connection_count(), 0);
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn full_queues_do_not_block_disconnect_or_event_waiters() {
        let (_server, connection, mut messages, mut events) =
            new_connection(|builder| builder.disconnect_timeout(Duration::from_secs(1)));

        ready(&connection, &mut messages).await;
        connection.send_message(Message::Binary(Bytes::new())).await.unwrap();

        incoming(&connection, WsIoPacket::new_event("first", None))
            .await
            .unwrap();

        let mut blocked = Box::pin(incoming(&connection, WsIoPacket::new_event("blocked", None)));
        assert!(poll!(&mut blocked).is_pending());
        timeout(TEST_TIMEOUT, connection.disconnect()).await.unwrap();
        timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert!(connection.cancel_token.is_cancelled());
        assert_eq!(events.try_recv().unwrap().0.key.as_deref(), Some("first"));
        assert!(events.try_recv().is_err());
        connection.cleanup().await;
    }

    #[tokio::test]
    async fn pending_event_budget_is_held_until_dispatch_finishes() {
        // Budget for exactly two encoded events (the whole decoded buffer is charged); the count limit is not the bottleneck.
        let event_size = WsIoPacketCodec::Msgpack
            .encode(&WsIoPacket::new_event(
                "e",
                Some(WsIoPacketCodec::Msgpack.encode_data(&7_u8).unwrap()),
            ))
            .unwrap()
            .len();

        let (_server, connection, mut messages, events) =
            new_connection(|builder| builder.channel_capacity(16).max_pending_event_bytes(2 * event_size));

        ready(&connection, &mut messages).await;
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(Semaphore::new(0));
        let handler_release = Arc::clone(&release);
        connection.on("e", move |_, _: Arc<u8>| {
            let started_tx = started_tx.clone();
            let release = Arc::clone(&handler_release);
            async move {
                started_tx.send(()).unwrap();
                release.acquire().await?.forget();
                Ok(())
            }
        });

        connection.start_event_dispatcher(events);
        let event = || {
            WsIoPacket::new_event(
                "e",
                Some(
                    connection
                        .namespace
                        .config
                        .settings
                        .packet_codec
                        .encode_data(&7_u8)
                        .unwrap(),
                ),
            )
        };

        incoming(&connection, event()).await.unwrap();
        timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        incoming(&connection, event()).await.unwrap();
        let mut blocked = Box::pin(incoming(&connection, event()));
        assert!(poll!(&mut blocked).is_pending());

        release.add_permits(1);
        timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        for _ in 0..2 {
            timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
            release.add_permits(1);
        }

        connection.cleanup().await;
    }

    #[tokio::test]
    async fn cleanup_stops_dispatch_and_removes_membership_before_close_hook() {
        let (_server, connection, mut messages, events) = new_connection(|builder| builder);
        ready(&connection, &mut messages).await;
        connection.join(["room"]);
        let closes = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&closes);
        connection.on_close(move |connection| {
            let observed = Arc::clone(&observed);
            async move {
                assert_eq!(connection.namespace.connection_count(), 0);
                assert!(connection.joined_rooms.lock().is_empty());
                observed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        });

        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (alive_tx, mut alive_rx) = tokio::sync::mpsc::unbounded_channel();
        let id = connection.on("e", move |_, _: Arc<()>| {
            park_until_dropped(started_tx.clone(), alive_tx.clone())
        });

        connection.start_event_dispatcher(events);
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
        assert!(connection.event_dispatcher_task.lock().is_none());
        assert_eq!(connection.state.get(), ConnectionState::Closed);
    }

    #[tokio::test]
    async fn cleanup_releases_handlers_capturing_the_connection() {
        // `None`: no close hook; otherwise the hook panics before or while returning its future.
        for panics_in_future in [None, Some(false), Some(true)] {
            let (_server, connection, _, _) = new_connection(|builder| builder);
            let captured = Arc::clone(&connection);
            connection.on("e", move |_, _: Arc<()>| {
                let _connection = Arc::clone(&captured);
                async { Ok(()) }
            });

            let calls = Arc::new(AtomicUsize::new(0));
            if let Some(panics_in_future) = panics_in_future {
                let observed = Arc::clone(&calls);
                connection.on_close(move |_| {
                    if !panics_in_future {
                        observed.fetch_add(1, Ordering::SeqCst);
                        panic!("close hook panicked before returning its future");
                    }

                    let observed = Arc::clone(&observed);
                    async move {
                        observed.fetch_add(1, Ordering::SeqCst);
                        panic!("close hook future panicked");
                    }
                });
            }

            let weak = Arc::downgrade(&connection);
            connection.cleanup().await;
            assert_eq!(calls.load(Ordering::SeqCst), usize::from(panics_in_future.is_some()));
            assert_eq!(connection.state.get(), ConnectionState::Closed);
            drop(connection);
            assert!(weak.upgrade().is_none(), "{panics_in_future:?}");
        }
    }

    #[tokio::test]
    async fn close_handlers_registered_during_or_after_cleanup_release_the_connection() {
        fn register_capturing_handler(connection: &Arc<WsIoServerConnection>) {
            let captured = Arc::clone(connection);
            connection.on_close(move |_| {
                let _ = &captured;
                std::future::ready(Ok(()))
            });
        }

        let (_server, during_cleanup, _, _) = new_connection(|builder| builder);
        during_cleanup.on_close(async |connection| {
            register_capturing_handler(&connection);
            Ok(())
        });

        during_cleanup.cleanup().await;

        let (_server, after_cleanup, _, _) = new_connection(|builder| builder);
        after_cleanup.cleanup().await;
        register_capturing_handler(&after_cleanup);

        for connection in [during_cleanup, after_cleanup] {
            let weak = Arc::downgrade(&connection);
            drop(connection);
            assert!(weak.upgrade().is_none());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_close_hook_is_bounded_by_timeout() {
        let (_server, connection, _, _) =
            new_connection(|builder| builder.on_close_handler_timeout(Duration::from_secs(1)));

        connection.on_close(async |_| {
            pending::<()>().await;
            Ok(())
        });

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
                .settings
                .packet_codec
                .decode_data::<u32>(&packet.data.unwrap())
                .unwrap(),
            7
        );

        incoming(
            &connection,
            WsIoPacket::new_init(Some(
                connection
                    .namespace
                    .config
                    .settings
                    .packet_codec
                    .encode_data(&8_u32)
                    .unwrap(),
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
    async fn namespace_shutdown_while_queueing_ready_does_not_register_connection() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(Semaphore::new(0));
        let (server, connection, mut messages, _) = new_connection(|builder| {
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

        // Setup callbacks have finished, so only the registration check can still refuse the connection.
        assert_eq!(timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap(), Some(()));
        timeout(TEST_TIMEOUT, connection.namespace().shutdown()).await.unwrap();
        release.add_permits(1);
        let error = timeout(TEST_TIMEOUT, handshake).await.unwrap().unwrap().unwrap_err();
        assert!(
            matches!(
                error,
                WsIoError::InvalidState {
                    action: "initialize connection",
                    ..
                }
            ),
            "{error:?}"
        );

        assert_eq!(connection.namespace.connection_count(), 0);
        assert_eq!(server.connection_count(), 0);
        connection.cleanup().await;
    }

    #[tokio::test]
    async fn cleanup_aborts_pending_init_response_watchdog() {
        let (_server, connection, mut messages, _) = new_connection(|builder| builder);
        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        let watchdog = connection.init_timeout_task.lock().as_ref().unwrap().abort_handle();

        assert!(!watchdog.is_finished());
        connection.cleanup().await;
        assert!(connection.init_timeout_task.lock().is_none());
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
