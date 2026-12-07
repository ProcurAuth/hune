// SPDX-License-Identifier: MIT OR Apache-2.0
//! The connections of the state file (design 4.3): one writer behind a mutex, a fixed set of reader connections, the
//! async gate of the writer, and the watchdog thread that bounds each statement.
//!
//! SQLite is blocking, so each operation runs in `spawn_blocking`. The writer connection serves the transactions of
//! the leader and the writes of the routes. Both take the gate first (an async mutex), so a write of a route never
//! runs inside a transaction of the leader. A reader connection serves one read at a time, with a snapshot (WAL).
//!
//! # The bound of a statement
//!
//! Each operation registers the interrupt handle of its connection with the watchdog and a deadline. The watchdog
//! thread calls `InterruptHandle::interrupt` when the deadline passes, and the statement fails with
//! `SQLITE_INTERRUPT`. The operation removes its entry before it gives the connection back, so a late interrupt never
//! reaches the next operation. No hook and no `unsafe` code is needed.

use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use rusqlite::{Connection, InterruptHandle};
use tokio::sync::Semaphore;

use super::error::Fail;
use super::lock::LockFile;

/// The number of reader connections: a constant, not a key (design 4.3).
pub const READERS: usize = 2;

/// The bound of one statement of a route and of the leader: a longer statement is interrupted (`57014`).
pub const STATEMENT_TIMEOUT: Duration = Duration::from_secs(10);

/// The bound of one statement of the maintenance after a retention tick (the checkpoint and the vacuum).
pub const MAINTENANCE_TIMEOUT: Duration = Duration::from_secs(60);

/// The most pages that one `incremental_vacuum` frees at a retention tick.
pub const VACUUM_PAGES: u32 = 4096;

/// Locks a mutex and ignores a poison: a panic in a blocking task leaves the connection in a state that the next
/// operation resets (a rollback), never a state that the mutex protects.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ------------------------------------------------------------------ the watchdog

struct Entry {
    id: u64,
    deadline: Instant,
    handle: Arc<InterruptHandle>,
}

struct WatchState {
    entries: Vec<Entry>,
    next_id: u64,
    stop: bool,
}

/// The thread that interrupts the statements that run too long.
pub(super) struct Watchdog {
    state: Mutex<WatchState>,
    wake: Condvar,
}

impl Watchdog {
    /// Starts the thread.
    pub(super) fn start() -> std::io::Result<Arc<Watchdog>> {
        let wd = Arc::new(Watchdog {
            state: Mutex::new(WatchState { entries: Vec::new(), next_id: 1, stop: false }),
            wake: Condvar::new(),
        });
        let thread = wd.clone();
        std::thread::Builder::new().name("hune-sqlite-watchdog".to_owned()).spawn(move || thread.run())?;
        Ok(wd)
    }

    fn run(&self) {
        let mut st = lock(&self.state);
        loop {
            if st.stop {
                return;
            }
            let now = Instant::now();
            let mut next: Option<Instant> = None;
            for e in &mut st.entries {
                if e.deadline <= now {
                    // The call is under the lock of the state: the owner of the entry cannot remove it before the
                    // call ends, so the interrupt never reaches another operation of the connection.
                    e.handle.interrupt();
                    // Interrupt again after a second, if the statement still runs.
                    e.deadline = now + Duration::from_secs(1);
                }
                next = Some(next.map_or(e.deadline, |n| n.min(e.deadline)));
            }
            st = match next {
                None => self.wake.wait(st).unwrap_or_else(std::sync::PoisonError::into_inner),
                Some(at) => {
                    self.wake
                        .wait_timeout(st, at.saturating_duration_since(Instant::now()))
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .0
                }
            };
        }
    }

    /// Stops the thread.
    pub(super) fn stop(&self) {
        lock(&self.state).stop = true;
        self.wake.notify_all();
    }

    /// Registers a statement bound for the connection of `handle`. The bound ends when the guard drops.
    pub(super) fn arm(self: &Arc<Self>, handle: &Arc<InterruptHandle>, limit: Duration) -> Guard {
        let id = {
            let mut st = lock(&self.state);
            let id = st.next_id;
            st.next_id += 1;
            st.entries.push(Entry { id, deadline: Instant::now() + limit, handle: handle.clone() });
            id
        };
        self.wake.notify_all();
        Guard { wd: self.clone(), id, limit }
    }
}

/// The bound of one operation. The drop removes the entry of the watchdog.
pub(super) struct Guard {
    wd: Arc<Watchdog>,
    id: u64,
    limit: Duration,
}

impl Guard {
    /// Starts the bound again: a loop of statements has one bound for each statement.
    pub(super) fn rearm(&self) {
        let mut st = lock(&self.wd.state);
        if let Some(e) = st.entries.iter_mut().find(|e| e.id == self.id) {
            e.deadline = Instant::now() + self.limit;
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut st = lock(&self.wd.state);
        st.entries.retain(|e| e.id != self.id);
    }
}

/// A connection with its statement bound: an operation reads the connection through `Deref`.
pub(super) struct Ctx<'a> {
    conn: &'a Connection,
    guard: &'a Guard,
}

impl Deref for Ctx<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Ctx<'_> {
    /// Starts the bound of the statement again.
    pub(super) fn rearm(&self) {
        self.guard.rearm();
    }
}

// ------------------------------------------------------------------ the connections

/// The writer connection and the state of the transaction that it runs.
pub(super) struct Writer {
    conn: Connection,
    handle: Arc<InterruptHandle>,
    /// The number of the open transaction of the leader, or 0.
    tx: u64,
    next_tx: u64,
}

struct Reader {
    conn: Mutex<Connection>,
    handle: Arc<InterruptHandle>,
}

/// The shared part of an open state file. The drop of the last [`super::SqliteState`] closes the connections, then
/// releases the lock file (the field order is the drop order).
pub(super) struct Inner {
    pub(super) path: PathBuf,
    /// The configuration key that names the file in the texts of the errors.
    pub(super) key: &'static str,
    writer: Mutex<Writer>,
    /// The gate of the writer. A transaction of the leader holds it from `begin` to the end. A write of a route holds
    /// it for its own transaction.
    pub(super) gate: Arc<tokio::sync::Mutex<()>>,
    readers: Vec<Reader>,
    permits: Arc<Semaphore>,
    pub(super) wd: Arc<Watchdog>,
    pub(super) session_taken: AtomicBool,
    timeout_ms: AtomicU64,
    /// The device and the inode of the database file at the open.
    pub(super) identity: (u64, u64),
    pub(super) lock: LockFile,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteState").field("path", &self.path).finish_non_exhaustive()
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.wd.stop();
    }
}

impl Inner {
    pub(super) fn new(
        path: PathBuf,
        key: &'static str,
        writer: Connection,
        readers: Vec<Connection>,
        wd: Arc<Watchdog>,
        identity: (u64, u64),
        lock: LockFile,
    ) -> Inner {
        let handle = Arc::new(writer.get_interrupt_handle());
        let readers: Vec<Reader> = readers
            .into_iter()
            .map(|conn| Reader { handle: Arc::new(conn.get_interrupt_handle()), conn: Mutex::new(conn) })
            .collect();
        Inner {
            path,
            key,
            permits: Arc::new(Semaphore::new(readers.len())),
            writer: Mutex::new(Writer { conn: writer, handle, tx: 0, next_tx: 1 }),
            gate: Arc::new(tokio::sync::Mutex::new(())),
            readers,
            wd,
            session_taken: AtomicBool::new(false),
            timeout_ms: AtomicU64::new(u64::try_from(STATEMENT_TIMEOUT.as_millis()).unwrap_or(u64::MAX)),
            identity,
            lock,
        }
    }

    /// The bound of one statement of a route or of the leader.
    pub(super) fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.load(Ordering::Relaxed))
    }

    /// Sets the bound of the statements (the tests make it short).
    pub(super) fn set_timeout(&self, d: Duration) {
        self.timeout_ms.store(u64::try_from(d.as_millis()).unwrap_or(u64::MAX).max(1), Ordering::Relaxed);
    }

    /// Runs `f` on the writer, outside a transaction of the leader. The caller holds the gate.
    pub(super) fn run_writer<T>(
        &self,
        limit: Duration,
        f: impl FnOnce(&Ctx<'_>) -> Result<T, Fail>,
    ) -> Result<T, Fail> {
        let mut w = lock(&self.writer);
        if w.tx != 0 || !w.conn.is_autocommit() {
            // Nobody has the gate with a transaction open, so this is a left-over: the rollback is the clean state.
            drop(w.conn.execute_batch("ROLLBACK"));
            w.tx = 0;
        }
        let guard = self.wd.arm(&w.handle, limit);
        let ctx = Ctx { conn: &w.conn, guard: &guard };
        f(&ctx)
    }

    /// Starts the transaction of the leader on the writer with `BEGIN IMMEDIATE`. It gives the number of the
    /// transaction. The caller holds the gate.
    pub(super) fn begin(&self) -> Result<u64, Fail> {
        let mut w = lock(&self.writer);
        if w.tx != 0 || !w.conn.is_autocommit() {
            drop(w.conn.execute_batch("ROLLBACK"));
            w.tx = 0;
        }
        let guard = self.wd.arm(&w.handle, self.timeout());
        w.conn.execute_batch("BEGIN IMMEDIATE")?;
        drop(guard);
        let id = w.next_tx;
        w.next_tx += 1;
        w.tx = id;
        Ok(id)
    }

    /// Runs `f` inside the transaction number `id`. The call fails when that transaction ended: a drop, a commit, or
    /// a rollback by SQLite (a statement that the bound interrupted rolls the transaction back).
    pub(super) fn run_tx<T>(&self, id: u64, f: impl FnOnce(&Ctx<'_>) -> Result<T, Fail>) -> Result<T, Fail> {
        let mut w = lock(&self.writer);
        if w.tx != id || w.conn.is_autocommit() {
            if w.tx == id {
                w.tx = 0;
            }
            return Err(Fail::Ended);
        }
        let guard = self.wd.arm(&w.handle, self.timeout());
        let ctx = Ctx { conn: &w.conn, guard: &guard };
        let result = f(&ctx);
        drop(guard);
        if w.conn.is_autocommit() {
            // SQLite rolled the transaction back (an interrupted write does it): the transaction is over.
            w.tx = 0;
        }
        result
    }

    /// Commits the transaction number `id`. An error leaves no open transaction: it rolls back.
    pub(super) fn commit(&self, id: u64) -> Result<(), Fail> {
        let mut w = lock(&self.writer);
        if w.tx != id || w.conn.is_autocommit() {
            if w.tx == id {
                w.tx = 0;
            }
            return Err(Fail::Ended);
        }
        let guard = self.wd.arm(&w.handle, self.timeout());
        let result = w.conn.execute_batch("COMMIT");
        drop(guard);
        if result.is_err() {
            drop(w.conn.execute_batch("ROLLBACK"));
        }
        w.tx = 0;
        result.map_err(Fail::Db)
    }

    /// Rolls back the transaction number `id` if it is still open. The drop of a transaction calls it.
    pub(super) fn rollback(&self, id: u64) {
        let mut w = lock(&self.writer);
        if w.tx == id {
            drop(w.conn.execute_batch("ROLLBACK"));
            w.tx = 0;
        }
    }

    /// Runs `f` on a reader connection, inside one read transaction: all the reads of `f` see one snapshot.
    pub(super) fn run_reader<T>(&self, f: impl FnOnce(&Ctx<'_>) -> Result<T, Fail>) -> Result<T, Fail> {
        // One reader is free for each permit. A cancelled call can leave its reader busy for a moment: the wait on
        // the first reader is the fallback.
        let mut chosen = None;
        for r in &self.readers {
            match r.conn.try_lock() {
                Ok(g) => {
                    chosen = Some((g, &r.handle));
                    break;
                }
                Err(TryLockError::Poisoned(p)) => {
                    chosen = Some((p.into_inner(), &r.handle));
                    break;
                }
                Err(TryLockError::WouldBlock) => {}
            }
        }
        let (conn, handle) = match chosen {
            Some(c) => c,
            None => (lock(&self.readers[0].conn), &self.readers[0].handle),
        };
        let guard = self.wd.arm(handle, self.timeout());
        let ctx = Ctx { conn: &conn, guard: &guard };
        // A left-over transaction of a call that failed before its rollback: the next read starts clean.
        if !conn.is_autocommit() {
            drop(conn.execute_batch("ROLLBACK"));
        }
        conn.execute_batch("BEGIN")?;
        let result = f(&ctx);
        drop(conn.execute_batch("ROLLBACK"));
        drop(guard);
        result
    }

    /// Takes a permit of the readers, for a blocking read.
    pub(super) async fn reader_permit(&self) -> tokio::sync::OwnedSemaphorePermit {
        // The semaphore lives as long as the state and is never closed.
        self.permits.clone().acquire_owned().await.unwrap_or_else(|_| unreachable!("the semaphore is never closed"))
    }

    /// Checks that the lock file and the database file are still the files that the open used.
    pub(super) fn check_files(&self) -> Result<(), String> {
        self.lock.still_held()?;
        let now =
            rustix::fs::stat(&self.path).map_err(|e| format!("the state file {} is gone: {e}", self.path.display()))?;
        if (now.st_dev, now.st_ino) != self.identity {
            return Err(format!("the state file {} is not the file that this process opened", self.path.display()));
        }
        Ok(())
    }
}
