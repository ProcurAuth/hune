// SPDX-License-Identifier: MIT OR Apache-2.0
//! The retention task of 26.9. Each delete batch is one transaction of the queue of 26.10 rule 7, so the other
//! transactions go on between two batches. One run of the task deletes the batches of a rule until a batch is not
//! full, or until it did the cap N of the rule (26.9 rule 3).

use super::{DISPATCH_BATCH, Lost, LostReason, RETENTION_BATCH_INCIDENTS, RETENTION_BATCH_ROWS, SessionQueue, Shared};
use crate::config::LogLevel;
use hune_store::postgres::alert_state::{RetentionRule, StateError};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `MAX_SILENCES_PER_HOUR` of 30.21: the silences of one alert or one folder in one hour.
const MAX_SILENCES_PER_HOUR: f64 = 60.0;
/// The bound of the series rows of one alert, in units of `alerting.max_series` (26.2).
const MAX_SERIES_ROWS_FACTOR: f64 = 4.0;

/// The numbers of 26.9 that the caps read, in seconds and rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inputs {
    /// A: `MAX_ALERTS`.
    pub alerts: f64,
    /// S: `alerting.max_series`.
    pub max_series: f64,
    /// E: `alerting.min_interval` in seconds.
    pub min_interval: f64,
    /// P: the shortest period of poll of the stores, in seconds.
    pub poll: f64,
    /// `RETENTION_PERIOD` in seconds.
    pub period: f64,
    /// `DISPATCH_TICK` in seconds.
    pub dispatch_tick: f64,
    /// `MAX_FOLDERS`.
    pub folders: f64,
}

/// The rows of one batch of a rule: B.
fn batch_of(rule: RetentionRule) -> i64 {
    if rule == RetentionRule::Incidents { RETENTION_BATCH_INCIDENTS } else { RETENTION_BATCH_ROWS }
}

/// W: the highest number of rows that one second adds to the table of a rule (26.9).
pub fn rows_per_second(rule: RetentionRule, i: &Inputs) -> f64 {
    let r = i.alerts / i.min_interval + i.alerts / i.poll;
    let dispatch = DISPATCH_BATCH as f64 / i.dispatch_tick;
    match rule {
        RetentionRule::Values => i.alerts * i.max_series / i.min_interval,
        RetentionRule::RunLog => r,
        RetentionRule::Transitions => r * ((MAX_SERIES_ROWS_FACTOR + 1.0) * i.max_series + 300.0) + 2.0 * dispatch,
        RetentionRule::Incidents => 2.0 * r,
        RetentionRule::PairRows => 64.0 * r + dispatch,
        RetentionRule::Silences => (i.alerts + i.folders) * MAX_SILENCES_PER_HOUR / 3_600.0,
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
            let n = (2.0 * rows_per_second(rule, i) * i.period / batch_of(rule) as f64).ceil();
            // A cap above the range of u64 is no cap: the rate of the server is the real limit (26.9 rule 5).
            let n = if n.is_finite() && n < u64::MAX as f64 { n.max(1.0) as u64 } else { u64::MAX };
            caps.insert(rule.table(), n);
        }
        Caps(caps)
    }

    /// The caps of the keys of the leader, at its start.
    pub fn of(shared: &Shared) -> Caps {
        let secs = |d: Duration| d.as_secs_f64().max(0.001);
        Caps::compute(&Inputs {
            alerts: hune_store::MAX_ALERTS as f64,
            max_series: f64::from(shared.keys.max_series),
            min_interval: secs(shared.keys.min_interval),
            poll: secs(shared.stores.poll_interval()),
            period: secs(shared.timing.retention_period),
            dispatch_tick: secs(shared.timing.dispatch_tick),
            folders: hune_store::MAX_FOLDERS as f64,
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
    lag(shared, queue).await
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
            alerts: 1_000.0,
            max_series: 1_000.0,
            min_interval: 30.0,
            poll: 5.0,
            period: 60.0,
            dispatch_tick: 1.0,
            folders: 1_000.0,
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
        let caps = Caps::compute(&Inputs { max_series: 10_000.0, min_interval: 1.0, ..reference() });
        assert_eq!(caps.of_rule(RetentionRule::Values), 1_200_000);
    }

    #[test]
    fn each_rule_has_the_w_of_its_row() {
        let i = reference();
        let r = 1_000.0 / 30.0 + 1_000.0 / 5.0;
        assert!((rows_per_second(RetentionRule::RunLog, &i) - r).abs() < 1e-9);
        assert!((rows_per_second(RetentionRule::Incidents, &i) - 2.0 * r).abs() < 1e-9);
        assert!((rows_per_second(RetentionRule::Transitions, &i) - (r * (5.0 * 1_000.0 + 300.0) + 128.0)).abs() < 1e-6);
        assert!((rows_per_second(RetentionRule::PairRows, &i) - (64.0 * r + 64.0)).abs() < 1e-9);
        assert!((rows_per_second(RetentionRule::Silences, &i) - 2_000.0 * 60.0 / 3_600.0).abs() < 1e-9);
        // The incidents have batches of 100: N = ceil(2 x 2R x 60 / 100).
        let caps = Caps::compute(&i);
        assert_eq!(caps.of_rule(RetentionRule::Incidents), (2.0 * 2.0 * r * 60.0 / 100.0_f64).ceil() as u64);
    }
}
