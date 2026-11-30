use std::{
    any::{
        Any,
        TypeId,
    },
    fmt,
    fmt::{
        Debug as FmtDebug,
        Formatter,
    },
    iter::once,
    mem,
    panic::AssertUnwindSafe,
    pin::Pin,
    sync::{
        Arc,
        LazyLock,
        atomic::{
            AtomicBool,
            AtomicU32,
            Ordering,
        },
    },
};

use bytes::Bytes;
use foldhash::HashMap;
use futures_util::FutureExt;
use serde::de::DeserializeOwned;
use tokio::select;
use tokio_util::sync::CancellationToken;

use crate::{
    error::WsIoResult,
    packet::codecs::WsIoPacketCodec,
    transport::PendingEvent,
};

type DataDecoder = fn(&[u8], &WsIoPacketCodec) -> WsIoResult<Arc<dyn Any + Send + Sync>>;
type Handler<C> = Arc<
    dyn Fn(Arc<C>, Arc<dyn Any + Send + Sync>) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'static>>
        + Send
        + Sync
        + 'static,
>;

type HandlerResult = anyhow::Result<anyhow::Result<()>, Box<dyn Any + Send>>;

static EMPTY_EVENT_DATA_ANY_ARC: LazyLock<Arc<dyn Any + Send + Sync>> = LazyLock::new(|| Arc::new(()));

/// Never empty while stored in the registry; replaced as a whole on every change so dispatch
/// only clones the `Arc` under the read lock.
type Handlers<C> = Arc<[(u32, Handler<C>)]>;

struct EventEntry<C> {
    data_decoder: DataDecoder,
    data_type_id: TypeId,
    handlers: Handlers<C>,
}

impl<C> FmtDebug for EventEntry<C> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventEntry")
            .field("data_decoder", &self.data_decoder)
            .field("data_type_id", &self.data_type_id)
            .field("handlers_len", &self.handlers.len())
            .finish()
    }
}

/// Removed handlers are dropped after the lock is released, so a captured value whose `Drop`
/// calls back into the registry cannot deadlock.
#[derive(Debug)]
pub struct WsIoEventRegistry<C: Send + Sync + 'static> {
    /// Read and written only under the `event_entries` write lock, so `close` and `on` cannot race.
    closed: AtomicBool,
    event_entries: parking_lot::RwLock<HashMap<String, EventEntry<C>>>,
    next_handler_id: AtomicU32,
}

impl<C: Send + Sync + 'static> Default for WsIoEventRegistry<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C: Send + Sync + 'static> WsIoEventRegistry<C> {
    #[inline]
    pub fn new() -> Self {
        Self {
            closed: AtomicBool::new(false),
            event_entries: parking_lot::RwLock::new(HashMap::default()),
            next_handler_id: AtomicU32::new(0),
        }
    }

    /// Dispatches one event packet and waits until all selected handlers finish or are canceled.
    ///
    /// Handlers run concurrently in unspecified order: a single handler inline,
    /// multiple handlers in separate tasks. Without payload data, only handlers
    /// registered for `()` run. Handler errors and panics do not fail dispatch and
    /// are logged when the `tracing` feature is enabled.
    ///
    /// # Errors
    ///
    /// Returns [`WsIoError::Codec`](crate::error::WsIoError::Codec) if the data cannot be decoded
    /// as the registered payload type.
    ///
    /// # Panics
    ///
    /// Panics if multiple handlers are spawned outside a Tokio runtime.
    ///
    /// # Cancellation safety
    ///
    /// Canceling `cancel_token` drops unfinished handler futures. Dropping this
    /// dispatch future drops its inline handler future or aborts its handler tasks.
    /// Neither action rolls back completed side effects; retrying may invoke handlers again.
    #[inline]
    pub async fn dispatch_event_packet(
        &self,
        ctx: Arc<C>,
        event: impl AsRef<str>,
        packet_codec: &WsIoPacketCodec,
        packet_data: Option<Bytes>,
        cancel_token: &CancellationToken,
    ) -> WsIoResult<()> {
        let event = event.as_ref();
        let Some((data_decoder, data_type_id, handlers)) = self.event_entries.read().get(event).map(|event_entry| {
            (
                event_entry.data_decoder,
                event_entry.data_type_id,
                Arc::clone(&event_entry.handlers),
            )
        }) else {
            #[cfg(feature = "tracing")]
            tracing::trace!(event, "dropping event packet without registered handlers");
            return Ok(());
        };

        let data = match packet_data {
            Some(bytes) => match data_decoder(&bytes, packet_codec) {
                Ok(data) => data,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(
                        event,
                        error = &err as &(dyn std::error::Error + 'static),
                        "failed to decode event packet data"
                    );

                    return Err(err);
                },
            },
            None if data_type_id == TypeId::of::<()>() => EMPTY_EVENT_DATA_ANY_ARC.clone(),
            None => {
                #[cfg(feature = "tracing")]
                tracing::trace!(event, "dropping event packet without data for handlers expecting data");
                return Ok(());
            },
        };

        match &*handlers {
            [] => {},
            [(_, handler)] => {
                #[cfg(feature = "tracing")]
                tracing::trace!(event, handler_count = 1, "dispatching event handlers");

                if let Some(result) = run_handler(Arc::clone(handler), ctx, data, cancel_token).await {
                    log_handler_result(event, result);
                }
            },
            handlers => {
                #[cfg(feature = "tracing")]
                tracing::trace!(event, handler_count = handlers.len(), "dispatching event handlers");

                let mut handler_tasks = tokio::task::JoinSet::new();
                for (_, handler) in handlers {
                    let handler = Arc::clone(handler);
                    let ctx = Arc::clone(&ctx);
                    let data = Arc::clone(&data);
                    let cancel_token = cancel_token.clone();
                    handler_tasks.spawn(async move { run_handler(handler, ctx, data, &cancel_token).await });
                }

                while let Some(result) = handler_tasks.join_next().await {
                    match result {
                        Ok(Some(result)) => log_handler_result(event, result),
                        Ok(None) => {},
                        Err(_err) => {
                            #[cfg(feature = "tracing")]
                            tracing::debug!(event, error = %_err, "event handler task failed");
                        },
                    }
                }
            },
        }

        Ok(())
    }

    /// Dispatches queued events in order, holding each byte permit until its handlers finish.
    /// Stops when cancelled, the queue ends, or the context is no longer ready at dequeue.
    ///
    /// # Errors
    ///
    /// Returns the first payload decoding error from [`Self::dispatch_event_packet`].
    ///
    /// # Panics
    ///
    /// Panics if multiple handlers are spawned outside a Tokio runtime.
    pub async fn dispatch_queued_events(
        &self,
        ctx: &Arc<C>,
        event_queue_rx: &mut tokio::sync::mpsc::Receiver<PendingEvent>,
        packet_codec: &WsIoPacketCodec,
        cancel_token: &CancellationToken,
        is_ready: impl Fn(&C) -> bool,
    ) -> WsIoResult<()> {
        loop {
            let pending = select! {
                biased;
                () = cancel_token.cancelled() => break,
                pending = event_queue_rx.recv() => pending,
            };

            let Some((packet, _permit)) = pending else {
                break;
            };

            if !is_ready(ctx) {
                break;
            }

            if let Some(event) = packet.key {
                self.dispatch_event_packet(Arc::clone(ctx), event, packet_codec, packet.data, cancel_token)
                    .await?;
            }
        }

        Ok(())
    }

    /// Removes every handler and drops later registrations, so handlers that capture the
    /// registry's owner cannot keep it alive after it shuts down. Dispatches already in progress
    /// keep running their handlers.
    #[inline]
    pub fn close(&self) {
        let event_entries = {
            let mut event_entries = self.event_entries.write();
            self.closed.store(true, Ordering::Relaxed);
            mem::take(&mut *event_entries)
        };

        #[cfg(feature = "tracing")]
        tracing::trace!(event_count = event_entries.len(), "closed event registry");
        drop(event_entries);
    }

    #[inline]
    pub fn off(&self, event: impl AsRef<str>) {
        let event = event.as_ref();
        let removed = self.event_entries.write().remove(event);
        #[cfg(feature = "tracing")]
        tracing::trace!(event, removed = removed.is_some(), "removed event handlers");
        drop(removed);
    }

    #[inline]
    pub fn off_by_handler_id(&self, event: impl AsRef<str>, handler_id: u32) {
        let event = event.as_ref();
        let mut event_entries = self.event_entries.write();
        let Some(event_entry) = event_entries.get_mut(event) else {
            return;
        };

        let Some(index) = event_entry.handlers.iter().position(|(id, _)| *id == handler_id) else {
            return;
        };

        let removed = if event_entry.handlers.len() == 1 {
            event_entries.remove(event).map(|event_entry| event_entry.handlers)
        } else {
            let handlers = event_entry
                .handlers
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .map(|(_, handler)| handler.clone())
                .collect();

            Some(mem::replace(&mut event_entry.handlers, handlers))
        };

        drop(event_entries);
        #[cfg(feature = "tracing")]
        tracing::trace!(event, handler_id, "removed event handler by id");
        drop(removed);
    }

    /// # Panics
    ///
    /// Panics if `event` is empty or was already registered with a different `D`.
    #[inline]
    pub fn on<H, Fut, D>(&self, event: impl AsRef<str>, handler: H) -> u32
    where
        H: Fn(Arc<C>, Arc<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
        D: DeserializeOwned + Send + Sync + 'static,
    {
        let event = event.as_ref();
        assert!(!event.is_empty(), "Event key cannot be empty");
        let data_type_id = TypeId::of::<D>();

        let handler: Handler<C> = Arc::new(move |connection, data| {
            Box::pin(handler(
                connection,
                #[expect(
                    clippy::expect_used,
                    reason = "dispatch passes only this entry's decoded `D`, or `()` when `D` is `()`"
                )]
                data.downcast()
                    .expect("event data type does not match the registered handler type"),
            ))
        });

        let mut event_entries = self.event_entries.write();
        let handler_id = self.next_handler_id.fetch_add(1, Ordering::Relaxed);
        if self.closed.load(Ordering::Relaxed) {
            drop(event_entries);
            drop(handler);
            return handler_id;
        }

        let previous = if let Some(event_entry) = event_entries.get_mut(event) {
            assert_eq!(
                event_entry.data_type_id, data_type_id,
                "Event '{event}' already registered with a different data type — each event name must correspond to exactly one payload type."
            );

            let handlers = event_entry
                .handlers
                .iter()
                .cloned()
                .chain(once((handler_id, handler)))
                .collect();

            Some(mem::replace(&mut event_entry.handlers, handlers))
        } else {
            event_entries.insert(
                event.to_owned(),
                EventEntry {
                    data_decoder: decode_data_as_any_arc::<D>,
                    data_type_id,
                    handlers: Arc::new([(handler_id, handler)]),
                },
            );

            None
        };

        drop(event_entries);
        #[cfg(feature = "tracing")]
        tracing::trace!(event, handler_id, "registered event handler");
        drop(previous);
        handler_id
    }
}

#[inline]
fn decode_data_as_any_arc<D: DeserializeOwned + Send + Sync + 'static>(
    bytes: &[u8],
    packet_codec: &WsIoPacketCodec,
) -> WsIoResult<Arc<dyn Any + Send + Sync>> {
    Ok(Arc::new(packet_codec.decode_data::<D>(bytes)?))
}

#[inline]
fn log_handler_result(_event: &str, _result: HandlerResult) {
    #[cfg(feature = "tracing")]
    match _result {
        Ok(Ok(())) => {},
        Ok(Err(err)) => tracing::debug!(event = _event, error = %err, "event handler failed"),
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("<non-string panic payload>");

            tracing::debug!(event = _event, panic = message, "event handler panicked");
        },
    }
}

/// Runs one handler with panic isolation, returning `None` when canceled first.
#[inline]
async fn run_handler<C>(
    handler: Handler<C>,
    ctx: Arc<C>,
    data: Arc<dyn Any + Send + Sync>,
    cancel_token: &CancellationToken,
) -> Option<HandlerResult> {
    select! {
        biased;
        () = cancel_token.cancelled() => None,
        // Calling the handler inside the async block also catches panics raised while creating its future.
        result = AssertUnwindSafe(async move { handler(ctx, data).await }).catch_unwind() => Some(result),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        panic::catch_unwind,
        sync::atomic::AtomicUsize,
    };

    use anyhow::bail;
    use tokio::time::timeout;

    use super::*;
    use crate::{
        error::{
            WsIoCodecOperation,
            WsIoError,
        },
        test_support::{
            TEST_TIMEOUT,
            park_until_dropped,
        },
    };

    async fn dispatch<C: Send + Sync + 'static>(
        registry: &WsIoEventRegistry<C>,
        ctx: Arc<C>,
        data: Option<Bytes>,
        cancel: &CancellationToken,
    ) -> WsIoResult<()> {
        registry
            .dispatch_event_packet(ctx, "e", &WsIoPacketCodec::Msgpack, data, cancel)
            .await
    }

    #[test]
    fn registration_rejects_empty_keys_and_type_conflicts_until_handlers_are_removed() {
        let registry = WsIoEventRegistry::<()>::new();
        assert!(catch_unwind(AssertUnwindSafe(|| registry.on("", async |_, _: Arc<()>| { Ok(()) }))).is_err());
        registry.on("e", async |_, _: Arc<u32>| Ok(()));
        assert!(
            catch_unwind(AssertUnwindSafe(
                || registry.on("e", async |_, _: Arc<String>| { Ok(()) })
            ))
            .is_err()
        );

        // Removing every handler releases the payload type, so registering another type must not panic.
        registry.off("e");
        registry.on("e", async |_, _: Arc<String>| Ok(()));
        let id = registry.on("other", async |_, _: Arc<()>| Ok(()));
        registry.off_by_handler_id("other", id);
        registry.on("other", async |_, _: Arc<String>| Ok(()));
    }

    #[tokio::test]
    async fn removal_and_decode_errors_do_not_invoke_unselected_handlers() {
        let registry = WsIoEventRegistry::<AtomicUsize>::new();
        let count = Arc::new(AtomicUsize::new(0));
        let cancel = CancellationToken::new();
        let first = registry.on("e", async move |ctx, _: Arc<u32>| {
            ctx.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });

        registry.on("e", async move |ctx, _: Arc<u32>| {
            ctx.fetch_add(10, Ordering::SeqCst);
            Ok(())
        });

        registry.off_by_handler_id("e", first);
        registry.off_by_handler_id("e", u32::MAX);
        let data = WsIoPacketCodec::Msgpack.encode_data(&42_u32).unwrap();
        dispatch(&registry, Arc::clone(&count), Some(data), &cancel)
            .await
            .unwrap();

        assert_eq!(count.load(Ordering::SeqCst), 10);
        dispatch(&registry, Arc::clone(&count), None, &cancel).await.unwrap();

        assert!(matches!(
            dispatch(&registry, Arc::clone(&count), Some(Bytes::new()), &cancel).await,
            Err(WsIoError::Codec {
                operation: WsIoCodecOperation::DecodeData,
                ..
            })
        ));

        assert_eq!(count.load(Ordering::SeqCst), 10);
        registry.off("e");
        dispatch(&registry, Arc::clone(&count), Some(Bytes::new()), &cancel)
            .await
            .unwrap();

        assert_eq!(count.load(Ordering::SeqCst), 10);
        registry.on("e", async move |ctx, _: Arc<()>| {
            ctx.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });

        registry.close();
        let captured = Arc::new(());
        let captured_weak = Arc::downgrade(&captured);
        registry.on("e", move |ctx: Arc<AtomicUsize>, _: Arc<()>| {
            let _captured = Arc::clone(&captured);
            async move {
                ctx.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        });

        assert!(captured_weak.upgrade().is_none());
        dispatch(&registry, Arc::clone(&count), None, &cancel).await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 10);
    }

    #[tokio::test]
    async fn errors_and_panics_are_isolated_on_inline_and_spawned_paths() {
        for handlers in [1, 3] {
            for failure in 0..3 {
                let registry = WsIoEventRegistry::<AtomicUsize>::new();
                let count = Arc::new(AtomicUsize::new(0));
                registry.on("e", move |ctx, _: Arc<()>| {
                    ctx.fetch_add(1, Ordering::SeqCst);
                    assert_ne!(failure, 0, "panic creating handler future");
                    async move {
                        assert_ne!(failure, 1, "panic polling handler future");
                        bail!("handler error")
                    }
                });

                for _ in 1..handlers {
                    registry.on("e", async move |ctx, _: Arc<()>| {
                        ctx.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    });
                }

                dispatch(&registry, Arc::clone(&count), None, &CancellationToken::new())
                    .await
                    .unwrap();

                assert_eq!(count.load(Ordering::SeqCst), handlers);
            }
        }
    }

    #[tokio::test]
    async fn active_dispatch_keeps_its_snapshot_when_handlers_are_replaced() {
        let registry = Arc::new(WsIoEventRegistry::<AtomicUsize>::new());
        let count = Arc::new(AtomicUsize::new(0));
        let release = CancellationToken::new();
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
        for _ in 0..2 {
            let release = release.clone();
            let started_tx = started_tx.clone();
            registry.on("e", move |ctx, _: Arc<()>| {
                let release = release.clone();
                let started_tx = started_tx.clone();
                async move {
                    started_tx.send(()).unwrap();
                    release.cancelled().await;
                    ctx.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            });
        }

        let task = tokio::task::spawn({
            let registry = Arc::clone(&registry);
            let count = Arc::clone(&count);
            async move { dispatch(&registry, count, None, &CancellationToken::new()).await }
        });

        for _ in 0..2 {
            timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
        }

        registry.off("e");
        registry.on("e", async move |ctx, _: Arc<()>| {
            ctx.fetch_add(100, Ordering::SeqCst);
            Ok(())
        });

        release.cancel();
        timeout(TEST_TIMEOUT, task).await.unwrap().unwrap().unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 2);
        dispatch(&registry, Arc::clone(&count), None, &CancellationToken::new())
            .await
            .unwrap();

        assert_eq!(count.load(Ordering::SeqCst), 102);
    }

    #[tokio::test]
    async fn cancellation_and_dropping_dispatch_release_all_active_handlers() {
        for handlers in [1, 3] {
            for abort_dispatch in [false, true] {
                let registry = Arc::new(WsIoEventRegistry::<()>::new());
                let cancel = CancellationToken::new();
                let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel();
                let (alive_tx, mut alive_rx) = tokio::sync::mpsc::unbounded_channel();
                for _ in 0..handlers {
                    let started_tx = started_tx.clone();
                    let alive_tx = alive_tx.clone();
                    registry.on("e", move |_, _: Arc<()>| {
                        park_until_dropped(started_tx.clone(), alive_tx.clone())
                    });
                }

                let task = tokio::task::spawn({
                    let registry = Arc::clone(&registry);
                    let cancel = cancel.clone();
                    async move { dispatch(&registry, Arc::new(()), None, &cancel).await }
                });

                for _ in 0..handlers {
                    timeout(TEST_TIMEOUT, started_rx.recv()).await.unwrap().unwrap();
                }

                registry.off("e");
                drop(alive_tx);
                if abort_dispatch {
                    task.abort();
                    assert!(task.await.unwrap_err().is_cancelled());
                } else {
                    cancel.cancel();
                    timeout(TEST_TIMEOUT, task).await.unwrap().unwrap().unwrap();
                }

                assert!(timeout(TEST_TIMEOUT, alive_rx.recv()).await.unwrap().is_none());
            }
        }
    }

    #[tokio::test]
    async fn already_cancelled_dispatch_never_invokes_handlers() {
        for handlers in [1, 2] {
            let registry = WsIoEventRegistry::<()>::new();
            let cancel = CancellationToken::new();
            cancel.cancel();
            // Use a side-effect assertion: handler panics are intentionally swallowed by dispatch.
            let count = Arc::new(AtomicUsize::new(0));
            let observed = Arc::clone(&count);
            for _ in 0..handlers {
                let observed = Arc::clone(&observed);
                registry.on("e", move |_, _: Arc<()>| {
                    observed.fetch_add(1, Ordering::SeqCst);
                    async { Ok(()) }
                });
            }

            dispatch(&registry, Arc::new(()), None, &cancel).await.unwrap();

            assert_eq!(count.load(Ordering::SeqCst), 0);
        }
    }
}
