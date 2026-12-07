// SPDX-License-Identifier: MIT OR Apache-2.0
//! The retention task of 26.9. Each delete batch is one transaction of the queue of 26.10 rule 7, so the other
//! transactions go on between two batches. One run of the task deletes the batches of a rule until a batch is not
//! full, or until it did the cap N of the rule (26.9 rule 3).

use super::{DISPATCH_BATCH, Lost, LostReason, RETENTION_BATCH_INCIDENTS, RETENTION_BATCH_ROWS, SessionQueue, Shared};
use crate::config::LogLevel;
use hune_store::state::{RetentionRule, StateError};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `MAX_SILENCES_PER_HOUR` of 30.21: the silences of one alert or one folder in one hour. The routes own the value.
const MAX_SILENCES_PER_HOUR: u128 = crate::server::alerts::limits::MAX_SILENCES_PER_HOUR.unsigned_abs() as u128;
/// The bound of the series rows of one alert, in units of `alerting.max_series` (26.2).
const MAX_SERIES_ROWS_FACTOR: u128 = hune_core::alert::state::MAX_SERIES_ROWS_FACTOR as u128;

/// The numbers of 26.9 that the caps read. The durations are in milliseconds, so the caps are exact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inputs {
    /// A: `MAX_ALERTS`.
    pub alerts: u128,
    /// S: `alerting.max_series`.
    pub max_series: u128,
    /// E: `alerting.min_interval`.
    pub min_interval_ms: u128,
    /// P: the shortest period of poll of the stores.
    pub poll_ms: u128,
    /// `RETENTION_PERIOD`.
    pub period_ms: u128,
    /// `DISPATCH_TICK`.
    pub dispatch_tick_ms: u128,
    /// `MAX_FOLDERS`.
    pub folders: u128,
}

/// A positive rational number: the arithmetic of the caps has no rounding before the last step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratio {
    n: u128,
    d: u128,
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Ratio {
    fn new(n: u128, d: u128) -> Ratio {
        let d = d.max(1);
        let g = gcd(n, d);
        Ratio { n: n / g, d: d / g }
    }

    fn int(n: u128) -> Ratio {
        Ratio::new(n, 1)
    }

    fn add(self, o: Ratio) -> Ratio {
        Ratio::new(self.n.saturating_mul(o.d).saturating_add(o.n.saturating_mul(self.d)), self.d.saturating_mul(o.d))
    }

    fn mul(self, o: Ratio) -> Ratio {
        Ratio::new(self.n.saturating_mul(o.n), self.d.saturating_mul(o.d))
    }

    /// The smallest whole number that is not below the value.
    fn ceil(self) -> u128 {
        self.n.div_ceil(self.d)
    }
}

/// The rows of one batch of a rule: B.
fn batch_of(rule: RetentionRule) -> i64 {
    if rule == RetentionRule::Incidents { RETENTION_BATCH_INCIDENTS } else { RETENTION_BATCH_ROWS }
}

/// W: the highest number of rows that one second adds to the table of a rule (26.9).
pub fn rows_per_second(rule: RetentionRule, i: &Inputs) -> Ratio {
    let per_second = |count: u128, ms: u128| Ratio::new(count.saturating_mul(1_000), ms);
    // R = A / E + A / P: the most runs and checks of one second.
    let r = per_second(i.alerts, i.min_interval_ms).add(per_second(i.alerts, i.poll_ms));
    let dispatch = per_second(u128::from(DISPATCH_BATCH), i.dispatch_tick_ms);
    match rule {
        RetentionRule::Values => per_second(i.alerts.saturating_mul(i.max_series), i.min_interval_ms),
        RetentionRule::RunLog => r,
        RetentionRule::Transitions => {
            let per_run = Ratio::int((MAX_SERIES_ROWS_FACTOR + 1).saturating_mul(i.max_series).saturating_add(300));
            r.mul(per_run).add(Ratio::int(2).mul(dispatch))
        }
        RetentionRule::Incidents => Ratio::int(2).mul(r),
        RetentionRule::PairRows => Ratio::int(64).mul(r).add(dispatch),
        RetentionRule::Silences => {
            Ratio::new(i.alerts.saturating_add(i.folders).saturating_mul(MAX_SILENCES_PER_HOUR), 3_600)
        }
    }
}

/// The cap N of each rule: N = ceil(2 x W x `RETENTION_PERIOD` / B) (26.9 rule 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caps(BTreeMap<&'static str, u64>);

impl Caps {
    /// The caps of the inputs.
    pub fn compute(i: &Inputs) -> Caps {
        let mut caps = BTreeMap::new();
        for rule in RetentionRule::ALL {
            let batch = u128::try_from(batch_of(rule)).unwrap_or(1);
            let n = Ratio::int(2).mul(rows_per_second(rule, i)).mul(Ratio::new(i.period_ms, 1_000 * batch)).ceil();
            caps.insert(rule.table(), u64::try_from(n).unwrap_or(u64::MAX).max(1));
        }
        Caps(caps)
    }

    /// The caps of the keys of the leader, at its start.
    pub fn of(shared: &Shared) -> Caps {
        let ms = |d: Duration| d.as_millis().max(1);
        Caps::compute(&Inputs {
            alerts: hune_store::MAX_ALERTS as u128,
            max_series: u128::from(shared.keys.max_series),
            min_interval_ms: ms(shared.keys.min_interval),
            poll_ms: ms(shared.store.poll_interval()),
            period_ms: ms(shared.timing.retention_period),
            dispatch_tick_ms: ms(shared.timing.dispatch_tick),
            folders: hune_store::MAX_FOLDERS as u128,
        })
    }

    /// The cap of a rule.
    pub fn of_rule(&self, rule: RetentionRule) -> u64 {
        self.0.get(rule.table()).copied().unwrap_or(1)
    }
}

/// The key of a rule, or `None` for the rows of the pairs, which have a count and no key.
fn key_of(shared: &Shared, rule: RetentionRule) -> Option<Duration> {
    let k = &shared.keys;
    match rule {
        RetentionRule::Values | RetentionRule::RunLog => Some(k.value_retention),
        RetentionRule::Transitions => Some(k.transition_retention),
        RetentionRule::Incidents | RetentionRule::Silences => Some(k.incident_retention),
        RetentionRule::PairRows => None,
    }
}

fn system_time(t: hune_core::time::UtcMillis) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(u64::try_from(t.as_millis()).unwrap_or(0))
}

/// One delete batch in one transaction. An error that leaves the session usable repeats it `WRITE_RETRY` times.
/// `Ok(None)`: a batch that the same input fails again; the rule stops for this run.
async fn batch(queue: &SessionQueue, rule: RetentionRule, cutoff: SystemTime) -> Result<Option<u64>, Lost> {
    let mut repeats = 0;
    loop {
        let result: Result<u64, (StateError, bool)> = async {
            let mut session = queue.lock().await;
            let mut tx = session.begin().await.map_err(|e| (e, false))?;
            let n = tx.retention_batch(rule, cutoff, batch_of(rule)).await.map_err(|e| (e, false))?;
            tx.commit().await.map_err(|e| (e, true))?;
            Ok(n)
        }
        .await;
        match result {
            Ok(n) => return Ok(Some(n)),
            Err((e, true)) => return Err(Lost::of(LostReason::WriteFailed, &e)),
            Err((e, false)) if e.ends_session() => return Err(Lost::of(LostReason::SessionLost, &e)),
            Err((e, false)) if e.is_retryable() && repeats < super::WRITE_RETRY => repeats += 1,
            Err((e, false)) if e.is_retryable() => return Err(Lost::of(LostReason::WriteFailed, &e)),
            Err(_) => return Ok(None),
        }
    }
}

/// One run of the retention task (26.9), then the gauge `hune_alert_retention_lag_seconds` of each table (26.20).
pub async fn run_once(shared: &Shared, queue: &SessionQueue, caps: &Caps) -> Result<(), Lost> {
    let metrics = &shared.state.metrics.alert;
    for rule in RetentionRule::ALL {
        let cap = caps.of_rule(rule);
        let mut done = 0u64;
        while done < cap {
            let now = system_time(shared.clock.wall());
            let cutoff = key_of(shared, rule).map_or(now, |k| now.checked_sub(k).unwrap_or(UNIX_EPOCH));
            let Some(deleted) = batch(queue, rule, cutoff).await? else {
                metrics.state_write_failures.inc();
                break;
            };
            done += 1;
            if deleted > 0 {
                metrics.retention_deleted.add(&[rule.table()], deleted);
                shared
                    .state
                    .logger
                    .event(LogLevel::Debug, "alerting.retention")
                    .field("table", rule.table())
                    .field("deleted", deleted)
                    .emit();
            }
            if deleted < u64::try_from(batch_of(rule)).unwrap_or(u64::MAX) {
                break;
            }
        }
    }
    maintain(shared, queue).await?;
    lag(shared, queue).await
}

/// The work of the backend after a retention run (26.9, 26.1b): nothing for PostgreSQL. For the SQLite file it is the
/// incremental vacuum and the checkpoint of the log, so the file and its `-wal` file do not grow without bound. A
/// failure that leaves the session usable counts as a failed state write: the next run does the work again.
async fn maintain(shared: &Shared, queue: &SessionQueue) -> Result<(), Lost> {
    let mut session = queue.lock().await;
    match session.after_retention().await {
        Ok(()) => Ok(()),
        Err(e) if e.ends_session() => Err(Lost::of(LostReason::SessionLost, &e)),
        Err(_) => {
            shared.state.metrics.alert.state_write_failures.inc();
            Ok(())
        }
    }
}

/// The age of the oldest row of each table minus its key, or 0 (26.20). The reads use the indexes of 26.8.
async fn lag(shared: &Shared, queue: &SessionQueue) -> Result<(), Lost> {
    let now = shared.clock.wall();
    let mut oldest: Vec<(RetentionRule, Option<hune_core::time::UtcMillis>)> = Vec::new();
    {
        let mut session = queue.lock().await;
        let mut tx = session.begin().await.map_err(|e| Lost::of(LostReason::SessionLost, &e))?;
        for rule in RetentionRule::ALL {
            if rule == RetentionRule::PairRows {
                continue;
            }
            match tx.oldest(rule).await {
                Ok(t) => oldest.push((rule, t)),
                Err(e) if e.ends_session() => return Err(Lost::of(LostReason::SessionLost, &e)),
                Err(_) => return Ok(()),
            }
        }
    }
    for (rule, t) in oldest {
        let key = key_of(shared, rule).unwrap_or_default();
        let lag = t.map_or(0, |t| {
            let age_ms = now.as_millis() - t.as_millis();
            let over = age_ms - i64::try_from(key.as_millis()).unwrap_or(i64::MAX);
            over.max(0) / 1000
        });
        shared.state.metrics.alert.retention_lag.set(&[rule.table()], lag);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference() -> Inputs {
        Inputs {
            alerts: 1_000,
            max_series: 1_000,
            min_interval_ms: 30_000,
            poll_ms: 5_000,
            period_ms: 60_000,
            dispatch_tick_ms: 1_000,
            folders: 1_000,
        }
    }

    #[test]
    fn the_cap_of_the_values_is_4000_batches_with_the_reference_values() {
        // 26.9 rule 4: S = 1000 and E = 30 s give W = 1,000 x 1,000 / 30 and N = 4,000.
        let caps = Caps::compute(&reference());
        assert_eq!(caps.of_rule(RetentionRule::Values), 4_000);
    }

    #[test]
    fn the_cap_of_the_values_at_the_bounds_of_the_keys_is_1200000() {
        // 26.9 rule 4: S = 10000 and E = 1 s give W = 10,000,000 and N = 1,200,000.
        let caps = Caps::compute(&Inputs { max_series: 10_000, min_interval_ms: 1_000, ..reference() });
        assert_eq!(caps.of_rule(RetentionRule::Values), 1_200_000);
    }

    #[test]
    fn each_rule_has_the_w_of_its_row() {
        let i = reference();
        // R = 1000 / 30 + 1000 / 5 = 700 / 3.
        let r = Ratio::new(700, 3);
        assert_eq!(rows_per_second(RetentionRule::RunLog, &i), r);
        assert_eq!(rows_per_second(RetentionRule::Incidents, &i), Ratio::new(1_400, 3));
        assert_eq!(rows_per_second(RetentionRule::Transitions, &i), Ratio::new(700 * 5_300 + 3 * 128, 3));
        assert_eq!(rows_per_second(RetentionRule::PairRows, &i), Ratio::new(64 * 700 + 3 * 64, 3));
        assert_eq!(rows_per_second(RetentionRule::Silences, &i), Ratio::new(2_000 * 60, 3_600));
        // The incidents have batches of 100: N = ceil(2 x 1400/3 x 60 / 100) = ceil(560) = 560.
        let caps = Caps::compute(&i);
        assert_eq!(caps.of_rule(RetentionRule::Incidents), 560);
        // The run log: N = ceil(2 x 700/3 x 60 / 1000) = ceil(28) = 28.
        assert_eq!(caps.of_rule(RetentionRule::RunLog), 28);
        // The silences: W = 100/3, N = ceil(2 x 100/3 x 60 / 1000) = ceil(4) = 4.
        assert_eq!(caps.of_rule(RetentionRule::Silences), 4);
    }
}
