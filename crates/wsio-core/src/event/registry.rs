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
    mem,
    sync::{
        Arc,
        LazyLock,
    },
};

use bytes::{
    Buf,
    Bytes,
};
use foldhash::HashMap;
use futures_util::future::{
    BoxFuture,
    Either,
};
use serde::de::DeserializeOwned;
use smallvec::SmallVec;
use tokio::select;
use tokio_util::sync::CancellationToken;

use crate::{
    error::WsIoResult,
    packet::codecs::{
        PayloadKind,
        WsIoPacketCodec,
    },
    transport::PendingEvent,
    utils,
};

type EventData = Arc<dyn Any + Send + Sync>;
type Handler<C> = Arc<dyn Fn(Arc<C>, EventData) -> BoxFuture<'static, anyhow::Result<()>> + Send + Sync + 'static>;

type HandlerResult = std::thread::Result<anyhow::Result<()>>;

static EMPTY_EVENT_DATA: LazyLock<EventData> = LazyLock::new(|| Arc::new(()));

// The first handler fits inside the Arc allocation.
type Handlers<C> = Arc<SmallVec<[(u32, Handler<C>); 1]>>;

struct EventDataType {
    id: TypeId,
    decode: fn(Bytes, &WsIoPacketCodec) -> WsIoResult<EventData>,
}

struct EventEntry<C> {
    data_type: &'static EventDataType,
    handlers: Handlers<C>,
}

impl<C> FmtDebug for EventEntry<C> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventEntry")
            .field("data_decoder", &self.data_type.decode)
            .field("data_type_id", &self.data_type.id)
            .field("handlers_len", &self.handlers.len())
            .finish()
    }
}

#[derive(derive_more::Debug)]
struct RegistryState<C> {
    closed: bool,
    entries: HashMap<Box<str>, EventEntry<C>>,
    next_handler_id: u32,
    #[debug(skip)]
    handler_ids_wrapped: bool,
}

/// Removed handlers are dropped after the lock is released, so a captured value whose `Drop`
/// calls back into the registry cannot deadlock.
#[derive(Debug)]
pub struct WsIoEventRegistry<C: Send + Sync + 'static> {
    state: parking_lot::RwLock<RegistryState<C>>,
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
            state: parking_lot::RwLock::new(RegistryState {
                closed: false,
                entries: HashMap::default(),
                next_handler_id: 0,
                handler_ids_wrapped: false,
            }),
        }
    }

    /// Dispatch holds a snapshot of the registrations. A single handler runs inline, while multiple
    /// handlers run in separate tasks in unspecified order. Absent payloads reach only `()` handlers.
    /// Handler errors and panics are isolated and logged when `tracing` is enabled.
    ///
    /// # Panics
    ///
    /// Panics if multiple handlers are spawned outside a Tokio runtime.
    ///
    /// # Cancellation safety
    ///
    /// Canceling `cancel_token` cancels unfinished handlers, and the future completes only after
    /// they stop. Dropping the future also cancels them, but handlers running in separate tasks
    /// may still be executing when the drop returns.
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
        let Some((data_type, handlers)) = self
            .state
            .read()
            .entries
            .get(event)
            .map(|entry| (entry.data_type, Arc::clone(&entry.handlers)))
        else {
            #[cfg(feature = "tracing")]
            tracing::trace!(event, "dropping event packet without registered handlers");
            return Ok(());
        };

        let data = match packet_data {
            Some(bytes) => (data_type.decode)(bytes, packet_codec).inspect_err(|_err| {
                #[cfg(feature = "tracing")]
                tracing::debug!(
                    event,
                    error = _err as &(dyn std::error::Error + 'static),
                    "failed to decode event packet data"
                );
            })?,
            None if data_type.id == TypeId::of::<()>() => EMPTY_EVENT_DATA.clone(),
            None => {
                #[cfg(feature = "tracing")]
                tracing::trace!(event, "dropping event packet without data for handlers expecting data");
                return Ok(());
            },
        };

        if let [(_, handler)] = handlers.as_slice() {
            #[cfg(feature = "tracing")]
            tracing::trace!(event, handler_count = 1, "dispatching event handlers");

            if let Some(result) = run_handler(handler, ctx, data, cancel_token).await {
                log_handler_result(event, result);
            }
        } else {
            #[cfg(feature = "tracing")]
            tracing::trace!(event, handler_count = handlers.len(), "dispatching event handlers");

            let mut handler_tasks = tokio::task::JoinSet::new();
            for (_, handler) in handlers.iter() {
                let handler = Arc::clone(handler);
                let ctx = Arc::clone(&ctx);
                let data = Arc::clone(&data);
                let cancel_token = cancel_token.clone();
                handler_tasks.spawn(async move { run_handler(&handler, ctx, data, &cancel_token).await });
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
        }

        Ok(())
    }

    /// Calls [`Self::dispatch_event_packet`] in queue order, stopping at the first decode error
    /// or loss of readiness. Each event holds its byte permit until dispatch finishes.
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

    /// Drops later registrations too, so handlers that capture the registry's owner cannot keep
    /// it alive after shutdown.
    #[inline]
    pub fn close(&self) {
        let event_entries = {
            let mut state = self.state.write();
            state.closed = true;
            mem::take(&mut state.entries)
        };

        #[cfg(feature = "tracing")]
        tracing::trace!(event_count = event_entries.len(), "closed event registry");
        drop(event_entries);
    }

    #[inline]
    pub fn off(&self, event: impl AsRef<str>) {
        let event = event.as_ref();
        let removed = self.state.write().entries.remove(event);
        #[cfg(feature = "tracing")]
        tracing::trace!(event, removed = removed.is_some(), "removed event handlers");
        drop(removed);
    }

    /// If an ID is reused after wrapping, removes the oldest matching registration for this event.
    #[inline]
    pub fn off_by_handler_id(&self, event: impl AsRef<str>, handler_id: u32) {
        const MIN_HANDLERS_FOR_BINARY_SEARCH: usize = 32;

        let event = event.as_ref();
        let mut state = self.state.write();
        let handler_ids_wrapped = state.handler_ids_wrapped;
        let Some(event_entry) = state.entries.get_mut(event) else {
            return;
        };

        let handlers = &event_entry.handlers;
        // Until IDs wrap, each event's handlers stay in ascending ID order.
        let index = if handlers.len() >= MIN_HANDLERS_FOR_BINARY_SEARCH && !handler_ids_wrapped {
            handlers.binary_search_by_key(&handler_id, |(id, _)| *id).ok()
        } else {
            handlers.iter().position(|(id, _)| *id == handler_id)
        };

        let Some(index) = index else {
            return;
        };

        let removed = if event_entry.handlers.len() == 1 {
            Either::Left(state.entries.remove(event))
        } else {
            let handlers = Arc::make_mut(&mut event_entry.handlers);
            let removed = handlers.remove(index);
            // Release burst capacity without reallocating on every removal near a growth boundary.
            if handlers.len() <= handlers.capacity().div_ceil(4) {
                handlers.shrink_to_fit();
            }

            Either::Right(removed)
        };

        drop(state);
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
        let data_type = const {
            &EventDataType {
                id: TypeId::of::<D>(),
                decode: |bytes, codec| {
                    if TypeId::of::<D>() == TypeId::of::<Bytes>()
                        && bytes.len() >= 8 * 1024
                        && let Some(payload) = codec.borrowed_payload(&bytes, PayloadKind::Binary)
                    {
                        let prefix_len = bytes.len() - payload.len();
                        // A frame slice can pin a much larger socket buffer. Vec recovers the
                        // whole allocation when uniquely owned, or copies the visible frame.
                        let mut compact = Bytes::from(Vec::from(bytes).into_boxed_slice());
                        compact.advance(prefix_len);
                        return Ok(Arc::new(compact));
                    }

                    if TypeId::of::<D>() == TypeId::of::<String>()
                        && bytes.len() >= 256
                        && let Some(payload) = codec.borrowed_payload(&bytes, PayloadKind::Text)
                        && let Ok(text) = simdutf8::compat::from_utf8(payload)
                    {
                        return Ok(Arc::new(text.to_owned()));
                    }

                    Ok(Arc::new(codec.decode_data::<D>(&bytes)?))
                },
            }
        };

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

        let mut state = self.state.write();
        let handler_id = state.next_handler_id;
        state.next_handler_id = handler_id.wrapping_add(1);
        state.handler_ids_wrapped |= state.next_handler_id == 0;
        if state.closed {
            drop(state);
            drop(handler);
            return handler_id;
        }

        if let Some(event_entry) = state.entries.get_mut(event) {
            assert_eq!(
                event_entry.data_type.id, data_type.id,
                "Event '{event}' already registered with a different data type — each event name must correspond to exactly one payload type."
            );

            Arc::make_mut(&mut event_entry.handlers).push((handler_id, handler));
        } else {
            state.entries.insert(
                Box::from(event),
                EventEntry {
                    data_type,
                    handlers: Arc::new(SmallVec::from_buf([(handler_id, handler)])),
                },
            );
        }

        drop(state);
        #[cfg(feature = "tracing")]
        tracing::trace!(event, handler_id, "registered event handler");
        handler_id
    }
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

#[inline]
async fn run_handler<C>(
    handler: &Handler<C>,
    ctx: Arc<C>,
    data: EventData,
    cancel_token: &CancellationToken,
) -> Option<HandlerResult> {
    select! {
        biased;
        () = cancel_token.cancelled() => None,
        result = utils::call_catching_unwind(|| handler(ctx, data)) => Some(result),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        error::Error,
        panic::{
            AssertUnwindSafe,
            catch_unwind,
        },
        sync::atomic::{
            AtomicUsize,
            Ordering,
        },
    };

    use anyhow::bail;

    use super::*;
    use crate::{
        error::{
            WsIoCodecOperation,
            WsIoError,
        },
        test_support::{
            self,
            TEST_TIMEOUT,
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

    const BUILTIN_CODECS: &[WsIoPacketCodec] = &[
        WsIoPacketCodec::Msgpack,
        #[cfg(feature = "packet-codec-cbor")]
        WsIoPacketCodec::Cbor,
        #[cfg(feature = "packet-codec-postcard")]
        WsIoPacketCodec::Postcard,
    ];

    #[tokio::test]
    async fn string_handlers_accept_utf8_and_preserve_decoder_errors() {
        let text = "cafe\u{301}\0配送\u{200d}🍵".repeat(100);
        let registry = WsIoEventRegistry::new();
        registry.on("e", async |seen: Arc<parking_lot::Mutex<Vec<Arc<String>>>>, data| {
            seen.lock().push(data);
            Ok(())
        });

        let cancel = CancellationToken::new();
        for codec in BUILTIN_CODECS {
            let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
            let wire = codec.encode_data(&text).unwrap();
            let mut trailing = wire.to_vec();
            trailing.push(0xc0);
            for bytes in [wire.clone(), trailing.into()] {
                registry
                    .dispatch_event_packet(Arc::clone(&seen), "e", codec, Some(bytes), &cancel)
                    .await
                    .unwrap();
            }

            let mut invalid = wire.to_vec();
            *invalid.last_mut().unwrap() = 0xff;
            for bytes in [Bytes::from(invalid), wire.slice(..wire.len() - 1)] {
                let expected = codec.decode_data::<String>(&bytes).unwrap_err();
                let error = registry
                    .dispatch_event_packet(Arc::clone(&seen), "e", codec, Some(bytes), &cancel)
                    .await
                    .unwrap_err();

                std::assert_matches!(
                    error,
                    WsIoError::Codec {
                        operation: WsIoCodecOperation::DecodeData,
                        ..
                    }
                );

                assert_eq!(
                    error.source().unwrap().to_string(),
                    expected.source().unwrap().to_string()
                );
            }

            assert_eq!(*seen.lock(), vec![Arc::new(text.clone()); 2]);
        }
    }

    #[tokio::test]
    async fn byte_handlers_accept_binary_strings_and_sequences() {
        let registry = WsIoEventRegistry::new();
        registry.on(
            "e",
            async |values: Arc<parking_lot::Mutex<Vec<Bytes>>>, data: Arc<Bytes>| {
                values.lock().push((*data).clone());
                Ok(())
            },
        );

        let values = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let cancel = CancellationToken::new();
        for wire in [
            Bytes::from_static(b"\xc4\x02xy"),
            Bytes::from_static(b"\xa2xy"),
            Bytes::from_static(b"\x92xy"),
            Bytes::from_static(b"\xc4\x02xytrailing"),
        ] {
            dispatch(&registry, Arc::clone(&values), Some(wire), &cancel)
                .await
                .unwrap();
        }

        assert_eq!(*values.lock(), vec![Bytes::from_static(b"xy"); 4]);

        let truncated = Bytes::from_static(b"\xc4\x02x");
        std::assert_matches!(
            dispatch(&registry, values, Some(truncated), &cancel).await,
            Err(WsIoError::Codec {
                operation: WsIoCodecOperation::DecodeData,
                ..
            })
        );
    }

    #[tokio::test]
    async fn retained_binary_events_release_the_receive_buffer() {
        let registry = WsIoEventRegistry::new();
        registry.on("e", async |saved: Arc<parking_lot::Mutex<Option<Arc<Bytes>>>>, data| {
            *saved.lock() = Some(data);
            Ok(())
        });

        let cancel = CancellationToken::new();
        for codec in BUILTIN_CODECS {
            for len in [4 * 1024, 8 * 1024] {
                let data = Bytes::from(vec![7; len]);
                let encoded = codec.encode_data(&data).unwrap();
                let mut buffer = vec![0; 256 * 1024];
                let offset = buffer.len() - encoded.len();
                buffer[offset..].copy_from_slice(&encoded);
                let owner = Arc::<[u8]>::from(buffer);
                let original = Arc::downgrade(&owner);
                let input = Bytes::from_owner(owner).slice(offset..);
                let saved = Arc::new(parking_lot::Mutex::new(None));
                registry
                    .dispatch_event_packet(Arc::clone(&saved), "e", codec, Some(input), &cancel)
                    .await
                    .unwrap();

                assert_eq!(saved.lock().as_deref(), Some(&data));
                assert!(original.upgrade().is_none());
            }
        }
    }

    #[test]
    fn registration_rejects_empty_keys_and_type_conflicts_until_handlers_are_removed() {
        let panic_message = |register: &dyn Fn()| {
            let payload = catch_unwind(AssertUnwindSafe(register)).unwrap_err();
            payload
                .downcast_ref::<&str>()
                .map(|message| (*message).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap()
        };

        let registry = WsIoEventRegistry::<()>::new();
        assert_eq!(
            panic_message(&|| {
                registry.on("", async |_, _: Arc<()>| Ok(()));
            }),
            "Event key cannot be empty"
        );

        registry.on("e", async |_, _: Arc<u32>| Ok(()));
        assert!(
            panic_message(&|| {
                registry.on("e", async |_, _: Arc<String>| Ok(()));
            })
            .starts_with("assertion `left == right` failed: Event 'e' already registered with a different data type")
        );

        registry.off("e");
        registry.on("e", async |_, _: Arc<String>| Ok(()));
        let id = registry.on("other", async |_, _: Arc<()>| Ok(()));
        registry.off_by_handler_id("other", id);
        registry.on("other", async |_, _: Arc<String>| Ok(()));
    }

    #[test]
    fn handler_id_removal_skips_gaps_and_drops_the_oldest_duplicate() {
        let registry = WsIoEventRegistry::<()>::new();
        let register = || {
            let capture = Arc::new(());
            let weak = Arc::downgrade(&capture);
            let id = registry.on("e", move |_, _: Arc<()>| {
                let _ = &capture;
                std::future::ready(Ok(()))
            });

            (id, weak)
        };

        let (first, original) = register();
        // Advance past registrations on unrelated events without allocating billions of callbacks.
        registry.state.write().next_handler_id = u32::MAX - 32;
        let (high_id, before_wrap) = register();
        for _ in high_id + 1..u32::MAX {
            register();
        }

        registry.off_by_handler_id("e", high_id - 1);
        assert!(before_wrap.upgrade().is_some());
        registry.off_by_handler_id("e", high_id);
        assert!(before_wrap.upgrade().is_none());

        assert_eq!(register().0, u32::MAX);
        let (reused, newer) = register();
        let (next, last) = register();
        assert_eq!(first, reused);
        registry.off_by_handler_id("e", next);
        assert!(last.upgrade().is_none());
        registry.off_by_handler_id("e", reused);
        assert!(original.upgrade().is_none());
        assert!(newer.upgrade().is_some());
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

        std::assert_matches!(
            dispatch(&registry, Arc::clone(&count), Some(Bytes::new()), &cancel).await,
            Err(WsIoError::Codec {
                operation: WsIoCodecOperation::DecodeData,
                ..
            })
        );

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
            tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
                .await
                .unwrap()
                .unwrap();
        }

        registry.off("e");
        registry.on("e", async move |ctx, _: Arc<()>| {
            ctx.fetch_add(100, Ordering::SeqCst);
            Ok(())
        });

        release.cancel();
        tokio::time::timeout(TEST_TIMEOUT, task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();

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
                        test_support::park_until_dropped(started_tx.clone(), alive_tx.clone())
                    });
                }

                let task = tokio::task::spawn({
                    let registry = Arc::clone(&registry);
                    let cancel = cancel.clone();
                    async move { dispatch(&registry, Arc::new(()), None, &cancel).await }
                });

                for _ in 0..handlers {
                    tokio::time::timeout(TEST_TIMEOUT, started_rx.recv())
                        .await
                        .unwrap()
                        .unwrap();
                }

                registry.off("e");
                drop(alive_tx);
                if abort_dispatch {
                    task.abort();
                    assert!(task.await.unwrap_err().is_cancelled());
                } else {
                    cancel.cancel();
                    tokio::time::timeout(TEST_TIMEOUT, task)
                        .await
                        .unwrap()
                        .unwrap()
                        .unwrap();
                }

                assert!(
                    tokio::time::timeout(TEST_TIMEOUT, alive_rx.recv())
                        .await
                        .unwrap()
                        .is_none()
                );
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
            for _ in 0..handlers {
                let observed = Arc::clone(&count);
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
