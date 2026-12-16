use std::{
    future::pending,
    sync::Arc,
    time::Duration,
};

use anyhow::{
    bail,
    ensure,
};
use async_trait::async_trait;
use bytes::Bytes;

use crate::packet::transformers::{
    WsIoPacketTransformer,
    custom::WsIoPacketCustomTransformer,
};

pub(crate) const TEST_TIMEOUT: Duration = Duration::from_secs(2);

const _: fn() = || {
    fn cloneable<T: Clone + Send + Sync + 'static>() {}

    #[cfg(any(feature = "packet-transformer-lz4", feature = "packet-transformer-zstd"))]
    fn config<T: Copy + Default + Send + Sync + 'static>() {}

    fn operation<T: Copy + Eq + std::fmt::Display + Send + Sync + 'static>() {}

    fn error<T: std::error::Error + Send + Sync + 'static>() {}

    error::<crate::error::WsIoError>();
    operation::<crate::error::WsIoCodecOperation>();
    operation::<crate::error::WsIoTransformerOperation>();
    cloneable::<crate::packet::WsIoPacket>();
    cloneable::<crate::packet::WsIoPacketType>();
    cloneable::<crate::packet::codecs::WsIoPacketCodec>();
    cloneable::<WsIoPacketTransformer>();
    #[cfg(feature = "packet-transformer-lz4")]
    config::<crate::packet::transformers::lz4::WsIoPacketLz4TransformerConfig>();
    #[cfg(feature = "packet-transformer-zstd")]
    config::<crate::packet::transformers::zstd::WsIoPacketZstdTransformerConfig>();
};

struct TaggedTransformer {
    max_input: usize,
}

#[async_trait]
impl WsIoPacketCustomTransformer for TaggedTransformer {
    async fn decode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
        let Some((0xa5, payload)) = bytes.split_first() else {
            bail!("invalid custom tag")
        };

        Ok(Bytes::copy_from_slice(payload))
    }

    async fn encode(&self, bytes: &[u8]) -> anyhow::Result<Bytes> {
        ensure!(bytes.len() <= self.max_input, "custom input too large");
        let mut output = vec![0xa5];
        output.extend_from_slice(bytes);
        Ok(output.into())
    }
}

pub(crate) async fn park_until_dropped(
    started: tokio::sync::mpsc::UnboundedSender<()>,
    _keep_alive: tokio::sync::mpsc::UnboundedSender<()>,
) -> anyhow::Result<()> {
    started.send(()).unwrap();
    pending().await
}

pub(crate) fn tagged_transformer(max_input: usize) -> WsIoPacketTransformer {
    WsIoPacketTransformer::custom(Arc::new(TaggedTransformer { max_input }))
}
