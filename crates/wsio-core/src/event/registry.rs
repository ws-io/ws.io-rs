use std::{
    any::{
        Any,
        TypeId,
    },
    collections::hash_map::Entry,
    fmt,
    fmt::{
        Debug as FmtDebug,
        Formatter,
    },
    iter::once,
    panic::AssertUnwindSafe,
    pin::Pin,
    sync::{
        Arc,
        LazyLock,
        atomic::{
            AtomicU32,
            Ordering,
        },
    },
};

use anyhow::Result;
use bytes::Bytes;
use foldhash::HashMap;
use futures_util::FutureExt;
use serde::de::DeserializeOwned;
use tokio::select;
use tokio_util::sync::CancellationToken;

use crate::packet::codecs::WsIoPacketCodec;

type DataDecoder = fn(&[u8], &WsIoPacketCodec) -> Result<Arc<dyn Any + Send + Sync>>;
type Handler<C> = Arc<
    dyn Fn(Arc<C>, Arc<dyn Any + Send + Sync>) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'static>>
        + Send
        + Sync
        + 'static,
>;

type HandlerResult = Result<Result<()>, Box<dyn Any + Send>>;

static EMPTY_EVENT_DATA_ANY_ARC: LazyLock<Arc<dyn Any + Send + Sync>> = LazyLock::new(|| Arc::new(()));

enum HandlerSnapshot<C> {
    Single(Handler<C>),
    Multiple(Vec<Handler<C>>),
}

struct EventEntry<C> {
    data_decoder: DataDecoder,
    data_type_id: TypeId,
    handlers: parking_lot::RwLock<HashMap<u32, Handler<C>>>,
}

impl<C> FmtDebug for EventEntry<C> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("EventEntry");
        debug
            .field("data_decoder", &self.data_decoder)
            .field("data_type_id", &self.data_type_id);

        match self.handlers.try_read() {
            Some(handlers) => {
                debug.field("handlers_len", &handlers.len());
            },
            None => {
                debug.field("handlers", &"<locked>");
            },
        }

        debug.finish()
    }
}

#[derive(Debug)]
pub struct WsIoEventRegistry<C: Send + Sync + 'static> {
    event_entries: parking_lot::RwLock<HashMap<String, Arc<EventEntry<C>>>>,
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
    /// Returns a payload decoding error if the data cannot be decoded as the
    /// registered payload type.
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
    ) -> Result<()> {
        let event = event.as_ref();
        let Some(event_entry) = self.event_entries.read().get(event).cloned() else {
            #[cfg(feature = "tracing")]
            tracing::trace!(event, "dropping event packet without registered handlers");
            return Ok(());
        };

        let data = match packet_data {
            Some(bytes) => match (event_entry.data_decoder)(&bytes, packet_codec) {
                Ok(data) => data,
                Err(err) => {
                    #[cfg(feature = "tracing")]
                    tracing::debug!(event, error = %err, "failed to decode event packet data");
                    return Err(err);
                },
            },
            None => EMPTY_EVENT_DATA_ANY_ARC.clone(),
        };

        let handlers = {
            let handlers = event_entry.handlers.read();
            let mut handler_iter = handlers.values().cloned();
            let Some(first_handler) = handler_iter.next() else {
                return Ok(());
            };

            if handlers.len() == 1 {
                HandlerSnapshot::Single(first_handler)
            } else {
                HandlerSnapshot::Multiple(once(first_handler).chain(handler_iter).collect())
            }
        };

        match handlers {
            HandlerSnapshot::Single(handler) => {
                #[cfg(feature = "tracing")]
                tracing::trace!(event, handler_count = 1, "dispatching event handlers");

                if let Some(result) = run_handler(handler, ctx, data, cancel_token).await {
                    log_handler_result(event, result);
                }
            },
            HandlerSnapshot::Multiple(handlers) => {
                #[cfg(feature = "tracing")]
                tracing::trace!(event, handler_count = handlers.len(), "dispatching event handlers");

                let mut handler_tasks = tokio::task::JoinSet::new();
                for handler in handlers {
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

    #[inline]
    pub fn off(&self, event: impl AsRef<str>) {
        let event = event.as_ref();
        let _removed = self.event_entries.write().remove(event).is_some();
        #[cfg(feature = "tracing")]
        tracing::trace!(event, removed = _removed, "removed event handlers");
    }

    #[inline]
    pub fn off_by_handler_id(&self, event: impl AsRef<str>, handler_id: u32) {
        let event = event.as_ref();
        if let Some(event_entry) = self.event_entries.read().get(event) {
            let _removed = event_entry.handlers.write().remove(&handler_id).is_some();

            #[cfg(feature = "tracing")]
            tracing::trace!(event, handler_id, removed = _removed, "removed event handler by id");
            if !event_entry.handlers.read().is_empty() {
                return;
            }
        }

        let mut event_entries = self.event_entries.write();
        if event_entries
            .get(event)
            .is_some_and(|event_entry| event_entry.handlers.read().is_empty())
        {
            event_entries.remove(event);
        }
    }

    /// # Panics
    ///
    /// Panics if `event` is empty or was already registered with a different `D`.
    #[inline]
    pub fn on<H, Fut, D>(&self, event: impl AsRef<str>, handler: H) -> u32
    where
        H: Fn(Arc<C>, Arc<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
        D: DeserializeOwned + Send + Sync + 'static,
    {
        let event = event.as_ref();
        assert!(!event.is_empty(), "Event key cannot be empty");
        let data_type_id = TypeId::of::<D>();

        let mut event_entries = self.event_entries.write();
        let event_entry = match event_entries.entry(event.to_owned()) {
            Entry::Occupied(occupied) => {
                let event_entry = occupied.into_mut();
                assert_eq!(
                    event_entry.data_type_id, data_type_id,
                    "Event '{event}' already registered with a different data type — each event name must correspond to exactly one payload type."
                );

                event_entry
            },
            Entry::Vacant(vacant) => vacant.insert(Arc::new(EventEntry {
                data_decoder: decode_data_as_any_arc::<D>,
                data_type_id,
                handlers: parking_lot::RwLock::new(HashMap::default()),
            })),
        };

        let handler_id = self.next_handler_id.fetch_add(1, Ordering::Relaxed);

        #[cfg(feature = "tracing")]
        tracing::trace!(event, handler_id, "registered event handler");
        event_entry.handlers.write().insert(
            handler_id,
            Arc::new(move |connection, data| {
                if (*data).type_id() != data_type_id {
                    return Box::pin(async { Ok(()) });
                }

                Box::pin(handler(
                    connection,
                    #[expect(clippy::expect_used, reason = "the type id was checked above")]
                    data.downcast()
                        .expect("data type id matched handler registration but Arc::downcast failed"),
                ))
            }),
        );

        handler_id
    }
}

#[inline]
fn decode_data_as_any_arc<D: DeserializeOwned + Send + Sync + 'static>(
    bytes: &[u8],
    packet_codec: &WsIoPacketCodec,
) -> Result<Arc<dyn Any + Send + Sync>> {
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
    use crate::test_support::{
        TEST_TIMEOUT,
        park_until_dropped,
    };

    async fn dispatch<C: Send + Sync + 'static>(
        registry: &WsIoEventRegistry<C>,
        ctx: Arc<C>,
        data: Option<Bytes>,
        cancel: &CancellationToken,
    ) -> Result<()> {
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

        assert!(
            dispatch(&registry, Arc::clone(&count), Some(Bytes::new()), &cancel)
                .await
                .is_err()
        );

        assert_eq!(count.load(Ordering::SeqCst), 10);
        registry.off("e");
        dispatch(&registry, Arc::clone(&count), Some(Bytes::new()), &cancel)
            .await
            .unwrap();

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
