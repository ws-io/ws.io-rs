use std::{
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        LazyLock,
    },
};

use anyhow::{
    Result,
    anyhow,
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
        packet::{
            WsIoPacket,
            WsIoPacketType,
        },
        traits::task::spawner::TaskSpawner,
        utils::task::abort_locked_task,
    },
    runtime::WsIoClientRuntime,
};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, IntoPrimitive, PartialEq, TryFromPrimitive)]
enum SessionState {
    AwaitingInit,
    AwaitingReady,
    Closed,
    Closing,
    Created,
    Initiating,
    Ready,
}

#[derive(Debug)]
pub struct WsIoClientSession {
    cancel_token: CancellationToken,
    event_dispatcher_task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    event_queue_tx: tokio::sync::mpsc::Sender<WsIoPacket>,
    init_timeout_task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    message_tx: tokio::sync::mpsc::Sender<Arc<Message>>,
    ping_task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    ready_timeout_task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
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
        tokio::sync::mpsc::Receiver<Arc<Message>>,
        tokio::sync::mpsc::Receiver<WsIoPacket>,
    ) {
        let channel_capacity = runtime.config.channel_capacity;
        let (event_queue_tx, event_queue_rx) = tokio::sync::mpsc::channel(channel_capacity);
        let (message_tx, message_rx) = tokio::sync::mpsc::channel(channel_capacity);

        (
            Arc::new(Self {
                cancel_token: CancellationToken::new(),
                event_dispatcher_task: tokio::sync::Mutex::new(None),
                event_queue_tx,
                init_timeout_task: tokio::sync::Mutex::new(None),
                message_tx,
                ping_task: tokio::sync::Mutex::new(None),
                ready_timeout_task: tokio::sync::Mutex::new(None),
                runtime,
                state: AtomicEnumCell::new(SessionState::Created),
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
        let runtime = Arc::clone(&self.runtime);
        tokio::task::spawn(async move { runtime.disconnect().await });
    }

    #[inline]
    async fn handle_event_packet(self: &Arc<Self>, packet: WsIoPacket) -> Result<()> {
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
            result = self.event_queue_tx.send(packet) => result.map_err(|_| anyhow!("event dispatcher is closed")),
        }
    }

    async fn handle_init_packet(self: &Arc<Self>, packet_data: Option<&[u8]>) -> Result<()> {
        self.state
            .try_transition(SessionState::AwaitingInit, SessionState::Initiating)
            .map_err(|error| {
                #[cfg(feature = "tracing")]
                tracing::debug!(state = ?error.actual, "received init packet in invalid client session state");
                anyhow!("Received init packet in invalid state: {:?}", error.actual)
            })?;

        #[cfg(feature = "tracing")]
        tracing::debug!("received server init packet");

        abort_locked_task(&self.init_timeout_task).await;

        let response_data = if let Some(init_handler) = &self.runtime.config.init_handler {
            match timeout(
                self.runtime.config.init_handler_timeout,
                init_handler(Arc::clone(self), packet_data, &self.runtime.config.packet_codec),
            )
            .await
            {
                Ok(result) => result?,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(error = %err, "client init handler timed out");
                    return Err(err.into());
                },
            }
        } else {
            None
        };

        self.state
            .try_transition(SessionState::Initiating, SessionState::AwaitingReady)?;

        let session = Arc::clone(self);
        *self.ready_timeout_task.lock().await = Some(tokio::task::spawn(async move {
            sleep(session.runtime.config.ready_packet_timeout).await;
            if session.state.is(SessionState::AwaitingReady) {
                #[cfg(feature = "tracing")]
                tracing::warn!("timed out waiting for server ready packet");
                session.close();
            }
        }));

        self.send_packet(&WsIoPacket::new_init(response_data)).await
    }

    async fn handle_ready_packet(self: &Arc<Self>) -> Result<()> {
        self.state
            .try_transition(SessionState::AwaitingReady, SessionState::Ready)
            .map_err(|error| {
                #[cfg(feature = "tracing")]
                tracing::debug!(state = ?error.actual, "received ready packet in invalid client session state");
                anyhow!("Received ready packet in invalid state: {:?}", error.actual)
            })?;

        #[cfg(feature = "tracing")]
        tracing::debug!("client session is ready");

        abort_locked_task(&self.ready_timeout_task).await;

        self.runtime.wake_send_event_message_task_notify.notify_waiters();

        if let Some(on_session_ready_handler) = &self.runtime.config.on_session_ready_handler {
            self.spawn_task(on_session_ready_handler(Arc::clone(self)));
        }

        Ok(())
    }

    async fn send_message(&self, message: Arc<Message>) -> Result<()> {
        Ok(self.message_tx.send(message).await?)
    }

    async fn send_packet(&self, packet: &WsIoPacket) -> Result<()> {
        self.send_message(self.runtime.encode_packet_to_message(packet).await?)
            .await
    }

    pub(super) async fn cleanup(self: &Arc<Self>) {
        #[cfg(feature = "tracing")]
        tracing::debug!("cleaning up client session");

        self.state.store(SessionState::Closing);

        // Revoke work immediately, including when the transport closed independently.
        self.cancel_token.cancel();

        let event_dispatcher_task = self.event_dispatcher_task.lock().await.take();
        if let Some(event_dispatcher_task) = event_dispatcher_task {
            event_dispatcher_task.abort();
            let _ = event_dispatcher_task.await;
        }

        abort_locked_task(&self.init_timeout_task).await;
        abort_locked_task(&self.ping_task).await;
        abort_locked_task(&self.ready_timeout_task).await;

        if let Some(on_session_close_handler) = &self.runtime.config.on_session_close_handler
            && let Err(_err) = timeout(
                self.runtime.config.on_session_close_handler_timeout,
                on_session_close_handler(Arc::clone(self)),
            )
            .await
        {
            #[cfg(feature = "tracing")]
            tracing::warn!(error = %_err, "client session close handler timed out");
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
            | SessionState::Created
            | SessionState::Initiating
            | SessionState::Ready => Some(SessionState::Closing),
        }) else {
            return;
        };

        #[cfg(feature = "tracing")]
        tracing::debug!(state = ?_previous, "closing client session");

        // Revoke event dispatch and managed tasks before waiting for transport shutdown.
        self.cancel_token.cancel();

        // A full queue skips the close frame; transport shutdown can then wait up to disconnect_timeout.
        let _ = self.message_tx.try_send(Arc::new(Message::Close(None)));
    }

    pub(super) async fn emit_event_message(&self, message: Arc<Message>) -> Result<()> {
        self.state.ensure(SessionState::Ready, |state| {
            format!("Cannot emit event message in invalid state: {state:?}")
        })?;

        self.send_message(message).await
    }

    pub(super) async fn handle_incoming_packet(self: &Arc<Self>, encoded_packet: Bytes) -> Result<()> {
        let packet = {
            let encoded_packet = self.runtime.config.packet_transformer.decode(encoded_packet).await?;
            match self.runtime.config.packet_codec.decode(&encoded_packet) {
                Ok(packet) => packet,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(error = %err, "failed to decode server packet");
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
                    return self.handle_event_packet(packet).await;
                }

                Ok(())
            },
            WsIoPacketType::Init => self.handle_init_packet(packet.data.as_deref()).await,
            WsIoPacketType::Ready => self.handle_ready_packet().await,
        }
    }

    pub(super) async fn init(self: &Arc<Self>) {
        self.state.store(SessionState::AwaitingInit);
        #[cfg(feature = "tracing")]
        tracing::debug!("client session awaiting server init packet");
        let session = Arc::clone(self);

        *self.init_timeout_task.lock().await = Some(tokio::task::spawn(async move {
            sleep(session.runtime.config.init_packet_timeout).await;
            if session.state.is(SessionState::AwaitingInit) {
                #[cfg(feature = "tracing")]
                tracing::warn!("timed out waiting for server init packet");
                session.close();
            }
        }));

        let session = Arc::clone(self);
        *self.ping_task.lock().await = Some(tokio::task::spawn(async move {
            loop {
                sleep(session.runtime.config.ping_interval).await;
                if session.send_message(PING_MESSAGE.clone()).await.is_err() {
                    #[cfg(feature = "tracing")]
                    tracing::warn!("failed to send client heartbeat; closing session");
                    session.close();
                    break;
                }
            }
        }));
    }

    pub(super) async fn start_event_dispatcher(
        self: &Arc<Self>,
        mut event_queue_rx: tokio::sync::mpsc::Receiver<WsIoPacket>,
    ) {
        let cancel_token = self.cancel_token();
        let session = Arc::clone(self);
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

                    if !session.is_ready() {
                        break;
                    }

                    let Some(event) = event_packet.key else {
                        continue;
                    };

                    if let Err(_err) = session
                        .runtime
                        .event_registry
                        .dispatch_event_packet(
                            Arc::clone(&session),
                            event,
                            &session.runtime.config.packet_codec,
                            event_packet.data,
                            &cancel_token,
                        )
                        .await
                    {
                        #[cfg(feature = "tracing")]
                        tracing::warn!(error = %_err, "client event dispatcher failed; closing session");
                        session.close();
                        break;
                    }
                }
            };

            if AssertUnwindSafe(dispatcher).catch_unwind().await.is_err() {
                #[cfg(feature = "tracing")]
                tracing::error!("client event dispatcher panicked; closing session");
                session.close();
            }
        }));
    }

    pub fn client(&self) -> WsIoClient {
        WsIoClient(Arc::clone(&self.runtime))
    }

    pub fn is_ready(&self) -> bool {
        self.state.is(SessionState::Ready)
    }
}

static PING_MESSAGE: LazyLock<Arc<Message>> = LazyLock::new(|| Arc::new(Message::Binary(vec![0x01].into())));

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
        tokio::sync::mpsc::Receiver<Arc<Message>>,
        tokio::sync::mpsc::Receiver<WsIoPacket>,
    ) {
        let builder = WsIoClient::builder("ws://localhost/test").unwrap().channel_capacity(1);
        WsIoClientSession::new(configure(builder).build().unwrap().0)
    }

    async fn incoming(session: &Arc<WsIoClientSession>, packet: WsIoPacket) -> Result<()> {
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

    async fn ready(session: &Arc<WsIoClientSession>, messages: &mut tokio::sync::mpsc::Receiver<Arc<Message>>) {
        session.init().await;
        incoming(session, WsIoPacket::new_init(None)).await.unwrap();
        let packet = decode_message(session, &messages.try_recv().unwrap()).await;
        assert!(matches!(packet.r#type, WsIoPacketType::Init));
        incoming(session, WsIoPacket::new_ready()).await.unwrap();
    }

    #[tokio::test]
    async fn handshake_rejects_out_of_order_packets_and_gates_events_until_ready() {
        let (session, mut messages, mut events) = new_session(|builder| builder);
        assert!(incoming(&session, WsIoPacket::new_init(None)).await.is_err());
        assert!(incoming(&session, WsIoPacket::new_ready()).await.is_err());
        session.init().await;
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

        assert_eq!(events.try_recv().unwrap().key.as_deref(), Some("accepted"));
        session.close();
        assert!(
            session
                .emit_event_message(Arc::new(Message::Binary(Bytes::new())))
                .await
                .is_err()
        );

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
            session.init().await;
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
        assert!(session.init_timeout_task.lock().await.is_none());
        assert!(session.ready_timeout_task.lock().await.is_none());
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

                        Err::<Option<()>, _>(anyhow!("init failed"))
                    },
                )
            });

            session.init().await;
            assert!(
                timeout(TEST_TIMEOUT, incoming(&session, WsIoPacket::new_init(None)))
                    .await
                    .unwrap()
                    .is_err()
            );

            assert!(!session.is_ready());
            assert!(messages.try_recv().is_err());
            assert!(session.ready_timeout_task.lock().await.is_none());
            session.cleanup().await;
        }
    }

    #[tokio::test]
    async fn full_queues_do_not_block_close_or_event_waiters() {
        let (session, mut messages, mut events) = new_session(|builder| builder);
        ready(&session, &mut messages).await;
        session
            .send_message(Arc::new(Message::Binary(Bytes::new())))
            .await
            .unwrap();

        incoming(&session, WsIoPacket::new_event("first", None)).await.unwrap();
        let mut blocked = Box::pin(incoming(&session, WsIoPacket::new_event("blocked", None)));
        assert!(poll!(&mut blocked).is_pending());
        session.close();
        // Closing again must be a no-op.
        session.close();
        timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert!(session.cancel_token.is_cancelled());
        assert_eq!(events.try_recv().unwrap().key.as_deref(), Some("first"));
        assert!(events.try_recv().is_err());
        timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
        assert!(session.ping_task.lock().await.is_none());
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

        session.start_event_dispatcher(events).await;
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
        assert!(session.event_dispatcher_task.lock().await.is_none());
        assert!(session.ping_task.lock().await.is_none());
        assert_eq!(session.state.get(), SessionState::Closed);
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_close_hook_is_bounded_by_timeout() {
        let (session, _, _) = new_session(|builder| {
            builder
                .on_session_close_handler_timeout(Duration::from_secs(1))
                .on_session_close(async |_| {
                    pending::<()>().await;
                    Ok(())
                })
        });

        timeout(TEST_TIMEOUT, session.cleanup()).await.unwrap();
        assert_eq!(session.state.get(), SessionState::Closed);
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

        session.init().await;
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
            session.init().await;
            if awaiting_ready {
                incoming(&session, WsIoPacket::new_init(None)).await.unwrap();
                messages.try_recv().unwrap();
            }

            let watchdog = if awaiting_ready {
                &session.ready_timeout_task
            } else {
                &session.init_timeout_task
            };

            let watchdog_abort = watchdog.lock().await.as_ref().unwrap().abort_handle();
            let ping_abort = session.ping_task.lock().await.as_ref().unwrap().abort_handle();
            assert!(!watchdog_abort.is_finished());
            assert!(!ping_abort.is_finished());
            session.cleanup().await;
            assert!(watchdog.lock().await.is_none());
            assert!(session.ping_task.lock().await.is_none());
            // abort_locked_task requests cancellation; it does not promise to join.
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
