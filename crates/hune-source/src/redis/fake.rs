// SPDX-License-Identifier: MIT OR Apache-2.0
//! A fake client that scripts the replies of a server, for the unit tests (8f.17).
//!
//! [`FakeRedis`] is a cheap handle. Each clone shares the script and the record of the commands. A test keeps
//! one handle and gives clones to the code under test. [`FakeRedis::run`] takes the next [`Step`] of the queue.
//! When the queue is empty, it asks the handler, if there is one, and else it gives an error of the class
//! `Network`. Each pipeline is recorded before the delay of its step.
//!
//! The fake counts the connections like the real client: a connection that gets an error, or an error reply, or
//! a drop is closed and not released (8f.8). The tests read the counts.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::redis::command::RedisCommand;
use crate::redis::iface::{RedisClient, RedisError, RedisErrorClass, Reply, ReplyCaps};

/// One scripted step: a delay, then the result of one pipeline.
#[derive(Debug, Clone)]
pub struct Step {
    /// The time that the call waits before it answers.
    pub delay: Duration,
    /// The replies, one for each command, or an error.
    pub result: Result<Vec<Reply>, RedisError>,
}

impl Step {
    /// Good replies with no delay.
    pub fn replies(replies: Vec<Reply>) -> Step {
        Step { delay: Duration::ZERO, result: Ok(replies) }
    }

    /// An error with no delay.
    pub fn error(error: RedisError) -> Step {
        Step { delay: Duration::ZERO, result: Err(error) }
    }

    /// The same step after a delay.
    #[must_use]
    pub fn after(mut self, delay: Duration) -> Step {
        self.delay = delay;
        self
    }
}

/// The function that answers a pipeline when the queue is empty.
pub type Handler = Arc<dyn Fn(&[RedisCommand]) -> Result<Vec<Reply>, RedisError> + Send + Sync>;

#[derive(Default)]
struct Inner {
    queue: Mutex<VecDeque<Step>>,
    acquire_errors: Mutex<VecDeque<RedisError>>,
    handler: Mutex<Option<Handler>>,
    seen: Mutex<Vec<Vec<RedisCommand>>>,
    acquired: AtomicUsize,
    released: AtomicUsize,
    closed: AtomicUsize,
    caps: Mutex<Vec<ReplyCaps>>,
    /// The generation of the pool: `close_idle` starts a new one (8f.10).
    generation: AtomicU64,
}

/// The fake client.
#[derive(Clone, Default)]
pub struct FakeRedis {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for FakeRedis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeRedis")
    }
}

/// A connection of the fake. A drop that is not a release counts as a close.
pub struct FakeConn {
    inner: Arc<Inner>,
    broken: bool,
    done: bool,
    generation: u64,
}

impl std::fmt::Debug for FakeConn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeConn")
    }
}

impl Drop for FakeConn {
    fn drop(&mut self) {
        if !self.done {
            self.inner.closed.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl FakeRedis {
    /// Makes a fake with no script.
    pub fn new() -> FakeRedis {
        FakeRedis::default()
    }

    /// Adds a step at the end of the queue.
    pub fn push(&self, step: Step) -> &FakeRedis {
        self.inner.queue.lock().unwrap_or_else(PoisonError::into_inner).push_back(step);
        self
    }

    /// Adds good replies at the end of the queue.
    pub fn push_replies(&self, replies: Vec<Reply>) -> &FakeRedis {
        self.push(Step::replies(replies))
    }

    /// Adds an error at the end of the queue.
    pub fn push_error(&self, error: RedisError) -> &FakeRedis {
        self.push(Step::error(error))
    }

    /// Makes the next `acquire` fail with this error.
    pub fn push_acquire_error(&self, error: RedisError) -> &FakeRedis {
        self.inner.acquire_errors.lock().unwrap_or_else(PoisonError::into_inner).push_back(error);
        self
    }

    /// Sets the function that answers a pipeline when the queue is empty.
    pub fn set_handler(
        &self,
        handler: impl Fn(&[RedisCommand]) -> Result<Vec<Reply>, RedisError> + Send + Sync + 'static,
    ) {
        *self.inner.handler.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(handler));
    }

    /// The pipelines that the fake received, in order.
    pub fn seen(&self) -> Vec<Vec<RedisCommand>> {
        self.inner.seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The caps of each call, in order.
    pub fn caps_seen(&self) -> Vec<ReplyCaps> {
        self.inner.caps.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The count of connections that `acquire` gave.
    pub fn acquired(&self) -> usize {
        self.inner.acquired.load(Ordering::SeqCst)
    }

    /// The count of connections that went back to the pool.
    pub fn released(&self) -> usize {
        self.inner.released.load(Ordering::SeqCst)
    }

    /// The count of connections that were closed: dropped, or released after a fault, or released after a call
    /// of `close_idle` that came while a query held them.
    pub fn closed(&self) -> usize {
        self.inner.closed.load(Ordering::SeqCst)
    }

    fn next_result(&self, commands: &[RedisCommand]) -> Step {
        let queued = self.inner.queue.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
        if let Some(step) = queued {
            return step;
        }
        let handler = self.inner.handler.lock().unwrap_or_else(PoisonError::into_inner).clone();
        match handler {
            Some(h) => Step { delay: Duration::ZERO, result: h(commands) },
            None => Step::error(RedisError::network("The fake client has no scripted reply.")),
        }
    }
}

impl RedisClient for FakeRedis {
    type Conn = FakeConn;

    async fn acquire(&self) -> Result<FakeConn, RedisError> {
        let failure = self.inner.acquire_errors.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
        if let Some(e) = failure {
            return Err(e);
        }
        self.inner.acquired.fetch_add(1, Ordering::SeqCst);
        let generation = self.inner.generation.load(Ordering::SeqCst);
        Ok(FakeConn { inner: self.inner.clone(), broken: false, done: false, generation })
    }

    async fn run(
        &self,
        conn: &mut FakeConn,
        commands: &[RedisCommand],
        caps: ReplyCaps,
    ) -> Result<Vec<Reply>, RedisError> {
        self.inner.seen.lock().unwrap_or_else(PoisonError::into_inner).push(commands.to_vec());
        self.inner.caps.lock().unwrap_or_else(PoisonError::into_inner).push(caps);
        let step = self.next_result(commands);
        if !step.delay.is_zero() {
            tokio::time::sleep(step.delay).await;
        }
        match step.result {
            Ok(replies) if replies.len() != commands.len() => {
                conn.broken = true;
                Err(RedisError::new(RedisErrorClass::Decode, "The fake script has a wrong number of replies."))
            }
            // An error reply leaves the connection clean, as in the real client (8f.8).
            Ok(replies) => Ok(replies),
            Err(e) => {
                conn.broken = true;
                Err(e)
            }
        }
    }

    fn release(&self, mut conn: FakeConn) {
        conn.done = true;
        let old = conn.generation != self.inner.generation.load(Ordering::SeqCst);
        let counter = if conn.broken || old { &self.inner.closed } else { &self.inner.released };
        counter.fetch_add(1, Ordering::SeqCst);
    }

    fn close_idle(&self) {
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hune_core::redis::InfoSection;

    fn info() -> RedisCommand {
        RedisCommand::Info { section: InfoSection::Server }
    }

    #[tokio::test]
    async fn the_fake_replays_the_script_and_records_the_commands() {
        let fake = FakeRedis::new();
        fake.push_replies(vec![Reply::bulk(b"x")]).push_error(RedisError::network("cut"));
        let mut c = fake.acquire().await.unwrap();
        let r = fake.run(&mut c, &[info()], ReplyCaps::control()).await.unwrap();
        assert_eq!(r, vec![Reply::bulk(b"x")]);
        assert!(fake.run(&mut c, &[info()], ReplyCaps::control()).await.is_err());
        // The queue is empty and there is no handler: an error of the class Network.
        let e = fake.run(&mut c, &[info()], ReplyCaps::control()).await.unwrap_err();
        assert_eq!(e.class, RedisErrorClass::Network);
        assert_eq!(fake.seen().len(), 3);
        assert_eq!(fake.seen()[0], vec![info()]);
    }

    #[tokio::test]
    async fn the_counts_follow_the_rules_of_the_pool() {
        let fake = FakeRedis::new();
        fake.set_handler(|c| Ok(c.iter().map(|_| Reply::Integer(1)).collect()));
        // A clean connection goes back.
        let mut c = fake.acquire().await.unwrap();
        fake.run(&mut c, &[info()], ReplyCaps::control()).await.unwrap();
        fake.release(c);
        // A dropped connection is closed.
        let c = fake.acquire().await.unwrap();
        drop(c);
        // A connection that had an error reply goes back: the reply came in full (8f.8).
        fake.set_handler(|_| Ok(vec![Reply::error("WRONGTYPE")]));
        let mut c = fake.acquire().await.unwrap();
        fake.run(&mut c, &[info()], ReplyCaps::control()).await.unwrap();
        fake.release(c);
        // A connection that had a fault is closed at its release.
        fake.push_error(RedisError::network("cut"));
        let mut c = fake.acquire().await.unwrap();
        fake.run(&mut c, &[info()], ReplyCaps::control()).await.unwrap_err();
        fake.release(c);
        assert_eq!((fake.acquired(), fake.released(), fake.closed()), (4, 2, 2));
    }

    #[tokio::test]
    async fn a_wrong_number_of_replies_is_a_fault() {
        let fake = FakeRedis::new();
        fake.push_replies(vec![]);
        let mut c = fake.acquire().await.unwrap();
        let e = fake.run(&mut c, &[info()], ReplyCaps::control()).await.unwrap_err();
        assert_eq!(e.class, RedisErrorClass::Decode);
    }

    #[tokio::test]
    async fn acquire_errors_come_first() {
        let fake = FakeRedis::new();
        fake.push_acquire_error(RedisError::new(RedisErrorClass::Auth, "x"));
        assert_eq!(fake.acquire().await.unwrap_err().class, RedisErrorClass::Auth);
        assert!(fake.acquire().await.is_ok());
    }
}
