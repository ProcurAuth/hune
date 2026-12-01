// SPDX-License-Identifier: MIT OR Apache-2.0
//! The real client of a Redis source: [`WireClient`] implements [`RedisClient`] with the connections of 8f.4
//! and the pool of 8f.10.
//!
//! # Pool
//!
//! The client has one pool. It keeps at most `max_concurrent` idle connections and closes an idle connection
//! after 60 s, or when it has something to read: RESP2 sends nothing without a command. [`RedisClient::acquire`] takes an idle connection, or opens a new one. A connection goes back
//! to the pool only through [`RedisClient::release`], and only when it is clean: no request in flight, no
//! fault and no unread byte. An error reply of the server leaves the connection clean: each reply came in full
//! (8f.8). A connection that is dropped, or whose request was cancelled or failed, is closed. The pool holds the connection of a query and the one of
//! the probe, so a source holds up to `max_concurrent + 1` connections (8f.10).
//!
//! # The rate of new connections
//!
//! The client opens at most `max_concurrent` new connections in one second (8f.10). A query that needs one more
//! waits for the next second, in the order of arrival, within the wait of the client (`queue_wait` for a source),
//! and then gets the class `Busy`: `503 source_busy`. The probe waits with no bound of its own: its deadline bounds
//! it. Thus failed queries cannot make Hune and the server open connections at a high rate.
//!
//! # One send for each request
//!
//! A reused connection can fail before the first byte of a request goes out. The client then opens a new
//! connection and starts the request again, one time. After a byte went out, it never sends again (8f.5).
//!
//! The calls have no deadline of their own, except `connect_timeout` for a new connection. The caller bounds
//! a call with the deadline of the query.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use tokio::task::JoinHandle;

use crate::config::RedisTlsMode;
use crate::redis::command::RedisCommand;
use crate::redis::conn::{self, Conn, Settings};
use crate::redis::iface::{ConnectOptions, RedisClient, RedisError, RedisErrorClass, Reply, ReplyCaps};
use crate::redis::pool::{Pool, Poolable};
use crate::redis::resp::encode_pipeline;

pub use crate::redis::pool::IDLE_CLOSE;

/// The time between two runs of the task that closes idle connections.
const REAP_INTERVAL: Duration = Duration::from_secs(15);

/// The window of the rate of new connections (8f.10).
const OPEN_WINDOW: Duration = Duration::from_secs(1);

/// The bound of the new connections of a client: at most `max` in each window of one second (8f.10).
struct OpenRate {
    max: usize,
    /// The times of the last openings, oldest first. The lock is fair: the waiters take the slots in order.
    opened: tokio::sync::Mutex<VecDeque<tokio::time::Instant>>,
}

impl OpenRate {
    /// Waits for a slot and takes it. Gives false when no slot comes within `wait` (`None`: no bound).
    async fn take(&self, wait: Option<Duration>) -> bool {
        let slot = async {
            let mut opened = self.opened.lock().await;
            loop {
                let now = tokio::time::Instant::now();
                while opened.front().is_some_and(|t| now.saturating_duration_since(*t) >= OPEN_WINDOW) {
                    opened.pop_front();
                }
                match opened.front() {
                    Some(first) if opened.len() >= self.max => {
                        let free = *first + OPEN_WINDOW;
                        tokio::time::sleep_until(free).await;
                    }
                    _ => {
                        opened.push_back(now);
                        return;
                    }
                }
            }
        };
        match wait {
            None => {
                slot.await;
                true
            }
            Some(w) => tokio::time::timeout(w, slot).await.is_ok(),
        }
    }
}

/// The error of a query that got no new connection within the wait.
fn busy() -> RedisError {
    RedisError::new(RedisErrorClass::Busy, "The source opened its most new connections in this second.")
}

impl Poolable for Conn {
    fn is_usable(&mut self) -> bool {
        Conn::is_usable(self)
    }
}

/// What a client shares between its methods and its reaper.
struct Shared {
    settings: Settings,
    pool: Pool<Conn>,
    rate: OpenRate,
    reaper: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(h) = self.reaper.get_mut().unwrap_or_else(PoisonError::into_inner).take() {
            h.abort();
        }
    }
}

/// A connection that a query holds. It goes back to the pool only through [`RedisClient::release`]. A drop
/// closes it.
pub struct WireConn {
    conn: Conn,
    /// True for a connection that came from the pool: the retry rule of 8f.5 applies to it.
    reused: bool,
    /// True while a request is in flight. A future that is dropped in the middle leaves it true.
    in_flight: bool,
    /// True after a fault: a cap, a fault of the format or of the link.
    broken: bool,
    /// The generation of the pool when the query took or opened the connection (8f.10).
    generation: u64,
}

impl std::fmt::Debug for WireConn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WireConn")
            .field("reused", &self.reused)
            .field("in_flight", &self.in_flight)
            .field("broken", &self.broken)
            .field("generation", &self.generation)
            .finish()
    }
}

impl WireConn {
    fn new(conn: Conn, reused: bool, generation: u64) -> WireConn {
        WireConn { conn, reused, in_flight: false, broken: false, generation }
    }

    /// True when the pool can take the connection back.
    fn is_clean(&self) -> bool {
        !self.in_flight && !self.broken
    }

    /// Makes a connection of the unit tests around a stream.
    #[cfg(test)]
    pub(crate) fn from_io(io: conn::Io, reused: bool) -> WireConn {
        WireConn::new(Conn::new(io), reused, 0)
    }
}

/// The real client.
pub struct WireClient {
    shared: Arc<Shared>,
    /// The most time that a query waits for a slot of the rate of new connections.
    open_wait: Duration,
}

impl std::fmt::Debug for WireClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WireClient").field("settings", &self.shared.settings).finish()
    }
}

impl WireClient {
    /// Makes a client. It opens no connection: the TLS settings are built here, so a bad CA stops the start.
    /// The call needs a Tokio runtime, because it starts the task that closes idle connections. A query waits
    /// for a new connection `connect_timeout` at most; [`WireClient::with_open_wait`] sets another wait.
    ///
    /// # Errors
    ///
    /// The class `Certificate` when `tls_mode` is `verify-full` and the CA list is absent or not valid.
    pub async fn connect(options: ConnectOptions) -> Result<WireClient, RedisError> {
        let tls = match options.tls_mode {
            RedisTlsMode::Disable => None,
            RedisTlsMode::VerifyFull => {
                let pem = options.tls_ca_pem.as_deref().ok_or_else(|| {
                    RedisError::new(RedisErrorClass::Certificate, "The block has no CA certificates.")
                })?;
                Some(conn::tls_connector(pem)?)
            }
        };
        let settings = Settings {
            host: options.host.clone(),
            port: options.port,
            tls,
            user: options.user.clone(),
            password: options.password.clone(),
            connect_timeout: options.connect_timeout,
        };
        let rate = OpenRate { max: options.max_idle.max(1), opened: tokio::sync::Mutex::new(VecDeque::new()) };
        let shared = Arc::new(Shared { settings, pool: Pool::new(options.max_idle), rate, reaper: Mutex::new(None) });
        // The reaper closes idle connections after 60 s. It holds a weak pointer, so it ends with the client.
        let weak: Weak<Shared> = Arc::downgrade(&shared);
        let handle = tokio::spawn(async move {
            loop {
                tokio::time::sleep(REAP_INTERVAL).await;
                let Some(shared) = weak.upgrade() else { break };
                shared.pool.reap(Instant::now());
            }
        });
        *shared.reaper.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
        Ok(WireClient { shared, open_wait: options.connect_timeout })
    }

    /// Sets the most time that a query waits for a new connection when the source opened `max_concurrent`
    /// connections in the last second (8f.10). A source sets its `queue_wait`.
    #[must_use]
    pub fn with_open_wait(mut self, wait: Duration) -> WireClient {
        self.open_wait = wait;
        self
    }

    /// Takes a connection of the pool, or opens a new one after a slot of the rate. `wait` bounds the wait for
    /// the slot (`None`: no bound).
    async fn take(&self, wait: Option<Duration>) -> Result<WireConn, RedisError> {
        // The generation comes first: a change to `misconfigured` while the connection opens makes it old.
        let generation = self.shared.pool.generation();
        if let Some(conn) = self.shared.pool.take(Instant::now()) {
            return Ok(WireConn::new(conn, true, generation));
        }
        if !self.shared.rate.take(wait).await {
            return Err(busy());
        }
        Ok(WireConn::new(conn::open(&self.shared.settings).await?, false, generation))
    }

    /// The count of idle connections. The tests read it.
    #[cfg(test)]
    pub(crate) fn idle(&self) -> usize {
        self.shared.pool.len()
    }
}

impl RedisClient for WireClient {
    type Conn = WireConn;

    async fn acquire(&self) -> Result<WireConn, RedisError> {
        self.take(Some(self.open_wait)).await
    }

    async fn acquire_probe(&self) -> Result<WireConn, RedisError> {
        self.take(None).await
    }

    async fn run(
        &self,
        conn: &mut WireConn,
        commands: &[RedisCommand],
        caps: ReplyCaps,
    ) -> Result<Vec<Reply>, RedisError> {
        // The login has its own path. A second AUTH on a live connection would change the user.
        if commands.iter().any(|c| matches!(c, RedisCommand::Auth { .. })) {
            return Err(RedisError::decode("A pipeline holds the login command."));
        }
        let wire = encode_pipeline(commands)?;
        if conn.in_flight || conn.broken {
            return Err(RedisError::network("The connection is not clean."));
        }
        conn.in_flight = true;
        let mut retried = false;
        loop {
            match conn.conn.request(&wire, commands.len(), &caps).await {
                Ok(replies) => {
                    // Each reply came in full and no byte is left: the connection stays clean, also after an
                    // error reply (8f.8).
                    conn.in_flight = false;
                    return Ok(replies);
                }
                Err(failure) if !failure.sent && conn.reused && !retried => {
                    // The reused connection failed before the first byte. Close it, and start again once, after a
                    // slot of the rate of new connections.
                    retried = true;
                    if !self.shared.rate.take(Some(self.open_wait)).await {
                        conn.in_flight = false;
                        conn.broken = true;
                        return Err(busy());
                    }
                    match conn::open(&self.shared.settings).await {
                        Ok(fresh) => {
                            conn.conn = fresh;
                            conn.reused = false;
                        }
                        Err(e) => {
                            conn.in_flight = false;
                            conn.broken = true;
                            return Err(e);
                        }
                    }
                }
                Err(failure) => {
                    conn.in_flight = false;
                    conn.broken = true;
                    return Err(failure.error);
                }
            }
        }
    }

    fn release(&self, conn: WireConn) {
        if conn.is_clean() {
            self.shared.pool.put(conn.conn, conn.generation, Instant::now());
        }
    }

    /// Closes each idle connection and starts a new generation of the pool: a connection that a query holds now
    /// is closed at its release (8f.10).
    fn close_idle(&self) {
        self.shared.pool.clear();
    }
}
