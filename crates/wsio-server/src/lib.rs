use std::sync::Arc;

use serde::Serialize;
pub use wsio_core as core;

pub mod builder;
pub mod connection;
pub mod namespace;
mod request;
pub mod request_adapters;
mod runtime;
mod settings;

#[cfg(test)]
mod test_support;

use self::{
    builder::WsIoServerBuilder,
    core::error::WsIoResult,
    namespace::{
        WsIoServerNamespace,
        builder::WsIoServerNamespaceBuilder,
    },
    request_adapters::{
        service::{
            NotFoundService,
            WsIoServerService,
        },
        tower::layer::WsIoServerLayer,
    },
    runtime::WsIoServerRuntime,
};

#[derive(Debug, Clone)]
pub struct WsIoServer(Arc<WsIoServerRuntime>);

impl WsIoServer {
    pub fn builder() -> WsIoServerBuilder {
        WsIoServerBuilder::new()
    }

    pub fn close_all(&self) {
        self.0.close_all();
    }

    pub fn connection_count(&self) -> usize {
        self.0.connection_count()
    }

    pub async fn disconnect_all(&self) {
        self.0.disconnect_all().await;
    }

    /// Broadcasts to every registered namespace with
    /// [`WsIoServerNamespaceBroadcastOperator::emit`](crate::namespace::operators::broadcast::WsIoServerNamespaceBroadcastOperator::emit).
    ///
    /// The event name must be nonempty, even when no namespaces are registered.
    /// An error from one namespace does not roll back sends accepted by other namespaces.
    pub async fn emit<D: Serialize>(&self, event: impl AsRef<str>, data: Option<&D>) -> WsIoResult<()> {
        self.0.emit(event.as_ref(), data).await
    }

    pub fn layer(&self) -> WsIoServerLayer {
        WsIoServerLayer::new(Arc::clone(&self.0))
    }

    /// Looks up a namespace after normalizing `path`; an invalid path returns `None`.
    #[inline]
    pub fn of(&self, path: impl AsRef<str>) -> Option<Arc<WsIoServerNamespace>> {
        self.0.get_namespace(path.as_ref())
    }

    pub fn namespace_count(&self) -> usize {
        self.0.namespace_count()
    }

    /// Creates a namespace builder. The path is normalized and validated by
    /// [`resolve_path`](crate::core::utils::path::resolve_path) when registering.
    #[inline]
    pub fn new_namespace_builder(&self, path: impl AsRef<str>) -> WsIoServerNamespaceBuilder {
        WsIoServerNamespaceBuilder::new(path.as_ref(), Arc::clone(&self.0))
    }

    /// Removes and shuts down the namespace with this normalized path. The shutdown continues if
    /// this future is dropped, and [`Self::shutdown`] waits for it.
    pub async fn remove_namespace(&self, path: impl AsRef<str>) {
        self.0.remove_namespace(path.as_ref()).await;
    }

    /// Sums the room's connection count across namespaces; not an atomic snapshot.
    #[inline]
    pub fn room_connection_count(&self, room_name: impl AsRef<str>) -> u64 {
        self.0.room_connection_count(room_name.as_ref())
    }

    pub fn service(&self) -> WsIoServerService {
        self.service_with_inner(NotFoundService)
    }

    pub fn service_with_inner<S>(&self, inner: S) -> WsIoServerService<S> {
        WsIoServerService::new(inner, Arc::clone(&self.0))
    }

    /// Shuts down every namespace and waits for their connections to clean up. The server cannot be
    /// restarted: later registrations, upgrades, and server-wide emits are rejected.
    pub async fn shutdown(&self) {
        self.0.shutdown().await;
    }
}
