use std::{
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        atomic::{
            AtomicBool,
            Ordering,
        },
    },
};

use bytes::Bytes;
use futures_util::FutureExt;
use kikiutils::atomic::enum_cell::AtomicEnumCell;
use num_enum::{
    IntoPrimitive,
    TryFromPrimitive,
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

use crate::{
    WsIoClient,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        packet::{
            WsIoPacket,
            WsIoPacketType,
        },
        traits::task::spawner::TaskSpawner,
        transport::{
            PendingEvent,
            PendingEventBudget,
        },
        utils::call_catching_unwind,
    },
    runtime::{
        WsIoClientRun,
        WsIoClientRuntime,
    },
};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, IntoPrimitive, PartialEq, TryFromPrimitive)]
enum SessionState {
    AwaitingInit,
    AwaitingReady,
    Closed,
    Closing,
    Initiating,
    Ready,
}

type TaskSlot = parking_lot::Mutex<Option<tokio::task::JoinHandle<()>>>;

/// Takes the handle out first so `abort` never runs under the lock.
fn abort_task(slot: &TaskSlot) {
    let task = slot.lock().take();
    if let Some(task) = task {
        task.abort();
    }
}

#[derive(Debug)]
pub struct WsIoClientSession {
    cancel_token: CancellationToken,
    event_dispatcher_task: TaskSlot,
    event_queue_tx: tokio::sync::mpsc::Sender<PendingEvent>,
    init_timeout_task: TaskSlot,
    message_tx: tokio::sync::mpsc::Sender<Message>,
    pending_event_budget: PendingEventBudget,
    ping_task: TaskSlot,
    reached_ready: AtomicBool,
    ready_timeout_task: TaskSlot,
    run: Arc<WsIoClientRun>,
    runtime: Arc<WsIoClientRuntime>,
    state: AtomicEnumCell<SessionState>,
}

impl TaskSpawner for WsIoClientSession {
    #[inline]
    fn cancel_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }
}

impl WsIoClientSession {
    #[inline]
    pub(crate) fn new(
        runtime: Arc<WsIoClientRuntime>,
    ) -> (
        Arc<Self>,
        tokio::sync::mpsc::Receiver<Message>,
        tokio::sync::mpsc::Receiver<PendingEvent>,
    ) {
        let channel_capacity = runtime.config.channel_capacity;
        let (event_queue_tx, event_queue_rx) = tokio::sync::mpsc::channel(channel_capacity);
        let (message_tx, message_rx) = tokio::sync::mpsc::channel(channel_capacity);
        let pending_event_budget = PendingEventBudget::new(runtime.config.max_pending_event_bytes);

        (
            Arc::new(Self {
                cancel_token: CancellationToken::new(),
                event_dispatcher_task: parking_lot::Mutex::new(None),
                event_queue_tx,
                init_timeout_task: parking_lot::Mutex::new(None),
                message_tx,
                pending_event_budget,
                ping_task: parking_lot::Mutex::new(None),
                reached_ready: AtomicBool::new(false),
                ready_timeout_task: parking_lot::Mutex::new(None),
                run: runtime.current_run.load_full(),
                runtime,
                state: AtomicEnumCell::new(SessionState::AwaitingInit),
            }),
            message_rx,
            event_queue_rx,
        )
    }

    #[inline]
    fn handle_disconnect_packet(&self) {
        #[cfg(feature = "tracing")]
        tracing::debug!("received server disconnect packet");

        self.close();
        self.run.request_disconnect(&self.runtime);
    }

    #[inline]
    async fn handle_event_packet(self: &Arc<Self>, packet: WsIoPacket, decoded_len: usize) -> WsIoResult<()> {
        #[cfg(feature = "tracing")]
        tracing::trace!(
            event = packet.key.as_deref().unwrap_or_default(),
            has_data = packet.data.is_some(),
            "received server event packet"
        );

        let cancel_token = self.cancel_token();
        select! {
            biased;
            () = cancel_token.cancelled() => Ok(()),
            result = async {
                let permit = self.pending_event_budget.acquire(decoded_len).await;
                self.event_queue_tx.send((packet, permit)).await
            } => result.map_err(|_| WsIoError::invalid_state("dispatch event", SessionState::Closed)),
        }
    }

    async fn handle_init_packet(self: &Arc<Self>, packet_data: Option<&[u8]>) -> WsIoResult<()> {
        self.state
            .try_transition(SessionState::AwaitingInit, SessionState::Initiating)
            .map_err(|error| {
                #[cfg(feature = "tracing")]
                tracing::debug!(state = ?error.actual, "received init packet in invalid client session state");
                WsIoError::Protocol(format!("Received init packet in invalid state: {:?}", error.actual))
            })?;

        #[cfg(feature = "tracing")]
        tracing::debug!("received server init packet");

        abort_task(&self.init_timeout_task);

        let response_data = if let Some(init_handler) = &self.runtime.config.init_handler {
            let handler = timeout(
                self.runtime.config.init_handler_timeout,
                init_handler(Arc::clone(self), packet_data, &self.runtime.config.packet_codec),
            );

            // `Ok` keeps the read task reading so the close handshake can still complete.
            let handler_result = select! {
                biased;
                () = self.cancel_token.cancelled() => return Ok(()),
                result = handler => result,
            };

            let Ok(result) = handler_result else {
                #[cfg(feature = "tracing")]
                tracing::warn!("client init handler timed out");
                return Err(WsIoError::Timeout {
                    operation: "init handler",
                    timeout: self.runtime.config.init_handler_timeout,
                });
            };

            result?
        } else {
            None
        };

        if let Err(error) = self
            .state
            .try_transition(SessionState::Initiating, SessionState::AwaitingReady)
        {
            // Closed while the handler was finishing; `Closing` is stored before the token is
            // cancelled, so the state is checked rather than the token.
            if matches!(error.actual, SessionState::Closing | SessionState::Closed) {
                return Ok(());
            }

            return Err(WsIoError::invalid_state("initialize session", error.actual));
        }

        let session = Arc::clone(self);
        *self.ready_timeout_task.lock() = Some(tokio::task::spawn(async move {
            sleep(session.runtime.config.ready_packet_timeout).await;
            if let Ok(()) = session
                .state
                .try_transition(SessionState::AwaitingReady, SessionState::Closing)
            {
                #[cfg(feature = "tracing")]
                tracing::warn!("timed out waiting for server ready packet");
                session.on_closing(SessionState::AwaitingReady);
            }
        }));

        self.send_packet(&WsIoPacket::new_init(response_data)).await
    }

    fn handle_ready_packet(self: &Arc<Self>) -> WsIoResult<()> {
        self.state
            .try_transition(SessionState::AwaitingReady, SessionState::Ready)
            .map_err(|error| {
                #[cfg(feature = "tracing")]
                tracing::debug!(state = ?error.actual, "received ready packet in invalid client session state");
                WsIoError::Protocol(format!("Received ready packet in invalid state: {:?}", error.actual))
            })?;

        #[cfg(feature = "tracing")]
        tracing::debug!("client session is ready");
        self.reached_ready.store(true, Ordering::Relaxed);

        abort_task(&self.ready_timeout_task);

        self.runtime.wake_send_event_message_task_notify.notify_waiters();

        if let Some(on_session_ready_handler) = &self.runtime.config.on_session_ready_handler {
            self.spawn_task(on_session_ready_handler(Arc::clone(self)));
        }

        Ok(())
    }

    /// Runs after a successful transition into `Closing`, so it executes at most once per session.
    fn on_closing(&self, _previous: SessionState) {
        #[cfg(feature = "tracing")]
        tracing::debug!(state = ?_previous, "closing client session");

        // Revokes event dispatch and managed tasks; the write task then flushes the queue and sends Close.
        self.cancel_token.cancel();
    }

    async fn send_message(&self, message: Message) -> WsIoResult<()> {
        self.message_tx
            .send(message)
            .await
            .map_err(|_| WsIoError::invalid_state("send message", SessionState::Closed))
    }

    async fn send_packet(&self, packet: &WsIoPacket) -> WsIoResult<()> {
        self.send_message(self.runtime.encode_packet_to_message(packet).await?)
            .await
    }

    pub(super) async fn cleanup(self: &Arc<Self>) {
        #[cfg(feature = "tracing")]
        tracing::debug!("cleaning up client session");

        self.state.store(SessionState::Closing);

        // Revoke work immediately, including when the transport closed independently.
        self.cancel_token.cancel();

        let event_dispatcher_task = self.event_dispatcher_task.lock().take();
        if let Some(event_dispatcher_task) = event_dispatcher_task {
            event_dispatcher_task.abort();
            let _ = event_dispatcher_task.await;
        }

        abort_task(&self.init_timeout_task);
        abort_task(&self.ping_task);
        abort_task(&self.ready_timeout_task);

        // Runs inside the reconnect loop, so a panicking handler must not end that loop.
        if let Some(on_session_close_handler) = &self.runtime.config.on_session_close_handler {
            match timeout(
                self.runtime.config.on_session_close_handler_timeout,
                call_catching_unwind(|| on_session_close_handler(Arc::clone(self))),
            )
            .await
            {
                Ok(Ok(_)) => {},
                Ok(Err(_)) => {
                    #[cfg(feature = "tracing")]
                    tracing::error!("client session close handler panicked");
                },
                Err(_err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(error = %_err, "client session close handler timed out");
                },
            }
        }

        self.state.store(SessionState::Closed);

        #[cfg(feature = "tracing")]
        tracing::debug!("client session closed");
    }

    #[inline]
    pub(super) fn close(&self) {
        let Ok(_previous) = self.state.try_update(|state| match state {
            SessionState::Closed | SessionState::Closing => None,
            SessionState::AwaitingInit
            | SessionState::AwaitingReady
            | SessionState::Initiating
            | SessionState::Ready => Some(SessionState::Closing),
        }) else {
            return;
        };

        self.on_closing(_previous);
    }

    pub(super) async fn emit_event_message(&self, message: Message) -> WsIoResult<()> {
        let state = self.state.get();
        if state != SessionState::Ready {
            return Err(WsIoError::invalid_state("emit event message", state));
        }

        self.send_message(message).await
    }

    pub(super) async fn handle_incoming_packet(self: &Arc<Self>, encoded_packet: Bytes) -> WsIoResult<()> {
        let (packet, decoded_len) = {
            let encoded_packet = self.runtime.config.packet_transformer.decode(encoded_packet).await?;
            match self.runtime.config.packet_codec.decode(&encoded_packet) {
                Ok(packet) => (packet, encoded_packet.len()),
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(
                        error = &err as &(dyn std::error::Error + 'static),
                        "failed to decode server packet"
                    );

                    return Err(err);
                },
            }
        };

        match &packet.r#type {
            WsIoPacketType::Disconnect => {
                self.handle_disconnect_packet();
                Ok(())
            },
            WsIoPacketType::Event => {
                if self.is_ready() {
                    return self.handle_event_packet(packet, decoded_len).await;
                }

                Ok(())
            },
            WsIoPacketType::Init => self.handle_init_packet(packet.data.as_deref()).await,
            WsIoPacketType::Ready => self.handle_ready_packet(),
            _ => Ok(()),
        }
    }

    pub(super) fn init(self: &Arc<Self>) {
        #[cfg(feature = "tracing")]
        tracing::debug!("client session awaiting server init packet");
        let session = Arc::clone(self);

        *self.init_timeout_task.lock() = Some(tokio::task::spawn(async move {
            sleep(session.runtime.config.init_packet_timeout).await;
            if let Ok(()) = session
                .state
                .try_transition(SessionState::AwaitingInit, SessionState::Closing)
            {
                #[cfg(feature = "tracing")]
                tracing::warn!("timed out waiting for server init packet");
                session.on_closing(SessionState::AwaitingInit);
            }
        }));

        let session = Arc::clone(self);
        *self.ping_task.lock() = Some(tokio::task::spawn(async move {
            loop {
                sleep(session.runtime.config.ping_interval).await;
                if session
                    .send_message(Message::Binary(Bytes::from_static(&[0x01])))
                    .await
                    .is_err()
                {
                    #[cfg(feature = "tracing")]
                    tracing::warn!("failed to send client heartbeat; closing session");
                    session.close();
                    break;
                }
            }
        }));
    }

    pub(super) fn start_event_dispatcher(
        self: &Arc<Self>,
        mut event_queue_rx: tokio::sync::mpsc::Receiver<PendingEvent>,
    ) {
        let session = Arc::clone(self);
        let task = tokio::task::spawn(async move {
            let dispatcher = session.runtime.event_registry.dispatch_queued_events(
                &session,
                &mut event_queue_rx,
                &session.runtime.config.packet_codec,
                &session.cancel_token,
                Self::is_ready,
            );

            match AssertUnwindSafe(dispatcher).catch_unwind().await {
                Ok(Ok(())) => return,
                Ok(Err(_err)) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(
                        error = &_err as &(dyn std::error::Error + 'static),
                        "client event dispatcher failed; closing session"
                    );
                },
                Err(_) => {
                    #[cfg(feature = "tracing")]
                    tracing::error!("client event dispatcher panicked; closing session");
                },
            }

            session.close();
        });

        *self.event_dispatcher_task.lock() = Some(task);
    }

    pub fn client(&self) -> WsIoClient {
        WsIoClient(Arc::clone(&self.runtime))
    }

    /// Whether this session ever became ready; its state does not keep that after closing.
    pub(super) fn reached_ready(&self) -> bool {
        self.reached_ready.load(Ordering::Relaxed)
    }

    pub fn is_ready(&self) -> bool {
        self.state.is(SessionState::Ready)
    }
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

    use futures_util::poll;
    use tokio::time::advance;

    use super::*;
    use crate::{
        builder::WsIoClientBuilder,
        test_support::{
            TEST_TIMEOUT,
            park_until_dropped,
        },
    };

    fn new_session(
        configure: impl FnOnce(WsIoClientBuilder) -> WsIoClientBuilder,
    ) -> (
        Arc<WsIoClientSession>,
        tokio::sync::mpsc::Receiver<Message>,
        tokio::sync::mpsc::Receiver<PendingEvent>,
    ) {
        let builder = WsIoClient::builder("ws://localhost/test").unwrap().channel_capacity(1);
        WsIoClientSession::new(configure(builder).build().unwrap().0)
    }

    async fn incoming(session: &Arc<WsIoClientSession>, packet: WsIoPacket) -> WsIoResult<()> {
        let config = &session.runtime.config;
        let encoded_packet = config
            .packet_transformer
            .encode(config.packet_codec.encode(&packet)?)
            .await?;

        session.handle_incoming_packet(encoded_packet).await
    }

    async fn decode_message(session: &WsIoClientSession, message: &Message) -> WsIoPacket {
        let Message::Binary(bytes) = message else {
            panic!("expected a binary packet")
        };

        let config = &session.runtime.config;
        let bytes = config.packet_transformer.decode(bytes.clone()).await.unwrap();
        config.packet_codec.decode(&bytes).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn late_disconnect_packet_from_an_old_run_does_not_stop_a_newer_run() {
        let (attempt_tx, mut attempts) = tokio::sync::mpsc::unbounded_channel();
        let client = WsIoClient::builder("ws://localhost/test")
            .unwrap()
            .reconnect_delay(Duration::ZERO)
            .request_modifier(move |_| {
                let (release, wait) = tokio::sync::oneshot::channel::<()>();
                attempt_tx.send(release).unwrap();
                async move {
                    wait.await?;
                    anyhow::bail!("retry this connection")
                }
            })
            .build()
            .unwrap();

        timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let _old_attempt = timeout(TEST_TIMEOUT, attempts.recv()).await.unwrap().unwrap();
        let (stale_session, _messages, _events) = WsIoClientSession::new(Arc::clone(&client.0));
        timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        timeout(TEST_TIMEOUT, client.connect()).await.unwrap();

        let new_attempt = timeout(TEST_TIMEOUT, attempts.recv()).await.unwrap().unwrap();
        incoming(&stale_session, WsIoPacket::new_disconnect()).await.unwrap();
        // With the clock paused, sleeping returns only after the spawned stop request has run.
        tokio::time::sleep(Duration::from_millis(1)).await;
        new_attempt.send(()).unwrap();
        let _retry = timeout(TEST_TIMEOUT, attempts.recv()).await.unwrap().unwrap();

        timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    async fn ready(session: &Arc<WsIoClientSession>, messages: &mut tokio::sync::mpsc::Receiver<Message>) {
        session.init();
        incoming(session, WsIoPacket::new_init(None)).await.unwrap();
        let packet = decode_message(session, &messages.try_recv().unwrap()).await;
        assert!(matches!(packet.r#type, WsIoPacketType::Init));
        incoming(session, WsIoPacket::new_ready()).await.unwrap();
    }

    #[tokio::test]
    async fn handshake_rejects_out_of_order_packets_and_gates_events_until_ready() {
        let (session, mut messages, mut events) = new_session(|builder| builder);
        session.init();
        assert!(incoming(&session, WsIoPacket::new_ready()).await.is_err());
        incoming(&session, WsIoPacket::new_event("early", None)).await.unwrap();
        assert!(events.try_recv().is_err());
        incoming(&session, WsIoPacket::new_init(None)).await.unwrap();
        assert_eq!(session.state.get(), SessionState::AwaitingReady);
        messages.try_recv().unwrap();
        assert!(incoming(&session, WsIoPacket::new_init(None)).await.is_err());
        incoming(&session, WsIoPacket::new_ready()).await.unwrap();
        assert!(session.is_ready());
        assert!(incoming(&session, WsIoPacket::new_ready()).await.is_err());
        incoming(&session, WsIoPacket::new_event("accepted", None))
            .await
            .unwrap();

        assert_eq!(events.try_recv().unwrap().0.key.as_deref(), Some("accepted"));
        session.close();
        assert!(session.emit_event_message(Message::Binary(Bytes::new())).await.is_err());

        assert!(incoming(&session, WsIoPacket::new_init(None)).await.is_err());
        assert!(incoming(&session, WsIoPacket::new_ready()).await.is_err());
        session.cleanup().await;
        assert_eq!(session.state.get(), SessionState::Closed);
    }

    #[tokio::test(start_paused = true)]
    async fn missing_init_or_ready_expires_and_success_disarms_watchdogs() {
        let configure = |builder: WsIoClientBuilder| {
            builder
                .init_packet_timeout(Duration::from_secs(2))
                .ready_packet_timeout(Duration::from_secs(2))
        };

        for awaiting_ready in [false, true] {
            let (session, mut messages, _) = new_session(configure);
            session.init();
            if awaiting_ready {
                incoming(&session, WsIoPacket::new_init(None)).await.unwrap();
                messages.try_recv().unwrap();
            }

            timeout(Duration::from_secs(3), session.cancel_token.cancelled())
                .await
                .unwrap();

            assert_eq!(session.state.get(), SessionState::Closing);
            session.cleanup().await;
        }

        let (session, mut messages, _) = new_session(configure);
        ready(&session, &mut messages).await;
        advance(Duration::from_secs(3)).await;
        tokio::task::yield_now().await;
        assert!(session.is_ready());
        assert!(!session.cancel_token.is_cancelled());
        assert!(session.init_timeout_task.lock().is_none());
        assert!(session.ready_timeout_task.lock().is_none());
        session.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    #[expect(
        closure_returning_async_block,
        reason = "an async closure would borrow its captures, which the `Fn -> Fut` bound rejects"
    )]
    async fn init_handler_failure_and_timeout_never_publish_ready_or_a_response() {
        for stalls in [false, true] {
            let (session, mut messages, _) = new_session(|builder| {
                builder.init_handler_timeout(Duration::from_secs(1)).with_init_handler(
                    move |_, _: Option<()>| async move {
                        if stalls {
                            pending::<()>().await;
                        }

                        Err::<Option<()>, _>(anyhow::anyhow!("init failed"))
                    },
                )
            });

            session.init();
            let error = timeout(TEST_TIMEOUT, incoming(&session, WsIoPacket::new_init(None)))
                .await
                .unwrap()
                .unwrap_err();

            if stalls {
                assert!(matches!(
                    error,
                    WsIoError::Timeout {
                        operation: "init handler",
                        ..
                    }
                ));
            } else {
                assert!(matches!(error, WsIoError::Handler { handler: "init", .. }));
            }

            assert!(!session.is_ready());
            assert!(messages.try_recv().is_err());
            assert!(session.ready_timeout_task.lock().is_none());
            session.cleanup().await;
        }
    }

    #[tokio::test]
    async fn close_drops_a_running_init_handler_without_responding() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let handler_alive = Arc::new(());
        let handler_guard = Arc::clone(&handler_alive);
        let (session, mut messages, _) = new_session(|builder| {
            builder
                .init_handler_timeout(Duration::from_secs(60))
                .with_init_handler(move |_, _: Option<()>| {
                    started_tx.send(()).unwrap();
                    let guard = Arc::clone(&handler_guard);
                    async move {
                        let result = pending::<anyhow::Result<Option<()>>>().await;
                        drop(guard);
                        result
                    }
                })
        });

        session.init();
        let mut init = Box::pin(incoming(&session, WsIoPacket::new_init(None)));
        assert!(poll!(&mut init).is_pending());
        started_rx.try_recv().unwrap();
        session.close();
        timeout(TEST_TIMEOUT, init).await.unwrap().unwrap();
        // Only this test and the registered handler closure still hold it.
        assert_eq!(Arc::strong_count(&handler_alive), 2);
        assert!(messages.try_recv().is_err());
        assert!(session.ready_timeout_task.lock().is_none());
        session.cleanup().await;
    }

    #[tokio::test]
    async fn full_queues_do_not_block_close_or_event_waiters() {
        let (session, mut messages, mut events) = new_session(|builder| builder);
        ready(&session, &mut messages).await;
        session.send_message(Message::Binary(Bytes::new())).await.unwrap();

        incoming(&session, WsIoPacket::new_event("first", None)).await.unwrap();
        let mut blocked = Box::pin(incoming(&session, WsIoPacket::new_event("blocked", None)));
        assert!(poll!(&mut blocked).is_pending());
        session.close();
        // Closing again must be a no-op.
        session.close();
        timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert!(session.cancel_token.is_cancelled());
        assert_eq!(events.try_recv().unwrap().0.key.as_deref(), Some("first"));
        assert!(events.try_recv().is_err());
        timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
        assert!(session.ping_task.lock().is_none());
    }

    #[tokio::test]
    async fn pending_event_budget_is_held_until_dispatch_finishes() {
        // Budget for exactly two encoded events (the whole decoded buffer is charged); the count limit is not the bottleneck.
        let event_size = crate::core::packet::codecs::WsIoPacketCodec::Msgpack
            .encode(&WsIoPacket::new_event(
                "e",
                Some(
                    crate::core::packet::codecs::WsIoPacketCodec::Msgpack
                        .encode_data(&7_u8)
                        .unwrap(),
                ),
            ))
            .unwrap()
            .len();

        let (session, mut messages, events) =
            new_session(|builder| builder.channel_capacity(16).max_pending_event_bytes(2 * event_size));

        ready(&session, &mut messages).await;
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        let handler_release = Arc::clone(&release);
        session.runtime.event_registry.on("e", move |_, _: Arc<u8>| {
            let started_tx = started_tx.clone();
            let release = Arc::clone(&handler_release);
            async move {
                started_tx.send(()).unwrap();
                release.acquire().await?.forget();
                Ok(())
            }
        });

        session.start_event_dispatcher(events);
        let event = || {
            WsIoPacket::new_event(
                "e",
                Some(session.runtime.config.packet_codec.encode_data(&7_u8).unwrap()),
            )
        };

        incoming(&session, event()).await.unwrap();
        timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        incoming(&session, event()).await.unwrap();
        let mut blocked = Box::pin(incoming(&session, event()));
        assert!(poll!(&mut blocked).is_pending());

        release.add_permits(1);
        timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        for _ in 0..2 {
            timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
            release.add_permits(1);
        }

        session.cleanup().await;
    }

    #[tokio::test]
    async fn cleanup_cancels_and_joins_dispatch_without_prior_close() {
        let closes = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&closes);
        let (session, mut messages, events) = new_session(|builder| {
            builder.on_session_close(move |_| {
                let observed = Arc::clone(&observed);
                async move {
                    observed.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            })
        });

        ready(&session, &mut messages).await;
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (alive_tx, mut alive_rx) = tokio::sync::mpsc::unbounded_channel();
        let id = session.runtime.event_registry.on("e", move |_, _: Arc<()>| {
            park_until_dropped(started_tx.clone(), alive_tx.clone())
        });

        session.start_event_dispatcher(events);
        incoming(&session, WsIoPacket::new_event("e", None)).await.unwrap();
        timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        session.runtime.event_registry.off_by_handler_id("e", id);
        // Transport failure can enter cleanup without close() running first.
        assert!(!session.cancel_token.is_cancelled());
        timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
        assert!(session.cancel_token.is_cancelled());
        assert_eq!(
            alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );

        assert_eq!(closes.load(Ordering::SeqCst), 1);
        assert!(session.event_dispatcher_task.lock().is_none());
        assert!(session.ping_task.lock().is_none());
        assert_eq!(session.state.get(), SessionState::Closed);
    }

    #[tokio::test(start_paused = true)]
    #[expect(
        closure_returning_async_block,
        reason = "an async closure would borrow its captures, which the `Fn -> Fut` bound rejects"
    )]
    async fn stalled_or_panicking_close_hook_still_finishes_cleanup() {
        for panics in [false, true] {
            let (session, _, _) = new_session(|builder| {
                builder
                    .on_session_close_handler_timeout(Duration::from_secs(1))
                    .on_session_close(move |_| async move {
                        assert!(!panics, "close hook panicked");
                        pending::<()>().await;
                        Ok(())
                    })
            });

            timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
            assert_eq!(session.state.get(), SessionState::Closed, "panics: {panics}");
        }
    }

    #[tokio::test]
    async fn init_exchange_is_typed_and_ready_hook_runs_once() {
        let (ready_tx, mut ready_rx) = tokio::sync::mpsc::unbounded_channel();
        let (session, mut messages, _) = new_session(|builder| {
            builder
                .with_init_handler(async move |_, data: Option<u32>| {
                    assert_eq!(data, Some(7));
                    Ok(Some(8_u32))
                })
                .on_session_ready(move |session| {
                    let ready_tx = ready_tx.clone();
                    async move {
                        ready_tx.send(session.is_ready()).unwrap();
                        Ok(())
                    }
                })
        });

        session.init();
        incoming(
            &session,
            WsIoPacket::new_init(Some(session.runtime.config.packet_codec.encode_data(&7_u32).unwrap())),
        )
        .await
        .unwrap();

        let packet = decode_message(&session, &messages.try_recv().unwrap()).await;
        assert_eq!(
            session
                .runtime
                .config
                .packet_codec
                .decode_data::<u32>(&packet.data.unwrap())
                .unwrap(),
            8
        );

        incoming(&session, WsIoPacket::new_ready()).await.unwrap();
        assert!(timeout(TEST_TIMEOUT, ready_rx.recv()).await.unwrap().unwrap());
        assert!(incoming(&session, WsIoPacket::new_ready()).await.is_err());
        session.cleanup().await;
        assert!(ready_rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn close_cancels_managed_work_before_cleanup() {
        let (session, _, _) = new_session(|builder| builder);
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (alive_tx, mut alive_rx) = tokio::sync::mpsc::unbounded_channel();
        session.spawn_task(park_until_dropped(started_tx, alive_tx));
        timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        session.close();
        assert!(timeout(TEST_TIMEOUT, alive_rx.recv()).await.unwrap().is_none());
        session.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn cleanup_aborts_pending_handshake_watchdogs_and_ping_task() {
        for awaiting_ready in [false, true] {
            let (session, mut messages, _) = new_session(|builder| builder);
            session.init();
            if awaiting_ready {
                incoming(&session, WsIoPacket::new_init(None)).await.unwrap();
                messages.try_recv().unwrap();
            }

            let watchdog = if awaiting_ready {
                &session.ready_timeout_task
            } else {
                &session.init_timeout_task
            };

            let watchdog_abort = watchdog.lock().as_ref().unwrap().abort_handle();
            let ping_abort = session.ping_task.lock().as_ref().unwrap().abort_handle();
            assert!(!watchdog_abort.is_finished());
            assert!(!ping_abort.is_finished());
            session.cleanup().await;
            assert!(watchdog.lock().is_none());
            assert!(session.ping_task.lock().is_none());
            // abort_task requests cancellation; it does not promise to join.
            timeout(TEST_TIMEOUT, async {
                while !watchdog_abort.is_finished() || !ping_abort.is_finished() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();

            assert_eq!(session.state.get(), SessionState::Closed);
        }
    }
}
