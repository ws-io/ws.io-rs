use std::sync::Arc;

use futures_util::future::BoxFuture;

type AsyncUnaryResultHandler<T> = dyn Fn(Arc<T>) -> BoxFuture<'static, anyhow::Result<()>> + Send + Sync + 'static;

pub type ArcAsyncUnaryResultHandler<T> = Arc<AsyncUnaryResultHandler<T>>;
pub type BoxAsyncUnaryResultHandler<T> = Box<AsyncUnaryResultHandler<T>>;
