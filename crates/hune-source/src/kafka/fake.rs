// SPDX-License-Identifier: MIT OR Apache-2.0
//! A fake client that scripts the answers of a broker, for the unit tests (8c.17).
//!
//! [`FakeKafka`] is a cheap handle: each clone shares the scripts and the record of the requests, so a
//! test keeps one handle and gives clones to the connector of a source. Each method has a queue of
//! [`Reply`] values. A reply has a delay and a result. When the queue is empty, the method gives the
//! default reply of its script, or an error of the class `Network`. Each call is recorded as a
//! [`Seen`] value, before the delay.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::kafka::iface::{
    ApiVersionsAnswer, BrokerId, ConnectOptions, FetchAnswer, FetchCaps, FetchRequest, GroupAnswer, KafkaClient,
    KafkaError, KafkaErrorClass, ListOffsetsAnswer, ListOffsetsRequest, MetadataAnswer, OffsetFetchAnswer,
};

/// One scripted reply: a delay, then a result.
#[derive(Debug, Clone)]
pub struct Reply<T> {
    /// The time that the call waits before it answers.
    pub delay: Duration,
    /// The result.
    pub result: Result<T, KafkaError>,
}

impl<T> Reply<T> {
    /// A good answer with no delay.
    pub fn ok(value: T) -> Reply<T> {
        Reply { delay: Duration::ZERO, result: Ok(value) }
    }

    /// An error with no delay.
    pub fn err(error: KafkaError) -> Reply<T> {
        Reply { delay: Duration::ZERO, result: Err(error) }
    }

    /// The same reply after a delay.
    #[must_use]
    pub fn after(mut self, delay: Duration) -> Reply<T> {
        self.delay = delay;
        self
    }
}

/// One call that the fake received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// `metadata`.
    Metadata {
        /// The topics.
        topics: Vec<String>,
        /// The flag of the authorized operations.
        authorized_operations: bool,
    },
    /// `list_offsets`.
    ListOffsets {
        /// The broker.
        broker: BrokerId,
        /// The request.
        request: ListOffsetsRequest,
    },
    /// `fetch`.
    Fetch {
        /// The broker.
        broker: BrokerId,
        /// The request.
        request: FetchRequest,
        /// The caps.
        caps: FetchCaps,
    },
    /// `find_coordinator`.
    FindCoordinator {
        /// The group.
        group: String,
    },
    /// `offset_fetch`.
    OffsetFetch {
        /// The broker.
        broker: BrokerId,
        /// The group.
        group: String,
        /// The topics and partitions.
        topics: Vec<(String, Vec<i32>)>,
    },
    /// `describe_groups`.
    DescribeGroups {
        /// The groups.
        groups: Vec<String>,
    },
    /// `api_versions`.
    ApiVersions,
}

/// The queue and the default reply of one method.
struct Script<T> {
    queue: VecDeque<Reply<T>>,
    default: Option<Reply<T>>,
}

impl<T> Default for Script<T> {
    fn default() -> Self {
        Script { queue: VecDeque::new(), default: None }
    }
}

impl<T: Clone> Script<T> {
    fn next(&mut self) -> Reply<T> {
        self.queue.pop_front().or_else(|| self.default.clone()).unwrap_or_else(|| {
            Reply::err(KafkaError::new(KafkaErrorClass::Network, "The fake client has no scripted reply."))
        })
    }
}

#[derive(Default)]
struct Inner {
    metadata: Mutex<Script<MetadataAnswer>>,
    list_offsets: Mutex<Script<ListOffsetsAnswer>>,
    fetch: Mutex<Script<FetchAnswer>>,
    find_coordinator: Mutex<Script<BrokerId>>,
    offset_fetch: Mutex<Script<OffsetFetchAnswer>>,
    describe_groups: Mutex<Script<Vec<GroupAnswer>>>,
    api_versions: Mutex<Script<ApiVersionsAnswer>>,
    seen: Mutex<Vec<Seen>>,
    options: Mutex<Option<ConnectOptions>>,
}

/// The scripted fake client.
#[derive(Clone, Default)]
pub struct FakeKafka {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for FakeKafka {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeKafka")
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

macro_rules! script_methods {
    ($push:ident, $default:ident, $field:ident, $ty:ty) => {
        /// Adds a reply to the queue of the method.
        pub fn $push(&self, reply: Reply<$ty>) -> &Self {
            lock(&self.inner.$field).queue.push_back(reply);
            self
        }

        /// Sets the reply that the method gives when its queue is empty.
        pub fn $default(&self, reply: Reply<$ty>) -> &Self {
            lock(&self.inner.$field).default = Some(reply);
            self
        }
    };
}

impl FakeKafka {
    /// Makes a fake with no script.
    pub fn new() -> FakeKafka {
        FakeKafka::default()
    }

    script_methods!(push_metadata, default_metadata, metadata, MetadataAnswer);
    script_methods!(push_list_offsets, default_list_offsets, list_offsets, ListOffsetsAnswer);
    script_methods!(push_fetch, default_fetch, fetch, FetchAnswer);
    script_methods!(push_find_coordinator, default_find_coordinator, find_coordinator, BrokerId);
    script_methods!(push_offset_fetch, default_offset_fetch, offset_fetch, OffsetFetchAnswer);
    script_methods!(push_describe_groups, default_describe_groups, describe_groups, Vec<GroupAnswer>);
    script_methods!(push_api_versions, default_api_versions, api_versions, ApiVersionsAnswer);

    /// Gives the calls that the fake received, in order.
    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.inner.seen).clone()
    }

    /// Gives the options of the last `connect`, when the client came from `connect`.
    pub fn options(&self) -> Option<ConnectOptions> {
        lock(&self.inner.options).clone()
    }

    fn record(&self, seen: Seen) {
        lock(&self.inner.seen).push(seen);
    }

    async fn play<T>(reply: Reply<T>) -> Result<T, KafkaError> {
        if !reply.delay.is_zero() {
            tokio::time::sleep(reply.delay).await;
        }
        reply.result
    }
}

impl KafkaClient for FakeKafka {
    async fn connect(options: ConnectOptions) -> Result<FakeKafka, KafkaError> {
        let fake = FakeKafka::new();
        *lock(&fake.inner.options) = Some(options);
        Ok(fake)
    }

    async fn metadata(&self, topics: &[String], authorized_operations: bool) -> Result<MetadataAnswer, KafkaError> {
        self.record(Seen::Metadata { topics: topics.to_vec(), authorized_operations });
        let reply = lock(&self.inner.metadata).next();
        FakeKafka::play(reply).await
    }

    async fn list_offsets(
        &self,
        broker: BrokerId,
        request: ListOffsetsRequest,
    ) -> Result<ListOffsetsAnswer, KafkaError> {
        self.record(Seen::ListOffsets { broker, request });
        let reply = lock(&self.inner.list_offsets).next();
        FakeKafka::play(reply).await
    }

    async fn fetch(&self, broker: BrokerId, request: FetchRequest, caps: FetchCaps) -> Result<FetchAnswer, KafkaError> {
        self.record(Seen::Fetch { broker, request, caps });
        let reply = lock(&self.inner.fetch).next();
        FakeKafka::play(reply).await
    }

    async fn find_coordinator(&self, group: &str) -> Result<BrokerId, KafkaError> {
        self.record(Seen::FindCoordinator { group: group.to_owned() });
        let reply = lock(&self.inner.find_coordinator).next();
        FakeKafka::play(reply).await
    }

    async fn offset_fetch(
        &self,
        broker: BrokerId,
        group: &str,
        topics: &[(String, Vec<i32>)],
    ) -> Result<OffsetFetchAnswer, KafkaError> {
        self.record(Seen::OffsetFetch { broker, group: group.to_owned(), topics: topics.to_vec() });
        let reply = lock(&self.inner.offset_fetch).next();
        FakeKafka::play(reply).await
    }

    async fn describe_groups(&self, groups: &[String]) -> Result<Vec<GroupAnswer>, KafkaError> {
        self.record(Seen::DescribeGroups { groups: groups.to_vec() });
        let reply = lock(&self.inner.describe_groups).next();
        FakeKafka::play(reply).await
    }

    async fn api_versions(&self) -> Result<ApiVersionsAnswer, KafkaError> {
        self.record(Seen::ApiVersions);
        let reply = lock(&self.inner.api_versions).next();
        FakeKafka::play(reply).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kafka::iface::FetchPartition;

    #[tokio::test]
    async fn the_fake_gives_scripted_answers_and_records_each_call() {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(MetadataAnswer::default()));
        fake.push_find_coordinator(Reply::ok(BrokerId(2)));
        fake.default_list_offsets(Reply::ok(ListOffsetsAnswer::default()));
        assert_eq!(fake.metadata(&["t".to_owned()], true).await.unwrap(), MetadataAnswer::default());
        // The queue is empty now: an error of the class Network.
        let e = fake.metadata(&[], false).await.unwrap_err();
        assert_eq!(e.class, KafkaErrorClass::Network);
        assert_eq!(fake.find_coordinator("g").await.unwrap(), BrokerId(2));
        // The default reply serves each call.
        for _ in 0..3 {
            fake.list_offsets(BrokerId(0), ListOffsetsRequest { partitions: vec![] }).await.unwrap();
        }
        let req = FetchRequest {
            max_bytes: 10,
            partitions: vec![FetchPartition { topic: "t".to_owned(), partition: 0, fetch_offset: 1, max_bytes: 10 }],
        };
        let caps = FetchCaps { max_answer_bytes: 100, max_batch_bytes: 10, decoded_budget: 5 };
        fake.push_fetch(Reply::err(KafkaError::broker(6)));
        assert_eq!(fake.fetch(BrokerId(1), req.clone(), caps).await.unwrap_err().code, Some(6));
        let seen = fake.seen();
        assert_eq!(seen.len(), 7);
        assert_eq!(seen[0], Seen::Metadata { topics: vec!["t".to_owned()], authorized_operations: true });
        assert_eq!(seen[6], Seen::Fetch { broker: BrokerId(1), request: req, caps });
    }

    #[tokio::test]
    async fn a_reply_waits_for_its_delay() {
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(ApiVersionsAnswer::default()).after(Duration::from_millis(60)));
        let start = tokio::time::Instant::now();
        fake.api_versions().await.unwrap();
        assert!(start.elapsed() >= Duration::from_millis(60));
    }

    #[tokio::test]
    async fn clones_share_the_script_and_connect_keeps_the_options() {
        let a = FakeKafka::new();
        let b = a.clone();
        a.push_describe_groups(Reply::ok(vec![]));
        assert_eq!(b.describe_groups(&["g".to_owned()]).await.unwrap(), vec![]);
        assert_eq!(a.seen().len(), 1);
        let o = ConnectOptions {
            brokers: vec![],
            tls_mode: crate::config::KafkaTlsMode::Disable,
            tls_ca_pem: None,
            sasl_mechanism: crate::config::KafkaSaslMechanism::None,
            user: None,
            password: None,
            client_id: "hune".to_owned(),
            isolation: crate::config::KafkaIsolation::ReadCommitted,
            max_idle: 1,
            connect_timeout: Duration::from_secs(1),
        };
        let c = FakeKafka::connect(o).await.unwrap();
        assert_eq!(c.options().unwrap().client_id, "hune");
    }
}
