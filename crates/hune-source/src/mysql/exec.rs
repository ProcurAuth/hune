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
//! `KILL QUERY` first on a short connection: a close of the socket alone does not stop a statement that sends
//! no row (8e.8). The drop of the whole future (the client left) is the job of [`InFlight`].

use std::sync::Arc;
use std::time::{Duration, Instant as StdInstant};

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use tokio::sync::Mutex;
use tokio::time::{Instant, timeout, timeout_at};

use crate::admission::Permits;
use crate::error::{ErrorCtx, SourceError, exec_seconds};
use crate::mysql::conn::{ConnError, ExecHead, Reply, RowPacket};
use crate::mysql::errors::{hune_error, map_conn, map_row_conn, map_server, unsupported_type};
use crate::mysql::fixed::Fixed;
use crate::mysql::frame::{Caps, Fault, MyFrameBuilder, classify};
use crate::mysql::session::{Connector, Session};
use crate::mysql::wire::{self, Column};
use crate::postgres::attrib;
use crate::types::{EffectiveLimits, LogComment, Uuid};

/// The wait after the effective `max_execution_time` before the client deadline (8e.8).
pub(crate) const DEADLINE_MARGIN: Duration = Duration::from_secs(5);
/// The time that `COM_STMT_CLOSE` and `ROLLBACK` have together (8e.6).
pub(crate) const CLEANUP_LIMIT: Duration = Duration::from_secs(2);
/// The room of one row packet above `max_result_bytes` (8e.7).
pub(crate) const ROW_ROOM: u64 = 1 << 20;

/// Sends `KILL QUERY` on a short connection, one at a time for each source (8e.8).
#[derive(Debug)]
pub(crate) struct Killer {
    connector: Connector,
    turn: Mutex<()>,
}

impl Killer {
    /// Makes the killer of a source.
    pub(crate) fn new(connector: Connector) -> Killer {
        Killer { connector, turn: Mutex::new(()) }
    }

    /// Sends `KILL QUERY <id>`. The wait for the turn and the kill share the time limit `connect_timeout`. A
    /// lost kill is not an error: the caller closes the connection anyway.
    pub(crate) async fn kill(&self, id: u32) {
        let limit = self.connector.connect_timeout();
        let _ = timeout(limit, async {
            let _turn = self.turn.lock().await;
            if let Ok(mut conn) = self.connector.login().await {
                let _ = conn.run_fixed(Fixed::KillQuery { id }).await;
                conn.quit().await;
            }
        })
        .await;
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
pub(crate) async fn run(session: &mut Session, run: &Run<'_>, killer: &Killer) -> Outcome {
    let ectx = ErrorCtx { source: run.source, query_id: run.query_id, limits: run.limits };
    let id = session.conn.connection_id();
    // Step 3.
    let started = StdInstant::now();
    let deadline = Instant::now() + Duration::from_secs(exec_seconds(run.limits)) + DEADLINE_MARGIN;
    match timeout_at(deadline, work(session, run, &ectx, started)).await {
        Ok(Ok((frame, cleaned))) => {
            Outcome { result: Ok(frame), keep: cleaned && session.is_open(), begin_fault: false }
        }
        Ok(Err(Fail::Clean(e))) => {
            let cleaned = timeout(CLEANUP_LIMIT, session.conn.run_fixed(Fixed::Rollback)).await;
            let keep = matches!(cleaned, Ok(Ok(Reply::Ok))) && session.is_open();
            Outcome { result: Err(e), keep, begin_fault: false }
        }
        Ok(Err(Fail::Ended(e))) => Outcome { result: Err(e), keep: false, begin_fault: false },
        Ok(Err(Fail::Begin(e))) => Outcome { result: Err(e), keep: false, begin_fault: true },
        Ok(Err(Fail::Stop(e))) => {
            killer.kill(id).await;
            Outcome { result: Err(e), keep: false, begin_fault: false }
        }
        Err(_) => {
            killer.kill(id).await;
            Outcome { result: Err(ectx.timeout()), keep: false, begin_fault: false }
        }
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
}

impl InFlight {
    pub(crate) fn new(session: Session, permits: Permits, killer: Arc<Killer>) -> InFlight {
        InFlight { session: Some(session), permits: Some(permits), killer }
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
        let id = session.conn.connection_id();
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    killer.kill(id).await;
                    drop(session);
                    drop(permits);
                });
            }
            Err(_) => drop((session, permits)),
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
