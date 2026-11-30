use std::sync::Arc;

use futures_util::{
    StreamExt,
    stream::iter,
};
use roaring::RoaringTreemap;
use serde::Serialize;
use tokio::time::timeout;

use super::super::WsIoServerNamespace;
use crate::{
    connection::{
        WsIoServerConnection,
        until_deadline,
    },
    core::{
        error::{
            WsIoError,
            WsIoResult,
        },
        event::validate_event_name,
        packet::WsIoPacket,
    },
};

#[derive(Debug, Clone)]
#[must_use]
pub struct WsIoServerNamespaceBroadcastOperator {
    exclude_connection_ids: Vec<u64>,
    exclude_rooms: Vec<String>,
    include_rooms: Vec<String>,
    namespace: Arc<WsIoServerNamespace>,
}

impl WsIoServerNamespaceBroadcastOperator {
    #[inline]
    pub(in super::super) fn new(namespace: Arc<WsIoServerNamespace>) -> Self {
        Self {
            exclude_connection_ids: Vec::new(),
            exclude_rooms: Vec::new(),
            include_rooms: Vec::new(),
            namespace,
        }
    }

    /// Calls `f` once per target while holding a `connections` read guard, so `f` must not block
    /// or touch the namespace connection map.
    fn for_each_target(&self, mut f: impl FnMut(&Arc<WsIoServerConnection>)) {
        let mut excluded_connection_ids = self.exclude_connection_ids.iter().copied().collect::<RoaringTreemap>();
        for room_name in &self.exclude_rooms {
            if let Some(room) = self.namespace.rooms.get(room_name) {
                excluded_connection_ids |= room.value();
            }
        }

        #[cfg(feature = "tracing")]
        let mut target_count = 0_usize;
        let mut visit = |connection: &Arc<WsIoServerConnection>| {
            #[cfg(feature = "tracing")]
            {
                target_count += 1;
            }

            f(connection);
        };

        if self.include_rooms.is_empty() {
            for entry in &self.namespace.connections {
                if !excluded_connection_ids.contains(*entry.key()) {
                    visit(entry.value());
                }
            }
        } else {
            let mut target_connection_ids = RoaringTreemap::new();
            for room_name in &self.include_rooms {
                if let Some(room) = self.namespace.rooms.get(room_name) {
                    target_connection_ids |= room.value();
                }
            }

            target_connection_ids -= excluded_connection_ids;
            for target_connection_id in target_connection_ids {
                if let Some(entry) = self.namespace.connections.get(&target_connection_id) {
                    visit(entry.value());
                }
            }
        }

        #[cfg(feature = "tracing")]
        tracing::trace!(
            namespace = self.namespace.path(),
            target_count,
            include_room_count = self.include_rooms.len(),
            exclude_room_count = self.exclude_rooms.len(),
            exclude_connection_count = self.exclude_connection_ids.len(),
            "resolved broadcast targets"
        );
    }

    pub fn close(self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.namespace.path(),
            "broadcasting close to namespace targets"
        );

        self.for_each_target(|connection| connection.close());
    }

    /// Selects targets, encodes the Disconnect packet once, then disconnects each target as
    /// [`WsIoServerConnection::disconnect`] does; encoding and queueing share one `disconnect_timeout`.
    ///
    /// Targets are still closed if encoding fails or exceeds `disconnect_timeout`.
    pub async fn disconnect(self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.namespace.path(),
            "broadcasting disconnect to namespace targets"
        );

        let mut targets = Vec::new();
        self.for_each_target(|connection| targets.push(Arc::clone(connection)));
        if targets.is_empty() {
            return;
        }

        let settings = &self.namespace.config.settings;
        let deadline = tokio::time::Instant::now().checked_add(settings.disconnect_timeout);
        let Some(Ok(message)) = until_deadline(
            deadline,
            self.namespace.encode_packet_to_message(&WsIoPacket::new_disconnect()),
        )
        .await
        else {
            for connection in &targets {
                connection.close();
            }

            return;
        };

        iter(targets)
            .for_each_concurrent(settings.broadcast_concurrency_limit, |connection| {
                let message = message.clone();
                async move { connection.disconnect_with_message(message, deadline).await }
            })
            .await;
    }

    /// Encodes the event once and queues it to each target; success does not mean any peer received it.
    ///
    /// Targets that are not ready are skipped, and targets whose queue stays full past
    /// `broadcast_send_timeout` are closed.
    ///
    /// # Errors
    ///
    /// Fails if the event name is empty, the namespace is not running, encoding fails,
    /// or the transformed packet exceeds `max_outgoing_message_size`.
    pub async fn emit<D: Serialize>(self, event: impl AsRef<str>, data: Option<&D>) -> WsIoResult<()> {
        let event = event.as_ref();
        validate_event_name(event)?;
        if !self.namespace.is_running() {
            return Err(WsIoError::invalid_state("emit", format_args!("not running")));
        }

        #[cfg(feature = "tracing")]
        tracing::trace!(
            namespace = self.namespace.path(),
            event,
            has_data = data.is_some(),
            "broadcasting event to namespace targets"
        );

        let packet = WsIoPacket::from_event_data(event, data, &self.namespace.config.settings.packet_codec)?;
        let message = self.namespace.encode_packet_to_message(&packet).await?;

        let mut full_targets = Vec::new();
        self.for_each_target(|connection| {
            if let Err(tokio::sync::mpsc::error::TrySendError::Full(message)) =
                connection.try_emit_event_message(message.clone())
            {
                full_targets.push((Arc::clone(connection), message));
            }
        });

        if !full_targets.is_empty() {
            let send_timeout = self.namespace.config.settings.broadcast_send_timeout;
            iter(full_targets)
                .for_each_concurrent(
                    self.namespace.config.settings.broadcast_concurrency_limit,
                    async |(connection, message)| {
                        if timeout(send_timeout, connection.emit_event_message(message))
                            .await
                            .is_err()
                        {
                            #[cfg(feature = "tracing")]
                            tracing::debug!(
                                connection_id = connection.id(),
                                "closing broadcast target whose outgoing queue stayed full"
                            );

                            connection.close();
                        }
                    },
                )
                .await;
        }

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
    use std::time::Duration;

    use futures_util::poll;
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

    fn target_connection_ids(operator: &WsIoServerNamespaceBroadcastOperator) -> RoaringTreemap {
        let mut target_connection_ids = RoaringTreemap::new();
        operator.for_each_target(|connection| assert!(target_connection_ids.insert(connection.id())));
        target_connection_ids
    }

    #[tokio::test]
    async fn empty_event_names_fail_before_encoding_or_delivery() {
        struct UnexpectedPayload;

        impl Serialize for UnexpectedPayload {
            fn serialize<S: serde::Serializer>(&self, _: S) -> anyhow::Result<S::Ok, S::Error> {
                panic!("empty event name reached payload serialization")
            }
        }

        let server = WsIoServer::builder().build().unwrap();
        let data = Some(&UnexpectedPayload);
        assert!(matches!(server.emit("", data).await, Err(WsIoError::EmptyEventName)));

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (connection, mut messages) = ready_connection(&namespace).await;
        connection.join(["room"]);
        let assert_empty_name_errors = async || {
            for result in [
                server.emit("", data).await,
                namespace.emit("", data).await,
                namespace.to(["room"]).emit("", data).await,
                connection.emit("", data).await,
            ] {
                assert!(matches!(result, Err(WsIoError::EmptyEventName)));
            }
        };

        assert_empty_name_errors().await;

        assert!(matches!(
            messages.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        ));

        connection.cleanup().await;
        server.shutdown().await;
        assert_empty_name_errors().await;
    }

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
            assert_eq!(target_connection_ids(&operator), expected);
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
                    let Message::Binary(bytes) = message else {
                        panic!("expected event")
                    };

                    let bytes = namespace
                        .config
                        .settings
                        .packet_transformer
                        .decode(bytes)
                        .await
                        .unwrap();

                    let packet = namespace.config.settings.packet_codec.decode(&bytes).unwrap();
                    assert!(matches!(packet.r#type, WsIoPacketType::Event));
                    assert_eq!(packet.key.as_deref(), Some("e"));
                    assert_eq!(
                        namespace
                            .config
                            .settings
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
        assert!(target_connection_ids(&WsIoServerNamespaceBroadcastOperator::new(namespace)).is_empty());
    }

    #[tokio::test]
    async fn emit_waits_for_full_queues_and_delivers_in_order() {
        let server = WsIoServer::builder().channel_capacity(1).build().unwrap();
        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (connection, mut messages) = ready_connection(&namespace).await;
        let decode_key = async |message: Message| {
            let Message::Binary(bytes) = message else {
                panic!("expected event")
            };

            let bytes = namespace
                .config
                .settings
                .packet_transformer
                .decode(bytes)
                .await
                .unwrap();

            namespace.config.settings.packet_codec.decode(&bytes).unwrap().key
        };

        timeout(TEST_TIMEOUT, namespace.emit::<()>("first", None))
            .await
            .unwrap()
            .unwrap();

        let mut blocked = Box::pin(namespace.emit::<()>("second", None));
        assert!(poll!(&mut blocked).is_pending());
        assert_eq!(decode_key(messages.try_recv().unwrap()).await.as_deref(), Some("first"));
        timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert_eq!(
            decode_key(messages.try_recv().unwrap()).await.as_deref(),
            Some("second")
        );

        assert!(messages.try_recv().is_err());
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn emit_closes_targets_whose_queue_stays_full() {
        let server = WsIoServer::builder()
            .channel_capacity(1)
            .broadcast_send_timeout(Duration::from_secs(1))
            .build()
            .unwrap();

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (connection, _messages) = ready_connection(&namespace).await;
        namespace.emit::<()>("fills the queue", None).await.unwrap();
        timeout(TEST_TIMEOUT, namespace.emit::<()>("times out", None))
            .await
            .unwrap()
            .unwrap();

        assert!(!connection.is_ready());
        connection.cleanup().await;
    }
}
