// SPDX-License-Identifier: MIT OR Apache-2.0
//! The decoder of an answer of a Prometheus source and the frame builder (7.57, 7.58, 8d.6). Pure: no I/O.
//!
//! CONTRACT (lot A implements the bodies; the signatures and the types are fixed for the other lots).

use crate::frame::{Frame, FrameStats};
use crate::prom::plan::PromPlan;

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
    /// More rows than `R` (8d.6). `effective` is `R`.
    Rows { effective: u64 },
    /// The frame is above `max_result_bytes` (8d.6).
    ResultBytes,
    /// A non-empty `warnings` (8d.6): the first warning, its first line cut at 1,000 bytes.
    Warnings { message: String },
    /// A sample of a native histogram (7.57).
    NativeHistogram,
    /// An answer that breaks 8d.6: the shape, a number, a time, a duplicate label, the content type. The
    /// message is a fixed English text with no byte of the answer.
    BadResponse { message: String },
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
    let _ = (plan, status, content_type, body, caps, query_id, stats);
    Err(AnswerFault::BadResponse { message: "The decoder of Prometheus answers is not built yet.".to_string() })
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

/// P0 of 8d.11: the answer of `buildinfo` has the status 200 and `data.version`, a text of 1 to 64 bytes.
pub fn check_buildinfo(status: u16, content_type: Option<&str>, body: &[u8]) -> Result<String, ProbeFault> {
    let _ = (status, content_type, body);
    Err(ProbeFault::Shape { message: "P0: not built yet".to_string() })
}

/// P1 of 8d.11: the answer of `vector(1)` is a vector with one series, no label and the value `1`.
pub fn check_vector_one(status: u16, content_type: Option<&str>, body: &[u8]) -> Result<(), ProbeFault> {
    let _ = (status, content_type, body);
    Err(ProbeFault::Shape { message: "P1: not built yet".to_string() })
}

/// P2 of 8d.11: the four flags are `false`, and `enable-feature` holds no receiver name.
pub fn check_flags(status: u16, content_type: Option<&str>, body: &[u8]) -> Result<(), ProbeFault> {
    let _ = (status, content_type, body);
    Err(ProbeFault::Shape { message: "P2: not built yet".to_string() })
}
