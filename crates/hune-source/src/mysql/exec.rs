// SPDX-License-Identifier: MIT OR Apache-2.0
//! The run of one query (8e.6, 8e.7, 8e.8) and the kill (8e.8).
//!
//! [`run`] does the steps 3 to 10 of 8e.6 on one session: the deadline, the time limit of the session,
//! `START TRANSACTION READ ONLY`, `COM_STMT_PREPARE` of the comment and the SQL, the check of the types
//! (7.67), `COM_STMT_EXECUTE`, the rows one at a time with the caps, then `COM_STMT_CLOSE` and `ROLLBACK`.
//!
//! What closes the session. The caller reuses a session in one case only: an ERR packet before the execute,
//! or a stop of Hune before the execute, with `COM_STMT_CLOSE` and `ROLLBACK` done within 2 s. A cap, the
//! deadline and a transport fault close the session. For a cap and the deadline, [`Killer::kill`] sends
//! `KILL QUERY` first on the kill connection of the source: a close of the socket alone does not stop a statement
//! that sends no row (8e.8). The drop of the whole future (the client left) is the job of [`InFlight`].
//!
//! A kill goes to the address of the query connection. A kill that the server does not confirm keeps the permits of
//! the query until the time limit of the session has passed, so the server never runs more statements of the source
//! than its admission allows.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant as StdInstant};

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use tokio::sync::{Mutex, Notify};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};

use crate::admission::Permits;
use crate::error::{ErrorCtx, SourceError, exec_seconds};
use crate::mysql::conn::{Conn, ConnError, ExecHead, Reply, RowPacket};
use crate::mysql::errors::{hune_error, map_conn, map_row_conn, map_server, unsupported_type};
use crate::mysql::fixed::Fixed;
use crate::mysql::frame::{Caps, Fault, MyFrameBuilder, classify};
use crate::mysql::session::{Connector, Session, read_identity};
use crate::mysql::wire::{self, Column};
use crate::postgres::attrib;
use crate::types::{EffectiveLimits, LogComment, Uuid};

/// The wait after the effective `max_execution_time` before the client deadline (8e.8).
pub(crate) const DEADLINE_MARGIN: Duration = Duration::from_secs(5);
/// The time that `COM_STMT_CLOSE` and `ROLLBACK` have together (8e.6).
pub(crate) const CLEANUP_LIMIT: Duration = Duration::from_secs(2);
/// The room of one row packet above `max_result_bytes` (8e.7).
pub(crate) const ROW_ROOM: u64 = 1 << 20;
/// The kill connection closes when it had no kill for this time (8e.8).
pub(crate) const KILL_IDLE: Duration = Duration::from_secs(60);
/// The time after the server limit at which an unconfirmed kill gives the permits back (8e.8).
pub(crate) const HOLD_MARGIN: Duration = Duration::from_secs(1);
/// The error of `KILL QUERY` for a connection that no longer exists: the statement ended, so the kill is done.
const ER_NO_SUCH_THREAD: u16 = 1094;

/// The kill connection of a source.
struct KillSession {
    conn: Conn,
    addr: Option<SocketAddr>,
    identity: Vec<u8>,
    used: Instant,
    /// True while a command is on the link. A command that a time limit stopped leaves it true: the link is then in
    /// an unknown state and the session is not used again.
    busy: bool,
}

/// Sends `KILL QUERY` on the kill connection of a source, one at a time (8e.8).
pub(crate) struct Killer {
    connector: Connector,
    kept: Mutex<Option<KillSession>>,
    pending: AtomicUsize,
    settled: Notify,
}

impl std::fmt::Debug for Killer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Killer").field("pending", &self.pending.load(Ordering::Acquire)).finish_non_exhaustive()
    }
}

/// The query connection that a kill stops: its connection id, its address and the identity of its server.
#[derive(Debug, Clone)]
pub(crate) struct KillTarget {
    /// The connection id of the handshake.
    pub id: u32,
    /// The address of the server at the TCP level.
    pub addr: Option<SocketAddr>,
    /// The product of the handshake.
    pub product: crate::mysql::version::Product,
    /// The identity of the server (`session::read_identity`).
    pub identity: Vec<u8>,
}

impl KillTarget {
    /// The target of the query on `session`.
    pub(crate) fn of(session: &Session) -> KillTarget {
        KillTarget {
            id: session.conn.connection_id(),
            addr: session.conn.peer(),
            product: session.product,
            identity: session.identity.clone(),
        }
    }
}

/// The end of the time limit of the session of a query (8e.8). It starts at step 3 and moves to the execute of step
/// 8, because the server limit counts from the start of the statement.
#[derive(Debug, Clone)]
pub(crate) struct EndMark(Arc<std::sync::Mutex<Instant>>);

impl EndMark {
    /// A mark for a query that starts now.
    pub(crate) fn new(limits: &EffectiveLimits) -> EndMark {
        EndMark(Arc::new(std::sync::Mutex::new(server_end(limits))))
    }

    /// Moves the mark: the statement starts now.
    fn restart(&self, limits: &EffectiveLimits) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = server_end(limits);
    }

    /// Gives the end.
    pub(crate) fn get(&self) -> Instant {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A kill on its way. The count of the kills on their way goes down at its drop.
pub(crate) struct KillTicket {
    killer: Arc<Killer>,
}

impl Drop for KillTicket {
    fn drop(&mut self) {
        if self.killer.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.killer.settled.notify_waiters();
        }
    }
}

impl Killer {
    /// Makes the killer of a source.
    pub(crate) fn new(connector: Connector) -> Killer {
        Killer { connector, kept: Mutex::new(None), pending: AtomicUsize::new(0), settled: Notify::new() }
    }

    /// Counts one kill on its way, before the kill starts.
    pub(crate) fn ticket(self: &Arc<Self>) -> KillTicket {
        self.pending.fetch_add(1, Ordering::AcqRel);
        KillTicket { killer: Arc::clone(self) }
    }

    /// Waits until no kill is on its way, for `within` at most. Gives true when none is left (14.13, step 5).
    pub(crate) async fn settle(&self, within: Duration) -> bool {
        let deadline = Instant::now() + within;
        loop {
            let notified = self.settled.notified();
            if self.pending.load(Ordering::Acquire) == 0 {
                return true;
            }
            if timeout_at(deadline, notified).await.is_err() {
                return self.pending.load(Ordering::Acquire) == 0;
            }
        }
    }

    /// Sends `KILL QUERY <id>` to `addr`, the address of the query connection, on a session whose server has the
    /// identity of the query connection. The wait for the turn and the kill share the time limit `connect_timeout`.
    /// Gives true when that server confirmed the kill: an OK packet, or the error 1094 because the statement already
    /// ended. After the kill, a task closes the kill connection when it had no kill for 60 s.
    pub(crate) async fn kill(self: &Arc<Self>, target: &KillTarget) -> bool {
        let limit = self.connector.connect_timeout();
        let done = timeout(limit, self.kill_now(target)).await.unwrap_or(false);
        let me = Arc::downgrade(self);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                tokio::time::sleep(KILL_IDLE + HOLD_MARGIN).await;
                let Some(killer) = me.upgrade() else { return };
                if let Ok(mut kept) = killer.kept.try_lock()
                    && kept.as_ref().is_some_and(|k| k.used.elapsed() >= KILL_IDLE)
                {
                    *kept = None;
                }
            });
        }
        done
    }

    async fn kill_now(&self, target: &KillTarget) -> bool {
        let mut kept = self.kept.lock().await;
        let id = target.id;
        // The kept session first, then new sessions. Behind one address, a balancer can send a new connection to
        // another server: a session whose identity differs is closed, and the next one is tried.
        for _ in 0..4 {
            let usable = kept.as_ref().is_some_and(|k| {
                k.addr == target.addr
                    && k.identity == target.identity
                    && !k.busy
                    && !k.conn.is_broken()
                    && k.used.elapsed() < KILL_IDLE
            });
            if !usable {
                *kept = None;
                let opened = match target.addr {
                    Some(a) => self.connector.login_at(a).await,
                    None => self.connector.login().await,
                };
                let Ok(mut conn) = opened else { return false };
                let Ok(identity) = read_identity(&mut conn, target.product).await else { return false };
                if identity != target.identity {
                    continue;
                }
                *kept = Some(KillSession { conn, addr: target.addr, identity, used: Instant::now(), busy: false });
            }
            let Some(k) = kept.as_mut() else { return false };
            k.used = Instant::now();
            k.busy = true;
            let r = k.conn.run_fixed(Fixed::KillQuery { id }).await;
            k.busy = false;
            match r {
                Ok(_) => return true,
                Err(ConnError::Server(e)) => return e.code == ER_NO_SUCH_THREAD,
                Err(_) => *kept = None,
            }
        }
        false
    }
}

/// The parameters of one query.
pub(crate) struct Run<'a> {
    /// The id of the source, for the errors.
    pub source: &'a SourceId,
    /// The final SQL, without the attribution comment.
    pub sql: &'a str,
    /// The effective limits.
    pub limits: &'a EffectiveLimits,
    /// The query id.
    pub query_id: Uuid,
    /// The members of the attribution comment.
    pub log_comment: &'a LogComment,
}

/// The end of one run.
pub(crate) struct Outcome {
    /// The frame, or the error of 8e.9.
    pub result: Result<Frame, SourceError>,
    /// The end of the time limit of the session when a kill was not confirmed: the caller keeps the permits until
    /// then (8e.8).
    pub hold_until: Option<Instant>,
    /// True when the session is clean and can go back to the pool.
    pub keep: bool,
    /// True when the first statement failed by a transport fault: a reused session that gives this can be
    /// replaced by a new one, one time (8e.6, step 4).
    pub begin_fault: bool,
}

/// Why the work of a query stopped.
enum Fail {
    /// An ERR packet before the execute, or a stop of Hune before it. The session can be cleaned and reused.
    Clean(SourceError),
    /// An ERR packet after the execute: the statement ended. The session is closed.
    Ended(SourceError),
    /// A cap, a value that does not decode, or a transport fault. The statement can still run: kill and close.
    Stop(SourceError),
    /// The first statement failed by a transport fault.
    Begin(SourceError),
}

/// Tells if two column definitions describe the same type (8e.6, step 9).
fn same_type(a: &Column, b: &Column) -> bool {
    let binary = |c: &Column| c.charset == wire::CHARSET_BINARY;
    let mask = wire::colflag::UNSIGNED | wire::colflag::ENUM | wire::colflag::SET;
    a.type_code == b.type_code && binary(a) == binary(b) && (a.flags & mask) == (b.flags & mask)
}

fn row_fault(f: Fault, ectx: &ErrorCtx<'_>) -> SourceError {
    match f {
        Fault::Rows => ectx.rows(),
        Fault::Bytes => ectx.bytes(),
        Fault::BadResponse(m) => ectx.bad_response(m),
    }
}

/// The steps 4 to 10 of 8e.6.
/// Gives the frame and true when the cleanup of step 10 passed.
async fn work(
    session: &mut Session,
    run: &Run<'_>,
    ectx: &ErrorCtx<'_>,
    started: StdInstant,
    mark: &EndMark,
) -> Result<(Frame, bool), Fail> {
    let conn = &mut session.conn;
    // Step 4: the time limit of the session. A transport fault here can be retried on a new session.
    let limit = Fixed::TimeLimit { product: session.product, seconds: exec_seconds(run.limits) };
    match conn.run_fixed(limit).await {
        Ok(Reply::Ok) => {}
        Ok(Reply::Rows(_)) => return Err(Fail::Stop(ectx.bad_response("The time limit statement gave rows."))),
        Err(ConnError::Server(e)) => return Err(Fail::Clean(map_server(ectx, &e))),
        Err(e @ ConnError::Lost(_)) => return Err(Fail::Begin(map_conn(ectx, &e))),
        Err(e) => return Err(Fail::Stop(map_conn(ectx, &e))),
    }
    // Step 5.
    match conn.run_fixed(Fixed::StartReadOnly).await {
        Ok(Reply::Ok) => {}
        Ok(Reply::Rows(_)) => return Err(Fail::Stop(ectx.bad_response("START TRANSACTION gave rows."))),
        Err(ConnError::Server(e)) => return Err(Fail::Clean(map_server(ectx, &e))),
        Err(e) => return Err(Fail::Stop(map_conn(ectx, &e))),
    }
    // Step 6.
    let text = attrib::commented_sql(run.log_comment, &run.query_id, run.sql);
    let prepared = match conn.prepare(&text).await {
        Ok(p) => p,
        Err(ConnError::Server(e)) => return Err(Fail::Clean(map_server(ectx, &e))),
        // The statement does not run: the connection closes with no kill.
        Err(e @ ConnError::TooManyColumns) => return Err(Fail::Ended(map_conn(ectx, &e))),
        Err(e) => return Err(Fail::Stop(map_conn(ectx, &e))),
    };
    // Step 7.
    let checked = if prepared.params != 0 {
        Err(hune_error(ectx, "The statement has parameters, and the source sends none."))
    } else if prepared.columns.is_empty() {
        Err(hune_error(ectx, "The statement gives no column."))
    } else {
        classify(&prepared.columns).map_err(|u| unsupported_type(ectx, &u))
    };
    let types = match checked {
        Ok(t) => t,
        Err(e) => {
            let _ = conn.close_statement(prepared.id).await;
            return Err(Fail::Clean(e));
        }
    };
    let caps = Caps { max_rows: run.limits.max_result_rows, max_bytes: run.limits.max_result_bytes };
    let mut builder = MyFrameBuilder::new(types, caps).map_err(|f| Fail::Stop(row_fault(f, ectx)))?;
    // Step 8.
    mark.restart(run.limits);
    let columns = match conn.execute(&prepared).await {
        Ok(ExecHead::Columns(c)) => c,
        Ok(ExecHead::NoResult) => return Err(Fail::Ended(hune_error(ectx, "The statement gives no column."))),
        Err(ConnError::Server(e)) => return Err(Fail::Ended(map_server(ectx, &e))),
        Err(e) => return Err(Fail::Stop(map_conn(ectx, &e))),
    };
    if columns.len() != prepared.columns.len() || columns.iter().zip(&prepared.columns).any(|(a, b)| !same_type(a, b)) {
        return Err(Fail::Stop(ectx.bad_response("The columns of the result differ from the columns of the prepare.")));
    }
    // Step 9.
    let cap = usize::try_from(run.limits.max_result_bytes.saturating_add(ROW_ROOM)).unwrap_or(usize::MAX);
    let mut seen = 0u32;
    loop {
        match conn.next_row(cap).await {
            Ok(RowPacket::Row(p)) => {
                let values = wire::parse_binary_row(&p, &columns)
                    .map_err(|_| Fail::Stop(ectx.bad_response("A row of the server does not decode.")))?;
                builder.push_row(&values).map_err(|f| Fail::Stop(row_fault(f, ectx)))?;
                seen = seen.wrapping_add(1);
                // Give the runtime a turn now and then, so the deadline and a client that left act on a long result.
                if seen.is_multiple_of(4096) {
                    tokio::task::yield_now().await;
                }
            }
            Ok(RowPacket::End(_)) => break,
            Err(ConnError::Server(e)) => return Err(Fail::Ended(map_server(ectx, &e))),
            Err(e) => return Err(Fail::Stop(map_row_conn(ectx, &e))),
        }
    }
    // Step 10: the statement and the transaction, within 2 s together.
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let frame = builder.finish(run.query_id.to_string(), elapsed_ms);
    let cleaned = timeout(CLEANUP_LIMIT, async {
        conn.close_statement(prepared.id).await.is_ok()
            && matches!(conn.run_fixed(Fixed::Rollback).await, Ok(Reply::Ok))
    })
    .await;
    // The frame is complete in each case. A failed cleanup only keeps the session out of the pool.
    Ok((frame, cleaned == Ok(true)))
}

/// Runs the steps 3 to 10 of 8e.6 on `session`. At the deadline and at a cap or a transport fault it sends
/// `KILL QUERY` first, and the caller closes the session. The future is safe to drop: [`InFlight`] kills and
/// closes then.
/// The end of the time limit of the session of a query that starts now: the server stops the statement by then
/// (8e.8).
pub(crate) fn server_end(limits: &EffectiveLimits) -> Instant {
    Instant::now() + Duration::from_secs(exec_seconds(limits)) + HOLD_MARGIN
}

pub(crate) async fn run(session: &mut Session, run: &Run<'_>, killer: &Arc<Killer>, mark: &EndMark) -> Outcome {
    let ectx = ErrorCtx { source: run.source, query_id: run.query_id, limits: run.limits };
    let target = KillTarget::of(session);
    // Step 3.
    let started = StdInstant::now();
    let deadline = Instant::now() + Duration::from_secs(exec_seconds(run.limits)) + DEADLINE_MARGIN;
    let kill = || async {
        let _ticket = killer.ticket();
        if killer.kill(&target).await { None } else { Some(mark.get()) }
    };
    let done = |result, keep, begin_fault| Outcome { result, keep, begin_fault, hold_until: None };
    match timeout_at(deadline, work(session, run, &ectx, started, mark)).await {
        Ok(Ok((frame, cleaned))) => done(Ok(frame), cleaned && session.is_open(), false),
        Ok(Err(Fail::Clean(e))) => {
            let cleaned = timeout(CLEANUP_LIMIT, session.conn.run_fixed(Fixed::Rollback)).await;
            let keep = matches!(cleaned, Ok(Ok(Reply::Ok))) && session.is_open();
            done(Err(e), keep, false)
        }
        Ok(Err(Fail::Ended(e))) => done(Err(e), false, false),
        Ok(Err(Fail::Begin(e))) => done(Err(e), false, true),
        Ok(Err(Fail::Stop(e))) => {
            let hold_until = kill().await;
            Outcome { result: Err(e), keep: false, begin_fault: false, hold_until }
        }
        Err(_) => {
            // At the deadline the time limit of the session has passed: the permits need no hold.
            let _ = kill().await;
            done(Err(ectx.timeout()), false, false)
        }
    }
}

/// Keeps the permits of a query whose kill the server did not confirm until `until`, in a task (8e.8).
pub(crate) fn hold_permits(permits: Permits, until: Instant) {
    if until <= Instant::now() {
        return;
    }
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn(async move {
                sleep_until(until).await;
                drop(permits);
            });
        }
        Err(_) => drop(permits),
    }
}

/// The session and the permits of a query in flight. The drop of the guard, while it is armed, means that
/// the caller left (8e.8): a task sends `KILL QUERY`, closes the session and gives the permits back. The
/// permits stay in the task until the session is closed, so the source never holds more connections than
/// its admission allows.
pub(crate) struct InFlight {
    session: Option<Session>,
    permits: Option<Permits>,
    killer: Arc<Killer>,
    end: EndMark,
}

impl InFlight {
    /// Arms the guard. `end` gives the end of the time limit of the session.
    pub(crate) fn new(session: Session, permits: Permits, killer: Arc<Killer>, end: EndMark) -> InFlight {
        InFlight { session: Some(session), permits: Some(permits), killer, end }
    }

    /// Gives the session for the run.
    ///
    /// # Panics
    ///
    /// The guard was finished before. The code never does this.
    pub(crate) fn session_mut(&mut self) -> &mut Session {
        self.session.as_mut().expect("the guard holds its session until it is finished")
    }

    /// Disarms the guard and gives the session and the permits back to the caller.
    pub(crate) fn finish(mut self) -> (Session, Permits) {
        let session = self.session.take().expect("the guard holds its session until it is finished");
        let permits = self.permits.take().expect("the guard holds its permits until it is finished");
        (session, permits)
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let (Some(session), permits) = (self.session.take(), self.permits.take()) else { return };
        let killer = Arc::clone(&self.killer);
        let target = KillTarget::of(&session);
        let end = self.end.get();
        // The ticket counts the kill before the task starts, so the stop of 14.13 waits for it.
        let ticket = killer.ticket();
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    let confirmed = killer.kill(&target).await;
                    drop(ticket);
                    drop(session);
                    if !confirmed {
                        sleep_until(end).await;
                    }
                    drop(permits);
                });
            }
            Err(_) => drop((session, permits, ticket)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constants_are_the_values_of_8e6_to_8e8() {
        assert_eq!(DEADLINE_MARGIN, Duration::from_secs(5));
        assert_eq!(CLEANUP_LIMIT, Duration::from_secs(2));
        assert_eq!(ROW_ROOM, 1 << 20);
    }

    #[test]
    fn the_type_check_of_step_9_reads_the_code_the_charset_and_the_flags() {
        let c = |t: u8, cs: u16, f: u16| Column {
            name: "x".to_owned(),
            charset: cs,
            length: 1,
            type_code: t,
            flags: f,
            decimals: 0,
        };
        assert!(same_type(&c(3, 63, 0), &c(3, 63, wire::colflag::NOT_NULL)));
        assert!(!same_type(&c(3, 63, 0), &c(8, 63, 0)));
        assert!(!same_type(&c(253, 45, 0), &c(253, 63, 0)));
        assert!(!same_type(&c(3, 63, 0), &c(3, 63, wire::colflag::UNSIGNED)));
        assert!(same_type(&c(253, 45, 0), &c(253, 224, 0)));
    }
}
