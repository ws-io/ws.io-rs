use std::{
    collections::HashSet,
    sync::Arc,
};

use anyhow::Result;
use futures_util::{
    StreamExt,
    future::ready,
    stream::iter,
};
use roaring::RoaringTreemap;
use serde::Serialize;

use super::super::{
    NamespaceStatus,
    WsIoServerNamespace,
};
use crate::{
    connection::WsIoServerConnection,
    core::packet::WsIoPacket,
};

#[derive(Debug, Clone)]
#[must_use]
pub struct WsIoServerNamespaceBroadcastOperator {
    exclude_connection_ids: HashSet<u64>,
    exclude_rooms: HashSet<String>,
    include_rooms: HashSet<String>,
    namespace: Arc<WsIoServerNamespace>,
}

impl WsIoServerNamespaceBroadcastOperator {
    #[inline]
    pub(in super::super) fn new(namespace: Arc<WsIoServerNamespace>) -> Self {
        Self {
            exclude_connection_ids: HashSet::new(),
            exclude_rooms: HashSet::new(),
            include_rooms: HashSet::new(),
            namespace,
        }
    }

    async fn for_each_target_connections<F, Fut>(&self, f: F)
    where
        F: Fn(Arc<WsIoServerConnection>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        let target_connection_ids = self.target_connection_ids();
        if target_connection_ids.is_empty() {
            return;
        }

        iter(target_connection_ids)
            .filter_map(|target_connection_id| {
                ready(
                    self.namespace
                        .connections
                        .get(&target_connection_id)
                        .map(|entry| Arc::clone(entry.value())),
                )
            })
            .for_each_concurrent(self.namespace.config.broadcast_concurrency_limit, async |connection| {
                let _ = f(connection).await;
            })
            .await;
    }

    fn target_connection_ids(&self) -> RoaringTreemap {
        let mut target_connection_ids = if self.include_rooms.is_empty() {
            self.namespace.connections.iter().map(|entry| *entry.key()).collect()
        } else {
            let mut connection_ids = RoaringTreemap::new();
            for room_name in &self.include_rooms {
                if let Some(room) = self.namespace.rooms.get(room_name) {
                    connection_ids |= room.value();
                }
            }

            connection_ids
        };

        for room_name in &self.exclude_rooms {
            if let Some(room) = self.namespace.rooms.get(room_name) {
                target_connection_ids -= room.value();
                if target_connection_ids.is_empty() {
                    break;
                }
            }
        }

        for exclude_connection_id in &self.exclude_connection_ids {
            target_connection_ids.remove(*exclude_connection_id);
        }

        #[cfg(feature = "tracing")]
        tracing::trace!(
            namespace = self.namespace.path(),
            target_count = target_connection_ids.len(),
            include_room_count = self.include_rooms.len(),
            exclude_room_count = self.exclude_rooms.len(),
            exclude_connection_count = self.exclude_connection_ids.len(),
            "resolved broadcast targets"
        );

        target_connection_ids
    }

    pub async fn close(self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.namespace.path(),
            "broadcasting close to namespace targets"
        );

        self.for_each_target_connections(async |connection| {
            connection.close();
            Ok(())
        })
        .await;
    }

    pub async fn disconnect(self) -> Result<()> {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.namespace.path(),
            "broadcasting disconnect to namespace targets"
        );

        self.for_each_target_connections(async |connection| {
            connection.disconnect().await;
            Ok(())
        })
        .await;

        Ok(())
    }

    /// Encodes and queues an event without waiting for peer receipt.
    ///
    /// The transformed packet must fit the configured outgoing message limit.
    /// Success is not a delivery acknowledgement; disconnected broadcast targets may be skipped.
    pub async fn emit<D: Serialize>(self, event: impl AsRef<str>, data: Option<&D>) -> Result<()> {
        self.namespace.status.ensure(NamespaceStatus::Running, |status| {
            format!("Cannot emit in invalid status: {status:?}")
        })?;

        let event = event.as_ref();

        #[cfg(feature = "tracing")]
        tracing::trace!(
            namespace = self.namespace.path(),
            event,
            has_data = data.is_some(),
            "broadcasting event to namespace targets"
        );

        let message = self
            .namespace
            .encode_packet_to_message(&WsIoPacket::new_event(
                event,
                data.map(|data| self.namespace.config.packet_codec.encode_data(data))
                    .transpose()?,
            ))
            .await?;

        self.for_each_target_connections(move |connection| {
            let message = Arc::clone(&message);
            async move { connection.emit_event_message(message).await }
        })
        .await;

        Ok(())
    }

    #[inline]
    pub fn except(mut self, room_names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.exclude_rooms.extend(room_names.into_iter().map(Into::into));
        self
    }

    pub fn except_connection_ids(mut self, connection_ids: impl IntoIterator<Item = u64>) -> Self {
        self.exclude_connection_ids.extend(connection_ids);
        self
    }

    #[inline]
    pub fn to(mut self, room_names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.include_rooms.extend(room_names.into_iter().map(Into::into));
        self
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::timeout;
    use tokio_tungstenite::tungstenite::Message;

    use super::*;
    use crate::{
        WsIoServer,
        core::packet::WsIoPacketType,
        test_support::{
            TEST_TIMEOUT,
            ready_connection,
        },
    };

    #[tokio::test]
    async fn room_union_exclusion_and_delivery_are_exactly_once_per_target() {
        let server = WsIoServer::builder().build().unwrap();
        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (first, mut first_messages) = ready_connection(&namespace).await;
        let (second, mut second_messages) = ready_connection(&namespace).await;
        let (third, mut third_messages) = ready_connection(&namespace).await;
        first.join(["red", "blue"]);
        second.join(["red"]);
        third.join(["blue", "excluded"]);
        let cases = [
            (
                WsIoServerNamespaceBroadcastOperator::new(Arc::clone(&namespace)),
                vec![first.id(), second.id(), third.id()],
            ),
            (
                namespace.to(["red", "blue", "red"]),
                vec![first.id(), second.id(), third.id()],
            ),
            (
                namespace
                    .to(["red", "blue"])
                    .except(["excluded"])
                    .except_connection_ids([second.id()]),
                vec![first.id()],
            ),
            (namespace.to(["red"]).except(["red"]), vec![]),
            (namespace.to(["missing"]), vec![]),
            (
                namespace
                    .to(["red"])
                    .except(["missing"])
                    .except_connection_ids([u64::MAX]),
                vec![first.id(), second.id()],
            ),
        ];

        for (operator, expected) in cases {
            let expected: RoaringTreemap = expected.into_iter().collect();
            assert_eq!(operator.target_connection_ids(), expected);
            timeout(TEST_TIMEOUT, operator.emit("e", Some(&7_u8)))
                .await
                .unwrap()
                .unwrap();

            for (id, messages) in [
                (first.id(), &mut first_messages),
                (second.id(), &mut second_messages),
                (third.id(), &mut third_messages),
            ] {
                if expected.contains(id) {
                    let message = messages.try_recv().unwrap();
                    let Message::Binary(bytes) = message.as_ref() else {
                        panic!("expected event")
                    };

                    let bytes = namespace.config.packet_transformer.decode(bytes.clone()).await.unwrap();
                    let packet = namespace.config.packet_codec.decode(&bytes).unwrap();
                    assert!(matches!(packet.r#type, WsIoPacketType::Event));
                    assert_eq!(packet.key.as_deref(), Some("e"));
                    assert_eq!(
                        namespace
                            .config
                            .packet_codec
                            .decode_data::<u8>(&packet.data.unwrap())
                            .unwrap(),
                        7
                    );
                }

                assert!(messages.try_recv().is_err(), "unexpected or duplicate delivery to {id}");
            }
        }

        first.cleanup().await;
        second.cleanup().await;
        third.cleanup().await;
        assert!(namespace.rooms.is_empty());
        assert!(namespace.connections.is_empty());
        assert_eq!(server.connection_count(), 0);
        assert!(
            WsIoServerNamespaceBroadcastOperator::new(namespace)
                .target_connection_ids()
                .is_empty()
        );
    }
}
