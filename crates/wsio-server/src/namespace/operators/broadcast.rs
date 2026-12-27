use std::sync::Arc;

use futures_util::{
    StreamExt,
    stream::iter,
};
use roaring::RoaringTreemap;
use serde::Serialize;

use super::super::WsIoServerNamespace;
use crate::{
    connection::{
        self,
        WsIoServerConnection,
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

    /// Holds a connection-map read guard while calling `f`, so `f` must avoid the map and blocking work.
    fn for_each_target(&self, mut f: impl FnMut(&Arc<WsIoServerConnection>)) {
        let (excluded_connection_id, mut excluded_connection_ids) = match self.exclude_connection_ids.as_slice() {
            [id] => (Some(*id), RoaringTreemap::new()),
            ids => (None, ids.iter().copied().collect()),
        };

        for room_name in &self.exclude_rooms {
            if let Some(room) = self.namespace.room(room_name) {
                excluded_connection_ids |= room.value();
            }
        }

        let includes_id = |id| excluded_connection_id != Some(id) && !excluded_connection_ids.contains(id);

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
            for (&id, connection) in self.namespace.connections.read().iter() {
                if includes_id(id) {
                    visit(connection);
                }
            }
        } else {
            let mut singleton = None;
            let mut target_connection_ids = RoaringTreemap::new();
            for room_name in &self.include_rooms {
                if let Some(room) = self.namespace.room(room_name) {
                    if self.include_rooms.len() == 1 && room.len() == 1 {
                        singleton = room.min();
                    } else {
                        target_connection_ids |= room.value();
                    }
                }
            }

            if let Some(id) = singleton {
                if includes_id(id)
                    && let Some(connection) = self.namespace.connections.read().get(&id)
                {
                    visit(connection);
                }
            } else {
                target_connection_ids -= excluded_connection_ids;
                if let Some(id) = excluded_connection_id {
                    target_connection_ids.remove(id);
                }

                let connections = self.namespace.connections.read();
                for target_connection_id in target_connection_ids {
                    if let Some(connection) = connections.get(&target_connection_id) {
                        visit(connection);
                    }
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

    fn clone_targets(&self) -> Vec<Arc<WsIoServerConnection>> {
        let mut targets = Vec::new();
        self.for_each_target(|connection| targets.push(Arc::clone(connection)));
        targets
    }

    pub fn close(self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.namespace.path(),
            "broadcasting close to namespace targets"
        );

        // Closing can invoke a tracing subscriber or wake tasks synchronously.
        for connection in self.clone_targets() {
            connection.close();
        }
    }

    /// Encoding one Disconnect packet and queueing it to all targets share a deadline.
    /// Encoding failure or timeout still closes the targets. Clients that miss the Disconnect
    /// can reconnect automatically.
    pub async fn disconnect(self) {
        #[cfg(feature = "tracing")]
        tracing::debug!(
            namespace = self.namespace.path(),
            "broadcasting disconnect to namespace targets"
        );

        let targets = self.clone_targets();
        if targets.is_empty() {
            return;
        }

        let settings = &self.namespace.config.settings;
        let deadline = tokio::time::Instant::now().checked_add(settings.disconnect_timeout);
        let Some(Ok(message)) = connection::until_deadline(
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

    /// Shares one encoded packet across ready targets. A target whose queue stays full past
    /// [the send timeout](crate::builder::WsIoServerBuilder::broadcast_send_timeout) is closed
    /// and does not contribute an error to the result.
    ///
    /// # Errors
    ///
    /// Rejects an empty event name, an oversized payload, or a stopped namespace.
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

        let message = self.namespace.encode_event_message(event, data).await?;

        let mut full_targets = Vec::new();
        self.for_each_target(|connection| {
            if let Err(tokio::sync::mpsc::error::TrySendError::Full(())) = connection.try_emit_event_message(&message) {
                full_targets.push(Arc::clone(connection));
            }
        });

        if !full_targets.is_empty() {
            let send_timeout = self.namespace.config.settings.broadcast_send_timeout;
            iter(full_targets)
                .for_each_concurrent(
                    self.namespace.config.settings.broadcast_concurrency_limit,
                    async |connection| {
                        if tokio::time::timeout(send_timeout, connection.emit_event_message(message.clone()))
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
    use tokio_tungstenite::tungstenite::Message;

    use super::*;
    use crate::{
        WsIoServer,
        core::packet::WsIoPacketType,
        test_support::{
            self,
            TEST_TIMEOUT,
        },
    };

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
        std::assert_matches!(server.emit("", data).await, Err(WsIoError::EmptyEventName));

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (connection, mut messages) = test_support::ready_connection(&namespace).await;
        connection.join(["room"]);
        let assert_empty_name_errors = async || {
            for result in [
                server.emit("", data).await,
                namespace.emit("", data).await,
                namespace.to(["room"]).emit("", data).await,
                connection.emit("", data).await,
            ] {
                std::assert_matches!(result, Err(WsIoError::EmptyEventName));
            }
        };

        assert_empty_name_errors().await;
        std::assert_matches!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));

        connection.cleanup().await;
        server.shutdown().await;
        assert_empty_name_errors().await;
    }

    #[tokio::test]
    async fn stopped_server_and_namespace_reject_broadcasts_without_targets() {
        let server = WsIoServer::builder().build().unwrap();
        let namespace = server.new_namespace_builder("/test").register().unwrap();
        server.remove_namespace("/test").await;
        std::assert_matches!(
            namespace.emit::<()>("e", None).await,
            Err(WsIoError::InvalidState { action: "emit", .. })
        );

        server.shutdown().await;
        std::assert_matches!(
            server.emit::<()>("e", None).await,
            Err(WsIoError::InvalidState { action: "emit", .. })
        );
    }

    #[tokio::test]
    async fn room_union_exclusion_and_delivery_are_exactly_once_per_target() {
        let server = WsIoServer::builder().build().unwrap();
        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (first, mut first_messages) = test_support::ready_connection(&namespace).await;
        let (second, mut second_messages) = test_support::ready_connection(&namespace).await;
        let (third, mut third_messages) = test_support::ready_connection(&namespace).await;
        first.join(["red", "blue"]);
        second.join(["red"]);
        third.join(["blue", "excluded"]);
        let all_ids = [first.id(), second.id(), third.id()];
        let cases = [
            (
                WsIoServerNamespaceBroadcastOperator::new(Arc::clone(&namespace)),
                all_ids.as_slice(),
            ),
            (namespace.to(std::iter::empty::<&str>()), all_ids.as_slice()),
            (namespace.except(["blue"]), &[second.id()]),
            (first.to(["red"]), &[second.id()]),
            (second.except(["excluded"]), &[first.id()]),
            (namespace.to(["red", "blue", "red"]), all_ids.as_slice()),
            (
                namespace
                    .to(["red", "blue"])
                    .except(["excluded"])
                    .except_connection_ids([second.id()]),
                &[first.id()],
            ),
            (namespace.to(["red"]).except(["red"]), &[]),
            (namespace.to(["missing"]), &[]),
            (namespace.to(["excluded"]), &[third.id()]),
            (namespace.to(["excluded"]).except(["blue"]), &[]),
            (namespace.to(["excluded"]).except_connection_ids([third.id()]), &[]),
            (
                namespace
                    .to(["excluded"])
                    .except_connection_ids([first.id(), third.id()]),
                &[],
            ),
            (
                namespace
                    .to(["red"])
                    .except(["missing"])
                    .except_connection_ids([u64::MAX]),
                &[first.id(), second.id()],
            ),
        ];

        for (operator, expected) in cases {
            tokio::time::timeout(TEST_TIMEOUT, operator.emit("e", Some(&7_u8)))
                .await
                .unwrap()
                .unwrap();

            for (id, messages) in [
                (first.id(), &mut first_messages),
                (second.id(), &mut second_messages),
                (third.id(), &mut third_messages),
            ] {
                if expected.contains(&id) {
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
                    std::assert_matches!(packet.r#type, WsIoPacketType::Event);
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

                assert_eq!(
                    messages.try_recv(),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty),
                    "unexpected or duplicate delivery to {id}"
                );
            }
        }

        first.cleanup().await;
        second.cleanup().await;
        third.cleanup().await;
    }

    #[tokio::test]
    async fn emit_waits_for_full_queues_and_delivers_in_order() {
        let server = WsIoServer::builder().channel_capacity(1).build().unwrap();
        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (connection, mut messages) = test_support::ready_connection(&namespace).await;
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

        tokio::time::timeout(TEST_TIMEOUT, namespace.emit::<()>("first", None))
            .await
            .unwrap()
            .unwrap();

        let mut blocked = Box::pin(namespace.emit::<()>("second", None));
        assert!(poll!(&mut blocked).is_pending());
        assert_eq!(decode_key(messages.try_recv().unwrap()).await.as_deref(), Some("first"));
        tokio::time::timeout(TEST_TIMEOUT, blocked).await.unwrap().unwrap();
        assert_eq!(
            decode_key(messages.try_recv().unwrap()).await.as_deref(),
            Some("second")
        );

        assert_eq!(messages.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty));
        connection.cleanup().await;
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_closes_full_targets_and_queues_disconnect_for_writable_targets() {
        let server = WsIoServer::builder()
            .channel_capacity(1)
            .disconnect_timeout(Duration::from_millis(125))
            .build()
            .unwrap();

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (full, mut pending) = test_support::ready_connection(&namespace).await;
        let (writable, mut messages) = test_support::ready_connection(&namespace).await;
        full.emit::<()>("queued", None).await.unwrap();

        let start = tokio::time::Instant::now();
        tokio::time::timeout(TEST_TIMEOUT, namespace.disconnect_all())
            .await
            .unwrap();

        assert_eq!(start.elapsed(), Duration::from_millis(125));
        assert!(!full.is_ready());
        assert!(!writable.is_ready());
        let codec = &namespace.config.settings.packet_codec;
        let queued = codec.decode(&pending.try_recv().unwrap().into_data()).unwrap();
        assert_eq!(queued.key.as_deref(), Some("queued"));
        let packet = codec.decode(&messages.try_recv().unwrap().into_data()).unwrap();
        std::assert_matches!(packet.r#type, WsIoPacketType::Disconnect);
        full.cleanup().await;
        writable.cleanup().await;
    }

    #[tokio::test]
    async fn disconnect_without_a_representable_deadline_still_queues_disconnect() {
        let server = WsIoServer::builder().disconnect_timeout(Duration::MAX).build().unwrap();

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let codec = &namespace.config.settings.packet_codec;
        for broadcast in [false, true] {
            let (connection, mut messages) = test_support::ready_connection(&namespace).await;
            if broadcast {
                tokio::time::timeout(TEST_TIMEOUT, namespace.disconnect_all())
                    .await
                    .unwrap();
            } else {
                tokio::time::timeout(TEST_TIMEOUT, connection.disconnect())
                    .await
                    .unwrap();
            }

            assert!(!connection.is_ready(), "broadcast: {broadcast}");
            let packet = codec.decode(&messages.try_recv().unwrap().into_data()).unwrap();
            std::assert_matches!(packet.r#type, WsIoPacketType::Disconnect, "broadcast: {broadcast}");
            connection.cleanup().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn emit_closes_targets_whose_queue_stays_full() {
        let server = WsIoServer::builder()
            .channel_capacity(1)
            .broadcast_send_timeout(Duration::from_secs(1))
            .build()
            .unwrap();

        let namespace = server.new_namespace_builder("/test").register().unwrap();
        let (connection, _messages) = test_support::ready_connection(&namespace).await;
        namespace.emit::<()>("fills the queue", None).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, namespace.emit::<()>("times out", None))
            .await
            .unwrap()
            .unwrap();

        assert!(!connection.is_ready());
        connection.cleanup().await;
    }
}
