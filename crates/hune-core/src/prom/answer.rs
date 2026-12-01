// SPDX-License-Identifier: MIT OR Apache-2.0
//! The decoder of an answer of a Prometheus source and the frame builder (7.57, 7.58, 8d.6). Pure: no I/O.
//!
//! The checks run in the order of 8d.6: the shape, the number of series, the warnings, the rows and the bytes of
//! the frame. The reader stops at once, before the end of the answer, at row number `R + 1`, at label name number
//! 257, and when its decoded answer passes `max_result_bytes`. The reader of the JSON is in [`crate::prom::wire`]
//! and the frame builders are in [`crate::prom::frame`].

use crate::frame::{Frame, FrameStats};
use crate::prom::frame::{Meta, marks_frame, names_frame, samples_frame, scalar_frame, string_frame};
use crate::prom::plan::PromPlan;
use crate::prom::wire::{
    ErrorBody, FLAG_NAMES, MAX_LABEL_NAMES, Payload, ReadCaps, ReadFault, Series, Shape, read_envelope,
    read_error_body, read_flags, read_version,
};

/// The greatest number of distinct label names in the series of one answer, thus of label columns of its frame
/// (7.57, 8d.6). It is the number of `MAX_FRAME_COLUMNS` of the MongoDB frames (7.16c).
pub const MAX_PROM_LABEL_COLUMNS: usize = MAX_LABEL_NAMES;

/// The bytes that the reader of the probe P1 keeps at most. The answer of `vector(1)` takes less than 200 bytes.
const PROBE_READ_BYTES: u64 = 1 << 20;

/// The caps of one answer and its frame (8d.6). The source computes them from its keys and the effective limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameCaps {
    /// `R`: the effective `max_result_rows`. Row number `R + 1` is the overflow.
    pub max_rows: u64,
    /// The key `max_series`. An answer with more series is the overflow.
    pub max_series: u64,
    /// The key `max_result_bytes`: the bytes of the frame, counted as 8d.6 says.
    pub max_result_bytes: u64,
}

/// Why an answer gives no frame (8d.6, 8d.8). The source maps each variant to a code of 8d.8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerFault {
    /// A status other than 200 with a JSON error body `{"status":"error",...}`. `error_type` is the member
    /// `errorType` when it matches `^[a-z0-9_]{1,32}$`, else `None`. `message` is the first line of the member
    /// `error`, cut at 1,000 bytes at a character boundary, or `None`.
    ServerError { status: u16, error_type: Option<String>, message: Option<String> },
    /// A status other than 200 with no JSON error body, for example a text of a proxy.
    Status { status: u16 },
    /// More series than `max_series` (8d.6). Checked before the warnings and before the rows.
    Series { count: u64 },
    /// More rows than `R` (8d.6). `effective` is `R`. The reader stops at row number `R + 1`.
    Rows { effective: u64 },
    /// The frame is above `max_result_bytes`, or the decoded answer is above it while the reader reads (8d.6).
    ResultBytes,
    /// The series of the answer hold more than [`MAX_PROM_LABEL_COLUMNS`] distinct label names (7.57, 8d.6). The
    /// reader stops at name number 257. The source maps it to `422 query_error` with no `prometheus_error_type`.
    LabelNames,
    /// A non-empty `warnings` (8d.6): the first warning, its first line cut at 1,000 bytes.
    Warnings { message: String },
    /// A sample of a native histogram (7.57).
    NativeHistogram,
    /// An answer that breaks 8d.6: the shape, a number, a time, a duplicate label, the content type. The
    /// message is a fixed English text with no byte of the answer.
    BadResponse { message: String },
    /// A body with the status 200 that is not valid UTF-8 (8d.8: `422 query_error`, no `errorType`). The check
    /// covers the whole body.
    NotUtf8,
}

/// Decodes the answer of the request of `plan` and builds its frame (7.57), or the frame of the marks of 7.58
/// when the plan is a range plan with `marks`. `body` is the whole body, at most `max_result_bytes` bytes: the
/// client stops the read at the cap. The frame gets `query_id`, `stats` and the `interval_ms` of the plan, and
/// `stats.result_bytes` is the count of bytes of the frame.
pub fn decode_frame(
    plan: &PromPlan,
    status: u16,
    content_type: Option<&str>,
    body: &[u8],
    caps: &FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, AnswerFault> {
    let payload = read_payload(plan, status, content_type, body, caps)?;
    build_frame(plan, payload, caps, query_id, stats)
}

/// The same as [`decode_frame`], and it takes the body. The decoder drops the body before it makes the frame, so
/// the memory of one query stays under `2 x max_result_bytes` (8d.6).
pub fn decode_frame_owned(
    plan: &PromPlan,
    status: u16,
    content_type: Option<&str>,
    body: Vec<u8>,
    caps: &FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, AnswerFault> {
    let payload = read_payload(plan, status, content_type, &body, caps)?;
    drop(body);
    build_frame(plan, payload, caps, query_id, stats)
}

/// The checks of 8d.6 that come before the frame: the envelope, the series, the rows of the answer and the warnings.
fn read_payload(
    plan: &PromPlan,
    status: u16,
    content_type: Option<&str>,
    body: &[u8],
    caps: &FrameCaps,
) -> Result<Payload, AnswerFault> {
    if status != 200 {
        return Err(not_ok(status, content_type, body));
    }
    let text = envelope_text(content_type, body)?;
    let shape = match plan {
        PromPlan::Range(_) => Shape::Range,
        PromPlan::Instant(_) => Shape::Instant,
        PromPlan::LabelNames(_) | PromPlan::LabelValues(_) => Shape::Names,
    };
    let read = ReadCaps { max_series: caps.max_series, max_rows: caps.max_rows, max_bytes: caps.max_result_bytes };
    let envelope = read_envelope(text, shape, read).map_err(|f| match f {
        ReadFault::Shape(reason) => bad(reason),
        ReadFault::Rows => AnswerFault::Rows { effective: caps.max_rows },
        ReadFault::Bytes => AnswerFault::ResultBytes,
        ReadFault::LabelNames => AnswerFault::LabelNames,
    })?;
    if !envelope.success {
        return Err(bad("The member status is not success."));
    }
    let Some(payload) = envelope.payload else {
        return Err(bad("The answer has no member data."));
    };
    // The order of 8d.6: the series, then the warnings, then the rows and the bytes of the frame.
    if let Payload::Series { count, .. } = &payload
        && *count > caps.max_series
    {
        return Err(AnswerFault::Series { count: *count });
    }
    // A server that cuts at `limit` adds a warning. A result above `R` rows is the row fault, not the warning.
    let before_warnings = match &payload {
        Payload::Series { count, .. } => *count,
        Payload::Names(names) => names.len() as u64,
        Payload::Scalar(_) | Payload::Text(..) => 0,
    };
    if before_warnings > caps.max_rows {
        return Err(AnswerFault::Rows { effective: caps.max_rows });
    }
    if let Some(message) = envelope.warning {
        return Err(AnswerFault::Warnings { message });
    }
    Ok(payload)
}

/// The frame of a payload (7.57, 7.58), with the checks of the rows and of the bytes.
fn build_frame(
    plan: &PromPlan,
    payload: Payload,
    caps: &FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, AnswerFault> {
    let meta = Meta { query_id, stats, interval_ms: plan.interval_ms() };
    match (plan, payload) {
        (_, Payload::Series { native: true, .. }) => Err(AnswerFault::NativeHistogram),
        (PromPlan::Range(r), Payload::Series { mut series, columns, .. }) => {
            sort_series(&mut series);
            if r.marks {
                // The samples of the answer have the caps of a panel query (7.58, item 7).
                let samples: u64 = series.iter().map(|s| s.samples.len() as u64).sum();
                if samples > caps.max_rows {
                    return Err(AnswerFault::Rows { effective: caps.max_rows });
                }
                marks_frame(&series, &columns, r.step_ms, caps, meta)
            } else {
                samples_frame(&series, &columns, caps, meta)
            }
        }
        (_, Payload::Series { mut series, columns, .. }) => {
            sort_series(&mut series);
            samples_frame(&series, &columns, caps, meta)
        }
        (_, Payload::Scalar(sample)) => scalar_frame(sample, caps, meta),
        (_, Payload::Text(time_ms, text)) => string_frame(time_ms, &text, caps, meta),
        (PromPlan::LabelNames(_), Payload::Names(names)) => names_frame("label", &names, caps, meta),
        (_, Payload::Names(names)) => names_frame("value", &names, caps, meta),
    }
}

/// The series in the order of 7.57: the pairs sorted by name come one after the other, the name first, then
/// the value, in byte order. A shorter set that starts a longer one comes first. The sort is stable. The index of
/// a label follows the byte order of the names, so the pairs `(index, value)` compare as the pairs of texts.
fn sort_series(series: &mut [Series]) {
    series.sort_by(|a, b| a.labels.cmp(&b.labels));
}

fn bad(reason: &str) -> AnswerFault {
    AnswerFault::BadResponse { message: reason.to_owned() }
}

/// Tells if a `Content-Type` value starts with `application/json`, with the case of the letters folded.
fn is_json(content_type: Option<&str>) -> bool {
    const JSON: &str = "application/json";
    content_type.is_some_and(|c| {
        let c = c.trim_start();
        c.len() >= JSON.len() && c.is_char_boundary(JSON.len()) && c[..JSON.len()].eq_ignore_ascii_case(JSON)
    })
}

/// The text of the body of a 200 answer, after the checks of the content type and of UTF-8.
fn envelope_text<'a>(content_type: Option<&str>, body: &'a [u8]) -> Result<&'a str, AnswerFault> {
    if !is_json(content_type) {
        return Err(bad("The answer has no Content-Type that starts with application/json."));
    }
    std::str::from_utf8(body).map_err(|_| AnswerFault::NotUtf8)
}

/// The fault of a status other than 200 (8d.6): a JSON error body, or the bare status.
fn not_ok(status: u16, content_type: Option<&str>, body: &[u8]) -> AnswerFault {
    if is_json(content_type)
        && let Ok(text) = std::str::from_utf8(body)
        && let Some(ErrorBody { is_error: true, error_type, message }) = read_error_body(text)
    {
        let error_type = error_type.filter(|t| valid_error_type(t));
        let message = message.filter(|m| !m.is_empty());
        return AnswerFault::ServerError { status, error_type, message };
    }
    AnswerFault::Status { status }
}

/// `^[a-z0-9_]{1,32}$`.
fn valid_error_type(t: &str) -> bool {
    (1..=32).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The answer of the probe (8d.11). P0: `buildinfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeFault {
    /// A status other than 200, or an error body.
    Status { status: u16 },
    /// The answer breaks the shape of the check. The text names the check, for example `P1`.
    Shape { message: String },
    /// P2: the first flag that fails, for example `web.enable-admin-api`, or `enable-feature`.
    Flag { name: String },
}

/// The shape of a probe answer: the status 200 and a JSON content type. `check` names the check.
fn probe_text<'a>(check: &str, status: u16, content_type: Option<&str>, body: &'a [u8]) -> Result<&'a str, ProbeFault> {
    if status != 200 {
        return Err(ProbeFault::Status { status });
    }
    if !is_json(content_type) {
        return Err(ProbeFault::Shape { message: format!("{check}: the answer has no JSON content type") });
    }
    std::str::from_utf8(body)
        .map_err(|_| ProbeFault::Shape { message: format!("{check}: the answer is not valid UTF-8") })
}

fn shape(check: &str, reason: &str) -> ProbeFault {
    ProbeFault::Shape { message: format!("{check}: {}", reason.trim_end_matches('.')) }
}

/// P0 of 8d.11: the answer of `buildinfo` has the status 200 and `data.version`, a text of 1 to 64 bytes.
pub fn check_buildinfo(status: u16, content_type: Option<&str>, body: &[u8]) -> Result<String, ProbeFault> {
    let text = probe_text("P0", status, content_type, body)?;
    let version = read_version(text).map_err(|r| shape("P0", r))?;
    if !(1..=64).contains(&version.len()) {
        return Err(shape("P0", "the version is not a text of 1 to 64 bytes"));
    }
    Ok(version)
}

/// P1 of 8d.11: the answer of `vector(1)` is a vector with one series, no label and the value `1`.
pub fn check_vector_one(status: u16, content_type: Option<&str>, body: &[u8]) -> Result<(), ProbeFault> {
    let text = probe_text("P1", status, content_type, body)?;
    let caps = ReadCaps { max_series: 1, max_rows: 1, max_bytes: PROBE_READ_BYTES };
    let envelope = read_envelope(text, Shape::Instant, caps).map_err(|f| shape("P1", f.reason()))?;
    match envelope.payload {
        Some(Payload::Series { series, count: 1, matrix: false, .. })
            if envelope.success
                && series.len() == 1
                && series[0].labels.is_empty()
                && series[0].samples.len() == 1
                && series[0].samples[0].1 == 1.0 =>
        {
            Ok(())
        }
        _ => Err(shape("P1", "the answer is not a vector with one series, no label and the value 1")),
    }
}

/// P2 of 8d.11: the four flags are `false`, and `enable-feature` holds no receiver name.
pub fn check_flags(status: u16, content_type: Option<&str>, body: &[u8]) -> Result<(), ProbeFault> {
    let text = probe_text("P2", status, content_type, body)?;
    let values = read_flags(text).map_err(|r| shape("P2", r))?;
    for (name, value) in FLAG_NAMES.iter().zip(values) {
        // A missing flag fails, except `enable-feature`: it can be absent (8d.11).
        let ok = match (*name, value.as_deref()) {
            ("enable-feature", None) => true,
            (_, None) => false,
            ("enable-feature", Some(list)) => {
                !list.split(',').map(str::trim).any(|f| f == "remote-write-receiver" || f == "otlp-write-receiver")
            }
            (_, Some(v)) => v == "false",
        };
        if !ok {
            return Err(ProbeFault::Flag { name: (*name).to_owned() });
        }
    }
    Ok(())
}
