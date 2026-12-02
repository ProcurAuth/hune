// SPDX-License-Identifier: MIT OR Apache-2.0
//! The dispatcher of 26.13 and the test send of 28.10.
//!
//! Each `DISPATCH_TICK`, on the leader, one tick:
//!
//! 1. takes the result of each send that ended since the last tick: a send that ended the leadership ends it;
//! 2. runs the repeat timer (25.12, 26.13 rule 8) in one transaction;
//! 3. reads at most `DISPATCH_BATCH` rows that are due, one for each pair (rules 1 and 2);
//! 4. for each row with no attempt, runs the first transaction of rule 3: the checks at render, then the text of 28.3
//!    with the start of attempt 1. For a row in retry, the first transaction starts the next attempt with the frozen
//!    text (rule 4). At most `SEND_CONCURRENCY` sends run at one time, and a pair has one send at one time;
//! 5. starts each send in [`Sends`]. The send runs the second transaction of rules 6 to 8 after the answer.
//!
//! The first transaction commits before the send, so a deposed leader cannot send (26.10 rule 8). A crash between the
//! two transactions leaves a `pending` row with one attempt more: the next leader sends it again (26.14).

use super::channels::{Attempt, Channels, Client, Outgoing};
use super::write::{Fail, Step, is_data};
use super::{DISPATCH_BATCH, Lost, LostReason, SessionQueue, Shared, WRITE_RETRY, new_row_id};
use crate::config::{AlertingEnabled, LogLevel};
use hune_core::alert::Level;
use hune_core::alert::message::{AlertFacts, ChannelType, Keys, RowFacts, message_text, test_text};
use hune_core::alert::state::{
    NOTIFY_MAX_ATTEMPTS, OutboxRow, Render, RenderInput, RowId, RowStatus, SendResult, Write, finish_attempt_with,
    render, repeat_rows, retry_attempt,
};
use hune_core::alert::{ExpressionBody, read_stored_alert};
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use hune_store::postgres::alert_state::{DueRow, StateError, id_text};
use hune_store::{CatalogEntry, DocKey, Store, Uid};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::task::JoinSet;

/// `SEND_CONCURRENCY`: the most sends at one time (26.2).
pub const SEND_CONCURRENCY: usize = 8;
/// `TEST_MIN_SPACING`: the least time between two accepted tests of one channel on one pod (26.2, 28.10 rule 8).
#[allow(dead_code)]
pub const TEST_MIN_SPACING: Duration = Duration::from_secs(10);
/// The versions of a deleted alert that the render reads for its title (28.3 rule 16).
const TITLE_VERSIONS: u32 = 20;

/// The sends in flight of one leadership. The drop of the value stops each send (26.10 rule 13).
#[derive(Default)]
pub struct Sends {
    set: JoinSet<Result<(), Lost>>,
    rows: HashMap<tokio::task::Id, RowId>,
}

impl Sends {
    /// The rows with a send in flight.
    fn busy(&self) -> HashSet<RowId> {
        self.rows.values().copied().collect()
    }

    /// Takes the result of each send that ended. A send that ended the leadership gives its end.
    fn collect(&mut self) -> Result<(), Lost> {
        while let Some(done) = self.set.try_join_next_with_id() {
            let (id, result) = match done {
                Ok((id, r)) => (id, r),
                // A send that panicked ended with no second transaction: its row stays `pending` with its attempt.
                Err(e) => (e.id(), Ok(())),
            };
            self.rows.remove(&id);
            result?;
        }
        Ok(())
    }

    fn start(&mut self, row: RowId, send: impl Future<Output = Result<(), Lost>> + Send + 'static) {
        let handle = self.set.spawn(send);
        self.rows.insert(handle.id(), row);
    }
}

/// The dispatcher of 26.13 with the clients of the channels of the configuration.
pub struct Dispatcher {
    channels: Channels,
}

impl Dispatcher {
    /// Makes the clients of the channels (28.2).
    pub fn new(keys: &AlertingEnabled) -> Result<Dispatcher, String> {
        Ok(Dispatcher { channels: Channels::new(keys)? })
    }
}

impl super::Dispatch for Dispatcher {
    fn tick<'a>(
        &'a self,
        shared: &'a Arc<Shared>,
        queue: &'a Arc<SessionQueue>,
        sends: &'a mut Sends,
    ) -> super::DispatchTick<'a> {
        Box::pin(self.run_tick(shared, queue, sends))
    }
}

/// Runs one transaction: `attempt` repeats `WRITE_RETRY` times after an error that leaves the session usable. An
/// error that ends the session, a failed fence and an error at `COMMIT` end the leadership (26.10 rules 10 and 11,
/// 26.12 rules 1 and 2). An error of the class `22` or `23` is `Fail::Data`: the leadership stays.
async fn transact<T, F, Fut>(mut attempt: F) -> Result<T, Fail>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, Step>>,
{
    let mut repeats = 0;
    loop {
        match attempt().await {
            Ok(v) => return Ok(v),
            Err(Step::Commit(e)) => return Err(Fail::Lost(Lost::of(LostReason::WriteFailed, &e))),
            Err(Step::Statement(e)) if e.ends_session() => {
                return Err(Fail::Lost(Lost::of(LostReason::SessionLost, &e)));
            }
            Err(Step::Statement(e)) if is_data(&e) => return Err(Fail::Data(e)),
            Err(Step::Statement(_)) if repeats < WRITE_RETRY => repeats += 1,
            Err(Step::Statement(e)) => return Err(Fail::Lost(Lost::of(LostReason::WriteFailed, &e))),
        }
    }
}

/// A transaction that failed with an error of the class `22` or `23`: the metric of 26.20 counts it, and the
/// leadership stays.
fn data_failure(shared: &Shared, e: &StateError) {
    shared.state.metrics.alert.state_write_failures.inc();
    shared.state.logger.event(LogLevel::Warn, "alert.dispatch.failed").opt_str("sqlstate", e.sqlstate()).emit();
}

/// The alert of a row at the render (28.3 rule 16): the current document, or the newest version that holds a valid
/// document for a deleted alert or for a stored alert that fails a class S check.
struct AlertView {
    title: Option<String>,
    folder: Option<String>,
    unit: String,
    levels: Vec<Level>,
}

impl AlertView {
    fn of(alert: &hune_core::alert::Alert, folder: Option<String>) -> AlertView {
        let levels = match alert.condition_expression().map(|e| &e.body) {
            Some(ExpressionBody::Threshold { steps, .. }) => steps.clone(),
            _ => Vec::new(),
        };
        AlertView { title: Some(alert.title.clone()), folder, unit: alert.unit.clone(), levels }
    }
}

async fn alert_view(shared: &Shared, uid: &str) -> AlertView {
    let mut folder: Option<String> = None;
    let Ok(id) = Uid::parse(uid) else {
        return AlertView { title: None, folder, unit: String::new(), levels: Vec::new() };
    };
    if let Some(entry) = shared.catalog.alert(&id) {
        match &*entry {
            CatalogEntry::Valid { current, doc } => {
                return AlertView::of(doc.alert(), Some(current.folder.to_string()));
            }
            CatalogEntry::Invalid { folder: f, .. } => folder = Some(f.to_string()),
        }
    }
    let key = DocKey::alert(id.clone());
    if let Some(store) = shared.stores.primary()
        && let Ok(metas) = store.history(&key, None, TITLE_VERSIONS).await
    {
        if folder.is_none() {
            folder = metas.iter().max_by_key(|m| m.version).map(|m| m.folder.to_string());
        }
        let mut metas = metas;
        metas.sort_by_key(|m| std::cmp::Reverse(m.version));
        for meta in metas.iter().filter(|m| m.etag.is_some()) {
            if let Ok(version) = store.version(&key, meta.version).await
                && let Some(bytes) = version.bytes
                && let Ok(stored) = read_stored_alert(&bytes, Some(&id))
            {
                return AlertView::of(stored.alert.alert(), folder);
            }
        }
    }
    AlertView { title: None, folder, unit: String::new(), levels: Vec::new() }
}

/// The result of the first transaction of a row.
enum First {
    /// The row is not `pending` with 0 attempts any more, or no slot is free for its send: nothing changed.
    Skip,
    /// A check at render ended the row.
    Ended { detail: String, status: RowStatus },
    /// Attempt 1 started with this text.
    Started { row: OutboxRow, text: String, at: UtcMillis },
}

/// What a send needs after its first transaction.
struct SendJob {
    client: Arc<Client>,
    /// The row after the start of its attempt.
    row: OutboxRow,
    text: String,
    /// The time `at:` of the text: the start of attempt 1.
    at: UtcMillis,
}

impl Dispatcher {
    async fn run_tick(&self, shared: &Arc<Shared>, queue: &Arc<SessionQueue>, sends: &mut Sends) -> Result<(), Lost> {
        sends.collect()?;
        self.repeat_timer(shared, queue).await?;
        let now = shared.clock.wall();
        let read = transact(|| async move {
            let mut session = queue.lock().await;
            let mut tx = session.begin().await.map_err(Step::Statement)?;
            tx.due_rows(now, i64::try_from(DISPATCH_BATCH).unwrap_or(64)).await.map_err(Step::Statement)
        })
        .await;
        let due = match read {
            Ok(rows) => rows,
            Err(Fail::Lost(l)) => return Err(l),
            Err(Fail::Data(e)) => {
                data_failure(shared, &e);
                return Ok(());
            }
        };
        let busy = sends.busy();
        for d in due {
            if busy.contains(&d.row.id) {
                continue;
            }
            let free = sends.rows.len() < SEND_CONCURRENCY;
            let job = if d.row.attempts == 0 {
                self.first(shared, queue, &d, free).await?
            } else if free {
                self.retry(shared, queue, &d).await?
            } else {
                None
            };
            if let Some(job) = job {
                sends.start(job.row.id, send(shared.clone(), queue.clone(), job));
            }
        }
        Ok(())
    }

    /// The repeat timer (25.12, 26.13 rule 8): one transaction that makes at most `DISPATCH_BATCH` `repeat` rows.
    async fn repeat_timer(&self, shared: &Shared, queue: &SessionQueue) -> Result<(), Lost> {
        let keys = shared.machine_keys();
        let interval = i64::try_from(keys.repeat_interval_ms).unwrap_or(i64::MAX);
        let limit = i64::try_from(DISPATCH_BATCH).unwrap_or(64);
        let result = transact(|| async move {
            let mut session = queue.lock().await;
            let mut tx = session.begin().await.map_err(Step::Statement)?;
            let now = shared.clock.wall();
            let candidates = tx.repeat_candidates(now, interval, limit).await.map_err(Step::Statement)?;
            let mut ids = new_row_id;
            let writes: Vec<Write> =
                candidates.iter().flat_map(|(i, pairs)| repeat_rows(i, pairs, now, &keys, &mut ids)).collect();
            if writes.is_empty() {
                return Ok(());
            }
            // These writes name their incident: they read no uid.
            tx.apply("", &writes).await.map_err(Step::Statement)?;
            tx.commit().await.map_err(Step::Commit)
        })
        .await;
        match result {
            Ok(()) => Ok(()),
            Err(Fail::Lost(l)) => Err(l),
            Err(Fail::Data(e)) => {
                data_failure(shared, &e);
                Ok(())
            }
        }
    }

    /// The first transaction of a row with no attempt (26.13 rules 3 and 4).
    async fn first(
        &self,
        shared: &Shared,
        queue: &SessionQueue,
        due: &DueRow,
        free: bool,
    ) -> Result<Option<SendJob>, Lost> {
        let view = alert_view(shared, &due.uid).await;
        let client = self.channels.get(&due.row.channel);
        let keys = Keys { public_url: &shared.keys.public_url, max_series_listed: shared.keys.max_series_listed };
        let folder = view.folder.as_deref().unwrap_or("");
        let (view, client_ref) = (&view, client.as_ref());
        let result = transact(|| async move {
            let mut session = queue.lock().await;
            let mut tx = session.begin().await.map_err(Step::Statement)?;
            let Some(cur) = tx.outbox_row(due.row.id).await.map_err(Step::Statement)? else { return Ok(First::Skip) };
            let row = cur.row;
            if row.status != RowStatus::Pending || row.attempts != 0 {
                return Ok(First::Skip);
            }
            let now = shared.clock.wall();
            let rr = tx.render_rows(&row, &cur.uid, folder, now).await.map_err(Step::Statement)?;
            let input = RenderInput {
                uid: &cur.uid,
                folder,
                incident: &rr.incident,
                members: &rr.members,
                series: &rr.series,
                pairs: &rr.pairs,
                silences: &rr.silences,
                channel_known: client_ref.is_some(),
            };
            let mut ids = new_row_id;
            let (rendered, mut writes) = render(&row, &input, now, &mut ids);
            let first = match (&rendered, client_ref) {
                (Render::Ended { status, detail }, _) => {
                    First::Ended { status: *status, detail: detail.as_str().to_owned() }
                }
                (Render::Send(_), _) if !free => return Ok(First::Skip),
                (Render::Send(message), Some(client)) => {
                    let incident = id_text(row.incident);
                    let facts = AlertFacts {
                        uid: &cur.uid,
                        title: view.title.as_deref(),
                        folder: view.folder.as_deref(),
                        unit: &view.unit,
                        first_level: view.levels.first(),
                    };
                    let row_facts = RowFacts { kind: row.kind, incident: &incident, channel: &row.channel, at: now };
                    let text = message_text(client.channel_type(), &keys, &facts, &row_facts, message);
                    for w in &mut writes {
                        if let Write::StartAttempt { body, .. } = w {
                            *body = Some(text.clone());
                        }
                    }
                    let mut started = row.clone();
                    started.attempts = 1;
                    started.word = Some(message.word);
                    started.level = message.level;
                    started.first_attempt_at = Some(now);
                    started.last_attempt_at = Some(now);
                    First::Started { row: started, text, at: now }
                }
                // `render` ends a row of an unknown channel before a send.
                (Render::Send(_), None) => return Ok(First::Skip),
            };
            tx.apply(&cur.uid, &writes).await.map_err(Step::Statement)?;
            tx.commit().await.map_err(Step::Commit)?;
            Ok(first)
        })
        .await;
        match result {
            Ok(First::Skip) => Ok(None),
            Ok(First::Ended { status, detail }) => {
                ended_by_check(shared, &due.row, client.as_deref(), status, &detail);
                Ok(None)
            }
            Ok(First::Started { row, text, at }) => {
                #[cfg(test)]
                if tests_hook::crash(&shared.db.options.database, tests_hook::Point::AfterFirst) {
                    return Err(Lost { reason: LostReason::WriteFailed, sqlstate: None });
                }
                Ok(client.map(|client| SendJob { client, row, text, at }))
            }
            Err(Fail::Lost(l)) => Err(l),
            Err(Fail::Data(e)) => {
                data_failure(shared, &e);
                Ok(None)
            }
        }
    }

    /// The first transaction of a retry (26.13 rule 4): the next attempt with the frozen text, and no check. A row of
    /// a channel that left the configuration ends `failed` with `unknown_channel`. A row that has its last attempt and
    /// no result of it (a crash before the second transaction of attempt 6) ends `failed` with `timeout`.
    async fn retry(&self, shared: &Shared, queue: &SessionQueue, due: &DueRow) -> Result<Option<SendJob>, Lost> {
        let client = self.channels.get(&due.row.channel);
        let backoff = backoff_ms(shared);
        let client_ref = client.as_ref();
        let result = transact(|| async move {
            let mut session = queue.lock().await;
            let mut tx = session.begin().await.map_err(Step::Statement)?;
            let Some(cur) = tx.outbox_row(due.row.id).await.map_err(Step::Statement)? else { return Ok(None) };
            let row = cur.row;
            if row.status != RowStatus::Pending || row.attempts == 0 {
                return Ok(None);
            }
            let now = shared.clock.wall();
            let mut ids = new_row_id;
            let end = match (client_ref, row.attempts >= NOTIFY_MAX_ATTEMPTS) {
                (None, _) => Some("unknown_channel"),
                (Some(_), true) => Some("timeout"),
                (Some(_), false) => None,
            };
            if let Some(class) = end {
                let result = SendResult::Failed { class: class.to_owned(), retry: class != "unknown_channel" };
                let writes = finish_attempt_with(&row, &result, now, &backoff, &mut ids);
                tx.apply(&cur.uid, &writes).await.map_err(Step::Statement)?;
                tx.commit().await.map_err(Step::Commit)?;
                return Ok(Some((row, None, class)));
            }
            let Some(text) = cur.body else {
                return Err(Step::Statement(StateError::Corrupt("a row with an attempt has no text".to_owned())));
            };
            let writes = retry_attempt(&row, now);
            tx.apply(&cur.uid, &writes).await.map_err(Step::Statement)?;
            tx.commit().await.map_err(Step::Commit)?;
            let mut started = row.clone();
            started.attempts += 1;
            started.last_attempt_at = Some(now);
            Ok(Some((started, Some(text), "")))
        })
        .await;
        match result {
            Ok(None) => Ok(None),
            Ok(Some((row, None, class))) => {
                ended_by_check(shared, &row, client.as_deref(), RowStatus::Failed, class);
                Ok(None)
            }
            Ok(Some((row, Some(text), _))) => {
                let at = row.first_attempt_at.unwrap_or(row.created_at);
                Ok(client.map(|client| SendJob { client, row, text, at }))
            }
            Err(Fail::Lost(l)) => Err(l),
            Err(Fail::Data(e)) => {
                data_failure(shared, &e);
                Ok(None)
            }
        }
    }
}

/// The waits of `NOTIFY_BACKOFF` in milliseconds.
fn backoff_ms(shared: &Shared) -> [u64; 5] {
    shared.timing.notify_backoff.map(super::millis)
}

/// The events and the metrics of a row that a check ended, or that ended with no attempt (26.13, 26.19, 26.20).
fn ended_by_check(shared: &Shared, row: &OutboxRow, client: Option<&Client>, status: RowStatus, detail: &str) {
    let m = &shared.state.metrics.alert;
    m.notifications.inc(&[&row.channel, row.kind.as_str(), status.as_str()]);
    if status == RowStatus::Failed {
        shared
            .state
            .logger
            .event(LogLevel::Error, "notification.failed")
            .field("channel", row.channel.as_str())
            .opt_str("channel_type", client.map(|c| c.channel_type().as_str()))
            .field("incident", id_text(row.incident))
            .field("message", id_text(row.id))
            .field("kind", row.kind.as_str())
            .field("step", row.step)
            .field("attempt", row.attempts)
            .field("final", true)
            .field("class", detail)
            .field("status", Value::Null)
            .field("remote_code", Value::Null)
            .field("duration_ms", 0)
            .emit();
    }
}

/// One send and its second transaction (26.13 rules 5 to 8).
async fn send(shared: Arc<Shared>, queue: Arc<SessionQueue>, job: SendJob) -> Result<(), Lost> {
    let key = format!("hune-{}", id_text(job.row.id));
    let started = tokio::time::Instant::now();
    let attempt = job.client.send(&Outgoing { text: &job.text, key: &key, at: job.at }).await;
    let elapsed = started.elapsed();
    shared.state.metrics.alert.notification_duration.observe_duration(&[&job.row.channel], elapsed);
    #[cfg(test)]
    if tests_hook::crash(&shared.db.options.database, tests_hook::Point::AfterSend) {
        return Err(Lost { reason: LostReason::WriteFailed, sqlstate: None });
    }
    let result = match attempt.failure {
        None => SendResult::Sent,
        Some(f) => SendResult::Failed { class: f.class.as_str().to_owned(), retry: f.retry },
    };
    let backoff = backoff_ms(&shared);
    let targets = if job.client.channel_type() == ChannelType::Portal { attempt.targets } else { None };
    let (q, sh, jb, res, att) = (&*queue, &*shared, &job, &result, &attempt);
    let written = transact(|| async move {
        let (queue, shared, job, result, attempt) = (q, sh, jb, res, att);
        let mut session = queue.lock().await;
        let mut tx = session.begin().await.map_err(Step::Statement)?;
        let now = shared.clock.wall();
        let mut ids = new_row_id;
        let mut writes = finish_attempt_with(&job.row, result, now, &backoff, &mut ids);
        writes.push(Write::SetSendFacts {
            row: job.row.id,
            last_status: attempt.status,
            remote_code: attempt.remote_code.clone(),
            targets: if attempt.failure.is_none() { targets } else { None },
        });
        tx.apply("", &writes).await.map_err(Step::Statement)?;
        tx.commit().await.map_err(Step::Commit)?;
        Ok(writes.iter().any(|w| matches!(w, Write::EndRow { .. })))
    })
    .await;
    match written {
        Ok(ended) => {
            events(&shared, &job, &attempt, ended, elapsed);
            Ok(())
        }
        Err(Fail::Lost(l)) => Err(l),
        Err(Fail::Data(e)) => {
            data_failure(&shared, &e);
            Ok(())
        }
    }
}

/// The events and the metrics of one attempt (26.19, 26.20). They name the channel and never hold a URL, a key, a
/// text or a series key (28.2 rule 10).
fn events(shared: &Shared, job: &SendJob, attempt: &Attempt, ended: bool, elapsed: Duration) {
    let row = &job.row;
    let ty = job.client.channel_type().as_str();
    let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let log = &shared.state.logger;
    let m = &shared.state.metrics.alert;
    match attempt.failure {
        None => {
            m.notifications.inc(&[&row.channel, row.kind.as_str(), RowStatus::Sent.as_str()]);
            log.event(LogLevel::Info, "notification.sent")
                .field("channel", row.channel.as_str())
                .field("channel_type", ty)
                .field("incident", id_text(row.incident))
                .field("message", id_text(row.id))
                .field("kind", row.kind.as_str())
                .field("step", row.step)
                .field("attempt", row.attempts)
                .field("status", attempt.status)
                .field("duration_ms", ms)
                .emit();
        }
        Some(f) => {
            if ended {
                m.notifications.inc(&[&row.channel, row.kind.as_str(), RowStatus::Failed.as_str()]);
            }
            log.event(if ended { LogLevel::Error } else { LogLevel::Warn }, "notification.failed")
                .field("channel", row.channel.as_str())
                .field("channel_type", ty)
                .field("incident", id_text(row.incident))
                .field("message", id_text(row.id))
                .field("kind", row.kind.as_str())
                .field("step", row.step)
                .field("attempt", row.attempts)
                .field("final", ended)
                .field("class", f.class.as_str())
                .field("status", attempt.status)
                .opt_str("remote_code", attempt.remote_code.as_deref())
                .field("duration_ms", ms)
                .emit();
        }
    }
}

// ------------------------------------------------------------------ the test send (28.10)

/// The result of a test send (28.10, 30.17).
// The route `POST /api/channels/{name}/test` of lot L8 calls the test send; the tests of this lot call it now.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSent {
    /// The name of the channel.
    pub channel: String,
    /// The type of the channel.
    pub channel_type: ChannelType,
    /// The time of the attempt: the line `at:` of the text.
    pub at: UtcMillis,
    /// The time of the attempt in milliseconds.
    pub elapsed_ms: u64,
    /// The success, or the class, the status and the remote code of the failure. It holds no secret, no URL and no
    /// part of the answer of the service (28.10 rule 7).
    pub attempt: Attempt,
}

/// The refusal of a test before its send (28.10 rule 8, 30.21).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestRefused {
    /// The configuration has no channel of this name: `404 not_found` (28.10 rule 10).
    NotFound,
    /// A test of this channel came less than `TEST_MIN_SPACING` before, on this pod: `503 server_busy` with the
    /// seconds that remain, rounded up, in `Retry-After`.
    TooSoon {
        /// The seconds that remain.
        retry_after: u64,
    },
}

/// The test sends of one pod: the clients of the channels and the time of the last accepted test of each channel, on
/// `mono()` (28.10 rule 8). The route keeps one value for the life of the process. The permits of
/// `MAX_INFLIGHT_CHANNEL_TESTS` (30.21) belong to the route.
#[allow(dead_code)]
pub struct ChannelTests {
    channels: Channels,
    spacing: Duration,
    last: std::sync::Mutex<HashMap<String, tokio::time::Instant>>,
    sent: AtomicU64,
}

#[allow(dead_code)]
impl ChannelTests {
    /// The test sends of the channels of the configuration.
    pub fn new(keys: &AlertingEnabled) -> Result<ChannelTests, String> {
        Ok(ChannelTests {
            channels: Channels::new(keys)?,
            spacing: TEST_MIN_SPACING,
            last: std::sync::Mutex::new(HashMap::new()),
            sent: AtomicU64::new(0),
        })
    }

    /// Sends one test message of the channel `name` with one attempt (28.10). `now` is `wall()`: the time `at:` of
    /// the text. The test writes no state, and it writes `notification.sent` or `notification.failed` with
    /// `kind` = `test` and adds 1 to `hune_alert_channel_tests_total` (28.10 rule 9).
    pub async fn send(
        &self,
        shared: &crate::server::state::AppState,
        keys: &AlertingEnabled,
        name: &str,
        now: UtcMillis,
    ) -> Result<TestSent, TestRefused> {
        let client = self.channels.get(name).ok_or(TestRefused::NotFound)?;
        {
            let mut last = self.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mono = tokio::time::Instant::now();
            if let Some(t) = last.get(name) {
                let since = mono.saturating_duration_since(*t);
                if since < self.spacing {
                    let left = self.spacing - since;
                    let retry_after = u64::try_from(left.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
                    return Err(TestRefused::TooSoon { retry_after });
                }
            }
            last.insert(name.to_owned(), mono);
        }
        self.sent.fetch_add(1, Ordering::Relaxed);
        let k = Keys { public_url: &keys.public_url, max_series_listed: keys.max_series_listed };
        let text = test_text(client.channel_type(), &k, name, now);
        let key = format!("hune-test-{}", id_text(RowId(*hune_source::Uuid::now_v7().as_bytes())));
        let started = tokio::time::Instant::now();
        let attempt = client.send(&Outgoing { text: &text, key: &key, at: now }).await;
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let ty = client.channel_type().as_str();
        let result = if attempt.failure.is_none() { "ok" } else { "failed" };
        shared.metrics.alert.channel_tests.inc(&[name, result]);
        let event = match attempt.failure {
            None => shared.logger.event(LogLevel::Info, "notification.sent"),
            Some(_) => shared.logger.event(LogLevel::Warn, "notification.failed"),
        };
        let mut event = event
            .field("channel", name)
            .field("channel_type", ty)
            .field("incident", Value::Null)
            .field("message", Value::Null)
            .field("kind", "test")
            .field("step", Value::Null)
            .field("attempt", 1);
        if let Some(f) = attempt.failure {
            event = event.field("final", true).field("class", f.class.as_str());
        }
        event = event.field("status", attempt.status);
        if attempt.failure.is_some() {
            event = event.opt_str("remote_code", attempt.remote_code.as_deref());
        }
        event.field("duration_ms", elapsed).emit();
        Ok(TestSent {
            channel: name.to_owned(),
            channel_type: client.channel_type(),
            at: now,
            elapsed_ms: elapsed,
            attempt,
        })
    }

    /// The number of the accepted tests of this pod.
    pub fn accepted(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }
}

/// The crash points of 26.14 for the tests (32.1 rule 3, AL-T13): the dispatcher ends the leadership at the point, as
/// a crash of the process does.
#[cfg(test)]
pub(crate) mod tests_hook {
    use std::sync::{Mutex, PoisonError};

    /// A point of the table of 26.14.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Point {
        /// After the first transaction of a send, before the send.
        AfterFirst,
        /// After the send, before the second transaction.
        AfterSend,
    }

    /// The state databases whose dispatcher stops at the point, one time each.
    pub static CRASH: Mutex<Vec<(String, Point)>> = Mutex::new(Vec::new());

    /// Tells if the dispatcher of this database stops at this point, and disarms the hook.
    pub fn crash(database: &str, point: Point) -> bool {
        let mut armed = CRASH.lock().unwrap_or_else(PoisonError::into_inner);
        match armed.iter().position(|(d, p)| d == database && *p == point) {
            Some(i) => {
                armed.remove(i);
                true
            }
            None => false,
        }
    }
}
