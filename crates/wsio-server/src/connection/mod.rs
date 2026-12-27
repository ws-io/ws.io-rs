use std::{
    fmt,
    fmt::{
        Debug as FmtDebug,
        Formatter,
    },
    mem,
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
use tokio::select;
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
            PreparedInitPacket,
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

pub(super) type IncomingEventQueue = (tokio::sync::mpsc::Sender<PendingEvent>, PendingEventBudget);

pub struct WsIoServerConnection {
    cancel_token: CancellationToken,
    event_dispatcher_task: parking_lot::Mutex<Option<tokio::task::JoinHandle<()>>>,
    event_registry: WsIoEventRegistry<WsIoServerConnection>,
    #[cfg(feature = "connection-extensions")]
    extensions: ConnectionExtensions,
    headers: HeaderMap,
    id: u64,
    init_timeout_task: parking_lot::Mutex<Option<tokio::task::JoinHandle<()>>>,
    joined_rooms: parking_lot::Mutex<HashSet<Arc<str>>>,
    message_tx: tokio::sync::mpsc::Sender<Message>,
    namespace: Arc<WsIoServerNamespace>,
    on_close_handler: parking_lot::Mutex<Option<BoxAsyncUnaryResultHandler<Self>>>,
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
    ) -> (Arc<Self>, tokio::sync::mpsc::Receiver<Message>) {
        let (message_tx, message_rx) = tokio::sync::mpsc::channel(namespace.config.settings.channel_capacity);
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
                event_dispatcher_task: parking_lot::Mutex::new(None),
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
                request_uri,
                state: AtomicEnumCell::new(ConnectionState::Created),
            }),
            message_rx,
        )
    }

    fn abort_init_timeout(&self) {
        let task = self.init_timeout_task.lock().take();
        if let Some(task) = task {
            task.abort();
        }
    }

    #[inline]
    async fn handle_event_packet(
        self: &Arc<Self>,
        packet: WsIoPacket,
        decoded_len: usize,
        event_queue: &mut Option<IncomingEventQueue>,
    ) -> WsIoResult<()> {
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
                let (event_tx, budget) = event_queue.get_or_insert_with(|| self.start_event_dispatcher());
                let permit = budget.acquire(decoded_len).await;
                event_tx.send((packet, permit)).await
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

        self.abort_init_timeout();

        let config = &self.namespace.config;
        let settings = &config.settings;
        if let Some(init_response_handler) = &config.init_response_handler {
            self.with_timeout(
                "init response handler",
                settings.init_response_handler_timeout,
                init_response_handler(Arc::clone(self), packet_data, &settings.packet_codec),
            )
            .await?;
        }

        for (handler, name, operation, duration) in [
            (
                &config.middleware,
                "middleware",
                "middleware",
                settings.middleware_execution_timeout,
            ),
            (
                &config.on_connect_handler,
                "on_connect",
                "on_connect handler",
                settings.on_connect_handler_timeout,
            ),
        ] {
            if let Some(handler) = handler {
                self.ensure_state(ConnectionState::Initiating, "activate connection")?;
                self.with_timeout(operation, duration, async {
                    handler(Arc::clone(self)).await.map_err(|source| WsIoError::Handler {
                        handler: name,
                        source: source.into(),
                    })
                })
                .await?;
            }
        }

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
            result = tokio::time::timeout(duration, future) => result,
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

        // Transport failure can reach cleanup directly without calling close().
        self.cancel_token.cancel();

        // Stop event dispatch before mutating namespace and room membership. Await rather than abort:
        // the cancellation above stops the dispatcher only after its handlers stop.
        let event_dispatcher_task = self.event_dispatcher_task.lock().take();
        if let Some(event_dispatcher_task) = event_dispatcher_task {
            let _ = event_dispatcher_task.await;
        }

        self.namespace.remove_connection(self.id);

        // Closing rejects new joins; taking the same lock also waits for accepted joins to finish both index updates.
        let joined_rooms = mem::take(&mut *self.joined_rooms.lock());
        for room_name in joined_rooms {
            self.namespace.remove_connection_id_from_room(&room_name, self.id);
        }

        self.abort_init_timeout();

        let on_close_handler = self.on_close_handler.lock().take();
        if let Some(on_close_handler) = on_close_handler {
            match tokio::time::timeout(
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

    /// Reports `Closed` outside the Ready state, including during setup.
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

    pub(super) async fn handle_incoming_packet(
        self: &Arc<Self>,
        encoded_packet: Bytes,
        event_queue: &mut Option<IncomingEventQueue>,
    ) -> WsIoResult<()> {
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
            WsIoPacketType::Event if self.is_ready() => {
                self.handle_event_packet(packet, decoded_len, event_queue).await
            },
            WsIoPacketType::Init => self.handle_init_packet(packet.data.as_deref()).await,
            _ => Ok(()),
        }
    }

    pub(super) async fn init(self: &Arc<Self>) -> WsIoResult<()> {
        self.ensure_state(ConnectionState::Created, "init connection")?;

        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, "initializing server connection");

        let settings = &self.namespace.config.settings;
        let init_request = if let Some(init_request_handler) = &self.namespace.config.init_request_handler {
            self.with_timeout(
                "init request handler",
                settings.init_request_handler_timeout,
                init_request_handler(Arc::clone(self), settings),
            )
            .await?
        } else {
            PreparedInitPacket::default()
        };

        {
            // Publish the watchdog before a concurrent Init response can take its handle.
            let mut init_timeout_task = self.init_timeout_task.lock();
            self.state
                .try_transition(ConnectionState::Created, ConnectionState::AwaitingInit)
                .map_err(|error| WsIoError::invalid_state("init connection", error.actual))?;

            let connection = Arc::clone(self);
            *init_timeout_task = Some(tokio::task::spawn(async move {
                tokio::time::sleep(connection.namespace.config.settings.init_response_timeout).await;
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

                    connection.signal_closing(ConnectionState::AwaitingInit);
                }
            }));
        }

        self.send_packet(&init_request.into_packet()?).await
    }

    pub(super) async fn send_message(&self, message: Message) -> WsIoResult<()> {
        self.message_tx
            .send(message)
            .await
            .map_err(|_| WsIoError::invalid_state("send message", ConnectionState::Closed))
    }

    fn start_event_dispatcher(self: &Arc<Self>) -> IncomingEventQueue {
        let settings = &self.namespace.config.settings;
        let (event_queue_tx, mut event_queue_rx) = tokio::sync::mpsc::channel(settings.channel_capacity);
        let budget = PendingEventBudget::new(settings.max_pending_event_bytes);
        let connection = Arc::clone(self);
        let task = tokio::task::spawn(async move {
            let dispatcher = connection.event_registry.dispatch_queued_events(
                &connection,
                &mut event_queue_rx,
                &connection.namespace.config.settings.packet_codec,
                &connection.cancel_token,
                Self::is_ready,
            );

            match call_catching_unwind(|| dispatcher).await {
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

        // Cleanup joins the read task before taking the dispatcher handle.
        *self.event_dispatcher_task.lock() = Some(task);
        (event_queue_tx, budget)
    }

    /// Signals transport closure and cancels managed tasks immediately. A running ws.io client
    /// can reconnect automatically because this sends no protocol Disconnect.
    pub fn close(&self) {
        if let Ok(previous) = self.state.try_update(|state| match state {
            ConnectionState::Closed | ConnectionState::Closing => None,
            ConnectionState::AwaitingInit
            | ConnectionState::Created
            | ConnectionState::Initiating
            | ConnectionState::Ready => Some(ConnectionState::Closing),
        }) {
            self.signal_closing(previous);
        }
    }

    fn signal_closing(&self, _previous: ConnectionState) {
        #[cfg(feature = "tracing")]
        tracing::debug!(connection_id = self.id, state = ?_previous, "closing server connection");

        self.cancel_token.cancel();
    }

    /// Attempts to queue a protocol Disconnect before requesting closure. Transformation and
    /// queueing share `disconnect_timeout`.
    pub async fn disconnect(&self) {
        self.disconnect_after(
            self.send_packet(&WsIoPacket::new_disconnect()),
            tokio::time::Instant::now().checked_add(self.namespace.config.settings.disconnect_timeout),
        )
        .await;
    }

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

    /// Waits for queue space. A successful return confirms queueing.
    ///
    /// # Errors
    ///
    /// Rejects an empty event name or an oversized payload. Requires a ready connection and an open send queue.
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

    /// Cleanup empties the rooms before its close hook runs.
    pub fn is_in_room(&self, room_name: impl AsRef<str>) -> bool {
        self.joined_rooms.lock().contains(room_name.as_ref())
    }

    pub fn is_ready(&self) -> bool {
        self.state.is(ConnectionState::Ready)
    }

    /// Joins rooms unless the connection is closing or closed.
    #[inline]
    pub fn join(self: &Arc<Self>, room_names: impl IntoIterator<Item = impl Into<String>>) {
        for room_name in room_names {
            let room_name = room_name.into();

            {
                let mut joined_rooms = self.joined_rooms.lock();
                if matches!(self.state.get(), ConnectionState::Closing | ConnectionState::Closed) {
                    return;
                }

                // Keep the lock order consistent with leave: connection rooms, then namespace rooms.
                joined_rooms.insert(self.namespace.add_connection_id_to_room(&room_name, self.id));
            }

            #[cfg(feature = "tracing")]
            tracing::trace!(connection_id = self.id, room = %room_name, "connection joined room");
        }
    }

    /// Snapshot in no particular order. Cleanup empties the rooms before its close hook runs.
    pub fn joined_rooms(&self) -> Vec<Arc<str>> {
        self.joined_rooms.lock().iter().cloned().collect()
    }

    #[inline]
    pub fn leave(self: &Arc<Self>, room_names: impl IntoIterator<Item = impl AsRef<str>>) {
        for room_name in room_names {
            let room_name = room_name.as_ref();
            {
                let mut joined_rooms = self.joined_rooms.lock();
                // Cleanup can take the local set before it removes the namespace memberships.
                if joined_rooms.remove(room_name) || self.state.is(ConnectionState::Closing) {
                    self.namespace.remove_connection_id_from_room(room_name, self.id);
                }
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

    /// Cleanup takes the handler once and drops registrations made after that point.
    /// Managed tasks are already cancelled when the handler runs. Shutdown waits for this handler,
    /// so start shutdown of the handler's own namespace or server with [`tokio::spawn`].
    /// Cleanup continues if the handler unwinds or times out.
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

/// Callers pass no deadline when `checked_add` overflows, for example with `Duration::MAX`.
pub(crate) async fn until_deadline<F: Future>(deadline: Option<tokio::time::Instant>, future: F) -> Option<F::Output> {
    match deadline {
        Some(deadline) => tokio::time::timeout_at(deadline, future).await.ok(),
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
    use tokio::sync::Semaphore;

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
        test_support::TEST_TIMEOUT,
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
    ) {
        let server = WsIoServer::builder().channel_capacity(1).build().unwrap();
        let (connection, messages) = WsIoServerConnection::new(
            HeaderMap::new(),
            configure(server.new_namespace_builder("/test")).register().unwrap(),
            Uri::from_static("/ws.io"),
        );

        (server, connection, messages)
    }

    async fn incoming(connection: &Arc<WsIoServerConnection>, packet: WsIoPacket) -> WsIoResult<()> {
        incoming_with_queue(connection, packet, &mut None).await
    }

    async fn incoming_with_queue(
        connection: &Arc<WsIoServerConnection>,
        packet: WsIoPacket,
        event_queue: &mut Option<IncomingEventQueue>,
    ) -> WsIoResult<()> {
        let settings = &connection.namespace.config.settings;
        let encoded_packet = settings
            .packet_transformer
            .encode(settings.packet_codec.encode(&packet)?)
            .await?;

        connection.handle_incoming_packet(encoded_packet, event_queue).await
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
        std::assert_matches!(packet.r#type, WsIoPacketType::Ready);
    }

    #[tokio::test]
    async fn oversized_init_request_is_rejected_before_sending() {
        let (_server, connection, mut messages) = new_connection(|builder| {
            builder
                .with_init_request(async |_| Ok(Some(Bytes::from_static(&[0; 64]))))
                .max_outgoing_message_size(32)
        });

        let error = connection.init().await.unwrap_err();
        std::assert_matches!(
            error,
            WsIoError::MessageTooLarge {
                limit: 32,
                limit_name: "max_outgoing_message_size",
                size: 71,
            }
        );

        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        assert!(!connection.is_ready());
        connection.cleanup().await;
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

        let (_server, connection, _) = new_connection(|builder| builder);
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
        let (connection, _) = WsIoServerConnection::new(headers.clone(), namespace, uri.clone());

        let debug = format!("{connection:?}");
        for credential in ["fake-cookie", "fake-bearer", "fake-query-token"] {
            assert!(!debug.contains(credential));
        }

        assert_eq!(connection.headers(), &headers);
        assert_eq!(connection.request_uri(), &uri);
    }

    #[tokio::test]
    async fn handshake_rejects_out_of_order_packets_and_gates_events_until_ready() {
        let (_server, connection, mut messages) = new_connection(|builder| builder);
        let (received, mut events) = tokio::sync::mpsc::unbounded_channel();
        connection.on("e", move |_, value: Arc<u8>| {
            std::future::ready(received.send(*value).map_err(anyhow::Error::from))
        });

        let event = |value: u8| {
            let codec = &connection.namespace.config.settings.packet_codec;
            WsIoPacket::new_event("e", Some(codec.encode_data(&value).unwrap()))
        };

        let mut event_queue = None;

        std::assert_matches!(
            incoming(&connection, WsIoPacket::new_init(None)).await,
            Err(WsIoError::Protocol(_))
        );

        // Ready is a server-to-client packet: receiving it must not activate a server connection.
        incoming(&connection, WsIoPacket::new_ready()).await.unwrap();
        assert_eq!(connection.state.get(), ConnectionState::Created);
        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        std::assert_matches!(
            connection.init().await,
            Err(WsIoError::InvalidState {
                action: "init connection",
                ..
            })
        );

        incoming_with_queue(&connection, event(1), &mut event_queue)
            .await
            .unwrap();

        incoming(&connection, WsIoPacket::new_init(None)).await.unwrap();
        messages.try_recv().unwrap();
        assert!(connection.is_ready());
        assert_eq!(connection.namespace.connection_count(), 1);
        std::assert_matches!(
            incoming(&connection, WsIoPacket::new_init(None)).await,
            Err(WsIoError::Protocol(_))
        );

        incoming_with_queue(&connection, event(2), &mut event_queue)
            .await
            .unwrap();

        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, events.recv()).await.unwrap(),
            Some(2)
        );

        assert_eq!(events.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        connection.close();
        std::assert_matches!(
            connection.emit("e", None::<&()>).await,
            Err(WsIoError::InvalidState { action: "emit", .. })
        );

        std::assert_matches!(
            incoming(&connection, WsIoPacket::new_init(None)).await,
            Err(WsIoError::Protocol(_))
        );

        connection.cleanup().await;
        assert_eq!(connection.namespace.connection_count(), 0);
        assert_eq!(connection.server().unwrap().connection_count(), 0);
    }

    #[tokio::test]
    async fn ready_is_queued_before_activation_and_broadcast_visibility() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(Semaphore::new(0));
        let (_server, connection, mut messages) = new_connection(|builder| {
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

        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap(),
            Some(())
        );

        assert_eq!(connection.state.get(), ConnectionState::Initiating);
        assert_eq!(connection.namespace.connection_count(), 0);
        tokio::time::timeout(TEST_TIMEOUT, connection.namespace.emit::<()>("before-ready", None))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));

        release.add_permits(1);
        tokio::time::timeout(TEST_TIMEOUT, handshake)
            .await
            .unwrap()
            .unwrap()
            .unwrap();

        assert!(connection.is_ready());
        assert_eq!(connection.namespace.connection_count(), 1);
        let ready = decode_message(&connection, &messages.try_recv().unwrap()).await;
        std::assert_matches!(ready.r#type, WsIoPacketType::Ready);

        tokio::time::timeout(TEST_TIMEOUT, connection.namespace.emit::<()>("after-ready", None))
            .await
            .unwrap()
            .unwrap();

        let event = decode_message(&connection, &messages.try_recv().unwrap()).await;
        std::assert_matches!(event.r#type, WsIoPacketType::Event);
        assert_eq!(event.key.as_deref(), Some("after-ready"));
        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));

        tokio::time::timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert_eq!(connection.namespace.connection_count(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn missing_init_response_expires_but_ready_disarms_watchdog() {
        let (_server, connection, mut messages) =
            new_connection(|builder| builder.init_response_timeout(Duration::from_secs(1)));

        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        tokio::time::timeout(TEST_TIMEOUT, connection.cancel_token.cancelled())
            .await
            .unwrap();

        assert_eq!(connection.state.get(), ConnectionState::Closing);
        connection.cleanup().await;
        let (_server, connection, mut messages) =
            new_connection(|builder| builder.init_response_timeout(Duration::from_secs(1)));

        ready(&connection, &mut messages).await;
        tokio::time::advance(Duration::from_secs(2)).await;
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
        for (stage, handler, operation, stage_timeout) in [
            (
                SetupStage::InitRequest,
                "init request",
                "init request handler",
                Duration::from_millis(100),
            ),
            (
                SetupStage::InitResponse,
                "init response",
                "init response handler",
                Duration::from_millis(200),
            ),
            (
                SetupStage::Middleware,
                "middleware",
                "middleware",
                Duration::from_millis(300),
            ),
            (
                SetupStage::OnConnect,
                "on_connect",
                "on_connect handler",
                Duration::from_millis(400),
            ),
        ] {
            for stalls in [false, true] {
                let (_server, connection, mut messages) = new_connection(|builder| {
                    let namespace_builder = builder
                        .init_request_handler_timeout(Duration::from_millis(100))
                        .init_response_handler_timeout(Duration::from_millis(200))
                        .middleware_execution_timeout(Duration::from_millis(300))
                        .on_connect_handler_timeout(Duration::from_millis(400));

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
                    tokio::time::timeout(TEST_TIMEOUT, connection.init())
                        .await
                        .unwrap()
                        .unwrap_err()
                } else {
                    connection.init().await.unwrap();
                    messages.try_recv().unwrap();
                    tokio::time::timeout(TEST_TIMEOUT, incoming(&connection, WsIoPacket::new_init(None)))
                        .await
                        .unwrap()
                        .unwrap_err()
                };

                assert!(
                    if stalls {
                        matches!(
                            error,
                            WsIoError::Timeout { operation: actual, timeout: actual_timeout }
                                if actual == operation && actual_timeout == stage_timeout
                        )
                    } else {
                        matches!(error, WsIoError::Handler { handler: actual, .. } if actual == handler)
                    },
                    "{stage:?}, stalls: {stalls}: {error:?}"
                );

                assert!(!connection.is_ready(), "{stage:?}, stalls: {stalls}");
                assert_eq!(
                    messages.try_recv(),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty),
                    "{stage:?}, stalls: {stalls}"
                );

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
        let (_server, connection, mut messages) = new_connection(|builder| {
            builder.with_middleware(async move |connection| {
                connection.close();
                Ok(())
            })
        });

        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        std::assert_matches!(
            incoming(&connection, WsIoPacket::new_init(None)).await,
            Err(WsIoError::InvalidState {
                action: "activate connection",
                ..
            })
        );

        assert_eq!(connection.state.get(), ConnectionState::Closing);
        assert_eq!(connection.namespace.connection_count(), 0);
        connection.cleanup().await;
    }

    #[tokio::test]
    async fn close_drops_a_running_setup_handler() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_server, connection, mut messages) = new_connection(|builder| {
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
        std::assert_matches!(
            tokio::time::timeout(TEST_TIMEOUT, handshake).await.unwrap(),
            Err(WsIoError::InvalidState {
                action: "on_connect handler",
                ..
            })
        );

        assert_eq!(
            alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );

        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        assert_eq!(connection.namespace.connection_count(), 0);
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn full_queues_do_not_block_disconnect_or_event_waiters() {
        let (_server, connection, mut messages) =
            new_connection(|builder| builder.disconnect_timeout(Duration::from_secs(1)));

        ready(&connection, &mut messages).await;
        connection.send_message(Message::Binary(Bytes::new())).await.unwrap();

        let (started, mut starts) = tokio::sync::mpsc::unbounded_channel();
        connection.on("e", move |_, _: Arc<()>| {
            started.send(()).unwrap();
            pending()
        });

        let event = || WsIoPacket::new_event("e", None);
        let mut event_queue = None;
        incoming_with_queue(&connection, event(), &mut event_queue)
            .await
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, starts.recv())
            .await
            .unwrap()
            .unwrap();

        incoming_with_queue(&connection, event(), &mut event_queue)
            .await
            .unwrap();

        let mut blocked = Box::pin(incoming_with_queue(&connection, event(), &mut event_queue));
        assert!(poll!(&mut blocked).is_pending());
        tokio::time::timeout(TEST_TIMEOUT, connection.disconnect())
            .await
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert!(connection.cancel_token.is_cancelled());
        connection.cleanup().await;
        assert_eq!(
            starts.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );
    }

    #[tokio::test]
    async fn pending_event_budget_is_held_until_dispatch_finishes() {
        let event_size = WsIoPacketCodec::Msgpack
            .encode(&WsIoPacket::new_event(
                "e",
                Some(WsIoPacketCodec::Msgpack.encode_data(&7_u8).unwrap()),
            ))
            .unwrap()
            .len();

        let (_server, connection, mut messages) =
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

        let mut event_queue = None;
        incoming_with_queue(&connection, event(), &mut event_queue)
            .await
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        incoming_with_queue(&connection, event(), &mut event_queue)
            .await
            .unwrap();

        let mut blocked = Box::pin(incoming_with_queue(&connection, event(), &mut event_queue));
        assert!(poll!(&mut blocked).is_pending());

        release.add_permits(1);
        tokio::time::timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        for _ in 0..2 {
            tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
                .await
                .unwrap()
                .unwrap();

            release.add_permits(1);
        }

        connection.cleanup().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cleanup_waits_for_handlers_running_on_other_workers() {
        struct Running(Arc<AtomicUsize>);

        impl Drop for Running {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }

        let (_server, connection, mut messages) = new_connection(|builder| builder);
        ready(&connection, &mut messages).await;
        let running = Arc::new(AtomicUsize::new(0));
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Arc::new(std::sync::Mutex::new(release_rx));
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        for blocks in [true, false] {
            let (running, release_rx, started_tx) = (Arc::clone(&running), Arc::clone(&release_rx), started_tx.clone());
            connection.on("e", move |_, _: Arc<()>| {
                let (running, release_rx, started_tx) =
                    (Arc::clone(&running), Arc::clone(&release_rx), started_tx.clone());

                async move {
                    running.fetch_add(1, Ordering::SeqCst);
                    let _running = Running(running);
                    started_tx.send(()).unwrap();
                    if blocks {
                        // Blocks its worker mid-poll, like CPU-bound work. Cleanup must wait out the bound
                        // instead of running the close hook first.
                        let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_millis(100));
                    }

                    pending().await
                }
            });
        }

        let (closed_tx, mut closed_rx) = tokio::sync::mpsc::unbounded_channel();
        let observed = Arc::clone(&running);
        connection.on_close(move |_| {
            closed_tx.send(observed.load(Ordering::SeqCst)).unwrap();
            let _ = release_tx.send(());
            async { Ok(()) }
        });

        incoming(&connection, WsIoPacket::new_event("e", None)).await.unwrap();
        for _ in 0..2 {
            tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
                .await
                .unwrap()
                .unwrap();
        }

        tokio::time::timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert_eq!(
            closed_rx.recv().await,
            Some(0),
            "close hook ran while handlers were running"
        );
    }

    #[tokio::test]
    async fn repeated_cleanup_removes_membership_and_runs_close_hook_once() {
        let (_server, connection, mut messages) = new_connection(|builder| builder);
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

        assert!(!connection.cancel_token.is_cancelled());
        tokio::time::timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert!(connection.cancel_token.is_cancelled());

        connection.cleanup().await;
        assert_eq!(closes.load(Ordering::SeqCst), 1);
        assert_eq!(connection.server().unwrap().connection_count(), 0);
        assert_eq!(connection.state.get(), ConnectionState::Closed);
    }

    #[tokio::test]
    async fn room_queries_follow_join_leave_and_cleanup() {
        let (_server, connection, mut messages) = new_connection(|builder| builder);
        ready(&connection, &mut messages).await;
        connection.join(["a", "b", "c"]);
        connection.leave(["b"]);
        assert!(connection.is_in_room("a"));
        assert!(!connection.is_in_room("b"));
        let mut rooms = connection.joined_rooms();
        rooms.sort_unstable();
        assert_eq!(rooms, [Arc::from("a"), Arc::from("c")]);

        tokio::time::timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert!(!connection.is_in_room("a"));
        assert_eq!(connection.joined_rooms(), Vec::<Arc<str>>::new());
    }

    #[tokio::test]
    async fn cleanup_releases_handlers_capturing_the_connection() {
        // `None`: no close hook; otherwise the hook panics before or while returning its future.
        for panics_in_future in [None, Some(false), Some(true)] {
            let (_server, connection, _) = new_connection(|builder| builder);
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

        let (_server, during_cleanup, _) = new_connection(|builder| builder);
        during_cleanup.on_close(async |connection| {
            register_capturing_handler(&connection);
            Ok(())
        });

        during_cleanup.cleanup().await;

        let (_server, after_cleanup, _) = new_connection(|builder| builder);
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
        let (_server, connection, _) =
            new_connection(|builder| builder.on_close_handler_timeout(Duration::from_secs(1)));

        connection.on_close(async |_| {
            pending::<()>().await;
            Ok(())
        });

        let started = tokio::time::Instant::now();
        tokio::time::timeout(TEST_TIMEOUT, connection.cleanup()).await.unwrap();
        assert_eq!(started.elapsed(), Duration::from_secs(1));
        assert_eq!(connection.state.get(), ConnectionState::Closed);
    }

    #[tokio::test]
    async fn setup_hooks_run_in_order_and_ready_hook_observes_published_connection() {
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let init_order = Arc::clone(&order);
        let middleware_order = Arc::clone(&order);
        let connect_order = Arc::clone(&order);
        let (ready_tx, mut ready_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_server, connection, mut messages) = new_connection(|builder| {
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
            tokio::time::timeout(TEST_TIMEOUT, ready_rx.recv())
                .await
                .unwrap()
                .unwrap(),
            (true, 1)
        );

        assert_eq!(*order.lock().unwrap(), ["init", "middleware", "connect"]);
        std::assert_matches!(
            incoming(&connection, WsIoPacket::new_init(None)).await,
            Err(WsIoError::Protocol(_))
        );

        connection.cleanup().await;
        assert_eq!(ready_rx.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        assert_eq!(*order.lock().unwrap(), ["init", "middleware", "connect"]);
    }

    #[tokio::test]
    async fn namespace_shutdown_while_queueing_ready_does_not_register_connection() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(Semaphore::new(0));
        let (server, connection, mut messages) = new_connection(|builder| {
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
        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap(),
            Some(())
        );

        tokio::time::timeout(TEST_TIMEOUT, connection.namespace().shutdown())
            .await
            .unwrap();

        release.add_permits(1);
        let error = tokio::time::timeout(TEST_TIMEOUT, handshake)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();

        std::assert_matches!(
            error,
            WsIoError::InvalidState {
                action: "initialize connection",
                ..
            },
            "{error:?}"
        );

        assert_eq!(connection.namespace.connection_count(), 0);
        assert_eq!(server.connection_count(), 0);
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn cleanup_aborts_pending_init_response_watchdog() {
        let (_server, connection, mut messages) = new_connection(|builder| builder);
        connection.init().await.unwrap();
        messages.try_recv().unwrap();
        let watchdog = connection.init_timeout_task.lock().as_ref().unwrap().abort_handle();

        assert!(!watchdog.is_finished());
        connection.cleanup().await;
        assert_eq!(connection.state.get(), ConnectionState::Closed);
        drop(connection);

        let start = tokio::time::Instant::now();
        assert!(
            tokio::time::timeout(TEST_TIMEOUT, messages.recv())
                .await
                .unwrap()
                .is_none()
        );

        assert_eq!(start.elapsed(), Duration::ZERO);
        assert!(watchdog.is_finished());
    }
}
