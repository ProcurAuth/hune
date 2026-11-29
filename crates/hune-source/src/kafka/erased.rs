// SPDX-License-Identifier: MIT OR Apache-2.0
//! The object-safe form of the client interface, and the connector of a source.
//!
//! The trait [`KafkaClient`] has methods that return `impl Future`, so it is not object-safe. The
//! source keeps its client behind a pointer, because the probe replaces the client at each good run.
//! [`ErasedClient`] is the same set of operations with boxed futures. Each [`KafkaClient`] has it.
//!
//! A [`KafkaConnector`] makes a client from the [`ConnectOptions`]. The real client gives
//! [`KafkaConnector::of_type`]. The tests give [`KafkaConnector::from_fn`] with a fake client.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::kafka::iface::{
    ApiVersionsAnswer, BrokerId, ConnectOptions, FetchAnswer, FetchCaps, FetchRequest, GroupAnswer, KafkaClient,
    KafkaError, ListOffsetsAnswer, ListOffsetsRequest, MetadataAnswer, OffsetFetchAnswer,
};

/// A boxed future that the source can move to another task.
pub(crate) type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// [`KafkaClient`] without the constructor, with boxed futures.
pub(crate) trait ErasedClient: Send + Sync {
    fn metadata<'a>(
        &'a self,
        topics: &'a [String],
        authorized_operations: bool,
    ) -> BoxFut<'a, Result<MetadataAnswer, KafkaError>>;
    fn list_offsets(
        &self,
        broker: BrokerId,
        request: ListOffsetsRequest,
    ) -> BoxFut<'_, Result<ListOffsetsAnswer, KafkaError>>;
    fn fetch(
        &self,
        broker: BrokerId,
        request: FetchRequest,
        caps: FetchCaps,
    ) -> BoxFut<'_, Result<FetchAnswer, KafkaError>>;
    fn find_coordinator<'a>(&'a self, group: &'a str) -> BoxFut<'a, Result<BrokerId, KafkaError>>;
    fn offset_fetch<'a>(
        &'a self,
        broker: BrokerId,
        group: &'a str,
        topics: &'a [(String, Vec<i32>)],
    ) -> BoxFut<'a, Result<OffsetFetchAnswer, KafkaError>>;
    fn describe_groups<'a>(&'a self, groups: &'a [String]) -> BoxFut<'a, Result<Vec<GroupAnswer>, KafkaError>>;
    fn api_versions(&self) -> BoxFut<'_, Result<ApiVersionsAnswer, KafkaError>>;
}

impl<C: KafkaClient> ErasedClient for C {
    fn metadata<'a>(
        &'a self,
        topics: &'a [String],
        authorized_operations: bool,
    ) -> BoxFut<'a, Result<MetadataAnswer, KafkaError>> {
        Box::pin(KafkaClient::metadata(self, topics, authorized_operations))
    }

    fn list_offsets(
        &self,
        broker: BrokerId,
        request: ListOffsetsRequest,
    ) -> BoxFut<'_, Result<ListOffsetsAnswer, KafkaError>> {
        Box::pin(KafkaClient::list_offsets(self, broker, request))
    }

    fn fetch(
        &self,
        broker: BrokerId,
        request: FetchRequest,
        caps: FetchCaps,
    ) -> BoxFut<'_, Result<FetchAnswer, KafkaError>> {
        Box::pin(KafkaClient::fetch(self, broker, request, caps))
    }

    fn find_coordinator<'a>(&'a self, group: &'a str) -> BoxFut<'a, Result<BrokerId, KafkaError>> {
        Box::pin(KafkaClient::find_coordinator(self, group))
    }

    fn offset_fetch<'a>(
        &'a self,
        broker: BrokerId,
        group: &'a str,
        topics: &'a [(String, Vec<i32>)],
    ) -> BoxFut<'a, Result<OffsetFetchAnswer, KafkaError>> {
        Box::pin(KafkaClient::offset_fetch(self, broker, group, topics))
    }

    fn describe_groups<'a>(&'a self, groups: &'a [String]) -> BoxFut<'a, Result<Vec<GroupAnswer>, KafkaError>> {
        Box::pin(KafkaClient::describe_groups(self, groups))
    }

    fn api_versions(&self) -> BoxFut<'_, Result<ApiVersionsAnswer, KafkaError>> {
        Box::pin(KafkaClient::api_versions(self))
    }
}

/// The function of a connector: options in, a client out.
type ConnectFn = dyn Fn(ConnectOptions) -> BoxFut<'static, Result<Arc<dyn ErasedClient>, KafkaError>> + Send + Sync;

/// Makes the client of a source from its options. The source calls it at each probe: a probe that
/// passes replaces the client, and the old client closes its connections when it drops.
#[derive(Clone)]
pub struct KafkaConnector {
    connect: Arc<ConnectFn>,
}

impl std::fmt::Debug for KafkaConnector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KafkaConnector")
    }
}

impl KafkaConnector {
    /// Makes a connector that calls [`KafkaClient::connect`] of the type `C`.
    pub fn of_type<C: KafkaClient + 'static>() -> KafkaConnector {
        KafkaConnector::from_fn(|options| C::connect(options))
    }

    /// Makes a connector from a function that gives a client. The tests use it with a fake client.
    pub fn from_fn<C, F, Fut>(connect: F) -> KafkaConnector
    where
        C: KafkaClient + 'static,
        F: Fn(ConnectOptions) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<C, KafkaError>> + Send + 'static,
    {
        KafkaConnector {
            connect: Arc::new(move |options| {
                let fut = connect(options);
                Box::pin(async move {
                    let client = fut.await?;
                    Ok(Arc::new(client) as Arc<dyn ErasedClient>)
                })
            }),
        }
    }

    pub(crate) fn connect(
        &self,
        options: ConnectOptions,
    ) -> BoxFut<'static, Result<Arc<dyn ErasedClient>, KafkaError>> {
        (self.connect)(options)
    }
}
