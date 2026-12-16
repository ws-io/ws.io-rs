use std::{
    future::pending,
    time::Duration,
};

pub(crate) const TEST_TIMEOUT: Duration = Duration::from_secs(2);

const _: fn() = || {
    fn shared<T: Send + Sync + 'static>() {}

    fn client<T: Clone + Send + Sync + 'static>() {}

    shared::<crate::builder::WsIoClientBuilder>();
    client::<crate::WsIoClient>();
};

pub(crate) async fn park_until_dropped(
    started: tokio::sync::mpsc::UnboundedSender<()>,
    _keep_alive: tokio::sync::mpsc::UnboundedSender<()>,
) -> anyhow::Result<()> {
    started.send(()).unwrap();
    pending().await
}
