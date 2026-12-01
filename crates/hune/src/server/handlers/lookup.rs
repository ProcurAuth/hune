// SPDX-License-Identifier: MIT OR Apache-2.0
//! The lookup of a query (4.25b, 7.90 to 7.99): the chain of one request of 6.20 or 6.22.
//!
//! The server runs the query A, takes the keys of its frame, runs the lookup B with these keys on its own source,
//! joins the two frames and answers one frame (7.95). The keys never come from the request (D160). The steps follow
//! 7.93. The panel route and the preview call the same function, [`run`], after the checks of their request.
//!
//! The memory (7.96). The hold is 2 × `Frame::approx_bytes` of the frame of A. The admission of B reserves the hold
//! and `2 × max_result_bytes` of S(B) in one reservation of `server.max_result_memory_bytes`, after the permits of B,
//! as each query does (8.8). Thus the request never holds budget bytes while it waits. After B, the request keeps
//! this reservation: the output is at most the lower `max_result_bytes`, so the build waits for nothing. The join
//! drops the frame of B and the keys before the server builds the text of the answer. The request releases the
//! reservation when the text of the answer exists, before the server writes it.
//!
//! The errors (7.97). [`part_of`] gives the member `part` of each error. A message never holds a key or a cell value.

use super::gate;
use super::query::{
    Failure, LookupMember, RunInfo, block, client_left_response, effective_limits, effective_limits_capped,
    expand_query_with, frame_json_in, run_query, run_query_keeping,
};
use super::support::lookup_text_fault;
use crate::metrics::Metrics;
use crate::server::ctx::Ctx;
use crate::server::error::{ApiError, Code};
use crate::server::response::{Response, bytes_response};
use crate::server::source_blocks::SourceBlock;
use bytes::Bytes;
use http::StatusCode;
use hune_core::document::{CanonicalDocument, Lookup, QueryFormat, QueryView};
use hune_core::frame::{Frame, json_string_len};
use hune_core::lookup::{
    LookupFault, LookupSpec, extract_keys, join_owned, output_size, output_size_without_b, without_b,
};
use hune_core::sql::{Interval, ResolvedValues, TimeRange};
use hune_source::{EffectiveLimits, KeptMemory, MemoryReservation, QueryKind, ResultMemoryBudget, SourceKind};
use procurauth_pep::ceilings::Ceilings;
use serde_json::Value;
use std::time::{Duration, Instant};

/// Tells if a query that has a lookup can run on a source of this kind: the query A (7.99). The match has no default
/// arm, so a kind that 8.2 adds later does not compile until its section gives its rule (D169). The kinds
/// `prometheus`, `mysql` and `redis` are not kinds of A until their sections allow them (D169).
pub(crate) fn lookup_query_kind(kind: SourceKind) -> bool {
    match kind {
        SourceKind::ClickHouse | SourceKind::Postgres | SourceKind::MongoDb | SourceKind::Kafka => true,
        SourceKind::Prometheus | SourceKind::MySql | SourceKind::Redis => false,
    }
}

/// Tells if a lookup B can run on a source of this kind (7.99). A Kafka query reads a range of offsets and has no
/// place for `$__keys`, so a `kafka` source is never B. The kinds `prometheus`, `mysql` and `redis` are not kinds of B
/// until their sections allow them. The match has no default arm (D169).
pub(crate) fn lookup_kind(kind: SourceKind) -> bool {
    match kind {
        SourceKind::ClickHouse | SourceKind::Postgres | SourceKind::MongoDb => true,
        SourceKind::Kafka | SourceKind::Prometheus | SourceKind::MySql | SourceKind::Redis => false,
    }
}

/// Tells if a `fields` name that B does not give is a null column (7.95, check 4): only a `mongodb` B, whose
/// documents can lack a field (7.16c).
fn sparse_kind(kind: SourceKind) -> bool {
    match kind {
        SourceKind::MongoDb => true,
        SourceKind::ClickHouse
        | SourceKind::Postgres
        | SourceKind::Kafka
        | SourceKind::Prometheus
        | SourceKind::MySql
        | SourceKind::Redis => false,
    }
}

/// The step of a request for a query with a lookup that gives an error (7.93, 7.97).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The checks of the request, before a part: the body, the access, the document, the check of the values of 7.7.
    Request,
    /// The query A: its expansion and its run.
    Query,
    /// The lookup B: its checks, the keys, the hold, its expansion, its run and the join.
    Lookup,
}

/// Tells if an error is an error of the request, with no member `part` (7.97): `400`, `401`, `403 forbidden`,
/// `403 cross_site_request`, `404`, `409`, `413`, `415`, `422 invalid_time_range`, `422 stored_document_invalid`,
/// `503 pdp_unavailable` and `503 storage_unavailable`.
fn request_error(code: Code) -> bool {
    matches!(code.status().as_u16(), 400 | 401 | 404 | 409 | 413 | 415)
        || matches!(
            code,
            Code::Forbidden
                | Code::CrossSiteRequest
                | Code::InvalidTimeRange
                | Code::StoredDocumentInvalid
                | Code::PdpUnavailable
                | Code::StorageUnavailable
        )
}

/// Gives the member `part` of an error of a request for a query with a lookup (6.8, 7.97): `query` for A, `lookup` for
/// B, the keys, the hold and the join, or `None` for an error of the request. A `variable_value_refused` of the check
/// of 7.7 has the stage `Request`, so it has no `part`. One of an expansion has the stage of its text.
pub(crate) fn part_of(code: Code, stage: Stage) -> Option<&'static str> {
    match stage {
        Stage::Request => None,
        Stage::Query | Stage::Lookup if request_error(code) => None,
        Stage::Query => Some("query"),
        Stage::Lookup => Some("lookup"),
    }
}

/// Adds the member `part` of the stage to an error, when the error has one (7.97).
fn tag(stage: Stage) -> impl Fn(ApiError) -> ApiError {
    move |e| match part_of(e.code, stage) {
        Some(part) => e.with_part(part),
        None => e,
    }
}

/// The limits of the lookup B (7.96).
///
/// - Rows: the lowest of the source key, the ceiling `max_rows` and the count of the keys. `rows_from_ceiling` is true
///   only when the ceiling is at or below the two other bounds.
/// - Time: with the ceiling `max_duration`, the remainder `R` is `max_duration - elapsed`, rounded down to whole
///   seconds, and the effective value is the lower of the source key and `R`. `time_from_ceiling` is true when `R` is
///   the effective value. An `R` of 0 makes each source refuse B with `403 ceiling_exceeded` before any byte goes out
///   (8.5). Without the ceiling, B keeps its source key.
///
/// `elapsed` is the time from the start of the admission of A to the start of the admission of B.
pub(crate) fn lookup_limits(
    block: &SourceBlock<'_>,
    ceilings: &Ceilings,
    keys: usize,
    elapsed: Duration,
) -> EffectiveLimits {
    let mut limits = effective_limits_capped(block, Some(u64::try_from(keys).unwrap_or(u64::MAX)), ceilings);
    if let Some(ceiling) = ceilings.get("max_duration") {
        let remainder = Duration::from_secs(ceiling).saturating_sub(elapsed).as_secs();
        let from_ceiling = remainder <= block.max_execution_time.as_secs();
        limits.max_execution_time =
            if from_ceiling { Duration::from_secs(remainder) } else { block.max_execution_time };
        limits.time_from_ceiling = from_ceiling;
    }
    limits
}

/// Maps a fault of the keys or of the join to the API error of 7.96 and 7.97. The message is a fixed sentence: it never
/// holds a key or a cell value.
fn lookup_error(fault: LookupFault, max_keys: u64) -> ApiError {
    match fault {
        LookupFault::Invalid { part, reason, row } => ApiError::new(Code::LookupInvalid, reason.message(part))
            .with("reason", reason.as_str())
            .with("row", row.map_or(Value::Null, Value::from)),
        LookupFault::TooManyKeys { .. } => ApiError::new(
            Code::QueryLimit,
            format!("The query gives more than {max_keys} distinct keys to its lookup (server.lookup_max_keys)."),
        )
        .with("limit", "lookup_max_keys")
        .with("value", max_keys),
        LookupFault::TooLarge { limit, .. } => ApiError::new(
            Code::QueryLimit,
            format!("The frame of the lookup join is larger than {limit} bytes (max_result_bytes)."),
        )
        .with("limit", "max_result_bytes")
        .with("value", limit),
    }
}

/// The bytes of the hold of step 4 of 7.93: 2 × `Frame::approx_bytes` of the frame of A (7.96). The admission of B
/// reserves them with the memory of B.
pub(crate) fn hold_size(a: &Frame) -> u64 {
    u64::try_from(a.approx_bytes()).unwrap_or(u64::MAX).saturating_mul(2)
}

/// Reserves `bytes` for the answer of zero keys, with no wait (7.93, 7.96). A budget with no room now, or a reservation
/// above the whole budget, gives `503 source_busy` with `source` = S(A) at once.
///
/// The request waits for budget bytes only in the admission of 8.8. Thus the cap of 256 waiters and the metrics of the
/// admission stay true. The refusal counts in `hune_source_refused_total` with the reason `memory` (14.8).
pub(crate) fn reserve_now(
    budget: &ResultMemoryBudget,
    metrics: &Metrics,
    bytes: u64,
    source: &str,
) -> Result<MemoryReservation, ApiError> {
    budget.try_reserve(bytes).ok_or_else(|| {
        metrics.source_refused(source, "memory");
        ApiError::new(Code::SourceBusy, "The memory budget cannot hold the answer of the lookup now.")
            .with("source", source)
    })
}

/// The answer of a query with a lookup (7.95). The text exists, so the request releases its reservations before the
/// server writes the body (7.93, step 8). A client that reads slowly thus holds no byte of the budget.
fn answer(json: String, reservation: MemoryReservation, raised: Option<MemoryReservation>) -> Response {
    drop((reservation, raised));
    bytes_response(StatusCode::OK, "application/json", Bytes::from(json.into_bytes()))
}

/// The bytes of the head of one column in the text of an answer (7.96): the members `name`, `type` and `kind` with
/// their punctuation (39 bytes with a kind of 11 bytes), the brackets of the values and the commas.
const COLUMN_TEXT_BYTES: u64 = 48;

/// The bytes of the fixed parts of the text of an answer (7.96): the names of the members, the punctuation and the
/// numbers of the frame and of the member `lookup`. They are about 500 bytes.
const FIXED_TEXT_BYTES: u64 = 1024;

/// The bytes that the estimate of the text counts for the type text of each field, before B gives it (7.96).
const FIELD_TYPE_ESTIMATE: u64 = 64;

/// The bytes of the text of an answer above the size of the output of 7.96. They are the head of each column, the JSON
/// text of each text member (the etag, the query ids, `ref` and the texts of Inspect) and the fixed parts. The size
/// counts the values. Thus the size and this count give the room of the whole text, and its buffer never grows.
fn text_overhead<'t>(columns: impl Iterator<Item = (&'t str, &'t str)>, texts: &[Option<&str>]) -> u64 {
    let heads = columns.fold(0u64, |sum, (name, type_text)| {
        sum.saturating_add(json_string_len(name))
            .saturating_add(json_string_len(type_text))
            .saturating_add(COLUMN_TEXT_BYTES)
    });
    texts.iter().flatten().fold(heads, |sum, t| sum.saturating_add(json_string_len(t))).saturating_add(FIXED_TEXT_BYTES)
}

/// The count of [`text_overhead`] before B runs (7.96): the columns of A, each field with a type text of 64 bytes, and
/// the texts. The admission of B reserves it with the hold.
fn text_estimate(a: &Frame, spec: &LookupSpec<'_>, texts: &[Option<&str>]) -> u64 {
    let columns = a.columns.iter().map(|c| (c.name.as_str(), c.type_text.as_str()));
    let fields = spec.fields.iter().fold(0u64, |sum, f| {
        sum.saturating_add(json_string_len(f)).saturating_add(FIELD_TYPE_ESTIMATE + COLUMN_TEXT_BYTES)
    });
    text_overhead(columns, texts).saturating_add(fields)
}

/// Reserves `bytes` more with no wait (7.96). The request already holds a reservation, so it never waits for more
/// budget bytes (7.93): a full budget gives `503 source_busy` with `source` = S(B) at once. 0 bytes give `None`. The
/// refusal counts in `hune_source_refused_total` with the reason `memory` (8.8, 14.8).
fn raise(
    budget: &ResultMemoryBudget,
    metrics: &Metrics,
    bytes: u64,
    source: &str,
) -> Result<Option<MemoryReservation>, ApiError> {
    if bytes == 0 {
        return Ok(None);
    }
    budget.try_reserve(bytes).map(Some).ok_or_else(|| {
        metrics.source_refused(source, "memory");
        ApiError::new(Code::SourceBusy, "The memory budget cannot hold the text of the answer now.")
            .with("source", source)
    })
}

/// The parts of the text of an answer (7.95, 7.97).
struct Parts<'a> {
    /// The output frame.
    frame: Frame,
    /// The size of the output (7.96).
    size: u64,
    etag: Option<String>,
    interval_ms: u64,
    lookup: Option<&'a LookupMember<'a>>,
    /// The text of A for Inspect.
    sql: Option<&'a str>,
    query_ref: Option<&'a str>,
}

impl Parts<'_> {
    /// The count of [`text_overhead`] for these parts.
    fn overhead(&self) -> u64 {
        let columns = self.frame.columns.iter().map(|c| (c.name.as_str(), c.type_text.as_str()));
        let texts = [
            self.etag.as_deref(),
            Some(self.frame.query_id.as_str()),
            self.query_ref,
            self.sql,
            self.lookup.map(|l| l.query_id),
            self.lookup.and_then(|l| l.sql),
        ];
        text_overhead(columns, &texts)
    }

    /// Writes the text in one buffer of the size plus `overhead` bytes (7.96). The request counts these bytes in its
    /// reservation before the call.
    fn write(self, overhead: u64) -> String {
        let capacity = usize::try_from(self.size.saturating_add(overhead)).unwrap_or(usize::MAX);
        let json = String::with_capacity(capacity);
        frame_json_in(json, self.frame, self.etag, Some(self.interval_ms), self.lookup, self.sql, self.query_ref)
    }
}

/// The rule of Inspect for one request (7.97).
pub(super) enum InspectRule<'a> {
    /// A panel query: the questions of `gate::lookup_inspect` on the dashboard.
    Panel {
        /// The folder of the dashboard.
        folder: &'a str,
        /// The uid of the dashboard.
        uid: &'a str,
    },
    /// A preview: the subject already has `source.query` on both sources and `dashboard.write`, so the key alone
    /// decides (6.22).
    Preview,
    /// No text shows: the catalog lost the dashboard during the request.
    Hidden,
}

/// What a request for a query with a lookup gives the chain, after the checks of its request (7.93, step 1, and the
/// checks of 6.20 or 6.22).
pub(super) struct Chain<'a> {
    pub ctx: &'a Ctx,
    /// The document of the request: the saved document or the draft of a preview.
    pub doc: &'a CanonicalDocument,
    /// The id of the panel.
    pub panel: u32,
    /// The query A.
    pub query: QueryView<'a>,
    /// The lookup B of the query.
    pub lookup: &'a Lookup,
    /// `QueryKind::Panel` or `QueryKind::Preview`.
    pub kind: QueryKind,
    /// The uid of the dashboard, or `None` for the preview of a new dashboard.
    pub uid: Option<&'a str>,
    /// The folder of the preview of a new dashboard (8.10).
    pub folder: Option<&'a str>,
    /// The ref of the request (6.20).
    pub query_ref: Option<&'a str>,
    /// The PDP action of a `ceiling_exceeded` error (11.24).
    pub action: &'static str,
    pub range: TimeRange,
    pub interval: Interval,
    /// The values of the request, checked one time for the two texts (7.7, 7.93 step 2).
    pub values: &'a ResolvedValues,
    /// The ceilings of the request. They apply to A alone and to B alone (7.93).
    pub ceilings: &'a Ceilings,
    /// The etag of the answer, or `None` for a preview.
    pub etag: Option<String>,
    pub inspect: InspectRule<'a>,
}

/// Step 2 of 7.93: each variable that A or B names has a member in the request (7.7). The list comes from the names of
/// 6.14, which hold the names of A, then the other names of B. Thus the `400` comes before any source query.
fn check_names(doc: &CanonicalDocument, panel: u32, position: usize, values: &ResolvedValues) -> Result<(), ApiError> {
    let names: Value = serde_json::from_str(doc.names_json()).map_err(|_| ApiError::internal())?;
    let list = names.pointer(&format!("/panels/{panel}/{position}")).and_then(Value::as_array);
    for name in list.into_iter().flatten().filter_map(Value::as_str) {
        if values.is_declared(name) && values.get(name).is_none() {
            return Err(ApiError::bad_request(format!("the request has no value for the variable {name}")));
        }
    }
    Ok(())
}

/// Runs the steps 2 to 8 of 7.93 for a query with a lookup, and gives the answer of 7.95.
pub(super) async fn run(c: Chain<'_>) -> Result<Response, ApiError> {
    let state = &c.ctx.state;
    let (a_id, b_id) = (c.query.source.as_str(), c.lookup.source.as_str());
    // Step 2: the checks before a source query. The request checked S(A) already.
    let a_source = state
        .source(a_id)
        .ok_or_else(|| ApiError::not_found("The source of the query is not in the configuration."))?;
    let a_cfg = block(state, a_id).ok_or_else(ApiError::internal)?;
    // 7.98, item 1 at run time: `404`, with no `part` (7.97).
    let b_source = state
        .source(b_id)
        .ok_or_else(|| ApiError::not_found("The source of the lookup is not in the configuration."))?;
    let b_cfg = block(state, b_id).ok_or_else(ApiError::internal)?;
    // 7.98, items 2 and 3 at run time: the save refuses them, so these are guards.
    if !lookup_kind(b_cfg.kind) {
        let message = format!("A lookup cannot run on a source of the kind {}.", b_cfg.kind.as_str());
        return Err(tag(Stage::Lookup)(ApiError::new(Code::SqlInvalid, message)));
    }
    if !lookup_query_kind(a_cfg.kind) {
        let message = format!("A query with a lookup cannot run on a source of the kind {}.", a_cfg.kind.as_str());
        return Err(tag(Stage::Query)(ApiError::new(Code::SqlInvalid, message)));
    }
    check_names(c.doc, c.panel, c.query.position, c.values)?;
    // The steps 8 to 12 of 7.2 for A. A query with a lookup has no `$__adhocFilters` (7.98, item 10): without the
    // filters, the macro is a fault of the text.
    let a_expanded = expand_query_with(&a_cfg, c.query.sql, c.values, c.range, Some(c.interval), None, None, None)
        .map_err(tag(Stage::Query))?;
    // The stored text of B gets the checks of its kind and of 7.98. A load does not run them (7.18).
    if let Some(fault) = lookup_text_fault(c.doc.document(), &b_cfg, &c.lookup.sql) {
        return Err(tag(Stage::Lookup)(ApiError::new(Code::SqlInvalid, fault.message)));
    }
    let a_limits = effective_limits(&a_cfg, false, c.ceilings);
    let (show_a, show_b) = match c.inspect {
        InspectRule::Panel { folder, uid } => gate::lookup_inspect(c.ctx, folder, uid, a_id, b_id).await,
        InspectRule::Preview => (state.config.server.query_inspect, state.config.server.query_inspect),
        InspectRule::Hidden => (false, false),
    };
    let a_text = show_a.then(|| a_expanded.text.clone());
    let a_info = RunInfo {
        kind: c.kind,
        uid: c.uid,
        folder: c.folder,
        panel: Some(c.panel),
        query_ref: c.query_ref,
        variable: None,
        annotation: None,
        source: a_id,
        time_series: c.query.format == QueryFormat::TimeSeries,
        action: c.action,
        lookup: false,
    };
    // Step 3: the query A. Its permits and its reservation go back when its frame is complete.
    let a_started = Instant::now();
    let a_frame = match run_query(c.ctx, a_source, &a_info, a_expanded, a_limits).await {
        Ok(frame) => frame,
        Err(Failure::ClientLeft) => return Ok(client_left_response()),
        Err(Failure::Api(e)) => return Err(tag(Stage::Query)(e)),
    };
    // Step 4: the hold. The admission of B reserves it with the memory of B (step 7). Until then, the budget does not
    // count the frame of A: the gap of 7.96.
    let held_bytes = hold_size(&a_frame);
    // Step 5: the keys (7.94, 7.96).
    let spec = LookupSpec {
        key: &c.lookup.key,
        match_field: &c.lookup.match_field,
        fields: &c.lookup.fields,
        sparse_b: sparse_kind(b_cfg.kind),
    };
    let max_keys = state.config.server.lookup_max_keys;
    let fault = |f: LookupFault| tag(Stage::Lookup)(lookup_error(f, u64::from(max_keys)));
    let keys = extract_keys(&a_frame, &spec, max_keys as usize).map_err(fault)?;
    let max_output = a_cfg.max_result_bytes.min(b_cfg.max_result_bytes);
    if keys.is_empty() {
        // Zero keys (7.95): B does not run, and the answer has no member `lookup`. The output has the cap of 7.96 too:
        // 16 null fields can make it much larger than A. The reservation of the hold, of the output and of the text
        // never waits: a budget with no room gives `503 source_busy` at once (7.93, 7.96).
        let size = output_size_without_b(&a_frame, &spec);
        if size > max_output {
            return Err(fault(LookupFault::TooLarge { size, limit: max_output }));
        }
        // The frame of zero keys moves the columns of A and adds null columns with no cell in memory (7.95).
        let parts = Parts {
            frame: without_b(a_frame, &spec),
            size,
            etag: c.etag,
            interval_ms: c.interval.ms,
            lookup: None,
            sql: a_text.as_deref(),
            query_ref: c.query_ref,
        };
        let overhead = parts.overhead();
        let bytes = held_bytes.saturating_add(size).saturating_add(overhead);
        let held = reserve_now(&state.budget, &state.metrics, bytes, a_id).map_err(tag(Stage::Lookup))?;
        return Ok(answer(parts.write(overhead), held, None));
    }
    // Step 6: the text of B with the keys (7.91, 7.92).
    let b_expanded =
        expand_query_with(&b_cfg, &c.lookup.sql, c.values, c.range, Some(c.interval), None, None, Some(keys.texts()))
            .map_err(tag(Stage::Lookup))?;
    let b_text = show_b.then(|| b_expanded.text.clone());
    // Step 7: the query B, with the limits of 7.96. B has no format: its frame stays as the source gives it (7.95).
    // Its admission takes the permits of B, then one reservation of the hold, of `2 × max_result_bytes` of S(B) and of
    // the estimate of the text (8.8). A reservation above the whole budget gives `503 source_busy` at once. The query
    // id of B is not known yet: the query id of A has the same length.
    let b_limits = lookup_limits(&b_cfg, c.ceilings, keys.len(), a_started.elapsed());
    let b_info = RunInfo { source: b_id, time_series: false, lookup: true, ..a_info };
    let a_id_text = Some(a_frame.query_id.as_str());
    let texts = [c.etag.as_deref(), a_id_text, c.query_ref, a_text.as_deref(), a_id_text, b_text.as_deref()];
    let counted = text_estimate(&a_frame, &spec, &texts);
    let keep = KeptMemory::new(held_bytes.saturating_add(counted));
    let b_frame = match run_query_keeping(c.ctx, b_source, &b_info, b_expanded, b_limits, Some(keep.clone())).await {
        Ok(frame) => frame,
        Err(Failure::ClientLeft) => return Ok(client_left_response()),
        Err(Failure::Api(e)) => return Err(tag(Stage::Lookup)(e)),
    };
    // The permits of B went back. The request keeps the reservation until the text of the answer exists.
    let held = keep.take().ok_or_else(ApiError::internal)?;
    // Step 8: the checks of the join and the size, before any cell is built (7.95, 7.96). The output is at most the
    // lower `max_result_bytes`, so the frame of B and the output fit in the reservation: no wait.
    let size = output_size(&a_frame, &keys, &b_frame, &spec).map_err(fault)?;
    if size > max_output {
        return Err(fault(LookupFault::TooLarge { size, limit: max_output }));
    }
    // The join takes the frame of B and the keys, and drops them before the text exists (7.96). The frame of B can be
    // near `max_result_bytes` of S(B) with columns that `fields` does not name: the reservation has no room for it
    // and for the text together.
    let key_count = keys.len();
    let (frame, b_summary) = join_owned(a_frame, keys, b_frame, &spec, max_output).map_err(fault)?;
    let member = LookupMember {
        query_id: &b_summary.query_id,
        keys: key_count,
        rows: b_summary.rows,
        elapsed_ms: b_summary.stats.elapsed_ms,
        sql: b_text.as_deref(),
    };
    let parts = Parts {
        frame,
        size,
        etag: c.etag,
        interval_ms: c.interval.ms,
        lookup: Some(&member),
        sql: a_text.as_deref(),
        query_ref: c.query_ref,
    };
    // The reservation counts `counted` bytes of the text above the size. Long type texts of B can need more: the
    // request takes the rest with no wait (7.96).
    let overhead = parts.overhead();
    let raised =
        raise(&state.budget, &state.metrics, overhead.saturating_sub(counted), b_id).map_err(tag(Stage::Lookup))?;
    Ok(answer(parts.write(overhead), held, raised))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hune_core::lookup::join;

    fn block(kind: SourceKind) -> SourceBlock<'static> {
        SourceBlock::stub("b", kind)
    }

    // LJ19 (server side): the function of the kinds (7.99).
    #[test]
    fn lj19_the_kinds_of_a_and_of_b() {
        for kind in [SourceKind::ClickHouse, SourceKind::Postgres, SourceKind::MongoDb, SourceKind::Kafka] {
            assert!(lookup_query_kind(kind), "{kind:?} is a kind of A");
        }
        for kind in [SourceKind::ClickHouse, SourceKind::Postgres, SourceKind::MongoDb] {
            assert!(lookup_kind(kind), "{kind:?} is a kind of B");
        }
        assert!(!lookup_kind(SourceKind::Kafka), "a kafka source is never B");
        // D169: the kinds `prometheus`, `mysql` and `redis` are neither A nor B until their sections allow them.
        for kind in [SourceKind::Prometheus, SourceKind::MySql, SourceKind::Redis] {
            assert!(!lookup_query_kind(kind) && !lookup_kind(kind), "{kind:?} is neither A nor B");
            assert!(!sparse_kind(kind));
        }
        assert!(sparse_kind(SourceKind::MongoDb) && !sparse_kind(SourceKind::ClickHouse));
        assert!(!sparse_kind(SourceKind::Postgres));
    }

    // LJ25: the time of B (7.96).
    #[test]
    fn lj25_the_remainder_of_max_duration_is_rounded_down_and_0_refuses() {
        let b = block(SourceKind::ClickHouse); // max_execution_time 60 s
        let three = Ceilings::from_pairs([("max_duration", 3)]);
        let l = lookup_limits(&b, &three, 5, Duration::from_millis(1200));
        assert_eq!((l.max_execution_time, l.time_from_ceiling), (Duration::from_secs(1), true));
        let l = lookup_limits(&b, &three, 5, Duration::from_millis(1999));
        assert_eq!(l.max_execution_time, Duration::from_secs(1));
        let l = lookup_limits(&b, &three, 5, Duration::from_millis(2000));
        assert_eq!(l.max_execution_time, Duration::from_secs(1));
        // A remainder of 0, or less, gives a time of 0: the source refuses B with `ceiling_exceeded` (8.5).
        for elapsed in [2200, 3000, 9000] {
            let l = lookup_limits(&b, &three, 5, Duration::from_millis(elapsed));
            assert_eq!((l.max_execution_time, l.time_from_ceiling), (Duration::ZERO, true), "{elapsed}");
        }
        // A remainder above the source key: the key applies, and the ceiling is not the cause.
        let long = Ceilings::from_pairs([("max_duration", 600)]);
        let l = lookup_limits(&b, &long, 5, Duration::from_secs(10));
        assert_eq!((l.max_execution_time, l.time_from_ceiling), (Duration::from_secs(60), false));
        // A remainder equal to the key: the ceiling is the cause (11.24).
        let l = lookup_limits(&b, &long, 5, Duration::from_secs(540));
        assert_eq!((l.max_execution_time, l.time_from_ceiling), (Duration::from_secs(60), true));
        // Without the ceiling, B keeps its source key.
        let l = lookup_limits(&b, &Ceilings::default(), 5, Duration::from_secs(1000));
        assert_eq!((l.max_execution_time, l.time_from_ceiling), (Duration::from_secs(60), false));
    }

    // LJ26: the rows of B (7.96).
    #[test]
    fn lj26_the_rows_of_b_are_the_lowest_of_the_key_the_ceiling_and_the_keys() {
        let b = block(SourceKind::ClickHouse); // max_result_rows 100000
        let none = Ceilings::default();
        let l = lookup_limits(&b, &none, 3, Duration::ZERO);
        assert_eq!((l.max_result_rows, l.rows_from_ceiling), (3, false));
        // The ceiling below the count of the keys is the cause.
        let two = Ceilings::from_pairs([("max_rows", 2)]);
        let l = lookup_limits(&b, &two, 3, Duration::ZERO);
        assert_eq!((l.max_result_rows, l.rows_from_ceiling), (2, true));
        // The ceiling equal to the count of the keys is the cause too (at or below).
        let three = Ceilings::from_pairs([("max_rows", 3)]);
        let l = lookup_limits(&b, &three, 3, Duration::ZERO);
        assert_eq!((l.max_result_rows, l.rows_from_ceiling), (3, true));
        // The ceiling above the count of the keys is not the cause.
        let l = lookup_limits(&b, &Ceilings::from_pairs([("max_rows", 50)]), 3, Duration::ZERO);
        assert_eq!((l.max_result_rows, l.rows_from_ceiling), (3, false));
        // The source key below the count of the keys and the ceiling.
        let mut small = block(SourceKind::Postgres);
        small.max_result_rows = 2;
        let l = lookup_limits(&small, &Ceilings::from_pairs([("max_rows", 5)]), 10, Duration::ZERO);
        assert_eq!((l.max_result_rows, l.rows_from_ceiling), (2, false));
        // The other limits are those of the source of B.
        assert_eq!((l.max_result_bytes, l.max_query_size), (small.max_result_bytes, small.max_query_size));
    }

    // LJ28: one function gives the `part` of each error of 6.20 (7.97).
    #[test]
    fn lj28_the_part_of_each_error() {
        let none = [
            Code::BadRequest,
            Code::Unauthenticated,
            Code::Forbidden,
            Code::CrossSiteRequest,
            Code::NotFound,
            Code::DashboardChanged,
            Code::PayloadTooLarge,
            Code::UnsupportedMediaType,
            Code::InvalidTimeRange,
            Code::StoredDocumentInvalid,
            Code::PdpUnavailable,
            Code::StorageUnavailable,
        ];
        let with_part = [
            Code::CeilingExceeded,
            Code::SqlInvalid,
            Code::SqlTooLarge,
            Code::QueryLimit,
            Code::QueryMemoryLimit,
            Code::QueryError,
            Code::LookupInvalid,
            Code::VariableValueRefused,
            Code::SourceAccessDenied,
            Code::SourceMisconfigured,
            Code::SourceBadResponse,
            Code::SourceUnavailable,
            Code::SourceBusy,
            Code::QueryTimeout,
        ];
        for code in Code::ALL {
            // An error of the request, the check of 7.7 included, never has a part.
            assert_eq!(part_of(code, Stage::Request), None, "{}", code.as_str());
        }
        for code in none {
            assert_eq!(part_of(code, Stage::Query), None, "{}", code.as_str());
            assert_eq!(part_of(code, Stage::Lookup), None, "{}", code.as_str());
        }
        for code in with_part {
            assert_eq!(part_of(code, Stage::Query), Some("query"), "{}", code.as_str());
            assert_eq!(part_of(code, Stage::Lookup), Some("lookup"), "{}", code.as_str());
        }
        // A `variable_value_refused` of an expansion has the part of its text, after the extra members of the code.
        let e = tag(Stage::Lookup)(
            ApiError::new(Code::VariableValueRefused, "m").with("variable", "__keys").with("reason", "r"),
        );
        let names: Vec<&str> = e.extras.iter().map(|(k, _)| *k).collect();
        assert_eq!(names, ["variable", "reason", "part"]);
        assert_eq!(e.body()["error"]["part"], "lookup");
        // A `404` keeps no part.
        assert!(tag(Stage::Lookup)(ApiError::not_found("m")).body()["error"].get("part").is_none());
    }

    // LJ27 (server side): each message of a fault is a fixed sentence with no key and no cell value.
    #[test]
    fn lj27_the_errors_of_the_faults_hold_no_value() {
        use hune_core::lookup::{Part, Reason};
        for reason in Reason::ALL {
            for part in [Part::Query, Part::Lookup] {
                let e = lookup_error(LookupFault::Invalid { part, reason, row: Some(7) }, 1000);
                let body = e.body();
                assert_eq!(body["error"]["code"], "lookup_invalid");
                assert_eq!(body["error"]["reason"], reason.as_str());
                assert_eq!(body["error"]["row"], 7);
                assert_eq!(body["error"]["message"], reason.message(part));
            }
        }
        let e = lookup_error(LookupFault::Invalid { part: Part::Query, reason: Reason::NoKeyColumn, row: None }, 1000);
        assert!(e.body()["error"]["row"].is_null());
        let e = lookup_error(LookupFault::TooManyKeys { limit: 3 }, 3);
        assert_eq!(
            (e.body()["error"]["limit"].clone(), e.body()["error"]["value"].clone()),
            ("lookup_max_keys".into(), 3.into())
        );
        let e = lookup_error(LookupFault::TooLarge { size: 99, limit: 50 }, 3);
        assert_eq!(
            (e.body()["error"]["limit"].clone(), e.body()["error"]["value"].clone()),
            ("max_result_bytes".into(), 50.into())
        );
        assert!(!e.message.contains("99"), "the size is not in the message");
    }

    /// A frame of `rows` rows with the columns (name, type).
    fn ch_frame(columns: &[(&str, &str)], rows: &[serde_json::Value]) -> Frame {
        let names = columns.iter().map(|c| c.0.to_owned()).collect();
        let types = columns.iter().map(|c| c.1.to_owned()).collect();
        let mut b = hune_core::frame::FrameBuilder::new(names, types).unwrap();
        for row in rows {
            b.push_row(&row.to_string()).unwrap();
        }
        b.finish("019a6b3c-6f1e-7d2a-9b4c-1e2f3a4b5c6d".into(), hune_core::frame::FrameStats::default())
    }

    // R4 (7.96): the text of an answer with two Inspect texts of 1 MiB stays in the bytes that the request reserves.
    // The buffer of the text has its whole room at once, so it never grows. A field of B with a long type text makes
    // the request take the rest with no wait, or gives `503 source_busy` at once.
    #[tokio::test]
    async fn lj29_the_text_of_the_answer_stays_in_its_reservation() {
        use serde_json::json;
        const MRB: u64 = 1 << 20;
        let a = ch_frame(
            &[("user_id", "UInt64"), ("orders", "UInt64")],
            &[json!(["17", "310"]), json!(["42", "290"]), json!(["1001", "288"])],
        );
        let enum_type = format!("Enum8({})", (0..200).map(|i| format!("'v{i}' = {i}")).collect::<Vec<_>>().join(", "));
        assert!(enum_type.len() > 2000);
        let fields = vec!["email".to_owned()];
        let spec = LookupSpec { key: "user_id", match_field: "user_id", fields: &fields, sparse_b: false };
        let keys = extract_keys(&a, &spec, 100).unwrap();
        let sql_a = format!("SELECT user_id, count() AS orders FROM shop.orders -- {}", "a".repeat(1 << 20));
        let sql_b = format!("SELECT user_id, email FROM shop.users -- {}", "b".repeat(1 << 20));
        let etag = "e".repeat(64);
        let a_id = Some(a.query_id.as_str());
        let texts = [Some(etag.as_str()), a_id, Some("A"), Some(sql_a.as_str()), a_id, Some(sql_b.as_str())];
        let counted = text_estimate(&a, &spec, &texts);
        let metrics = Metrics::new("test", "test", 0);
        for (email_type, budget_bytes, raises) in [("String", 1 << 30, false), (enum_type.as_str(), 1 << 30, true)] {
            let b = ch_frame(
                &[("user_id", "UInt64"), ("email", email_type)],
                &[json!(["17", "v1"]), json!(["1001", "v2"])],
            );
            let size = output_size(&a, &keys, &b, &spec).unwrap();
            let budget = ResultMemoryBudget::new(budget_bytes);
            // The reservation of the admission of B: the hold, 2 × max_result_bytes and the estimate of the text.
            let held = budget.try_reserve(hold_size(&a) + 2 * MRB + counted).unwrap();
            let frame = join(a.clone(), &keys, &b, &spec, u64::MAX).unwrap();
            let member = LookupMember {
                query_id: &b.query_id,
                keys: 3,
                rows: 2,
                elapsed_ms: b.stats.elapsed_ms,
                sql: Some(&sql_b),
            };
            let parts = Parts {
                frame,
                size,
                etag: Some(etag.clone()),
                interval_ms: 20_000,
                lookup: Some(&member),
                sql: Some(&sql_a),
                query_ref: Some("A"),
            };
            let overhead = parts.overhead();
            let raised = raise(&budget, &metrics, overhead.saturating_sub(counted), "b").unwrap();
            assert_eq!(raised.is_some(), raises, "{email_type}");
            let reserved = held.bytes() + raised.as_ref().map_or(0, MemoryReservation::bytes);
            let json = parts.write(overhead);
            assert!(json.len() > 2 << 20);
            assert_eq!(json.capacity() as u64, size + overhead, "the buffer never grew");
            assert!(json.capacity() as u64 <= reserved, "{} > {reserved}", json.capacity());
            assert_eq!(budget.in_use(), reserved);
            serde_json::from_str::<serde_json::Value>(&json).expect("a valid JSON text");
            drop((held, raised));
            assert_eq!(budget.in_use(), 0);
        }
        // A full budget: the rest of the room of the text gives `503 source_busy` at once.
        let budget = ResultMemoryBudget::new(100);
        let _all = budget.try_reserve(100).unwrap();
        let e = raise(&budget, &metrics, 10, "b").unwrap_err();
        assert_eq!((e.code, e.body()["error"]["source"].as_str()), (Code::SourceBusy, Some("b")));
        assert!(raise(&budget, &metrics, 0, "b").unwrap().is_none());
        // The refusal counts as a refusal of the admission for the memory (8.8, 14.8).
        let m = metrics.render();
        assert!(m.contains("hune_source_refused_total{source=\"b\",reason=\"memory\"} 1"), "{m}");
    }

    // LJ29: the hold is 2 × `Frame::approx_bytes`. The reservation of zero keys never waits: a reservation above the
    // whole budget, or a budget with no room, gives `source_busy` at once and counts in the metrics of 8.8. The budget
    // gets each byte back.
    #[test]
    fn lj29_the_hold_of_the_lookup() {
        let a = hune_core::frame::FrameBuilder::new(vec!["user_id".into()], vec!["String".into()]).unwrap();
        let mut a = a;
        a.push_row("[\"abcdef\"]").unwrap();
        let a = a.finish("q".into(), hune_core::frame::FrameStats::default());
        assert_eq!(hold_size(&a), 2 * a.approx_bytes() as u64);
        assert!(hold_size(&a) > 0);
        let metrics = Metrics::new("test", "test", 0);
        let budget = ResultMemoryBudget::new(100);
        let e = reserve_now(&budget, &metrics, 101, "a").unwrap_err();
        assert_eq!((e.code, e.body()["error"]["source"].as_str()), (Code::SourceBusy, Some("a")));
        assert_eq!(e.code.retry_after(), Some(1));
        let held = reserve_now(&budget, &metrics, 60, "a").unwrap();
        assert_eq!(budget.in_use(), 60);
        // A budget with no room gives `source_busy` at once (7.93, 7.96): the function has no wait.
        assert_eq!(reserve_now(&budget, &metrics, 50, "a").unwrap_err().code, Code::SourceBusy);
        let m = metrics.render();
        assert!(m.contains("hune_source_refused_total{source=\"a\",reason=\"memory\"} 2"), "{m}");
        // The answer releases the hold before the server writes it (7.93, step 8).
        let response = answer("{}".to_owned(), held, None);
        assert_eq!(budget.in_use(), 0);
        drop(response);
    }
}
