// SPDX-License-Identifier: MIT OR Apache-2.0
//! The probe of a Prometheus source (8d.11): P0 `buildinfo`, P1 `vector(1)` and P2 `flags`.
//!
//! The checks run in this order within one deadline of `connect_timeout` plus 5 s. The first failure gives the
//! state and the reason, and the later checks do not run. The reason names the check, for example `P2:
//! web.enable-admin-api`. A Prometheus source never writes `source.version_unsupported`.

use std::time::Duration;

use hune_core::prom::{ProbeFault, check_buildinfo, check_flags, check_vector_one};
use tokio::time::Instant;

use crate::config::PromFlagsCheck;
use crate::prometheus::client::{Backend, PromClient, PromError, PromErrorClass};
use crate::prometheus::request::PromRequest;
use crate::types::SourceState;

/// The wait after `connect_timeout` before the deadline of the whole probe (8d.11).
pub(crate) const PROBE_MARGIN: Duration = Duration::from_secs(5);

/// The most bytes of the answer of a probe request. It does not depend on `max_result_bytes`: the answer of
/// `flags` of Prometheus 3.16.0 has about 6 KiB, and a key below that must not break the probe.
const PROBE_BODY_CAP: u64 = 1 << 20;

/// The deadline of the whole probe.
pub(crate) fn probe_deadline(connect_timeout: Duration) -> Duration {
    connect_timeout + PROBE_MARGIN
}

/// The result of one probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub state: SourceState,
    pub version: Option<String>,
    /// The reason, with the check. `None` for the state `up`.
    pub detail: Option<String>,
}

impl Outcome {
    fn misconfigured(version: Option<String>, detail: String) -> Outcome {
        Outcome { state: SourceState::Misconfigured, version, detail: Some(detail) }
    }

    fn down(version: Option<String>, detail: String) -> Outcome {
        Outcome { state: SourceState::Down, version, detail: Some(detail) }
    }
}

/// The settings of the probe.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ProbeConfig {
    pub connect_timeout: Duration,
    pub flags_check: PromFlagsCheck,
}

fn from_client_error(check: &str, version: Option<String>, e: PromError) -> Outcome {
    match e.class {
        // The text of `rustls` holds the names of the certificate: the reason has the class only (L1-06).
        PromErrorClass::Certificate => {
            Outcome::misconfigured(version, format!("{check}: the certificate of the source failed the check"))
        }
        PromErrorClass::Redirect => Outcome::misconfigured(
            version,
            format!("{check}: the source answered with the HTTP status {}", e.status.unwrap_or(302)),
        ),
        PromErrorClass::Encoding | PromErrorClass::TooLarge => {
            Outcome::misconfigured(version, format!("{check}: {}", e.message))
        }
        PromErrorClass::Timeout => Outcome::down(version, format!("{check}: the probe passed its deadline")),
        PromErrorClass::Network | PromErrorClass::Tls | PromErrorClass::Closed | PromErrorClass::Request => {
            Outcome::down(version, format!("{check}: {}", e.message))
        }
    }
}

/// A status that the server gave and that a retry does not change is a misconfiguration: 3xx, and 4xx except
/// 408 and 429. Another status is `down`.
fn from_fault(check: &str, version: Option<String>, fault: ProbeFault) -> Outcome {
    match fault {
        ProbeFault::Status { status } => {
            let detail = format!("{check}: the source answered with the HTTP status {status}");
            if (300..500).contains(&status) && status != 408 && status != 429 {
                Outcome::misconfigured(version, detail)
            } else {
                Outcome::down(version, detail)
            }
        }
        ProbeFault::Shape { message } => Outcome::misconfigured(version, message),
        ProbeFault::Flag { name } => Outcome::misconfigured(version, format!("P2: {name}")),
    }
}

/// Runs the checks of 8d.11.
pub(crate) async fn run(client: &Backend, cfg: ProbeConfig) -> Outcome {
    let deadline = Instant::now() + probe_deadline(cfg.connect_timeout);
    let cap = PROBE_BODY_CAP;
    // P0.
    let answer = match client.send(&PromRequest::BuildInfo, cap, deadline).await {
        Ok(a) => a,
        Err(e) => return from_client_error("P0", None, e),
    };
    let version = match check_buildinfo(answer.status, answer.content_type.as_deref(), &answer.body) {
        Ok(v) => v,
        Err(f) => return from_fault("P0", None, f),
    };
    // P1: no `time`, so the server takes its own time.
    let timeout_s = u32::try_from(probe_deadline(cfg.connect_timeout).as_secs()).unwrap_or(u32::MAX).max(1);
    let p1 = PromRequest::Query { query: "vector(1)".to_owned(), time: None, timeout_s, limit: 2 };
    let answer = match client.send(&p1, cap, deadline).await {
        Ok(a) => a,
        Err(e) => return from_client_error("P1", Some(version), e),
    };
    if let Err(f) = check_vector_one(answer.status, answer.content_type.as_deref(), &answer.body) {
        return from_fault("P1", Some(version), f);
    }
    // P2: only with `flags_check = "required"`.
    if cfg.flags_check == PromFlagsCheck::Required {
        let answer = match client.send(&PromRequest::Flags, cap, deadline).await {
            Ok(a) => a,
            Err(e) => return from_client_error("P2", Some(version), e),
        };
        if let Err(f) = check_flags(answer.status, answer.content_type.as_deref(), &answer.body) {
            return from_fault("P2", Some(version), f);
        }
    }
    Outcome { state: SourceState::Up, version: Some(version), detail: None }
}
