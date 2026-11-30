use std::{
    collections::hash_map::Entry,
    sync::{
        Arc,
        atomic::{
            AtomicBool,
            AtomicUsize,
            Ordering,
        },
    },
};

use foldhash::HashMap;
use futures_util::future::join_all;
use serde::Serialize;
use tokio_util::task::TaskTracker;

use crate::{
    config::WsIoServerConfig,
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        event::validate_event_name,
        utils::{
            lifecycle::WsIoLifecycleCompletionSlot,
            path::resolve_path,
        },
    },
    namespace::{
        WsIoServerNamespace,
        builder::WsIoServerNamespaceBuilder,
    },
};

#[derive(Debug)]
pub(crate) struct WsIoServerRuntime {
    pub(crate) config: WsIoServerConfig,
    connection_count: AtomicUsize,
    namespaces: parking_lot::RwLock<HashMap<String, Arc<WsIoServerNamespace>>>,
    /// Shutdowns of namespaces already removed from `namespaces`, which server shutdown must still await.
    removed_namespace_tracker: TaskTracker,
    shutdown_completion: Arc<WsIoLifecycleCompletionSlot>,
    running: AtomicBool,
}

impl WsIoServerRuntime {
    pub(crate) fn new(config: WsIoServerConfig) -> Arc<Self> {
        Arc::new(Self {
            config,
            connection_count: AtomicUsize::new(0),
            namespaces: parking_lot::RwLock::new(HashMap::default()),
            removed_namespace_tracker: TaskTracker::new(),
            shutdown_completion: Arc::new(WsIoLifecycleCompletionSlot::default()),
            running: AtomicBool::new(true),
        })
    }

    #[inline]
    fn clone_namespaces(&self) -> Vec<Arc<WsIoServerNamespace>> {
        self.namespaces.read().values().cloned().collect()
    }

    async fn shutdown_inner(&self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            #[cfg(feature = "tracing")]
            tracing::trace!("server shutdown ignored because runtime is already stopped");
            return;
        }

        #[cfg(feature = "tracing")]
        tracing::info!(namespace_count = self.namespace_count(), "shutting down server runtime");
        join_all(self.clone_namespaces().iter().map(WsIoServerNamespace::shutdown)).await;
        self.removed_namespace_tracker.close();
        self.removed_namespace_tracker.wait().await;

        #[cfg(feature = "tracing")]
        tracing::info!("server runtime stopped");
    }

    #[inline]
    pub(crate) fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    #[inline]
    pub(crate) fn connection_count(&self) -> usize {
        self.connection_count.load(Ordering::Relaxed)
    }

    pub(crate) fn close_all(&self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace_count = self.namespace_count(),
            "closing all server connections"
        );

        for namespace in self.clone_namespaces() {
            namespace.close_all();
        }
    }

    #[inline]
    pub(crate) fn decrement_connection_count(&self) {
        self.connection_count.fetch_sub(1, Ordering::Relaxed);
    }

    pub(crate) async fn emit<D: Serialize>(&self, event: &str, data: Option<&D>) -> WsIoResult<()> {
        validate_event_name(event)?;
        if !self.is_running() {
            return Err(WsIoError::invalid_state("emit", format_args!("not running")));
        }

        #[cfg(feature = "tracing")]
        tracing::trace!(
            event,
            namespace_count = self.namespace_count(),
            "broadcasting server event"
        );

        for result in join_all(
            self.clone_namespaces()
                .iter()
                .map(|namespace| namespace.emit(event, data)),
        )
        .await
        {
            result?;
        }

        Ok(())
    }

    pub(crate) async fn disconnect_all(&self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace_count = self.namespace_count(),
            "disconnecting all server connections"
        );

        join_all(self.clone_namespaces().iter().map(WsIoServerNamespace::disconnect_all)).await;
    }

    #[inline]
    pub(crate) fn get_namespace(&self, path: &str) -> Option<Arc<WsIoServerNamespace>> {
        let path = resolve_path(path).ok()?;
        self.namespaces.read().get(&path).cloned()
    }

    #[inline]
    pub(crate) fn increment_connection_count(&self) {
        self.connection_count.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub(crate) fn insert_namespace(&self, namespace: Arc<WsIoServerNamespace>) -> WsIoResult<()> {
        let mut namespaces = self.namespaces.write();
        // Checked under the write lock: shutdown stops running before snapshotting the map, so a
        // registration either lands in that snapshot or sees the stopped state.
        if !self.is_running() {
            return Err(WsIoError::invalid_state(
                "register namespace",
                format_args!("not running"),
            ));
        }

        match namespaces.entry(namespace.path().to_owned()) {
            Entry::Occupied(entry) => {
                #[cfg(feature = "tracing")]
                tracing::debug!(namespace = entry.key(), "refusing duplicate namespace registration");
                return Err(WsIoError::invalid_config(format!(
                    "Namespace {} already exists",
                    entry.key()
                )));
            },
            Entry::Vacant(entry) => {
                #[cfg(feature = "tracing")]
                tracing::info!(namespace = entry.key(), "registered namespace");
                entry.insert(namespace);
            },
        }

        Ok(())
    }

    #[inline]
    pub(crate) fn namespace_count(&self) -> usize {
        self.namespaces.read().len()
    }

    #[inline]
    pub(crate) fn new_namespace_builder(self: &Arc<Self>, path: &str) -> WsIoServerNamespaceBuilder {
        WsIoServerNamespaceBuilder::new(path, Arc::clone(self))
    }

    pub(crate) async fn remove_namespace(&self, path: &str) {
        // Removing and tracking under one lock keeps the namespace visible to server shutdown, either
        // in its snapshot or in the tracker. The spawned task also finishes if this caller is dropped.
        let shutdown_task = resolve_path(path).ok().and_then(|path| {
            let mut namespaces = self.namespaces.write();
            namespaces.remove(&path).map(|namespace| {
                #[cfg(feature = "tracing")]
                tracing::info!(namespace = namespace.path(), "removing namespace");
                self.removed_namespace_tracker
                    .spawn(async move { namespace.shutdown().await })
            })
        });

        let Some(shutdown_task) = shutdown_task else {
            #[cfg(feature = "tracing")]
            tracing::trace!(
                namespace = path,
                "remove namespace ignored because namespace is not registered"
            );

            return;
        };

        let _ = shutdown_task.await;
    }

    pub(crate) fn room_connection_count(&self, room_name: &str) -> u64 {
        self.namespaces
            .read()
            .values()
            .map(|namespace| namespace.room_connection_count(room_name))
            .sum()
    }

    pub(crate) async fn shutdown(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        self.shutdown_completion
            .wait_or_spawn(async move || runtime.shutdown_inner().await)
            .await;
    }
}
