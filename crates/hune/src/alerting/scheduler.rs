// SPDX-License-Identifier: MIT OR Apache-2.0
//! The scheduler of 26.11: the schedule in memory, the grid of the start times, the reconcile of 25.14 and the class
//! C checks of 22.5.
//!
//! The leader keeps no copy of the state between two transactions, except this schedule (26.1 rule 2): for each alert,
//! the etag and the due time of its run row, the last content that it applied (25.14) and the result of its checks.

use super::run::{RunResult, run_alert};
use super::write::{write_check_fault, write_removal, write_run};
use super::{ConfigChecks, Lost, SessionQueue, Shared};
use hune_core::alert::state::{CheckFault, LeaveReason, Run};
use hune_core::alert::{CanonicalAlert, check_class_c, folder_gone, read_stored_alert};
use hune_core::etag::Etag;
use hune_core::time::UtcMillis;
use hune_store::{AlertEntry, CatalogEntry, DocKey, FolderId, Store, VersionKind};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio::time::Instant;

/// The offset of an alert on its grid (26.11 rule 5): the first 8 bytes of the SHA-256 of the uid, as an unsigned
/// big-endian integer, modulo `every` in milliseconds.
pub fn grid_offset(uid: &str, every_ms: u64) -> u64 {
    let digest = Sha256::digest(uid.as_bytes());
    let mut first = [0u8; 8];
    first.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(first) % every_ms.max(1)
}

/// The first time of the grid of an alert that is later than `end` (26.11 rule 6). A run that lasts longer than
/// `every` skips the times that it covers.
pub fn next_on_grid(uid: &str, every_ms: u64, end: UtcMillis) -> UtcMillis {
    let every = i128::from(every_ms.max(1));
    let offset = i128::from(grid_offset(uid, every_ms));
    let k = (i128::from(end.as_millis()) - offset).div_euclid(every) + 1;
    UtcMillis::from_millis(i64::try_from(offset + k * every).unwrap_or(i64::MAX))
}

/// The content of an alert that the leader applied last (25.14).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Applied {
    /// The head version of a PostgreSQL store, or 0 for an alert with no version (a volume file) and for a content that
    /// the leader does not know ([`Applied::unknown`]).
    version: u64,
    etag: Etag,
    folder: FolderId,
    enabled: bool,
}

/// The schedule of one alert.
#[derive(Debug, Default)]
struct Entry {
    /// The etag of the run row: the version of the last run or check. `None`: no run row.
    run_etag: Option<Etag>,
    /// The due time of the run row. `None`: due at once.
    next_run_at: Option<UtcMillis>,
    /// A run of the alert holds a slot (26.11 rule 4).
    running: bool,
    /// The last content that the leader applied (25.14).
    applied: Option<Applied>,
    /// The etag of the version that the class C checks read, and the first fault of the checks (26.11 rule 10).
    checked: Option<(Etag, Option<CheckFault>)>,
    /// The etag and the code of the last failed check that the leader wrote (26.11 rule 12).
    fault_written: Option<(Etag, &'static str)>,
}

/// An alert that was due at a tick and found no free slot (26.11 rule 3). The scheduler starts it when a run ends,
/// without a wait for the next tick, if its entry has not changed since.
#[derive(Debug)]
struct Waiting {
    /// The due time of the run row, or `None` for an alert that is due at once.
    scheduled: Option<UtcMillis>,
    uid: String,
    /// The etag of the version that was due.
    etag: Etag,
}

/// The end of one run: what the scheduler keeps of it.
struct RunDone {
    uid: String,
    /// The etag and the due time of the run row that the write stored, or `None` for a dropped run.
    written: Option<(Etag, UtcMillis)>,
    /// The end of the leadership, when the write ended it.
    lost: Option<Lost>,
}

/// The view of one valid alert of the catalog.
fn valid(entry: &AlertEntry) -> Option<(&hune_store::Current, &Arc<CanonicalAlert>)> {
    match entry {
        CatalogEntry::Valid { current, doc } => Some((current, doc)),
        CatalogEntry::Invalid { .. } => None,
    }
}

fn applied_of(entry: &AlertEntry) -> Option<Applied> {
    let (current, doc) = valid(entry)?;
    Some(Applied {
        version: current.version,
        etag: current.etag,
        folder: current.folder.clone(),
        enabled: doc.alert().enabled,
    })
}

impl Applied {
    /// The content of an alert with state whose applied content a new leader does not know: an entry that fails a
    /// class S check at the start (26.11 rule 13), or an alert whose removal at the start did not apply. The version 0
    /// makes the reconcile compare the contents, as for a new leader (25.14 rule 12). `enabled` = `true` makes a later
    /// delete or disable apply its row: an alert gets state from its runs only, and the row of a disable or a delete
    /// removes it. A uid that the catalog does not hold gets a folder and an etag that no document has: the reconcile
    /// reads only `version` and `enabled` of it.
    fn unknown(entry: Option<&AlertEntry>) -> Applied {
        let (folder, etag) = match entry {
            Some(CatalogEntry::Valid { current, .. }) => (current.folder.clone(), current.etag),
            Some(CatalogEntry::Invalid { folder, etag, .. }) => (folder.clone(), *etag),
            None => (FolderId::root(), Etag::of(b"")),
        };
        Applied { version: 0, etag, folder, enabled: true }
    }
}

/// The schedule of a leader, and the runs that hold a slot.
pub struct Scheduler {
    shared: Arc<Shared>,
    queue: Arc<SessionQueue>,
    entries: BTreeMap<String, Entry>,
    slots: Arc<Semaphore>,
    runs: JoinSet<RunDone>,
    /// The uid of each run task, so the end of a task that panicked frees its alert.
    run_uids: HashMap<tokio::task::Id, String>,
    /// The alerts that were due at the last tick and had no slot, in the order of the tick.
    waiting: Vec<Waiting>,
}

/// What the start of a leader read: the fields of `alerting.leader.acquired` (26.19).
pub struct Started {
    /// The schedule.
    pub scheduler: Scheduler,
    /// The run rows.
    pub runs: usize,
    /// The open incidents.
    pub open_incidents: u64,
}

impl Scheduler {
    /// The start of a leader (26.10 rule 6, 26.11 rules 1 and 2): it reads the run rows and makes the schedule, then
    /// it runs the reconcile. A uid with state that the catalog does not hold gets the row `delete`, and a disabled
    /// alert with state gets the row `disable` (25.14 rule 12).
    pub async fn start(shared: Arc<Shared>, queue: Arc<SessionQueue>) -> Result<Started, Lost> {
        let (rows, with_state, open_incidents) = {
            let mut session = queue.lock().await;
            let mut tx = session.begin().await.map_err(|e| Lost::of(super::LostReason::SessionLost, &e))?;
            let read = async {
                let rows = tx.run_rows().await?;
                let uids = tx.uids_with_state().await?;
                let open = tx.open_incidents().await?;
                Ok::<_, hune_store::postgres::alert_state::StateError>((rows, uids, open))
            }
            .await
            .map_err(|e| Lost::of(super::LostReason::SessionLost, &e))?;
            drop(tx);
            read
        };
        let slots = Arc::new(Semaphore::new(usize::try_from(shared.keys.max_concurrent_evaluations).unwrap_or(1)));
        let mut s = Scheduler {
            shared,
            queue,
            entries: BTreeMap::new(),
            slots,
            runs: JoinSet::new(),
            run_uids: HashMap::new(),
            waiting: Vec::new(),
        };
        for r in &rows {
            let e = s.entries.entry(r.uid.clone()).or_default();
            e.run_etag = Some(r.etag);
            e.next_run_at = Some(r.next_run_at);
        }
        let catalog: BTreeMap<String, Arc<AlertEntry>> =
            s.shared.catalog.alerts().into_iter().map(|e| (e.uid().as_str().to_owned(), e)).collect();
        // The uids whose removal did not apply: the reconcile applies it at a later tick.
        let mut pending: BTreeSet<&str> = BTreeSet::new();
        for uid in &with_state {
            let reason = match catalog.get(uid) {
                None => Some(LeaveReason::Deleted),
                Some(entry) => match valid(entry) {
                    Some((_, doc)) if !doc.alert().enabled => Some(LeaveReason::Disabled),
                    _ => None,
                },
            };
            if let Some(reason) = reason
                && !s.remove_state(uid, reason).await?
            {
                pending.insert(uid);
            }
        }
        // The schedule keeps the alerts of the catalog, and the uids whose delete is still to apply.
        s.entries.retain(|uid, _| catalog.contains_key(uid) || pending.contains(uid.as_str()));
        for uid in pending.iter().filter(|uid| !catalog.contains_key(**uid)) {
            s.entries.entry((*uid).to_owned()).or_default().applied = Some(Applied::unknown(None));
        }
        let with_state: BTreeSet<&str> = with_state.iter().map(String::as_str).collect();
        for (uid, entry) in &catalog {
            // An invalid entry with state keeps it (26.11 rule 13), and a later delete or disable removes it.
            let unknown = || with_state.contains(uid.as_str()).then(|| Applied::unknown(Some(entry)));
            let applied = if pending.contains(uid.as_str()) { None } else { applied_of(entry) };
            s.entries.entry(uid.clone()).or_default().applied = applied.or_else(unknown);
        }
        Ok(Started { runs: rows.len(), open_incidents, scheduler: s })
    }

    /// Applies a removal of 25.14 and forgets the run row of the alert. It gives `false` when the removal did not
    /// apply (an error of the class `22` or `23`): the alert keeps its state, and the caller tries again later.
    async fn remove_state(&mut self, uid: &str, reason: LeaveReason) -> Result<bool, Lost> {
        if !write_removal(&self.shared, &self.queue, uid, reason).await? {
            return Ok(false);
        }
        if let Some(e) = self.entries.get_mut(uid) {
            e.run_etag = None;
            e.next_run_at = None;
            e.fault_written = None;
        }
        Ok(true)
    }

    /// One tick of the scheduler (26.11 rule 3): the ends of the runs, the reconcile of the changes of the catalog
    /// (25.14), the class C checks, then the runs of the alerts that are due. `Err` ends the leadership.
    pub async fn tick(&mut self) -> Result<(), Lost> {
        while let Some(done) = self.runs.try_join_next_with_id() {
            self.finished(done)?;
        }
        // 26.18 rule 2: from the signal of a stop, the leader starts no run.
        if self.shared.state.stopping() {
            return Ok(());
        }
        let catalog: BTreeMap<String, Arc<AlertEntry>> =
            self.shared.catalog.alerts().into_iter().map(|e| (e.uid().as_str().to_owned(), e)).collect();
        self.reconcile(&catalog).await?;
        let folders: BTreeSet<FolderId> = self.shared.catalog.folders().into_iter().map(|f| f.id).collect();
        let mut counts = Counts::default();
        let mut due: Vec<(Option<UtcMillis>, String)> = Vec::new();
        let now = self.shared.clock.wall();
        for (uid, entry) in &catalog {
            let Some((current, doc)) = valid(entry) else {
                // 26.11 rule 13: an invalid entry is not scheduled and writes nothing.
                counts.invalid += 1;
                continue;
            };
            if !doc.alert().enabled {
                counts.disabled += 1;
                continue;
            }
            if self.check(uid, &current.folder, doc, &folders).await? {
                counts.not_run += 1;
                continue;
            }
            counts.enabled += 1;
            let e = self.entries.entry(uid.clone()).or_default();
            // A change of the catalog whose removal did not apply waits: the alert does not run before it.
            if e.running || e.applied != applied_of(entry) {
                continue;
            }
            // 26.11 rules 1, 7 and 8: no run row, another etag, or a due time that passed.
            let at_once = e.run_etag != Some(current.etag) || e.next_run_at.is_none();
            // 26.11 rule 9: a due time later than now plus `every` comes from a clock that was ahead, or from a step
            // back of the clock. It becomes the next time of the grid.
            let every = doc.alert().every.ms();
            let bound = now.as_millis().saturating_add(i64::try_from(every).unwrap_or(i64::MAX));
            if !at_once && e.next_run_at.is_some_and(|n| n.as_millis() > bound) {
                e.next_run_at = Some(next_on_grid(uid, every, now));
                self.shared.state.metrics.alert.clock_skew.inc(&["runs"]);
            }
            if at_once || e.next_run_at.is_some_and(|n| n <= now) {
                due.push((if at_once { None } else { e.next_run_at }, uid.clone()));
            }
        }
        counts.publish(&self.shared);
        due.sort();
        self.waiting.clear();
        let mut due = due.into_iter();
        for (scheduled, uid) in due.by_ref() {
            let Some(entry) = catalog.get(&uid) else { continue };
            let Some((current, doc)) = valid(entry) else { continue };
            let Ok(permit) = self.slots.clone().try_acquire_owned() else {
                self.waiting.push(Waiting { scheduled, uid, etag: current.etag });
                break;
            };
            self.start_run(uid, doc.clone(), scheduled, permit);
        }
        // The alerts that found no slot wait for the end of a run (see `next_end`), and not for the next tick.
        for (scheduled, uid) in due {
            if let Some((current, _)) = catalog.get(&uid).and_then(|e| valid(e)) {
                self.waiting.push(Waiting { scheduled, uid, etag: current.etag });
            }
        }
        Ok(())
    }

    /// Whether a run task holds a slot.
    pub fn has_runs(&self) -> bool {
        !self.runs.is_empty()
    }

    /// Waits for the end of one run task, takes its result, and starts the alerts that wait for a slot. A run takes a few
    /// milliseconds, and the tick comes each `SCHEDULER_TICK`: with no start between two ticks, the leader could start at
    /// most `alerting.max_concurrent_evaluations` runs each tick, whatever the time of a run. Cancel safe: the wait is
    /// the only point where the future yields.
    pub async fn next_end(&mut self) -> Result<(), Lost> {
        if let Some(done) = self.runs.join_next_with_id().await {
            self.finished(done)?;
            self.start_waiting();
        }
        Ok(())
    }

    /// Starts the alerts of `waiting` while a slot is free, in the order of the tick. An alert whose entry changed since
    /// the tick is left to the next tick, which takes the decision of 26.11 rule 3 on the current catalog.
    fn start_waiting(&mut self) {
        if self.shared.state.stopping() {
            self.waiting.clear();
            return;
        }
        let now = self.shared.clock.wall();
        let mut waiting = std::mem::take(&mut self.waiting).into_iter();
        for w in waiting.by_ref() {
            let Some(entry) = hune_store::Uid::parse(&w.uid).ok().and_then(|uid| self.shared.catalog.alert(&uid))
            else {
                continue;
            };
            let Some((current, doc)) = valid(&entry) else { continue };
            // The same test as the tick: the entry has not changed, and it is still due.
            let still_due = self.entries.get(&w.uid).is_some_and(|e| {
                let at_once = e.run_etag != Some(current.etag) || e.next_run_at.is_none();
                let scheduled = if at_once { None } else { e.next_run_at };
                !e.running
                    && e.applied == applied_of(&entry)
                    && scheduled == w.scheduled
                    && (at_once || scheduled.is_some_and(|n| n <= now))
            });
            if current.etag != w.etag || !doc.alert().enabled || !still_due {
                continue;
            }
            let Ok(permit) = self.slots.clone().try_acquire_owned() else {
                self.waiting.push(w);
                break;
            };
            self.start_run(w.uid, doc.clone(), w.scheduled, permit);
        }
        self.waiting.extend(waiting);
    }

    /// The end of a run task. A task that panicked wrote nothing: its alert is free, as after a dropped run.
    fn finished(&mut self, done: Result<(tokio::task::Id, RunDone), tokio::task::JoinError>) -> Result<(), Lost> {
        let id = match &done {
            Ok((id, _)) => *id,
            Err(e) => e.id(),
        };
        let uid = self.run_uids.remove(&id);
        let Ok((_, done)) = done else {
            if let Some(e) = uid.and_then(|uid| self.entries.get_mut(&uid)) {
                e.running = false;
            }
            return Ok(());
        };
        if let Some(e) = self.entries.get_mut(&done.uid) {
            e.running = false;
            if let Some((etag, next)) = done.written {
                e.run_etag = Some(etag);
                e.next_run_at = Some(next);
            }
        }
        match done.lost {
            Some(lost) => Err(lost),
            None => Ok(()),
        }
    }

    /// Starts one run in a task that keeps its slot until its write commits or fails (26.11 rule 4).
    fn start_run(
        &mut self,
        uid: String,
        doc: Arc<CanonicalAlert>,
        scheduled: Option<UtcMillis>,
        permit: OwnedSemaphorePermit,
    ) {
        if let Some(e) = self.entries.get_mut(&uid) {
            e.running = true;
        }
        let shared = self.shared.clone();
        let queue = self.queue.clone();
        let task_uid = uid.clone();
        let handle = self.runs.spawn(async move {
            let _permit = permit;
            let _in_flight = InFlight::new(&shared);
            one_run(&shared, &queue, task_uid, doc, scheduled).await
        });
        self.run_uids.insert(handle.id(), uid);
    }

    /// The class C checks of 22.5 on the current version, one time for each uid and etag, and the folder at each
    /// tick (26.11 rule 10). A fault writes the record `not_run` one time for each etag and code (rules 11 and 12).
    /// After a fault, an alert that passes is due at once (rule 7). It gives `true` when the alert fails a check.
    async fn check(
        &mut self,
        uid: &str,
        folder: &FolderId,
        doc: &Arc<CanonicalAlert>,
        folders: &BTreeSet<FolderId>,
    ) -> Result<bool, Lost> {
        let etag = *doc.etag();
        let e = self.entries.entry(uid.to_owned()).or_default();
        if e.checked.as_ref().is_none_or(|(checked, _)| *checked != etag) {
            let view = ConfigChecks::new(&self.shared.state.config, &self.shared.keys);
            let (errors, _) = check_class_c(doc.alert(), &view);
            let fault = errors.first().and_then(|err| CheckFault::of(doc.alert(), folder.as_str(), err));
            e.checked = Some((etag, fault));
        }
        let class_c = e.checked.as_ref().and_then(|(_, f)| f.clone());
        let fault = class_c.or_else(|| {
            (!folders.contains(folder))
                .then(|| CheckFault::of(doc.alert(), folder.as_str(), &folder_gone(folder.as_str())))
                .flatten()
        });
        let Some(fault) = fault else {
            if e.fault_written.take().is_some() {
                e.next_run_at = None;
            }
            return Ok(false);
        };
        if e.running || e.fault_written == Some((etag, fault.code())) {
            return Ok(true);
        }
        if !write_check_fault(&self.shared, &self.queue, doc.alert(), &etag, &fault).await? {
            // The record is not written: the next tick writes it again.
            return Ok(true);
        }
        let now = self.shared.clock.wall();
        let e = self.entries.entry(uid.to_owned()).or_default();
        e.fault_written = Some((etag, fault.code()));
        e.run_etag = Some(etag);
        e.next_run_at = Some(now);
        Ok(true)
    }

    /// The reconcile of the changes of the catalog (25.14, 26.11 rules 2 and 15), in the reconcile slot, one alert
    /// at a time. An alert with a run in flight waits for the next tick, so a run never writes after a removal. A
    /// change whose removal did not apply keeps the content before it, so the next tick applies it again.
    async fn reconcile(&mut self, catalog: &BTreeMap<String, Arc<AlertEntry>>) -> Result<(), Lost> {
        let gone: Vec<String> = self
            .entries
            .iter()
            .filter(|(uid, e)| e.applied.is_some() && !e.running && !catalog.contains_key(*uid))
            .map(|(uid, _)| uid.clone())
            .collect();
        for uid in gone {
            let applied = self.entries.get(&uid).and_then(|e| e.applied.clone());
            if let Some(applied) = applied
                && !self.apply_changes(&uid, &applied, None).await?
            {
                continue;
            }
            self.entries.remove(&uid);
        }
        for (uid, entry) in catalog {
            // 25.14 rule 11, 26.11 rule 13: an invalid entry applies no row: the leader keeps its last content.
            let Some(now) = applied_of(entry) else { continue };
            let e = self.entries.entry(uid.clone()).or_default();
            if e.running {
                continue;
            }
            match e.applied.clone() {
                // A new alert, a create or the restore of a deleted alert: no row (25.14).
                None => e.applied = Some(now),
                Some(before) if before == now => {}
                Some(before) => {
                    if self.apply_changes(uid, &before, Some(&now)).await?
                        && let Some(e) = self.entries.get_mut(uid)
                    {
                        e.applied = Some(now);
                    }
                }
            }
        }
        Ok(())
    }

    /// Applies the changes from the content `before` to the content `now` (`None`: the alert left the catalog). An
    /// alert of the primary store applies its versions after `before.version`, in version order (26.11 rule 2). An
    /// alert with no version, or whose versions are gone, compares the two contents (25.14 rules 10 and 12). It gives
    /// `false` when a removal did not apply: it stops there, and the next tick starts again from `before`. A removal
    /// that applied before it changes nothing the second time, because the alert has no state then.
    async fn apply_changes(&mut self, uid: &str, before: &Applied, now: Option<&Applied>) -> Result<bool, Lost> {
        let mut enabled = before.enabled;
        let mut present = true;
        let versions = self.versions_after(uid, before.version, now.map(|n| n.version)).await;
        if versions.is_empty() {
            let reason = match now {
                None => Some(LeaveReason::Deleted),
                Some(n) if enabled && !n.enabled => Some(LeaveReason::Disabled),
                Some(_) => None,
            };
            if let Some(reason) = reason {
                return self.remove_state(uid, reason).await;
            }
            return Ok(true);
        }
        let last = versions.last().map(|v| v.0);
        for (number, kind) in versions {
            let next = match kind {
                VersionKind::Delete => {
                    if present && !self.remove_state(uid, LeaveReason::Deleted).await? {
                        return Ok(false);
                    }
                    present = false;
                    continue;
                }
                VersionKind::Disable => false,
                VersionKind::Enable => true,
                VersionKind::Move => enabled,
                // The last version is the current content of the catalog.
                _ if Some(number) == last && now.is_some() => now.is_some_and(|n| n.enabled),
                _ => self.enabled_of(uid, number).await.unwrap_or(enabled),
            };
            if present && enabled && !next && !self.remove_state(uid, LeaveReason::Disabled).await? {
                return Ok(false);
            }
            present = true;
            enabled = next;
        }
        if now.is_none() && present {
            return self.remove_state(uid, LeaveReason::Deleted).await;
        }
        Ok(true)
    }

    /// The versions of an alert after `after` and up to `upto`, the version of the catalog, in version order: at most
    /// `history_keep` of them, from the primary store (26.11 rule 2). A version that the store wrote after the poll of
    /// the catalog waits for the next poll, so the leader applies each version one time, with the content that it
    /// runs. `upto` = `None` (the alert left the catalog) keeps each later version. An alert with no version, and a
    /// failed read, give none.
    async fn versions_after(&self, uid: &str, after: u64, upto: Option<u64>) -> Vec<(u64, VersionKind)> {
        if after == 0 {
            return Vec::new();
        }
        let Ok(key) = hune_store::Uid::parse(uid).map(DocKey::alert) else { return Vec::new() };
        let keep = self.shared.state.config.storage.postgres.as_ref().and_then(|p| p.history_keep).unwrap_or(1);
        let Ok(mut list) = self.shared.stores.history(&key, None, keep).await else { return Vec::new() };
        list.retain(|v| v.version > after && upto.is_none_or(|u| v.version <= u));
        list.sort_by_key(|v| v.version);
        list.into_iter().map(|v| (v.version, v.kind)).collect()
    }

    /// The member `enabled` of a stored version. `None` when the version cannot be read.
    async fn enabled_of(&self, uid: &str, version: u64) -> Option<bool> {
        let key = DocKey::alert(hune_store::Uid::parse(uid).ok()?);
        let v = self.shared.stores.version(&key, version).await.ok()?;
        let bytes = v.bytes?;
        Some(read_stored_alert(&bytes, None).ok()?.alert.alert().enabled)
    }
}

/// A run in `hune_alert_runs_in_flight` (26.20), until the end of its task: a run that ends, panics or is cancelled
/// at the end of the leadership.
struct InFlight<'a>(&'a crate::metrics::Gauge);

impl<'a> InFlight<'a> {
    fn new(shared: &'a Shared) -> InFlight<'a> {
        let gauge = &shared.state.metrics.alert.runs_in_flight;
        gauge.add(1);
        InFlight(gauge)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.add(-1);
    }
}

/// One run and its write (24.1). The start time `t` is `wall()` and the deadline starts on `mono()` (24.2).
async fn one_run(
    shared: &Arc<Shared>,
    queue: &SessionQueue,
    uid: String,
    doc: Arc<CanonicalAlert>,
    scheduled: Option<UtcMillis>,
) -> RunDone {
    let started = Instant::now();
    #[cfg(test)]
    tests_hook::panic_once(&uid);
    let t = shared.clock.wall();
    if let Some(at) = scheduled {
        let lag = (t.as_millis() - at.as_millis()).max(0);
        shared.state.metrics.alert.run_lag.observe(&[], lag as f64 / 1000.0);
    }
    let outcome = match run_alert(shared, doc.clone(), t, started).await {
        RunResult::Done(outcome) => outcome,
        RunResult::Dropped => return RunDone { uid, written: None, lost: None },
    };
    let duration_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    let next = next_on_grid(&uid, doc.alert().every.ms(), shared.clock.wall());
    let etag = *doc.etag();
    let run = Run { alert: doc.alert(), etag: &etag, t, duration_ms, next_run_at: next, instance: shared.instance };
    match write_run(shared, queue, &uid, &run, &outcome).await {
        Ok(()) => RunDone { uid, written: Some((etag, next)), lost: None },
        Err(lost) => RunDone { uid, written: None, lost: Some(lost) },
    }
}

/// The alerts of the catalog for each value of the label `state` of `hune_alert_alerts` (26.20).
#[derive(Debug, Default)]
struct Counts {
    enabled: i64,
    disabled: i64,
    not_run: i64,
    invalid: i64,
}

impl Counts {
    fn publish(&self, shared: &Shared) {
        let g = &shared.state.metrics.alert.alerts;
        g.set(&["enabled"], self.enabled);
        g.set(&["disabled"], self.disabled);
        g.set(&["not_run"], self.not_run);
        g.set(&["invalid"], self.invalid);
    }
}

/// The fault hook of the tests (32.1 rule 3): a run task that panics.
#[cfg(test)]
pub(crate) mod tests_hook {
    use std::sync::{Mutex, PoisonError};

    /// The uids whose next run panics, one time each. A uid keeps the hook of one test apart from the runs of the other
    /// tests of the binary.
    pub static PANIC_RUN: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Panics when the hook holds the uid, and disarms it.
    pub fn panic_once(uid: &str) {
        let armed = {
            let mut armed = PANIC_RUN.lock().unwrap_or_else(PoisonError::into_inner);
            let at = armed.iter().position(|u| u == uid);
            at.map(|i| armed.remove(i)).is_some()
        };
        assert!(!armed, "the test hook makes the run of {uid} panic");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offset_is_the_first_8_bytes_of_the_sha_256_of_the_uid() {
        // SHA-256 of "api-errors" starts with these 8 bytes (computed with the crate sha2 in the test).
        let digest = Sha256::digest(b"api-errors");
        let n = u64::from_be_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ]);
        assert_eq!(grid_offset("api-errors", 60_000), n % 60_000);
        assert!(grid_offset("api-errors", 60_000) < 60_000);
        assert_eq!(grid_offset("x", 1), 0);
    }

    #[test]
    fn the_next_time_is_the_first_time_of_the_grid_after_the_end() {
        let uid = "replication-delay";
        let every = 30_000;
        let offset = i64::try_from(grid_offset(uid, every)).unwrap();
        // 1796126700000 is a multiple of 30,000: the time of the grid with k = 59,870,890 is this time plus the offset.
        let base = 1_796_126_700_000 + offset;
        // An end on a time of the grid gives the next time.
        assert_eq!(next_on_grid(uid, every, UtcMillis::from_millis(base)).as_millis(), base + 30_000);
        // An end 1 ms before a time of the grid gives that time.
        assert_eq!(next_on_grid(uid, every, UtcMillis::from_millis(base - 1)).as_millis(), base);
        // A run longer than `every` skips the times that it covers (26.11 rule 6).
        assert_eq!(next_on_grid(uid, every, UtcMillis::from_millis(base + 95_000)).as_millis(), base + 120_000);
        // Each result is on the grid.
        for end in [0i64, 1, 29_999, 1_796_126_712_345] {
            let n = next_on_grid(uid, every, UtcMillis::from_millis(end)).as_millis();
            assert_eq!((n - offset).rem_euclid(30_000), 0);
            assert!(n > end && n <= end + 30_000);
        }
    }
}
