// SPDX-License-Identifier: MIT OR Apache-2.0
//! The client behind a pointer.
//!
//! The trait [`RedisClient`] has methods that return `impl Future` and an associated type, so it is not
//! object-safe. [`SharedClient`] keeps any client behind an `Arc` with boxed futures, and it implements
//! [`RedisClient`] too. Thus `RedisSource` is one type. It serves the real client and the
//! fake client of the tests, with no generic parameter.

use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::redis::command::RedisCommand;
use crate::redis::iface::{RedisClient, RedisError, Reply, ReplyCaps};

type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A connection of any client.
pub struct SharedConn(Box<dyn Any + Send>);

impl std::fmt::Debug for SharedConn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedConn")
    }
}

trait ErasedClient: Send + Sync {
    fn acquire(&self) -> BoxFut<'_, Result<SharedConn, RedisError>>;
    fn acquire_probe(&self) -> BoxFut<'_, Result<SharedConn, RedisError>>;
    fn run<'a>(
        &'a self,
        conn: &'a mut SharedConn,
        commands: &'a [RedisCommand],
        caps: ReplyCaps,
    ) -> BoxFut<'a, Result<Vec<Reply>, RedisError>>;
    fn release(&self, conn: SharedConn);
    fn close_idle(&self);
}

impl<C> ErasedClient for C
where
    C: RedisClient,
    C::Conn: 'static,
{
    fn acquire(&self) -> BoxFut<'_, Result<SharedConn, RedisError>> {
        Box::pin(async move { Ok(SharedConn(Box::new(RedisClient::acquire(self).await?))) })
    }

    fn acquire_probe(&self) -> BoxFut<'_, Result<SharedConn, RedisError>> {
        Box::pin(async move { Ok(SharedConn(Box::new(RedisClient::acquire_probe(self).await?))) })
    }

    fn run<'a>(
        &'a self,
        conn: &'a mut SharedConn,
        commands: &'a [RedisCommand],
        caps: ReplyCaps,
    ) -> BoxFut<'a, Result<Vec<Reply>, RedisError>> {
        Box::pin(async move {
            let Some(conn) = conn.0.downcast_mut::<C::Conn>() else {
                return Err(RedisError::network("The connection belongs to another client."));
            };
            RedisClient::run(self, conn, commands, caps).await
        })
    }

    fn release(&self, conn: SharedConn) {
        if let Ok(conn) = conn.0.downcast::<C::Conn>() {
            RedisClient::release(self, *conn);
        }
    }

    fn close_idle(&self) {
        RedisClient::close_idle(self);
    }
}

/// A client of any type, behind an `Arc`. A clone shares the same client.
#[derive(Clone)]
pub struct SharedClient {
    inner: Arc<dyn ErasedClient>,
}

impl std::fmt::Debug for SharedClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedClient")
    }
}

impl SharedClient {
    /// Wraps a client.
    pub fn new<C>(client: C) -> SharedClient
    where
        C: RedisClient + 'static,
        C::Conn: 'static,
    {
        SharedClient { inner: Arc::new(client) }
    }
}

impl RedisClient for SharedClient {
    type Conn = SharedConn;

    async fn acquire(&self) -> Result<SharedConn, RedisError> {
        self.inner.acquire().await
    }

    async fn acquire_probe(&self) -> Result<SharedConn, RedisError> {
        self.inner.acquire_probe().await
    }

    async fn run(
        &self,
        conn: &mut SharedConn,
        commands: &[RedisCommand],
        caps: ReplyCaps,
    ) -> Result<Vec<Reply>, RedisError> {
        self.inner.run(conn, commands, caps).await
    }

    fn release(&self, conn: SharedConn) {
        self.inner.release(conn);
    }

    fn close_idle(&self) {
        self.inner.close_idle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redis::fake::FakeRedis;
    use hune_core::redis::InfoSection;

    #[tokio::test]
    async fn a_shared_client_gives_the_calls_to_the_inner_client() {
        let fake = FakeRedis::new();
        fake.push_replies(vec![Reply::bulk(b"v")]);
        let shared = SharedClient::new(fake.clone());
        let mut conn = RedisClient::acquire(&shared).await.unwrap();
        let cmd = [RedisCommand::Info { section: InfoSection::Server }];
        let r = RedisClient::run(&shared, &mut conn, &cmd, ReplyCaps::control()).await.unwrap();
        assert_eq!(r, vec![Reply::bulk(b"v")]);
        RedisClient::release(&shared, conn);
        assert_eq!((fake.acquired(), fake.released(), fake.closed()), (1, 1, 0));
        assert_eq!(fake.seen().len(), 1);
    }
}
