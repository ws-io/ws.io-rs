use std::{
    any::{
        Any,
        TypeId,
    },
    sync::Arc,
};

use foldhash::HashMap;

#[derive(Debug)]
pub struct ConnectionExtensions {
    inner: parking_lot::RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl ConnectionExtensions {
    #[inline]
    pub(super) fn new() -> Self {
        Self {
            inner: parking_lot::RwLock::new(HashMap::default()),
        }
    }

    #[inline]
    pub fn clear<T: Send + Sync + 'static>(&self) {
        // Bind the removed value so it drops after the write lock is released.
        let _removed = self.inner.write().remove(&TypeId::of::<T>());
    }

    #[inline]
    pub fn contains<T: Send + Sync + 'static>(&self) -> bool {
        self.inner.read().contains_key(&TypeId::of::<T>())
    }

    #[inline]
    pub fn get<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let value = self.inner.read().get(&TypeId::of::<T>()).cloned();
        value.and_then(|value| value.downcast().ok())
    }

    #[inline]
    pub fn insert<T: Send + Sync + 'static>(&self, value: T) {
        let value: Arc<dyn Any + Send + Sync> = Arc::new(value);
        // Bind the replaced value so it drops after the write lock is released.
        let _previous = self.inner.write().insert(TypeId::of::<T>(), value);
    }

    #[inline]
    pub fn remove<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let value = self.inner.write().remove(&TypeId::of::<T>());
        value.and_then(|value| value.downcast().ok())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Records whether the extensions lock was free when this value was dropped.
    struct LockProbe {
        extensions: Arc<ConnectionExtensions>,
        unlocked_on_drop: Arc<Mutex<Vec<bool>>>,
    }

    impl Drop for LockProbe {
        fn drop(&mut self) {
            let unlocked = self.extensions.inner.try_write().is_some();
            self.unlocked_on_drop.lock().unwrap().push(unlocked);
        }
    }

    #[test]
    fn displaced_values_drop_after_the_lock_is_released() {
        let extensions = Arc::new(ConnectionExtensions::new());
        let unlocked_on_drop = Arc::new(Mutex::new(Vec::new()));
        let probe = || LockProbe {
            extensions: Arc::clone(&extensions),
            unlocked_on_drop: Arc::clone(&unlocked_on_drop),
        };

        extensions.insert(probe());
        extensions.insert(probe());
        extensions.clear::<LockProbe>();
        assert!(!extensions.contains::<LockProbe>());
        assert_eq!(*unlocked_on_drop.lock().unwrap(), [true, true]);
    }
}
