// SPDX-License-Identifier: MIT OR Apache-2.0
//! The dispatcher of 26.13 and the test send of 28.10.
//!
//! Each `DISPATCH_TICK`, on the leader, one tick:
//!
//! 1. takes the result of each send that ended since the last tick: a send that ended the leadership ends it;
//! 2. runs the repeat timer (25.12, 26.13 rule 8) in one transaction;
//! 3. moves the due times that are later than their bound (rule 10), then reads at most `DISPATCH_BATCH` rows that
//!    are due, one for each pair (rules 1 and 2);
//! 4. for each row with no attempt, runs the first transaction of rule 3: the checks at render, then the text of 28.3
//!    with the start of attempt 1. For a row in retry, the first transaction starts the next attempt with the frozen
//!    text (rule 4). At most `SEND_CONCURRENCY` sends run at one time, and a pair has one send at one time;
//! 5. starts each send in [`Sends`]. The send runs the second transaction of rules 6 to 8 after the answer.
//!
//! The first transaction commits before the send, so a deposed leader cannot send (26.10 rule 8). A crash between the
//! two transactions leaves a `pending` row with one attempt more: the next leader sends it again (26.14).

use super::channels::telegram::FindQuery;
use super::channels::{Attempt, Channels, Class, Client, Outgoing};
use super::write::{Fail, Step, is_data};
use super::{DISPATCH_BATCH, Lost, LostReason, SessionQueue, Shared, WRITE_RETRY, new_row_id};
use crate::config::{AlertingEnabled, ChannelConfig, LogLevel};
use crate::server::alerts::channels::{ChatsFuture, DiscoverFuture, FindFuture, TestFuture, TestSend, TestSender};
use hune_core::alert::Level;
use hune_core::alert::message::{
    AlertFacts, ChannelType, Keys, RowFacts, Templates, render_text, subject_fallback, test_text,
};
use hune_core::alert::state::{
    EndDetail, NOTIFY_MAX_ATTEMPTS, OutboxRow, Render, RenderInput, RowId, RowStatus, SendResult, Write,
    finish_attempt_with, render, repeat_rows, retry_attempt, text_too_long,
};
use hune_core::alert::validate::MAX_AFTER_MS;
use hune_core::alert::{ExpressionBody, read_stored_alert};
use hune_core::document::TextEnum;
use hune_core::time::UtcMillis;
use hune_store::state::{DueRow, RowWaits, StateError, id_text};
use hune_store::{CatalogEntry, DocKey, Store, Uid};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;

/// `SEND_CONCURRENCY`: the most sends at one time (26.2).
pub const SEND_CONCURRENCY: usize = 8;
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
/// leadership stays. 26.19 has no event for it, as for a run (26.12 rule 5).
fn data_failure(shared: &Shared, _e: &StateError) {
    shared.state.metrics.alert.state_write_failures.inc();
}

/// The alert of a row at the render (28.3 rule 16): the current document, or the newest version that holds a valid
/// document for a deleted alert or for a stored alert that fails a class S check. The Message and the Line come from
/// the same document (28.3 rule 20). A deleted alert has no template, so its row renders the fixed text (28.3 rule 19).
struct AlertView {
    title: Option<String>,
    folder: Option<String>,
    unit: String,
    levels: Vec<Level>,
    message: Option<String>,
    series_line: Option<String>,
}

impl AlertView {
    fn of(alert: &hune_core::alert::Alert, folder: Option<String>) -> AlertView {
        let levels = match alert.condition_expression().map(|e| &e.body) {
            Some(ExpressionBody::Threshold { steps, .. }) => steps.clone(),
            _ => Vec::new(),
        };
        AlertView {
            title: Some(alert.title.clone()),
            folder,
            unit: alert.unit.clone(),
            levels,
            message: alert.message.clone(),
            series_line: alert.series_line.clone(),
        }
    }

    /// A view with no document: no title, no unit and no template.
    fn empty(folder: Option<String>) -> AlertView {
        AlertView { title: None, folder, unit: String::new(), levels: Vec::new(), message: None, series_line: None }
    }

    /// The view with no template: the alert is gone (28.3 rule 19).
    fn without_template(mut self) -> AlertView {
        self.message = None;
        self.series_line = None;
        self
    }
}

async fn alert_view(shared: &Shared, uid: &str) -> AlertView {
    let mut folder: Option<String> = None;
    let Ok(id) = Uid::parse(uid) else {
        return AlertView::empty(folder);
    };
    // An alert that the catalog does not hold is deleted: its row has the title of its newest valid version and no
    // template. A stored alert that fails a class S check takes the title and the template of its newest valid
    // version (28.12 AL-N33).
    let deleted = shared.catalog.alert(&id).is_none();
    if let Some(entry) = shared.catalog.alert(&id) {
        match &*entry {
            CatalogEntry::Valid { current, doc } => {
                return AlertView::of(doc.alert(), Some(current.folder.to_string()));
            }
            CatalogEntry::Invalid { folder: f, .. } => folder = Some(f.to_string()),
        }
    }
    let key = DocKey::alert(id.clone());
    let store = &shared.store;
    if let Ok(metas) = store.history(&key, None, TITLE_VERSIONS).await {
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
                let view = AlertView::of(stored.alert.alert(), folder);
                return if deleted { view.without_template() } else { view };
            }
        }
    }
    AlertView::empty(folder)
}

/// The result of the first transaction of a row.
enum First {
    /// The row is not `pending` with 0 attempts any more: nothing changed.
    Skip,
    /// A check at render ended the row.
    Ended { detail: String, status: RowStatus },
    /// Attempt 1 started with this text.
    Started { row: Box<OutboxRow>, text: String, at: UtcMillis, subject: String },
}

/// What a send needs after its first transaction.
struct SendJob {
    client: Arc<Client>,
    /// The row after the start of its attempt.
    row: OutboxRow,
    text: String,
    /// The time `at:` of the text: the start of attempt 1.
    at: UtcMillis,
    /// The subject of an `email` whose Message gives an empty first line (28.3 rule 29): `[<level>] <WORD> (<uid>)`.
    subject: String,
}

impl Dispatcher {
    async fn run_tick(&self, shared: &Arc<Shared>, queue: &Arc<SessionQueue>, sends: &mut Sends) -> Result<(), Lost> {
        sends.collect()?;
        self.repeat_timer(shared, queue).await?;
        let waits = &RowWaits {
            group_window_ms: super::millis(shared.keys.group_window),
            max_after_ms: MAX_AFTER_MS,
            backoff_ms: backoff_ms(shared),
        };
        let read = transact(|| async move {
            let mut session = queue.lock().await;
            let mut tx = session.begin().await.map_err(Step::Statement)?;
            // The time after the wait for the session: each row that the leader wrote before has an earlier time, so
            // the bound acts only on a time of a clock that was ahead or that went back.
            let now = shared.clock.wall();
            // 26.13 rule 10: the due times later than their bound move first.
            let moved = tx.bound_due_times(now, waits).await.map_err(Step::Statement)?;
            let rows = tx.due_rows(now, i64::try_from(DISPATCH_BATCH).unwrap_or(64)).await.map_err(Step::Statement)?;
            if moved > 0 {
                tx.commit().await.map_err(Step::Commit)?;
            }
            Ok((moved, rows))
        })
        .await;
        let due = match read {
            Ok((moved, rows)) => {
                if moved > 0 {
                    shared.state.metrics.alert.clock_skew.add(&["outbox"], moved);
                }
                rows
            }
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
            // 26.13 rule 2: with no free send slot, the rows wait for a later tick, and the tick reads nothing more
            // for them. A send frees its slot at the earliest at the next tick.
            if sends.rows.len() >= SEND_CONCURRENCY {
                break;
            }
            let job = if d.row.attempts == 0 {
                self.first(shared, queue, &d).await?
            } else {
                self.retry(shared, queue, &d).await?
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

    /// The first transaction of a row with no attempt (26.13 rules 3 and 4). The caller has a free send slot.
    async fn first(&self, shared: &Shared, queue: &SessionQueue, due: &DueRow) -> Result<Option<SendJob>, Lost> {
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
                channel_known: client_ref.is_some_and(|c| c.has_destination(Some(&row.dest))),
            };
            let mut ids = new_row_id;
            let (rendered, mut writes) = render(&row, &input, now, &mut ids);
            let first = match (&rendered, client_ref) {
                (Render::Ended { status, detail }, _) => {
                    First::Ended { status: *status, detail: detail.as_str().to_owned() }
                }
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
                    let templates =
                        Templates { message: view.message.as_deref(), series_line: view.series_line.as_deref() };
                    let rendered = render_text(client.channel_type(), &keys, &facts, &row_facts, message, &templates);
                    // The test breaks a bound on purpose (AL-C29): the text is then above the limit of its type.
                    #[cfg(test)]
                    let rendered = if tests_hook::too_long(&super::leader::tests_hook::key(&shared.db)) {
                        Err(hune_core::alert::message::TooLong { text: String::new(), limit: 0 })
                    } else {
                        rendered
                    };
                    match rendered {
                        Ok(text) => {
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
                            let subject = subject_fallback(message.level, message.word.as_str(), &cur.uid);
                            First::Started { row: Box::new(started), text, at: now, subject }
                        }
                        // 28.3 rule 31: no cut and no request. The row ends `failed` with no attempt and no body.
                        Err(_) => {
                            writes = text_too_long(&row, now, &mut ids);
                            First::Ended {
                                status: RowStatus::Failed,
                                detail: EndDetail::TextTooLong.as_str().to_owned(),
                            }
                        }
                    }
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
            Ok(First::Started { row, text, at, subject }) => {
                #[cfg(test)]
                if tests_hook::crash(&super::leader::tests_hook::key(&shared.db), tests_hook::Point::AfterFirst) {
                    return Err(Lost { reason: LostReason::WriteFailed, sqlstate: None });
                }
                Ok(client.map(|client| SendJob { client, row: *row, text, at, subject }))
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
                return Ok(Some((row, None, class, String::new())));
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
            let word = row.word.map_or("", |w| w.as_str());
            let subject = subject_fallback(row.level, word, &cur.uid);
            Ok(Some((started, Some(text), "", subject)))
        })
        .await;
        match result {
            Ok(None) => Ok(None),
            Ok(Some((row, None, class, _))) => {
                ended_by_check(shared, &row, client.as_deref(), RowStatus::Failed, class);
                Ok(None)
            }
            Ok(Some((row, Some(text), _, subject))) => {
                let at = row.first_attempt_at.unwrap_or(row.created_at);
                Ok(client.map(|client| SendJob { client, row, text, at, subject }))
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

/// The destination of a row: the `dest` of its pair, which the pair froze at the open (25.8 rule 12). Only a bot with no
/// lock sends to it: the lock of a block wins over `dest` (28.6 rule 10, 28.7 rule 10), and a fixed channel has no
/// destination. The empty text gives none. The dispatcher reads no other table (26.13 rule 5).
fn destination(job: &SendJob) -> Option<&str> {
    (job.client.is_bot() && !job.row.dest.is_empty()).then_some(job.row.dest.as_str())
}

/// One send and its second transaction (26.13 rules 5 to 8).
async fn send(shared: Arc<Shared>, queue: Arc<SessionQueue>, job: SendJob) -> Result<(), Lost> {
    let key = format!("hune-{}", id_text(job.row.id));
    let started = tokio::time::Instant::now();
    let out = Outgoing { text: &job.text, key: &key, at: job.at, destination: destination(&job) };
    let attempt = job.client.send_with_subject(&out, &job.subject).await;
    let elapsed = started.elapsed();
    shared.state.metrics.alert.notification_duration.observe_duration(&[&job.row.channel], elapsed);
    #[cfg(test)]
    if tests_hook::crash(&super::leader::tests_hook::key(&shared.db), tests_hook::Point::AfterSend) {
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

/// The test send of the pods with `alerting.enabled = true`: the clients of the channels of the configuration and the
/// keys of the text (28.10). `alerting::start` gives it to the route `POST /api/channels/{name}/test` (30.17). The
/// route owns the permits of `MAX_INFLIGHT_CHANNEL_TESTS`, `TEST_MIN_SPACING`, the events and the metric.
pub struct ChannelTests {
    channels: Channels,
    public_url: String,
    max_series_listed: u32,
}

impl ChannelTests {
    /// The test sends of the channels of the configuration.
    pub fn new(keys: &AlertingEnabled) -> Result<ChannelTests, String> {
        Ok(ChannelTests {
            channels: Channels::new(keys)?,
            public_url: keys.public_url.clone(),
            max_series_listed: keys.max_series_listed,
        })
    }

    /// Sends one test message of the channel `name` with one attempt (28.10 rules 4 to 7): the fixed text, or the text
    /// that the route gives, the time `at` (`wall()`), the key `hune-test-<UUID v7>` and the `timeout` of the channel.
    /// The test writes no state. A name with no client is the class `connect`: the route checks the name against the
    /// configuration first.
    pub async fn send_test(&self, name: &str, at: UtcMillis, what: TestSend<'_>) -> Attempt {
        let Some(client) = self.channels.get(name) else { return Attempt::no_answer(Class::Connect) };
        let k = Keys { public_url: &self.public_url, max_series_listed: self.max_series_listed };
        let (fixed, to);
        let text = match what {
            TestSend::Fixed => {
                fixed = test_text(client.channel_type(), &k, name, at);
                to = None;
                fixed.as_str()
            }
            TestSend::Text { text, to: destination } => {
                to = destination;
                text
            }
        };
        send_text(&client, text, at, to).await
    }
}

/// One test attempt of a frozen text, with the key `hune-test-<UUID v7>` (28.10 rule 8).
async fn send_text(client: &Client, text: &str, at: UtcMillis, destination: Option<&str>) -> Attempt {
    send_text_with_subject(client, text, "", at, destination).await
}

async fn send_text_with_subject(
    client: &Client,
    text: &str,
    subject: &str,
    at: UtcMillis,
    destination: Option<&str>,
) -> Attempt {
    let key = format!("hune-test-{}", id_text(RowId(*hune_source::Uuid::now_v7().as_bytes())));
    client.send_with_subject(&Outgoing { text, key: &key, at, destination }, subject).await
}

impl TestSender for ChannelTests {
    fn send<'a>(&'a self, channel: &'a ChannelConfig, at: UtcMillis, what: TestSend<'a>) -> TestFuture<'a> {
        Box::pin(self.send_test(&channel.name, at, what))
    }

    fn discover<'a>(&'a self, channel: &'a str) -> DiscoverFuture<'a> {
        Box::pin(async move {
            let client = self.channels.get(channel)?;
            client.discover(&super::channels::discovery::Limits::RELEASE).await
        })
    }

    fn discover_chats<'a>(&'a self, channel: &'a str) -> ChatsFuture<'a> {
        Box::pin(async move {
            let client = self.channels.get(channel)?;
            client.discover_chats(&super::channels::discovery::Limits::RELEASE).await
        })
    }

    fn find_chat<'a>(&'a self, channel: &'a str, query: &'a FindQuery) -> FindFuture<'a> {
        Box::pin(async move {
            let client = self.channels.get(channel)?;
            client.find_chat(query, &super::channels::discovery::Limits::RELEASE).await
        })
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

    /// The state databases whose dispatcher finds the next rendered text above the limit of its type, one time each
    /// (AL-C29: a bound that the test breaks on purpose).
    pub static TOO_LONG: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Tells if the next text of this database is above the limit, and disarms the hook.
    pub fn too_long(database: &str) -> bool {
        let mut armed = TOO_LONG.lock().unwrap_or_else(PoisonError::into_inner);
        match armed.iter().position(|d| d == database) {
            Some(i) => {
                armed.remove(i);
                true
            }
            None => false,
        }
    }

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
