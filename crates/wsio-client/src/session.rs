use std::{
    sync::{
        Arc,
        atomic::{
            AtomicBool,
            Ordering,
        },
    },
    time::Duration,
};

use bytes::Bytes;
use kikiutils::atomic::enum_cell::AtomicEnumCell;
use num_enum::{
    IntoPrimitive,
    TryFromPrimitive,
};
use serde::Serialize;
use tokio::select;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::{
    WsIoClient,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        event::validate_event_name,
        packet::{
            WsIoPacket,
            WsIoPacketType,
        },
        traits::task::spawner::TaskSpawner,
        transport::{
            PendingEvent,
            PendingEventBudget,
            PreparedInitPacket,
            encode_event_to_message,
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
pub(super) type IncomingEventQueue = (tokio::sync::mpsc::Sender<PendingEvent>, PendingEventBudget);

#[derive(Debug)]
pub struct WsIoClientSession {
    cancel_token: CancellationToken,
    event_dispatcher_task: TaskSlot,
    handshake_timeout_task: TaskSlot,
    message_tx: tokio::sync::mpsc::Sender<Message>,
    reached_ready: AtomicBool,
    run: Arc<WsIoClientRun>,
    runtime: Arc<WsIoClientRuntime>,
    state: AtomicEnumCell<SessionState>,
}

impl TaskSpawner for WsIoClientSession {
    fn cancel_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }
}

impl WsIoClientSession {
    #[inline]
    pub(crate) fn new(
        runtime: Arc<WsIoClientRuntime>,
        run: Arc<WsIoClientRun>,
    ) -> (Arc<Self>, tokio::sync::mpsc::Receiver<Message>) {
        let (message_tx, message_rx) = tokio::sync::mpsc::channel(runtime.config.channel_capacity);

        (
            Arc::new(Self {
                cancel_token: CancellationToken::new(),
                event_dispatcher_task: parking_lot::Mutex::new(None),
                handshake_timeout_task: parking_lot::Mutex::new(None),
                message_tx,
                reached_ready: AtomicBool::new(false),
                run,
                runtime,
                state: AtomicEnumCell::new(SessionState::AwaitingInit),
            }),
            message_rx,
        )
    }

    fn abort_handshake_timeout(&self) {
        let task = self.handshake_timeout_task.lock().take();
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
            event = packet.key.as_deref().unwrap_or_default(),
            has_data = packet.data.is_some(),
            "received server event packet"
        );

        select! {
            biased;
            () = self.cancel_token.cancelled() => Ok(()),
            result = async {
                let (event_tx, budget) = event_queue.get_or_insert_with(|| self.start_event_dispatcher());
                let permit = budget.acquire(decoded_len).await;
                event_tx.send((packet, permit)).await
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

        self.abort_handshake_timeout();

        let config = &self.runtime.config;
        let response = if let Some(init_handler) = &config.init_handler {
            let handler = tokio::time::timeout(
                config.init_handler_timeout,
                init_handler(Arc::clone(self), packet_data, config),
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
                    timeout: config.init_handler_timeout,
                });
            };

            result?
        } else {
            PreparedInitPacket::default()
        };

        // Only closing can interrupt the handshake while its handler is running.
        if self
            .state
            .try_transition(SessionState::Initiating, SessionState::AwaitingReady)
            .is_err()
        {
            return Ok(());
        }

        self.start_handshake_timeout(SessionState::AwaitingReady, config.ready_packet_timeout, "ready");

        let message = self.runtime.encode_packet_to_message(&response.into_packet()?).await?;

        self.send_message(message).await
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

        self.abort_handshake_timeout();

        // Only the event forwarder waits for readiness. Keep a permit if it has not started waiting yet.
        self.runtime.session_ready.notify_one();

        if let Some(on_session_ready_handler) = &self.runtime.config.on_session_ready_handler {
            self.spawn_task(on_session_ready_handler(Arc::clone(self)));
        }

        Ok(())
    }

    // Callers run this only after winning the transition into `Closing`, so it runs at most once.
    fn on_closing(&self, _previous: SessionState) {
        #[cfg(feature = "tracing")]
        tracing::debug!(state = ?_previous, "closing client session");

        // The writer uses cancellation to begin draining its queue before it sends Close.
        self.cancel_token.cancel();
    }

    async fn send_message(&self, message: Message) -> WsIoResult<()> {
        self.message_tx
            .send(message)
            .await
            .map_err(|_| WsIoError::invalid_state("send message", SessionState::Closed))
    }

    pub(super) async fn cleanup(self: &Arc<Self>) {
        #[cfg(feature = "tracing")]
        tracing::debug!("cleaning up client session");

        self.close();

        // Await rather than abort: closing cancels the dispatcher, which stops only after its handlers stop.
        let event_dispatcher_task = self.event_dispatcher_task.lock().take();
        if let Some(event_dispatcher_task) = event_dispatcher_task {
            let _ = event_dispatcher_task.await;
        }

        self.abort_handshake_timeout();

        // Runs inside the reconnect loop, so a panicking handler must not end that loop.
        if let Some(on_session_close_handler) = &self.runtime.config.on_session_close_handler {
            match tokio::time::timeout(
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
        if let Ok(previous) = self.state.try_update(|state| match state {
            SessionState::Closed | SessionState::Closing => None,
            SessionState::AwaitingInit
            | SessionState::AwaitingReady
            | SessionState::Initiating
            | SessionState::Ready => Some(SessionState::Closing),
        }) {
            self.on_closing(previous);
        }
    }

    pub(super) async fn reserve_event_slot(&self) -> Option<tokio::sync::mpsc::Permit<'_, Message>> {
        if !self.is_ready() {
            return None;
        }

        let permit = self.message_tx.reserve().await.ok()?;
        // The session can begin closing while the outgoing queue is full.
        self.is_ready().then_some(permit)
    }

    pub(super) async fn handle_incoming_packet(
        self: &Arc<Self>,
        encoded_packet: Bytes,
        event_queue: &mut Option<IncomingEventQueue>,
    ) -> WsIoResult<()> {
        let (packet, decoded_len) = {
            let config = &self.runtime.config;
            let decoded_packet = config.packet_transformer.decode(encoded_packet).await?;
            let packet = config.packet_codec.decode(&decoded_packet).inspect_err(|_err| {
                #[cfg(feature = "tracing")]
                tracing::debug!(
                    error = _err as &(dyn std::error::Error + 'static),
                    "failed to decode server packet"
                );
            })?;

            (packet, decoded_packet.len())
        };

        match &packet.r#type {
            WsIoPacketType::Disconnect => {
                #[cfg(feature = "tracing")]
                tracing::debug!("received server disconnect packet");
                self.close();
                self.run.request_disconnect(&self.runtime);
                Ok(())
            },
            WsIoPacketType::Event if self.is_ready() => {
                self.handle_event_packet(packet, decoded_len, event_queue).await
            },
            WsIoPacketType::Init => self.handle_init_packet(packet.data.as_deref()).await,
            WsIoPacketType::Ready => self.handle_ready_packet(),
            _ => Ok(()),
        }
    }

    fn start_handshake_timeout(self: &Arc<Self>, state: SessionState, duration: Duration, _packet: &'static str) {
        let session = Arc::clone(self);
        *self.handshake_timeout_task.lock() = Some(tokio::task::spawn(async move {
            tokio::time::sleep(duration).await;
            if session.state.try_transition(state, SessionState::Closing).is_ok() {
                #[cfg(feature = "tracing")]
                tracing::warn!("timed out waiting for server {_packet} packet");
                session.on_closing(state);
            }
        }));
    }

    pub(super) fn start_init_timeout(self: &Arc<Self>) {
        #[cfg(feature = "tracing")]
        tracing::debug!("client session awaiting server init packet");
        self.start_handshake_timeout(
            SessionState::AwaitingInit,
            self.runtime.config.init_packet_timeout,
            "init",
        );
    }

    pub(super) async fn send_heartbeats(&self) {
        loop {
            tokio::time::sleep(self.runtime.config.ping_interval).await;
            if self
                .send_message(Message::Binary(Bytes::from_static(&[0x01])))
                .await
                .is_err()
            {
                #[cfg(feature = "tracing")]
                tracing::warn!("failed to send client heartbeat; closing session");
                return;
            }
        }
    }

    fn start_event_dispatcher(self: &Arc<Self>) -> IncomingEventQueue {
        let config = &self.runtime.config;
        let (event_queue_tx, mut event_queue_rx) = tokio::sync::mpsc::channel(config.channel_capacity);
        let budget = PendingEventBudget::new(config.max_pending_event_bytes);
        let session = Arc::clone(self);
        let task = tokio::task::spawn(async move {
            let dispatcher = session.runtime.event_registry.dispatch_queued_events(
                &session,
                &mut event_queue_rx,
                &session.runtime.config.packet_codec,
                &session.cancel_token,
                Self::is_ready,
            );

            match call_catching_unwind(|| dispatcher).await {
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

        // Cleanup joins the read task before taking the dispatcher handle.
        *self.event_dispatcher_task.lock() = Some(task);
        (event_queue_tx, budget)
    }

    pub fn client(&self) -> WsIoClient {
        WsIoClient(Arc::clone(&self.runtime))
    }

    /// Queues the event on this connection only. It may overtake events buffered by
    /// [`WsIoClient::emit`]. A reconnect never replays it.
    ///
    /// # Errors
    ///
    /// The session must be ready and `event` must be nonempty. The transformed packet must fit
    /// [`WsIoClientBuilder::max_outgoing_message_size`](crate::builder::WsIoClientBuilder::max_outgoing_message_size).
    pub async fn emit<D: Serialize>(&self, event: impl AsRef<str>, data: Option<&D>) -> WsIoResult<()> {
        let event = event.as_ref();
        validate_event_name(event)?;
        let not_ready = || WsIoError::invalid_state("emit", self.state.get());
        if !self.is_ready() {
            return Err(not_ready());
        }

        select! {
            biased;
            () = self.cancel_token.cancelled() => return Err(not_ready()),
            result = async {
                let config = &self.runtime.config;
                let message = encode_event_to_message(
                    &config.packet_codec,
                    &config.packet_transformer,
                    config.max_outgoing_message_size,
                    event,
                    data,
                ).await?;

                self.reserve_event_slot().await.ok_or_else(not_ready)?.send(message);
                WsIoResult::Ok(())
            } => result?,
        }

        #[cfg(feature = "tracing")]
        tracing::trace!(event, has_data = data.is_some(), "queued client session event message");
        Ok(())
    }

    pub(super) fn reached_ready(&self) -> bool {
        // The runtime reads this after joining the read task that sets it.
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

    use super::*;
    use crate::{
        builder::WsIoClientBuilder,
        core::packet::codecs::WsIoPacketCodec,
        test_support::{
            self,
            TEST_TIMEOUT,
        },
    };

    fn new_session(
        configure: impl FnOnce(WsIoClientBuilder) -> WsIoClientBuilder,
    ) -> (Arc<WsIoClientSession>, tokio::sync::mpsc::Receiver<Message>) {
        let builder = WsIoClient::builder("ws://localhost/test").unwrap().channel_capacity(1);
        let runtime = configure(builder).build().unwrap().0;
        let run = runtime.current_run.load_full();
        WsIoClientSession::new(runtime, run)
    }

    async fn incoming(session: &Arc<WsIoClientSession>, packet: WsIoPacket) -> WsIoResult<()> {
        incoming_with_queue(session, packet, &mut None).await
    }

    async fn incoming_with_queue(
        session: &Arc<WsIoClientSession>,
        packet: WsIoPacket,
        event_queue: &mut Option<IncomingEventQueue>,
    ) -> WsIoResult<()> {
        let config = &session.runtime.config;
        let encoded_packet = config
            .packet_transformer
            .encode(config.packet_codec.encode(&packet)?)
            .await?;

        session.handle_incoming_packet(encoded_packet, event_queue).await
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

        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();
        let _old_attempt = tokio::time::timeout(TEST_TIMEOUT, attempts.recv())
            .await
            .unwrap()
            .unwrap();

        let (stale_session, _messages) =
            WsIoClientSession::new(Arc::clone(&client.0), client.0.current_run.load_full());

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, client.connect()).await.unwrap();

        let new_attempt = tokio::time::timeout(TEST_TIMEOUT, attempts.recv())
            .await
            .unwrap()
            .unwrap();

        incoming(&stale_session, WsIoPacket::new_disconnect()).await.unwrap();
        // With the clock paused, sleeping returns only after the spawned stop request has run.
        tokio::time::sleep(Duration::from_millis(1)).await;
        new_attempt.send(()).unwrap();
        let _retry = tokio::time::timeout(TEST_TIMEOUT, attempts.recv())
            .await
            .unwrap()
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, client.disconnect()).await.unwrap();
    }

    async fn ready(session: &Arc<WsIoClientSession>, messages: &mut tokio::sync::mpsc::Receiver<Message>) {
        session.start_init_timeout();
        incoming(session, WsIoPacket::new_init(None)).await.unwrap();
        let packet = decode_message(session, &messages.try_recv().unwrap()).await;
        std::assert_matches!(packet.r#type, WsIoPacketType::Init);
        incoming(session, WsIoPacket::new_ready()).await.unwrap();
    }

    #[tokio::test]
    async fn handshake_rejects_out_of_order_packets_and_gates_events_until_ready() {
        let (session, mut messages) = new_session(|builder| builder);
        let (received, mut events) = tokio::sync::mpsc::unbounded_channel();
        session.runtime.event_registry.on("e", move |_, value: Arc<u8>| {
            std::future::ready(received.send(*value).map_err(anyhow::Error::from))
        });

        let event = |value: u8| {
            WsIoPacket::new_event(
                "e",
                Some(session.runtime.config.packet_codec.encode_data(&value).unwrap()),
            )
        };

        let mut event_queue = None;

        session.start_init_timeout();
        std::assert_matches!(
            incoming(&session, WsIoPacket::new_ready()).await,
            Err(WsIoError::Protocol(_))
        );

        incoming_with_queue(&session, event(1), &mut event_queue).await.unwrap();
        incoming(&session, WsIoPacket::new_init(None)).await.unwrap();
        assert_eq!(session.state.get(), SessionState::AwaitingReady);
        messages.try_recv().unwrap();
        incoming_with_queue(&session, event(2), &mut event_queue).await.unwrap();
        std::assert_matches!(
            incoming(&session, WsIoPacket::new_init(None)).await,
            Err(WsIoError::Protocol(_))
        );

        incoming(&session, WsIoPacket::new_ready()).await.unwrap();
        assert!(session.is_ready());
        std::assert_matches!(
            incoming(&session, WsIoPacket::new_ready()).await,
            Err(WsIoError::Protocol(_))
        );

        incoming_with_queue(&session, event(3), &mut event_queue).await.unwrap();

        assert_eq!(
            tokio::time::timeout(TEST_TIMEOUT, events.recv()).await.unwrap(),
            Some(3)
        );

        assert_eq!(events.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        session.close();
        assert!(session.reserve_event_slot().await.is_none());

        std::assert_matches!(
            incoming(&session, WsIoPacket::new_init(None)).await,
            Err(WsIoError::Protocol(_))
        );

        std::assert_matches!(
            incoming(&session, WsIoPacket::new_ready()).await,
            Err(WsIoError::Protocol(_))
        );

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
            let (session, mut messages) = new_session(configure);
            session.start_init_timeout();
            if awaiting_ready {
                incoming(&session, WsIoPacket::new_init(None)).await.unwrap();
                messages.try_recv().unwrap();
            }

            tokio::time::timeout(Duration::from_secs(3), session.cancel_token.cancelled())
                .await
                .unwrap();

            assert_eq!(session.state.get(), SessionState::Closing);
            session.cleanup().await;
        }

        let (session, mut messages) = new_session(configure);
        ready(&session, &mut messages).await;
        tokio::time::advance(Duration::from_secs(3)).await;
        tokio::task::yield_now().await;
        assert!(session.is_ready());
        assert!(!session.cancel_token.is_cancelled());
        assert!(session.handshake_timeout_task.lock().is_none());
        session.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    #[expect(
        closure_returning_async_block,
        reason = "an async closure would borrow its captures, which the `Fn -> Fut` bound rejects"
    )]
    async fn init_handler_failure_and_timeout_never_publish_ready_or_a_response() {
        for stalls in [false, true] {
            let (session, mut messages) = new_session(|builder| {
                builder.init_handler_timeout(Duration::from_secs(1)).with_init_handler(
                    move |_, _: Option<()>| async move {
                        if stalls {
                            pending::<()>().await;
                        }

                        Err::<Option<()>, _>(anyhow::anyhow!("init failed"))
                    },
                )
            });

            session.start_init_timeout();
            let error = tokio::time::timeout(TEST_TIMEOUT, incoming(&session, WsIoPacket::new_init(None)))
                .await
                .unwrap()
                .unwrap_err();

            if stalls {
                std::assert_matches!(
                    error,
                    WsIoError::Timeout {
                        operation: "init handler",
                        ..
                    }
                );
            } else {
                std::assert_matches!(error, WsIoError::Handler { handler: "init", .. });
            }

            assert!(!session.is_ready());
            assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
            assert!(session.handshake_timeout_task.lock().is_none());
            session.cleanup().await;
        }
    }

    #[tokio::test]
    async fn oversized_init_handler_response_is_rejected_before_sending() {
        let (session, mut messages) = new_session(|builder| {
            builder
                .with_init_handler(async |_, _: Option<()>| Ok(Some(Bytes::from_static(&[0; 64]))))
                .max_outgoing_message_size(32)
        });

        let error = incoming(&session, WsIoPacket::new_init(None)).await.unwrap_err();
        std::assert_matches!(
            error,
            WsIoError::MessageTooLarge {
                limit: 32,
                limit_name: "max_outgoing_message_size",
                size: 71,
            }
        );

        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        assert!(!session.is_ready());
        session.cleanup().await;
    }

    #[tokio::test]
    async fn close_drops_a_running_init_handler_without_responding() {
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let handler_alive = Arc::new(());
        let handler_guard = Arc::clone(&handler_alive);
        let (session, mut messages) = new_session(|builder| {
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

        session.start_init_timeout();
        let mut init = Box::pin(incoming(&session, WsIoPacket::new_init(None)));
        assert!(poll!(&mut init).is_pending());
        started_rx.try_recv().unwrap();
        session.close();
        tokio::time::timeout(TEST_TIMEOUT, init).await.unwrap().unwrap();
        // Only this test and the registered handler closure still hold it.
        assert_eq!(Arc::strong_count(&handler_alive), 2);
        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        assert!(session.handshake_timeout_task.lock().is_none());
        session.cleanup().await;
    }

    #[tokio::test]
    async fn session_emit_requires_ready_and_fails_once_the_session_closes() {
        let (session, mut messages) = new_session(|builder| builder);
        std::assert_matches!(
            session.emit("e", Some(&1_u8)).await,
            Err(WsIoError::InvalidState { action: "emit", .. })
        );

        ready(&session, &mut messages).await;
        std::assert_matches!(session.emit("", Some(&1_u8)).await, Err(WsIoError::EmptyEventName));
        session.emit("e", Some(&1_u8)).await.unwrap();
        let packet = decode_message(&session, &messages.try_recv().unwrap()).await;
        std::assert_matches!(packet.r#type, WsIoPacketType::Event);
        assert_eq!(packet.key.as_deref(), Some("e"));
        assert_eq!(packet.data.as_deref(), Some([1].as_slice()));

        session.emit("e", Some(&2_u8)).await.unwrap();
        let mut blocked = Box::pin(session.emit("e", Some(&3_u8)));
        assert!(poll!(&mut blocked).is_pending());
        session.close();
        std::assert_matches!(
            tokio::time::timeout(TEST_TIMEOUT, blocked).await.unwrap(),
            Err(WsIoError::InvalidState { action: "emit", .. })
        );

        let queued = decode_message(&session, &messages.try_recv().unwrap()).await;
        assert_eq!(queued.data.as_deref(), Some([2].as_slice()));
        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        session.cleanup().await;
    }

    #[tokio::test]
    async fn full_queues_do_not_block_close_or_event_waiters() {
        let (session, mut messages) = new_session(|builder| builder);
        ready(&session, &mut messages).await;
        session.send_message(Message::Binary(Bytes::new())).await.unwrap();
        let mut waiting_for_slot = Box::pin(session.reserve_event_slot());
        assert!(poll!(&mut waiting_for_slot).is_pending());

        let (started, mut starts) = tokio::sync::mpsc::unbounded_channel();
        session.runtime.event_registry.on("e", move |_, _: Arc<()>| {
            started.send(()).unwrap();
            std::future::pending()
        });

        let event = || WsIoPacket::new_event("e", None);
        let mut event_queue = None;
        incoming_with_queue(&session, event(), &mut event_queue).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, starts.recv())
            .await
            .unwrap()
            .unwrap();

        incoming_with_queue(&session, event(), &mut event_queue).await.unwrap();

        let mut blocked = Box::pin(incoming_with_queue(&session, event(), &mut event_queue));
        assert!(poll!(&mut blocked).is_pending());
        session.close();
        session.close();
        tokio::time::timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert!(session.cancel_token.is_cancelled());
        messages.try_recv().unwrap();
        assert!(
            tokio::time::timeout(TEST_TIMEOUT, waiting_for_slot)
                .await
                .unwrap()
                .is_none()
        );

        tokio::time::timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
        assert_eq!(starts.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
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

        let (session, mut messages) =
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

        let event = || {
            WsIoPacket::new_event(
                "e",
                Some(session.runtime.config.packet_codec.encode_data(&7_u8).unwrap()),
            )
        };

        let mut event_queue = None;
        incoming_with_queue(&session, event(), &mut event_queue).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        incoming_with_queue(&session, event(), &mut event_queue).await.unwrap();
        let mut blocked = Box::pin(incoming_with_queue(&session, event(), &mut event_queue));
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

        session.cleanup().await;
    }

    #[tokio::test]
    async fn cleanup_cancels_and_joins_dispatch_without_prior_close() {
        let closes = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&closes);
        let (session, mut messages) = new_session(|builder| {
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
            test_support::park_until_dropped(started_tx.clone(), alive_tx.clone())
        });

        let mut event_queue = None;
        incoming_with_queue(&session, WsIoPacket::new_event("e", None), &mut event_queue)
            .await
            .unwrap();

        tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        session.runtime.event_registry.off_by_handler_id("e", id);
        assert!(!session.cancel_token.is_cancelled());
        tokio::time::timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
        assert!(session.cancel_token.is_cancelled());
        assert_eq!(
            alive_rx.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        );

        assert_eq!(closes.load(Ordering::SeqCst), 1);
        assert!(session.event_dispatcher_task.lock().is_none());
        assert_eq!(session.state.get(), SessionState::Closed);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cleanup_waits_for_handlers_running_on_other_workers() {
        struct Running(Arc<AtomicUsize>);

        impl Drop for Running {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }

        let running = Arc::new(AtomicUsize::new(0));
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Arc::new(std::sync::Mutex::new(release_rx));
        let (closed_tx, mut closed_rx) = tokio::sync::mpsc::unbounded_channel();
        let observed = Arc::clone(&running);
        let (session, mut messages) = new_session(|builder| {
            builder.on_session_close(move |_| {
                closed_tx.send(observed.load(Ordering::SeqCst)).unwrap();
                let _ = release_tx.send(());
                async { Ok(()) }
            })
        });

        ready(&session, &mut messages).await;
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        for blocks in [true, false] {
            let (running, release_rx, started_tx) = (Arc::clone(&running), Arc::clone(&release_rx), started_tx.clone());
            session.runtime.event_registry.on("e", move |_, _: Arc<()>| {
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

        incoming(&session, WsIoPacket::new_event("e", None)).await.unwrap();
        for _ in 0..2 {
            tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
                .await
                .unwrap()
                .unwrap();
        }

        tokio::time::timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
        assert_eq!(
            closed_rx.recv().await,
            Some(0),
            "close hook ran while handlers were running"
        );
    }

    #[tokio::test(start_paused = true)]
    #[expect(
        closure_returning_async_block,
        reason = "an async closure would borrow its captures, which the `Fn -> Fut` bound rejects"
    )]
    async fn stalled_or_panicking_close_hook_still_finishes_cleanup() {
        for panics in [false, true] {
            let (session, _) = new_session(|builder| {
                builder
                    .on_session_close_handler_timeout(Duration::from_secs(1))
                    .on_session_close(move |_| async move {
                        assert!(!panics, "close hook panicked");
                        pending::<()>().await;
                        Ok(())
                    })
            });

            let started = tokio::time::Instant::now();
            tokio::time::timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
            let expected = if panics { Duration::ZERO } else { Duration::from_secs(1) };
            assert_eq!(started.elapsed(), expected, "panics: {panics}");
            assert_eq!(session.state.get(), SessionState::Closed, "panics: {panics}");
        }
    }

    #[tokio::test]
    async fn init_exchange_is_typed_and_ready_hook_runs_once() {
        let (ready_tx, mut ready_rx) = tokio::sync::mpsc::unbounded_channel();
        let (session, mut messages) = new_session(|builder| {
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

        session.start_init_timeout();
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
        assert!(
            tokio::time::timeout(TEST_TIMEOUT, ready_rx.recv())
                .await
                .unwrap()
                .unwrap()
        );

        std::assert_matches!(
            incoming(&session, WsIoPacket::new_ready()).await,
            Err(WsIoError::Protocol(_))
        );

        session.cleanup().await;
        assert_eq!(ready_rx.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
    }

    #[tokio::test]
    async fn close_cancels_managed_work_before_cleanup() {
        let (session, _) = new_session(|builder| builder);
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        let (alive_tx, mut alive_rx) = tokio::sync::mpsc::unbounded_channel();
        session.spawn_task(test_support::park_until_dropped(started_tx, alive_tx));
        tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
            .await
            .unwrap()
            .unwrap();

        session.close();
        assert!(
            tokio::time::timeout(TEST_TIMEOUT, alive_rx.recv())
                .await
                .unwrap()
                .is_none()
        );

        session.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn cleanup_aborts_pending_handshake_watchdogs() {
        for awaiting_ready in [false, true] {
            let (session, mut messages) = new_session(|builder| builder);
            session.start_init_timeout();
            if awaiting_ready {
                incoming(&session, WsIoPacket::new_init(None)).await.unwrap();
                messages.try_recv().unwrap();
            }

            let watchdog_abort = session.handshake_timeout_task.lock().as_ref().unwrap().abort_handle();
            assert!(!watchdog_abort.is_finished());
            session.cleanup().await;
            assert_eq!(session.state.get(), SessionState::Closed);
            drop(session);

            // The watchdog holds the session's last sender until its task is dropped.
            let start = tokio::time::Instant::now();
            assert!(
                tokio::time::timeout(TEST_TIMEOUT, messages.recv())
                    .await
                    .unwrap()
                    .is_none()
            );

            assert_eq!(start.elapsed(), Duration::ZERO);
            assert!(watchdog_abort.is_finished());
        }
    }
}
