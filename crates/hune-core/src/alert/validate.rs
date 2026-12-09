// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks of an alert (22.4): the class S checks of the bytes alone, the class C checks that read the
//! configuration (22.5), the canonical bytes and the etag, and the reader chain of the alert format (22.8).
//!
//! - [`validate_alert`] runs the steps 2 to 9 of 22.4: a create, a save, a restore, the validate route and an enable.
//!   An alert is in the format 1 or 2. The format is 2 if and only if an item of `notify` is a destination (22.8).
//! - [`read_stored_alert`] runs the class S checks only (steps 2 to 6 and 9), after the reader chain of 22.8: `load`,
//!   `poll`, `get`, `history`, `version`, the scan of a volume and the tools.
//! - [`check_class_c`] runs the steps 7 and 8 on a valid alert: the leader runs it (26.11).
//!
//! The configuration comes through the trait [`AlertConfig`], so `hune-core` reads no file and knows no
//! configuration crate. The errors have the form of 22.6. Their list has `MAX_ERRORS` items at most.

use super::document::{
    ALERT_FORMAT_VERSION, Alert, CanonicalAlert, Destination, DurationText, Expression, ExpressionBody, ExpressionKind,
    FailureOption, Level, LevelIs, NotifyItem, NotifyStep, ReduceFunction, ReduceMode, Severity, StoredAlert,
    alert_out, canonical_bytes, canonical_length,
};
use super::expr::types::{RefType, input_type, math_type, output_type, query_type};
use super::math::{self, MathRef};
use super::message::ChannelType;
use super::template::{self, Member};
use crate::document::json::Json;
use crate::document::read::{Ctx, Field, Obj, TextRule, quoted, show};
use crate::document::walk::{alert_query, uid_field, unit};
use crate::document::{QueryData, QueryFormat, parse_duration_ms, parse_object_max};
use crate::error::{ErrorCode, ValidationError};
use crate::ids::{Uid, is_valid_id};
use crate::limits::{
    MAX_ALERT_BYTES, MAX_ALERT_EXPRESSIONS, MAX_ALERT_LEVELS, MAX_ALERT_QUERIES, MAX_DEST_LABEL_CHARS,
    MAX_NOTIFY_STEPS, MAX_SERIES_LINE_CHARS, MAX_STEP_CHANNELS, MAX_TEMPLATE_CHARS,
};
use crate::redis::KeyLists;
use crate::report::{SaveReport, Warning};
use crate::sql::{AdhocSave, Dialect, SqlUse};

/// The longest title of an alert, in characters (22.2).
pub const MAX_ALERT_TITLE_CHARS: usize = 128;

/// One second, one minute, one day and seven days, in milliseconds.
const SECOND_MS: u64 = 1_000;
const MINUTE_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;
const WEEK_MS: u64 = 7 * DAY_MS;
/// The longest `after` of an escalation step after the first, in milliseconds (22.2): 7 days.
pub const MAX_AFTER_MS: u64 = WEEK_MS;

/// The members of an alert, in canonical order (22.2). The last two are optional.
const ALERT_MEMBERS: [&str; 16] = [
    "format_version",
    "uid",
    "title",
    "enabled",
    "unit",
    "every",
    "queries",
    "expressions",
    "condition",
    "fire_after",
    "keep_firing_for",
    "if_no_data",
    "if_error",
    "notify",
    "message",
    "series_line",
];

/// The members of a destination, in canonical order (22.2).
const DESTINATION_MEMBERS: [&str; 3] = ["channel", "to", "label"];

// ------------------------------------------------------------------ the configuration (class C)

/// What the class C checks read from the configuration of the instance (22.5). The server gives it from the
/// configuration that it read at start. A test gives a fixed one.
pub trait AlertConfig {
    /// The checks of the kind of the source with this id, or `None` when the configuration does not declare it (K1).
    fn source(&self, id: &str) -> Option<SourceChecks<'_>>;
    /// The facts of the block `channel "<name>"` that the checks of `notify` read (22.2, 28.1), or `None` when the
    /// configuration has no such block (29.5).
    fn channel(&self, name: &str) -> Option<ChannelFacts>;
    /// The key `alerting.min_interval`, in milliseconds (29.4).
    fn min_interval_ms(&self) -> u64;
}

/// The role of a block `channel` (28.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelRole {
    /// A bot: a block of the type `telegram` with no `chat_id`, or of the type `discord` with the bot form and no
    /// `channel_id`. An alert names it in a destination.
    Bot,
    /// A block with a lock of the operator: `chat_id` or `channel_id` is in the file. An alert names it with a text
    /// item, and it cannot choose another target (22.2 rule 10).
    Locked,
    /// Any other block: a fixed channel. An alert names it with a text item.
    Fixed,
}

/// The facts of a block `channel` that the class C checks of `notify` read (22.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelFacts {
    /// The type of the block (28.1).
    pub kind: ChannelType,
    /// The role of the block.
    pub role: ChannelRole,
}

/// The kind of a declared source, with the lists of the configuration that its checks read (K2 of 23.22).
#[derive(Debug, Clone, Copy)]
pub enum SourceChecks<'a> {
    /// A `clickhouse`, `postgres` or `mysql` source: the checks of 7.18, 7.26 or 7.66 in its dialect.
    Sql(Dialect),
    /// A `prometheus` source: the checks of 7.59. Only this kind takes `instant` = `true` (K3).
    Prometheus,
    /// A `mongodb` source: the checks of 7.36 with the keys `collections` and `databases` of the source.
    MongoDb {
        /// The key `collections`.
        collections: &'a [String],
        /// The key `databases`.
        databases: &'a [String],
    },
    /// A `kafka` source: the checks of 7.47 with the keys `topics` and `groups` of the source.
    Kafka {
        /// The key `topics`.
        topics: &'a [String],
        /// The key `groups`, or `None` for a source with no such key.
        groups: Option<&'a [String]>,
    },
    /// A `redis` source: the checks of 7.89 with the lists `keys` and `redact` of the source.
    Redis {
        /// The lists of the source.
        lists: &'a KeyLists,
    },
}

/// The result of [`validate_alert`]: the valid alert and the warnings of the checks of the texts (23.4, A3).
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedAlert {
    /// The canonical alert.
    pub alert: CanonicalAlert,
    /// The warnings of 7.18 and of the checks of each kind. A warning never stops a save.
    pub warnings: Vec<Warning>,
}

// ------------------------------------------------------------------ the entry points

/// Runs the steps 2 to 9 of 22.4 on the bytes of a create, a save, a restore, the validate route or an enable.
/// `expected_uid` is the location of the alert: a difference gives `uid_mismatch` at `/uid`. `None` skips the
/// check, for a create whose location is the uid itself.
///
/// The steps 2, 3 and 4 stop at their first error. The steps 5 to 8 collect their errors. The steps 7 and 8 run
/// only when the steps 2 to 6 give no error. The format 1 is the only format that a write accepts.
pub fn validate_alert(
    bytes: &[u8],
    expected_uid: Option<&Uid>,
    config: &dyn AlertConfig,
) -> Result<ValidatedAlert, Vec<ValidationError>> {
    finish_write(class_s_write(bytes, expected_uid)?, config)
}

/// The steps 2 to 6 of 22.4 on the bytes of a write: the first part of [`validate_alert`]. The format of the bytes
/// is 1 or 2, and it MUST fit the items of `notify` (22.8 rule 4). A create, a save and a
/// restore check the access questions after it (22.4 rule 5), then call [`finish_write`].
pub fn class_s_write(bytes: &[u8], expected_uid: Option<&Uid>) -> Result<Alert, Vec<ValidationError>> {
    let (tree, format) = parse_object_max(bytes, 1..=ALERT_FORMAT_VERSION, MAX_ALERT_BYTES).map_err(|e| vec![e])?;
    class_s_tree(tree, format, expected_uid)
}

/// The control route (22.18, 30.9): the alert with the member `enabled` set to `enabled` and no other change, as
/// canonical bytes (step 9 of 22.4). The caller then checks the result: the class S and class C checks for an enable,
/// the class S checks for a disable.
pub fn with_enabled(alert: &Alert, enabled: bool) -> Result<CanonicalAlert, Vec<ValidationError>> {
    let mut changed = alert.clone();
    changed.enabled = enabled;
    canonical(changed)
}

/// The steps 7 to 9 of 22.4 on the alert of [`class_s_write`]: the second part of [`validate_alert`].
pub fn finish_write(alert: Alert, config: &dyn AlertConfig) -> Result<ValidatedAlert, Vec<ValidationError>> {
    let (errors, warnings) = check_class_c(&alert, config);
    if !errors.is_empty() {
        return Err(errors);
    }
    let alert = canonical(alert)?;
    Ok(ValidatedAlert { alert, warnings })
}

/// Reads the bytes of a stored alert with the reader chain of 22.8 and the class S checks (22.5, rule 3). The result
/// is the stored validity: it reads no configuration.
///
/// A format above [`ALERT_FORMAT_VERSION`] gives one error `format_version` with the message
/// `not loadable: format N`. The format of the bytes MUST fit the items of `notify` (22.8 rule 4). The function is
/// pure: the same bytes give the same result.
pub fn read_stored_alert(bytes: &[u8], expected_uid: Option<&Uid>) -> Result<StoredAlert, Vec<ValidationError>> {
    // The chain of the alert format has no step (22.8 rule 7): the format 1 is a subset of the format 2. So the
    // reader parses the bytes, keeps the stored format and applies the rules of that format.
    let (tree, format) = parse_object_max(bytes, 1..=ALERT_FORMAT_VERSION, MAX_ALERT_BYTES).map_err(|e| vec![e])?;
    let alert = class_s_tree(tree, format, expected_uid)?;
    canonical(alert).map(|alert| StoredAlert { alert, format })
}

/// The steps 5 and 6 of 22.4 on the tree of an alert of the stored or written `format`. The tree is dropped after the
/// walk.
fn class_s_tree(tree: Json, format: u32, expected_uid: Option<&Uid>) -> Result<Alert, Vec<ValidationError>> {
    let mut cx = Ctx::default();
    let mut facts = Facts { format, ..Facts::default() };
    let alert = Obj::root(&tree, "alert")
        .and_then(|root| walk_alert(&mut cx, root.missing_at_member(), expected_uid, &mut facts));
    if !cx.stopped() {
        cross(&mut cx, &facts);
    }
    drop(facts);
    drop(tree);
    match alert.filter(|_| cx.errors.is_empty()) {
        Some(alert) => Ok(alert),
        None if cx.errors.is_empty() => {
            // The walk gave no alert and no error: this does not occur. Report it as an error.
            Err(vec![ValidationError::new("", ErrorCode::BadFormat, "the alert is not valid")])
        }
        None => Err(cx.errors),
    }
}

/// Step 9 of 22.4: the canonical bytes, at most `MAX_ALERT_BYTES`, and the etag.
fn canonical(alert: Alert) -> Result<CanonicalAlert, Vec<ValidationError>> {
    let out = alert_out(&alert);
    let len = canonical_length(&out);
    if len > MAX_ALERT_BYTES {
        return Err(vec![ValidationError::new(
            "",
            ErrorCode::TooLarge,
            format!("canonical alert must have at most {MAX_ALERT_BYTES} bytes; value {len} bytes"),
        )]);
    }
    let bytes = canonical_bytes(&out, len);
    Ok(CanonicalAlert::new(bytes, alert))
}

/// The steps 7 and 8 of 22.4 on a valid alert: the checks K1 to K3 of each query in array order (23.22), then
/// `every` against `alerting.min_interval` and each channel of `notify`, in the order of the document (22.5).
///
/// Gives the errors and the warnings, each list with its cap (4.35). The leader also checks that the folder of a
/// stored alert exists: [`folder_gone`] gives that error.
pub fn check_class_c(alert: &Alert, config: &dyn AlertConfig) -> (Vec<ValidationError>, Vec<Warning>) {
    let mut report = SaveReport::new();
    for (i, q) in alert.queries.iter().enumerate() {
        if report.errors_stopped() {
            break;
        }
        query_class_c(&format!("/queries/{i}"), q, config, &mut report);
    }
    let min = config.min_interval_ms();
    if alert.every.ms() < min {
        report.error_with(|| {
            ValidationError::new(
                "/every",
                ErrorCode::OutOfRange,
                format!(
                    "every must be at least alerting.min_interval ({min} ms); value {}",
                    quoted(alert.every.text())
                ),
            )
        });
    }
    let mut types: Vec<(&str, ChannelType)> = Vec::new();
    for (i, step) in alert.notify.iter().enumerate() {
        for (j, item) in step.channels.iter().enumerate() {
            let base = format!("/notify/{i}/channels/{j}");
            if let Some(facts) = notify_item_class_c(&base, item, config, &mut report) {
                types.push((item.channel(), facts.kind));
            }
        }
    }
    for (member, text) in [(Member::Message, &alert.message), (Member::SeriesLine, &alert.series_line)] {
        let Some(text) = text else { continue };
        let Ok(parsed) = template::parse(text, member) else { continue };
        if let Some(fault) = template::first_length_fault(member, &parsed, types.iter().copied()) {
            report.error_with(|| ValidationError::new(member.pointer(), ErrorCode::OutOfRange, fault.message()));
        }
    }
    report.into_parts()
}

/// The class C checks of one item of `notify` (22.5): the block exists, the role of the block fits the item, and `to`
/// has the form of the type of its bot. It gives the facts of the block when it exists.
fn notify_item_class_c(
    base: &str,
    item: &NotifyItem,
    config: &dyn AlertConfig,
    report: &mut SaveReport,
) -> Option<ChannelFacts> {
    let name = item.channel();
    let pointer = match item {
        NotifyItem::Channel(_) => base.to_owned(),
        NotifyItem::Destination(_) => format!("{base}/channel"),
    };
    let Some(facts) = config.channel(name) else {
        report.error_with(|| {
            ValidationError::new(
                pointer.clone(),
                ErrorCode::BadReference,
                format!("channels item must name a block channel of the configuration; value {}", quoted(name)),
            )
        });
        return None;
    };
    match (item, facts.role) {
        (NotifyItem::Channel(_), ChannelRole::Bot) => report.error_with(|| {
            ValidationError::new(
                pointer.clone(),
                ErrorCode::NotPermitted,
                format!(
                    "a text item names a fixed channel only (22.2 rule 3), and the channel is a bot that needs a destination; value {}",
                    quoted(name)
                ),
            )
        }),
        (NotifyItem::Channel(_), _) => {}
        (NotifyItem::Destination(_), ChannelRole::Fixed) => report.error_with(|| {
            ValidationError::new(
                pointer.clone(),
                ErrorCode::NotPermitted,
                format!("a destination needs a channel that is a bot; value {}", quoted(name)),
            )
        }),
        (NotifyItem::Destination(_), ChannelRole::Locked) => report.error_with(|| {
            ValidationError::new(
                format!("{base}/to"),
                ErrorCode::NotPermitted,
                format!(
                    "the channel has a lock of the operator, so an alert cannot choose another target; name it with a text item (22.2 rule 10); value {}",
                    quoted(name)
                ),
            )
        }),
        (NotifyItem::Destination(d), ChannelRole::Bot) => {
            // The class S check gave the form `^-?[0-9]{1,20}$`. A Discord id has no sign (22.2 rule 9).
            if facts.kind == ChannelType::Discord && d.to.starts_with('-') {
                report.error_with(|| {
                    ValidationError::new(
                        format!("{base}/to"),
                        ErrorCode::BadFormat,
                        format!("to must match ^[0-9]{{1,20}}$ for a discord bot (22.2 rule 9); value {}", quoted(&d.to)),
                    )
                });
            }
        }
    }
    Some(facts)
}

/// The class S checks of the member `query` of the body of the route "run query" (30.12a): the member checks of the
/// alert query (23.3, 23.4) and nothing else. `bytes` is the JSON text of the member. The pointers of the errors start
/// with `/query`, so they are pointers of the body. The rules across the members of an alert (the refs, the
/// expressions, the condition) do not apply to one query.
pub fn class_s_query(bytes: &[u8]) -> Result<QueryData, Vec<ValidationError>> {
    let text = crate::document::json::check_bytes_max(bytes, MAX_ALERT_BYTES).map_err(|e| vec![e])?;
    let query = crate::document::json::parse(text).map_err(|e| vec![e])?;
    // The query sits in a body object, so its fields have the pointers of the body: `/query/sql/0`.
    let body = Json::Obj(vec![("query".to_owned(), query)]);
    let mut cx = Ctx::default();
    let found = Obj::root(&body, "body")
        .and_then(|mut root| root.get(&mut cx, "query"))
        .and_then(|field| alert_query(&mut cx, &field).0);
    match found.filter(|_| cx.errors.is_empty()) {
        Some(query) => Ok(query),
        None if cx.errors.is_empty() => {
            Err(vec![ValidationError::new("/query", ErrorCode::BadFormat, "the query is not valid")])
        }
        None => Err(cx.errors),
    }
}

/// K1 to K3 of the query of [`class_s_query`] (23.22), with the pointers of the body (`/query/source`,
/// `/query/sql/<n>`, `/query/instant`). The warnings of the text are not kept.
pub fn class_c_query(query: &QueryData, config: &dyn AlertConfig) -> Vec<ValidationError> {
    let mut report = SaveReport::new();
    query_class_c("/query", query, config, &mut report);
    report.into_parts().0
}

/// The error of the leader for a stored alert whose folder is gone (22.5, the last row of the class C table).
pub fn folder_gone(folder: &str) -> ValidationError {
    ValidationError::new(
        "",
        ErrorCode::BadReference,
        format!("the folder of the alert must exist; value {}", quoted(folder)),
    )
}

/// The words of the routes of 30.3 that a create refuses as the uid of an alert.
pub const ROUTE_WORDS: [&str; 3] = ["validate", "dry-run", "run-query"];

/// The check of a create after step 9 of 22.4: the uid `validate`, `dry-run` or `run-query` gives `not_permitted` at `/uid` (30.3),
/// because a route word takes its path. A save, a restore and the scan of a volume do not run this check.
pub fn create_uid_fault(uid: &Uid) -> Option<ValidationError> {
    ROUTE_WORDS.contains(&uid.as_str()).then(|| {
        ValidationError::new(
            "/uid",
            ErrorCode::NotPermitted,
            format!("uid must not be a word of the routes of 30.3; value {}", quoted(uid.as_str())),
        )
    })
}

/// K1 to K3 of one query (23.22). A source that the configuration does not declare gives K1 only (23.7, item 3).
/// `base` is the pointer of the query: `/queries/<i>` in an alert, `/query` in the body of the route "run query".
fn query_class_c(base: &str, q: &QueryData, config: &dyn AlertConfig, report: &mut SaveReport) {
    let Some(checks) = config.source(q.source.as_str()) else {
        report.error_with(|| {
            ValidationError::new(
                format!("{base}/source"),
                ErrorCode::BadReference,
                format!("source must be a source id of the configuration; value {}", quoted(q.source.as_str())),
            )
        });
        return;
    };
    // K2: the checks of the kind with the profile "alert" of 23.4. The alert has no variable (A1).
    let pointer = format!("{base}/sql");
    let usage = SqlUse::Alert;
    match checks {
        SourceChecks::Sql(dialect) => {
            let text = q.sql.join("\n");
            crate::sql::save_checks_into_adhoc(dialect, &text, usage, &[], AdhocSave::default(), &pointer, report);
        }
        SourceChecks::Prometheus => {
            let ctx = crate::prom::SaveContext { variables: &[], usage };
            crate::prom::save_checks_into(&q.sql, &ctx, &pointer, report);
        }
        SourceChecks::MongoDb { collections, databases } => {
            let ctx = crate::mongo::SaveContext { variables: &[], collections, databases, usage };
            crate::mongo::save_checks_into(&q.sql, &ctx, &pointer, report);
        }
        SourceChecks::Kafka { topics, groups } => {
            let ctx = crate::kafka::SaveContext { variables: &[], topics, groups, usage };
            crate::kafka::save_checks_into(&q.sql, &ctx, &pointer, report);
        }
        SourceChecks::Redis { lists } => {
            let ctx = crate::redis::SaveContext { variables: &[], lists, usage };
            crate::redis::save_checks_into(&q.sql, &ctx, &pointer, report);
        }
    }
    // K3: `instant` = `true` only on a `prometheus` source (item PR7 of 7.59).
    if let Some(e) = instant_fault_of(base, q, checks) {
        report.error_with(|| e);
    }
}

/// K3 of one query (item PR7 of 7.59): `instant` = `true` on a source of another kind than `prometheus`.
fn instant_fault_of(base: &str, q: &QueryData, checks: SourceChecks<'_>) -> Option<ValidationError> {
    (q.instant && !matches!(checks, SourceChecks::Prometheus))
        .then(|| crate::prom::instant_fault(&format!("{base}/instant")))
}

/// The errors of K3 (item PR7 of 7.59) of an alert: the save gives the same errors with the same pointers. A query
/// whose source the configuration does not declare gives no error here: K1 gives the error for it (23.7).
/// `check-files` runs this check, because it runs no other check of class C (13.19a).
pub fn instant_faults(alert: &Alert, config: &dyn AlertConfig) -> Vec<ValidationError> {
    let mut out = Vec::new();
    for (i, q) in alert.queries.iter().enumerate() {
        if let Some(checks) = config.source(q.source.as_str())
            && let Some(e) = instant_fault_of(&format!("/queries/{i}"), q, checks)
        {
            out.push(e);
        }
    }
    out
}

// ------------------------------------------------------------------ the facts of the walk

/// What the rules across members (step 6 of 22.4) need from the walk. Each part holds only what passed its member
/// checks (4.36, step 6).
#[derive(Default)]
struct Facts<'a> {
    /// The queries, then the expressions: the ref order (23.2).
    items: Vec<RefItem<'a>>,
    /// `true` when the arrays `queries` and `expressions` both read. Else the ref order is not complete, and the rules
    /// X1 to X7 do not run: a ref of an array that did not read would give a second error for one fault.
    refs_read: [bool; 2],
    /// The member `condition`, when it matched the ref grammar (M15).
    condition: Option<String>,
    /// The escalation steps of `notify`, when the array read.
    notify: Vec<StepFacts>,
    /// `true` when the array `notify` and each item of it read, so the rules on the whole list can run.
    notify_read: bool,
    /// The format of the bytes: 1 or 2 (22.8).
    format: u32,
}

/// One item of the ref order.
struct RefItem<'a> {
    /// The pointer of the item: `/queries/0` or `/expressions/1`.
    ptr: String,
    /// The ref, when it matched its grammar (M4).
    name: Option<String>,
    /// What the item is.
    what: What,
    /// The texts that tell the names that the item reads, for the rule X7 (23.22, rule 2).
    reads: Reads<'a>,
}

/// The members `input` and `expression` of an expression when they are texts, whatever its kind and whatever the
/// result of its member checks. The texts stay in the JSON tree: the rule X7 scans them and copies no name.
#[derive(Default)]
struct Reads<'a> {
    input: Option<&'a str>,
    expression: Option<&'a str>,
}

impl<'a> Reads<'a> {
    fn of(json: &'a Json) -> Reads<'a> {
        let Json::Obj(members) = json else { return Reads::default() };
        let text = |name: &str| {
            members.iter().find(|(k, _)| k == name).and_then(|(_, v)| match v {
                Json::Str(s) => Some(s.as_str()),
                _ => None,
            })
        };
        Reads { input: text("input"), expression: text("expression") }
    }

    /// Tells if the item reads `name`: its `input` is `name`, or a `$` name of its `expression` (rule L4) is `name`.
    fn reads(&self, name: &str) -> bool {
        self.input == Some(name) || self.expression.is_some_and(|t| math::dollar_names(t).any(|d| d == name))
    }
}

/// The kind of an item, with the parts that passed their member checks.
enum What {
    /// A query, with its format when it read.
    Query(Option<QueryFormat>),
    /// An expression whose `kind` did not read. It has no known type (23.21, rule 2).
    UnknownKind,
    /// A Reduce, with its `input` when it is a text.
    Reduce(Option<String>),
    /// A Resample, with its `input` when it is a text.
    Resample(Option<String>),
    /// A Threshold, with its `input` when it is a text and the levels that passed their member checks.
    Threshold(Option<String>, Vec<LevelFacts>),
    /// A Math, with the `$REF` of its text when the text passed M13.
    Math(Option<Vec<MathRef>>),
}

/// A level that passed its member checks, with its pointer.
struct LevelFacts {
    ptr: String,
    level: Level,
}

/// An escalation step: the parts that passed their member checks.
struct StepFacts {
    ptr: String,
    /// The value of `after` in milliseconds.
    after_ms: Option<u64>,
    /// The items that passed their member checks, with their index in the array.
    channels: Vec<(usize, ItemFacts)>,
}

/// An item of `channels` that passed its member checks: its channel name, and its `to` for a destination.
struct ItemFacts {
    channel: String,
    to: Option<String>,
}

// ------------------------------------------------------------------ step 5: the member checks

const ANY: TextRule = TextRule::bytes(0, usize::MAX);

/// Reads the top-level object in the order of 22.2, then the unknown members in input order.
fn walk_alert<'a>(cx: &mut Ctx, mut obj: Obj<'a>, expected_uid: Option<&Uid>, facts: &mut Facts<'a>) -> Option<Alert> {
    obj.opt("format_version");
    let uid = obj.get(cx, "uid").and_then(|f| uid_field(cx, &f, expected_uid));
    let title = obj.get(cx, "title").and_then(|f| title(cx, &f));
    let enabled = obj.boolean(cx, "enabled");
    let unit = obj.get(cx, "unit").and_then(|f| alert_unit(cx, &f));
    let every = obj.get(cx, "every").and_then(|f| duration(cx, &f, SECOND_MS, WEEK_MS, "1s to 7d"));
    let queries = obj.get(cx, "queries").and_then(|f| queries(cx, &f, facts));
    let expressions = obj.get(cx, "expressions").and_then(|f| expressions(cx, &f, facts));
    let condition = obj.get(cx, "condition").and_then(|f| ref_text(cx, &f));
    facts.condition.clone_from(&condition);
    let fire_after =
        obj.get(cx, "fire_after").and_then(|f| f.nullable(|f| duration(cx, f, SECOND_MS, WEEK_MS, "1s to 7d")));
    let keep_firing_for =
        obj.get(cx, "keep_firing_for").and_then(|f| f.nullable(|f| duration(cx, f, SECOND_MS, WEEK_MS, "1s to 7d")));
    let if_no_data = obj.en::<FailureOption>(cx, "if_no_data");
    let if_error = obj.en::<FailureOption>(cx, "if_error");
    let notify = obj.get(cx, "notify").and_then(|f| notify(cx, &f, facts));
    facts.notify_read = notify.is_some();
    // The two texts are optional. An absent text is no text. A present text has its own member checks.
    let message = obj.opt("message").map(|f| template_member(cx, &f, Member::Message));
    let series_line = obj.opt("series_line").map(|f| template_member(cx, &f, Member::SeriesLine));
    obj.finish(cx, &ALERT_MEMBERS);
    Some(Alert {
        uid: uid?,
        title: title?,
        enabled: enabled?,
        unit: unit?,
        every: every?,
        queries: queries?,
        expressions: expressions?,
        condition: condition?,
        fire_after: fire_after?,
        keep_firing_for: keep_firing_for?,
        if_no_data: if_no_data?,
        if_error: if_error?,
        notify: notify?,
        message: message.map_or(Some(None), |m| m.map(Some))?,
        series_line: series_line.map_or(Some(None), |m| m.map(Some))?,
    })
}

/// The member `message` or `series_line` (22.2): 1 to 500 or 1 to 200 characters. `message` can hold LF, and no
/// member holds another control character. The text then reads as a template of 28.3 (rules 21 to 23), and a fault
/// gives `bad_format` with the place of the `{{` or the `}}` (22.6 rule 5).
fn template_member(cx: &mut Ctx, f: &Field<'_>, member: Member) -> Option<String> {
    let rule = match member {
        Member::Message => TextRule { allow_lf: true, ..TextRule::chars(1, MAX_TEMPLATE_CHARS) },
        Member::SeriesLine => TextRule::chars(1, MAX_SERIES_LINE_CHARS),
    };
    let text = f.text(cx, rule)?;
    match template::parse(&text, member) {
        Ok(_) => Some(text),
        Err(fault) => {
            cx.push_error(ValidationError {
                pointer: f.ptr().into_owned(),
                code: ErrorCode::BadFormat,
                message: fault.message(member),
                line: Some(fault.line),
                column: Some(fault.column),
            });
            None
        }
    }
}

/// Tells if a text holds a character that rule 9 of 7.37 refuses: a control character, a bidirectional control, a
/// zero-width character, a separator, the byte order mark or the form of an HTML tag.
fn has_refused_chars(s: &str) -> bool {
    crate::annotation::check_chars(s).is_err()
}

/// The member `title` (22.2): 1 to 128 characters, no control character, no character that rule 9 of 7.37 refuses,
/// and no space as the first or the last character.
fn title(cx: &mut Ctx, f: &Field<'_>) -> Option<String> {
    let text = f.text(cx, TextRule::chars(1, MAX_ALERT_TITLE_CHARS))?;
    if has_refused_chars(&text) {
        f.fail(cx, ErrorCode::BadFormat, "must not hold a character that rule 9 of 7.37 refuses");
        return None;
    }
    if text.starts_with(' ') || text.ends_with(' ') {
        f.fail(cx, ErrorCode::BadFormat, "must not start or end with a space");
        return None;
    }
    Some(text)
}

/// The member `unit` (22.2): a unit of 4.20. The text of a unit `suffix:` or `prefix:` holds no character that rule 9
/// of 7.37 refuses, because a message holds it (28.3).
fn alert_unit(cx: &mut Ctx, f: &Field<'_>) -> Option<String> {
    let text = unit(cx, f)?;
    let custom = text.strip_prefix("suffix:").or_else(|| text.strip_prefix("prefix:"));
    if custom.is_some_and(has_refused_chars) {
        f.fail(cx, ErrorCode::BadFormat, "must not hold a character that rule 9 of 7.37 refuses");
        return None;
    }
    Some(text)
}

/// A duration of 4.4 from `min_ms` to `max_ms`. A text outside the grammar gives `bad_format`, and a value outside
/// the range gives `out_of_range`.
fn duration(cx: &mut Ctx, f: &Field<'_>, min_ms: u64, max_ms: u64, range: &str) -> Option<DurationText> {
    let text = f.text(cx, ANY)?;
    match parse_duration_ms(&text) {
        None => {
            f.fail(cx, ErrorCode::BadFormat, "must be a duration (4.4)");
            None
        }
        Some(ms) if !(min_ms..=max_ms).contains(&ms) => {
            f.fail(cx, ErrorCode::OutOfRange, &format!("must be {range}"));
            None
        }
        Some(ms) => Some(DurationText::new(text, ms)),
    }
}

/// A ref (4.3): `^[A-Za-z][A-Za-z0-9_]{0,15}$`, else `bad_format`.
fn ref_text(cx: &mut Ctx, f: &Field<'_>) -> Option<String> {
    let text = f.text(cx, ANY)?;
    if crate::document::is_valid_query_ref(&text) {
        Some(text)
    } else {
        f.fail(cx, ErrorCode::BadFormat, "must match ^[A-Za-z][A-Za-z0-9_]{0,15}$ (4.3)");
        None
    }
}

/// The member `queries`: 1 to 8 queries with the profile "alert" (23.3, M1).
fn queries(cx: &mut Ctx, f: &Field<'_>, facts: &mut Facts<'_>) -> Option<Vec<QueryData>> {
    let items = f.items(cx, 1, MAX_ALERT_QUERIES, ErrorCode::OutOfRange)?;
    facts.refs_read[0] = true;
    let mut out = Vec::with_capacity(items.len());
    let mut ok = true;
    for item in &items {
        let (query, name, format) = alert_query(cx, &item);
        let ptr = item.ptr().into_owned();
        facts.items.push(RefItem { ptr, name, what: What::Query(format), reads: Reads::default() });
        match query {
            Some(q) => out.push(q),
            None => ok = false,
        }
    }
    ok.then_some(out)
}

/// The member `expressions`: 0 to 16 expressions (23.13, M8).
fn expressions<'a>(cx: &mut Ctx, f: &Field<'a>, facts: &mut Facts<'a>) -> Option<Vec<Expression>> {
    let items = f.items(cx, 0, MAX_ALERT_EXPRESSIONS, ErrorCode::OutOfRange)?;
    facts.refs_read[1] = true;
    let mut out = Vec::with_capacity(items.len());
    let mut ok = true;
    for item in &items {
        match expression(cx, &item, facts) {
            Some(x) => out.push(x),
            None => ok = false,
        }
    }
    ok.then_some(out)
}

/// The member `kind` (M9): a kind of 23.13. `classic_condition` and `sql` give `not_permitted` (21.4). Another text
/// gives `bad_format`.
fn kind(cx: &mut Ctx, f: &Field<'_>) -> Option<ExpressionKind> {
    let Json::Str(s) = f.json else {
        f.fail(cx, ErrorCode::WrongType, "must be text");
        return None;
    };
    if s == "classic_condition" || s == "sql" {
        f.fail(
            cx,
            ErrorCode::NotPermitted,
            "is a kind that Hune does not have; the kinds are reduce, math, resample and threshold (21.4)",
        );
        return None;
    }
    f.en::<ExpressionKind>(cx)
}

/// The member `input` (M11): a text. The rules X2 and X3 check the ref that it names.
fn input(cx: &mut Ctx, obj: &mut Obj<'_>) -> Option<String> {
    let f = obj.get(cx, "input")?;
    let Json::Str(s) = f.json else {
        f.fail(cx, ErrorCode::WrongType, "must be text");
        return None;
    };
    Some(s.clone())
}

/// One expression (23.13 to 23.19). An expression whose `kind` did not read gets no other member check (23.13).
fn expression<'a>(cx: &mut Ctx, f: &Field<'a>, facts: &mut Facts<'a>) -> Option<Expression> {
    let ptr = f.ptr().into_owned();
    let reads = Reads::of(f.json);
    let Some(obj) = f.object(cx, "expression") else {
        facts.items.push(RefItem { ptr, name: None, what: What::UnknownKind, reads });
        return None;
    };
    let mut obj = obj.missing_at_member();
    let name = obj.get(cx, "ref").and_then(|f| ref_text(cx, &f));
    let Some(kind) = obj.get(cx, "kind").and_then(|f| kind(cx, &f)) else {
        obj.skip_all();
        facts.items.push(RefItem { ptr, name, what: What::UnknownKind, reads });
        return None;
    };
    let (body, what) = match kind {
        ExpressionKind::Reduce => {
            let input = input(cx, &mut obj);
            let function = obj.en::<ReduceFunction>(cx, "function");
            let mode = obj.en::<ReduceMode>(cx, "mode");
            obj.finish(cx, &["ref", "kind", "input", "function", "mode"]);
            let what = What::Reduce(input.clone());
            let body = (|| Some(ExpressionBody::Reduce { input: input?, function: function?, mode: mode? }))();
            (body, what)
        }
        ExpressionKind::Math => {
            let read = obj.get(cx, "expression").and_then(|f| math_text(cx, &f));
            obj.finish(cx, &["ref", "kind", "expression"]);
            let what = What::Math(read.as_ref().map(|(_, tree)| tree.refs.clone()));
            (read.map(|(expression, tree)| ExpressionBody::Math { expression, tree }), what)
        }
        ExpressionKind::Resample => {
            let input = input(cx, &mut obj);
            let window = obj.get(cx, "window").and_then(|f| duration(cx, &f, SECOND_MS, DAY_MS, "1s to 1d"));
            let function = obj.en::<ReduceFunction>(cx, "function");
            obj.finish(cx, &["ref", "kind", "input", "window", "function"]);
            let what = What::Resample(input.clone());
            let body = (|| Some(ExpressionBody::Resample { input: input?, window: window?, function: function? }))();
            (body, what)
        }
        ExpressionKind::Threshold => {
            let input = input(cx, &mut obj);
            let mut levels = Vec::new();
            let steps = obj.get(cx, "steps").and_then(|f| steps(cx, &f, &mut levels));
            obj.finish(cx, &["ref", "kind", "input", "steps"]);
            let what = What::Threshold(input.clone(), levels);
            let body = (|| Some(ExpressionBody::Threshold { input: input?, steps: steps? }))();
            (body, what)
        }
    };
    facts.items.push(RefItem { ptr, name: name.clone(), what, reads });
    Some(Expression { expr_ref: name?, body: body? })
}

/// The member `expression` of a Math (M13): a text that passes the checks of 23.16. A fault of the lexer or of the
/// parser has the column of the fault (22.6, rule 4).
fn math_text(cx: &mut Ctx, f: &Field<'_>) -> Option<(String, math::MathTree)> {
    let Json::Str(s) = f.json else {
        f.fail(cx, ErrorCode::WrongType, "must be text");
        return None;
    };
    match math::parse(s) {
        Ok(tree) => Some((s.clone(), tree)),
        Err(fault) => {
            let message = match fault.column {
                Some(c) => format!("expression column {c}: {}; value {}", fault.message, show(f.json)),
                None => format!("{}; value {}", fault.message, show(f.json)),
            };
            let mut e = ValidationError::new(f.ptr().into_owned(), fault.code, message);
            e.column = fault.column;
            cx.push_error(e);
            None
        }
    }
}

/// The member `steps` of the Threshold (M14): 1 to 4 levels. A count outside the range gives `out_of_range`, and the
/// levels get no other check (23.19). `levels` gets each level that passed its member checks.
fn steps(cx: &mut Ctx, f: &Field<'_>, levels: &mut Vec<LevelFacts>) -> Option<Vec<Level>> {
    let items = f.items(cx, 1, MAX_ALERT_LEVELS, ErrorCode::OutOfRange)?;
    let mut out = Vec::with_capacity(items.len());
    let mut ok = true;
    for item in &items {
        match level(cx, &item) {
            Some(l) => {
                levels.push(LevelFacts { ptr: item.ptr().into_owned(), level: l.clone() });
                out.push(l);
            }
            None => ok = false,
        }
    }
    ok.then_some(out)
}

/// One level: `severity`, `is` and `values` (23.19).
fn level(cx: &mut Ctx, f: &Field<'_>) -> Option<Level> {
    let mut obj = f.object(cx, "level")?.missing_at_member();
    let severity = obj.en::<Severity>(cx, "severity");
    let is = obj.en::<LevelIs>(cx, "is");
    let values = obj.get(cx, "values").and_then(|f| level_values(cx, &f, is));
    obj.finish(cx, &["severity", "is", "values"]);
    Some(Level { severity: severity?, is: is?, values: values? })
}

/// The member `values` of a level: 1 number for `above` and `below`, 2 numbers for `within` and `outside`, the first
/// lower than the second (23.19, rules 2 and 3). With an `is` that did not read, the count is 1 or 2.
fn level_values(cx: &mut Ctx, f: &Field<'_>, is: Option<LevelIs>) -> Option<Vec<f64>> {
    let Json::Arr(a) = f.json else {
        f.fail(cx, ErrorCode::WrongType, "must be an array");
        return None;
    };
    let (min, max) = match is {
        Some(LevelIs::Above | LevelIs::Below) => (1, 1),
        Some(LevelIs::Within | LevelIs::Outside) => (2, 2),
        None => (1, 2),
    };
    if !(min..=max).contains(&a.len()) {
        let rule = match is {
            Some(is) if min == max => format!("must have {min} items for is = {is}"),
            _ => "must have 1 or 2 items".to_owned(),
        };
        cx.push(&f.ptr(), ErrorCode::OutOfRange, format!("values {rule}; value {} items", a.len()));
        return None;
    }
    let items = f.items(cx, min, max, ErrorCode::OutOfRange)?;
    let read: Vec<Option<f64>> = items.iter().map(|i| i.num(cx)).collect();
    let values: Vec<f64> = read.into_iter().collect::<Option<_>>()?;
    if matches!(is, Some(LevelIs::Within | LevelIs::Outside))
        && let [low, high] = values[..]
        && high <= low
        && let Some(second) = items.get(1)
    {
        second.fail(cx, ErrorCode::OutOfRange, "must be above the first value");
        return None;
    }
    Some(values)
}

/// The member `notify`: 1 to 4 escalation steps (22.2).
fn notify(cx: &mut Ctx, f: &Field<'_>, facts: &mut Facts<'_>) -> Option<Vec<NotifyStep>> {
    let items = f.items(cx, 1, MAX_NOTIFY_STEPS, ErrorCode::OutOfRange)?;
    let mut out = Vec::with_capacity(items.len());
    let mut ok = true;
    for (index, item) in items.iter().enumerate() {
        match notify_step(cx, &item, index, facts) {
            Some(s) => out.push(s),
            None => ok = false,
        }
    }
    ok.then_some(out)
}

/// One escalation step: `after` and `channels` (22.2).
fn notify_step(cx: &mut Ctx, f: &Field<'_>, index: usize, facts: &mut Facts<'_>) -> Option<NotifyStep> {
    let ptr = f.ptr().into_owned();
    let mut step = StepFacts { ptr, after_ms: None, channels: Vec::new() };
    let Some(obj) = f.object(cx, "escalation step") else {
        facts.notify.push(step);
        return None;
    };
    let mut obj = obj.missing_at_member();
    let after = obj.get(cx, "after").and_then(|f| after(cx, &f, index));
    step.after_ms = after.as_ref().map(DurationText::ms);
    let channels = obj.get(cx, "channels").and_then(|f| channels(cx, &f, &mut step.channels));
    obj.finish(cx, &["after", "channels"]);
    facts.notify.push(step);
    Some(NotifyStep { after: after?, channels: channels? })
}

/// The member `after` of the escalation step `index` (from 0). The escalation step 1 takes exactly `0m`, and another
/// value gives `out_of_range`. A later step takes a duration of 4.4 from 1m to 7d (22.2, rules 1 and 2).
fn after(cx: &mut Ctx, f: &Field<'_>, index: usize) -> Option<DurationText> {
    if index > 0 {
        return duration(cx, f, MINUTE_MS, MAX_AFTER_MS, "1m to 7d after the escalation step 1");
    }
    let text = f.text(cx, ANY)?;
    if text == "0m" {
        return Some(DurationText::new(text, 0));
    }
    f.fail(cx, ErrorCode::OutOfRange, "must be 0m in the escalation step 1");
    None
}

/// The member `channels`: 1 to 8 items (22.2). An item is a channel name of the grammar `^[a-z0-9][a-z0-9-]{0,39}$`,
/// or a destination object. `facts` gets each item that passed its member checks, with its index.
fn channels(cx: &mut Ctx, f: &Field<'_>, facts: &mut Vec<(usize, ItemFacts)>) -> Option<Vec<NotifyItem>> {
    let items = f.items(cx, 1, MAX_STEP_CHANNELS, ErrorCode::OutOfRange)?;
    let mut out = Vec::with_capacity(items.len());
    let mut ok = true;
    for (j, item) in items.iter().enumerate() {
        let read = match item.json {
            Json::Obj(_) => destination(cx, &item).map(NotifyItem::Destination),
            _ => channel_name(cx, &item).map(NotifyItem::Channel),
        };
        match read {
            Some(item) => {
                facts.push((j, ItemFacts { channel: item.channel().to_owned(), to: item.to().map(str::to_owned) }));
                out.push(item);
            }
            None => ok = false,
        }
    }
    ok.then_some(out)
}

/// A channel name (22.2): `^[a-z0-9][a-z0-9-]{0,39}$`, else `bad_format`.
fn channel_name(cx: &mut Ctx, f: &Field<'_>) -> Option<String> {
    let text = f.text(cx, ANY)?;
    if is_valid_id(&text) {
        Some(text)
    } else {
        f.fail(cx, ErrorCode::BadFormat, "must match ^[a-z0-9][a-z0-9-]{0,39}$");
        None
    }
}

/// A destination (22.2): the members `channel`, `to` and `label`. The object is closed.
fn destination(cx: &mut Ctx, f: &Field<'_>) -> Option<Destination> {
    let mut obj = f.object(cx, "destination")?.missing_at_member();
    let channel = obj.get(cx, "channel").and_then(|f| channel_name(cx, &f));
    let to = obj.get(cx, "to").and_then(|f| destination_to(cx, &f));
    let label = obj.opt("label").map(|f| destination_label(cx, &f));
    obj.finish(cx, &DESTINATION_MEMBERS);
    Some(Destination { channel: channel?, to: to?, label: label.map_or(Some(None), |l| l.map(Some))? })
}

/// The member `to` (22.2): `^-?[0-9]{1,20}$`, else `bad_format`. A public name never passes.
fn destination_to(cx: &mut Ctx, f: &Field<'_>) -> Option<String> {
    let text = f.text(cx, ANY)?;
    let digits = text.strip_prefix('-').unwrap_or(&text);
    if (1..=20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(text)
    } else {
        f.fail(cx, ErrorCode::BadFormat, "must match ^-?[0-9]{1,20}$ (22.2 rule 9)");
        None
    }
}

/// The member `label` (22.2): 1 to 100 characters, no control character, no character that rule 9 of 7.37 refuses, and
/// no space as the first or the last character. A `null` is a `wrong_type`: Hune never removes the label.
fn destination_label(cx: &mut Ctx, f: &Field<'_>) -> Option<String> {
    let text = f.text(cx, TextRule::chars(1, MAX_DEST_LABEL_CHARS))?;
    if has_refused_chars(&text) {
        f.fail(cx, ErrorCode::BadFormat, "must not hold a character that rule 9 of 7.37 refuses");
        return None;
    }
    if text.starts_with(' ') || text.ends_with(' ') {
        f.fail(cx, ErrorCode::BadFormat, "must not start or end with a space");
        return None;
    }
    Some(text)
}

// ------------------------------------------------------------------ step 6: the rules across members

/// The rules X1 to X7 of 23.22 in this order, then the rules of `notify` (22.2). Each rule walks the items in ref
/// order.
fn cross(cx: &mut Ctx, facts: &Facts<'_>) {
    if facts.refs_read == [true, true] {
        ref_rules(cx, facts);
    }
    notify_rules(cx, &facts.notify);
    format_rule(cx, facts);
}

/// The words that say what a ref is, for the message of `wrong_type` (23.21): "a table query", "a Reduce".
fn origin_words(what: &What) -> &'static str {
    match what {
        What::Query(Some(QueryFormat::Table)) => "a table query",
        What::Query(Some(QueryFormat::TimeSeries)) => "a time series query",
        What::Query(_) => "a query",
        What::UnknownKind => "an expression",
        What::Reduce(_) => "a Reduce",
        What::Resample(_) => "a Resample",
        What::Threshold(..) => "a Threshold",
        What::Math(_) => "a Math",
    }
}

/// The rules X1 to X7 of 23.22, on a complete ref order.
fn ref_rules(cx: &mut Ctx, facts: &Facts<'_>) {
    let items = &facts.items;
    // The first item of each ref, in ref order (23.2, rule 6). A later item with the same ref is refused by X1.
    let first_of = |name: &str| items.iter().position(|it| it.name.as_deref() == Some(name));
    // A name that an item at `at` reads names an earlier ref (23.2, rule 4).
    let earlier = |name: &str, at: usize| first_of(name).filter(|&k| k < at);
    let mut duplicate = vec![false; items.len()];

    // X1: the refs are unique.
    for (i, it) in items.iter().enumerate() {
        if let Some(name) = &it.name
            && first_of(name).is_some_and(|k| k < i)
        {
            duplicate[i] = true;
            cx.push(
                &format!("{}/ref", it.ptr),
                ErrorCode::NotUnique,
                format!("ref must be unique over the queries and the expressions; value {}", quoted(name)),
            );
        }
    }

    // X2: each input and each $REF of a Math text names an earlier ref.
    for (i, it) in items.iter().enumerate() {
        match &it.what {
            What::Reduce(Some(input)) | What::Resample(Some(input)) | What::Threshold(Some(input), _)
                if earlier(input, i).is_none() =>
            {
                cx.push(
                    &format!("{}/input", it.ptr),
                    ErrorCode::BadReference,
                    format!("input must name an earlier ref (23.2); value {}", quoted(input)),
                );
            }
            What::Math(Some(refs)) => {
                let mut seen: Vec<&str> = Vec::new();
                for r in refs {
                    if seen.contains(&r.name.as_str()) {
                        continue;
                    }
                    seen.push(&r.name);
                    if earlier(&r.name, i).is_none() {
                        let mut e = ValidationError::new(
                            format!("{}/expression", it.ptr),
                            ErrorCode::BadReference,
                            format!("expression column {}: ${} must name an earlier ref (23.2)", r.column, r.name),
                        );
                        e.column = Some(r.column);
                        cx.push_error(e);
                    }
                }
            }
            _ => {}
        }
    }

    // X3: the static types (23.21), computed in ref order with the one table of `expr::types`.
    let mut types: Vec<Option<RefType>> = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let type_of = |name: &str| earlier(name, i).and_then(|k| types[k]);
        let (needed, input) = match &it.what {
            What::Reduce(input) => (input_type(ExpressionKind::Reduce), input.as_deref()),
            What::Resample(input) => (input_type(ExpressionKind::Resample), input.as_deref()),
            What::Threshold(input, _) => (input_type(ExpressionKind::Threshold), input.as_deref()),
            _ => (None, None),
        };
        if let (Some(needed), Some(input)) = (needed, input)
            && let Some(found) = type_of(input)
            && found != needed
        {
            // The message names the ref, what it is, the type that it has, and the item that gives the type that the input needs.
            let origin = earlier(input, i).map_or("a ref", |k| origin_words(&items[k].what));
            let fix = match needed {
                RefType::Series => "A time series query gives series.",
                RefType::Numbers => "A table query and a Reduce give numbers.",
            };
            cx.push(
                &format!("{}/input", it.ptr),
                ErrorCode::WrongType,
                format!(
                    "input must name a ref of the type {}; ref {} is {}, which gives {}. {}",
                    needed.name(),
                    quoted(input),
                    origin,
                    found.name(),
                    fix
                ),
            );
        }
        let ty = match &it.what {
            What::Query(Some(format)) => query_type(*format),
            What::Query(None) | What::UnknownKind => None,
            What::Reduce(_) => output_type(ExpressionKind::Reduce),
            What::Resample(_) => output_type(ExpressionKind::Resample),
            What::Threshold(..) => output_type(ExpressionKind::Threshold),
            What::Math(None) => None,
            What::Math(Some(refs)) => math_type(refs.iter().map(|r| type_of(&r.name))),
        };
        types.push(ty);
    }

    // X4: one Threshold.
    let mut thresholds = items.iter().filter(|it| matches!(it.what, What::Threshold(..)));
    thresholds.next();
    for it in thresholds {
        cx.push(
            &format!("{}/kind", it.ptr),
            ErrorCode::NotPermitted,
            "kind threshold must occur one time in an alert: the condition is the one Threshold (23.20)".to_owned(),
        );
    }

    // X5: the rules C1 to C4 of the levels.
    for it in items {
        if let What::Threshold(_, levels) = &it.what {
            level_rules(cx, levels);
        }
    }

    // X6: the condition names a ref, and that ref is the Threshold.
    let condition_item = facts.condition.as_deref().and_then(first_of);
    if let Some(condition) = &facts.condition {
        match condition_item.map(|k| &items[k].what) {
            None => cx.push(
                "/condition",
                ErrorCode::BadReference,
                format!("condition must name a ref of the alert; value {}", quoted(condition)),
            ),
            // A ref with no known kind gives no second error (23.21, rule 3).
            Some(What::Threshold(..) | What::UnknownKind) => {}
            Some(_) => cx.push(
                "/condition",
                ErrorCode::NotThreshold,
                format!("condition must name the Threshold of the alert; value {}", quoted(condition)),
            ),
        }
    }

    // X7: each ref, except the condition, is read by a later expression.
    for (i, it) in items.iter().enumerate() {
        let Some(name) = &it.name else { continue };
        if duplicate[i] || condition_item == Some(i) {
            continue;
        }
        let used = items.iter().skip(i + 1).any(|later| later.reads.reads(name));
        if !used {
            cx.push(
                &format!("{}/ref", it.ptr),
                ErrorCode::NotUsed,
                format!("ref {} must be read by a later expression, or be the condition (23.2)", quoted(name)),
            );
        }
    }
}

/// The rules C1 to C4 of 23.19 on the levels that passed their member checks. The level under a level is the
/// nearest earlier level that passed.
fn level_rules(cx: &mut Ctx, levels: &[LevelFacts]) {
    let Some(first) = levels.first() else { return };
    for (k, high) in levels.iter().enumerate().skip(1) {
        let low = &levels[k - 1];
        let (h, l) = (&high.level, &low.level);
        // C1: a severity occurs in one level only. C2 does not apply when C1 applies.
        if levels[..k].iter().any(|e| e.level.severity == h.severity) {
            cx.push(
                &format!("{}/severity", high.ptr),
                ErrorCode::NotUnique,
                format!("severity must occur in one level only; value {}", h.severity),
            );
        } else if h.severity.rank() <= l.severity.rank() {
            // C2: the severity is higher than the severity of the level under it.
            cx.push(
                &format!("{}/severity", high.ptr),
                ErrorCode::NotOrdered,
                format!(
                    "severity must be above the severity {} of the level under it; value {}",
                    l.severity, h.severity
                ),
            );
        }
        // C3: all the levels have the operator of the first level.
        if h.is != first.level.is {
            cx.push(
                &format!("{}/is", high.ptr),
                ErrorCode::MixedDirection,
                format!("is must be the operator {} of the first level; value {}", first.level.is, h.is),
            );
        }
        // C4: the level is stricter than the level under it, when the two levels have the same operator.
        if h.is == l.is && !stricter(h, l) {
            cx.push(
                &format!("{}/values", high.ptr),
                ErrorCode::NotStricter,
                format!("values must be stricter than the values of the level under it (23.19), for is = {}", h.is),
            );
        }
    }
}

/// Tells if the level `k` is stricter than the level `j` under it (the table of C4 in 23.19).
fn stricter(k: &Level, j: &Level) -> bool {
    match (k.is, &k.values[..], &j.values[..]) {
        (LevelIs::Above, [xk], [xj]) => xk > xj,
        (LevelIs::Below, [xk], [xj]) => xk < xj,
        (LevelIs::Within, [k0, k1], [j0, j1]) => j0 <= k0 && k1 <= j1 && (k0, k1) != (j0, j1),
        (LevelIs::Outside, [k0, k1], [j0, j1]) => k0 <= j0 && j1 <= k1 && (k0, k1) != (j0, j1),
        _ => false,
    }
}

/// The rules of `notify` (22.2, rules 2 to 4) in the order of the document: each `after` is later than the `after`
/// of the step before it. A fixed channel occurs one time in all the steps. A destination (channel and `to`) occurs
/// one time. A text item and a destination with the same channel name give `not_unique` at the second item.
fn notify_rules(cx: &mut Ctx, steps: &[StepFacts]) {
    let mut before: Option<u64> = None;
    let mut texts: Vec<&str> = Vec::new();
    let mut destinations: Vec<(&str, &str)> = Vec::new();
    for step in steps {
        if let Some(ms) = step.after_ms {
            if let Some(prev) = before
                && ms <= prev
            {
                cx.push(
                    &format!("{}/after", step.ptr),
                    ErrorCode::OutOfRange,
                    "after must be later than the after of the escalation step before it".to_owned(),
                );
            }
            before = Some(ms);
        }
        for (j, item) in &step.channels {
            let name = item.channel.as_str();
            let twice = match item.to.as_deref() {
                None => texts.contains(&name) || destinations.iter().any(|(c, _)| *c == name),
                Some(to) => destinations.contains(&(name, to)) || texts.contains(&name),
            };
            if twice {
                let what = if item.to.is_some() { "destination" } else { "channel" };
                cx.push(
                    &format!("{}/channels/{j}", step.ptr),
                    ErrorCode::NotUnique,
                    format!("{what} must occur one time in notify; value {}", quoted(name)),
                );
            } else {
                match item.to.as_deref() {
                    None => texts.push(name),
                    Some(to) => destinations.push((name, to)),
                }
            }
        }
    }
}

/// The rule of the alert format (22.8 rule 4). A document of the format 1 with a destination gives `bad_format` at the
/// item. A document of the format 2 with no destination gives `bad_format` at `/format_version`. The second check
/// runs only when each item of `notify` read, so it never claims that a destination is absent when it did not read.
fn format_rule(cx: &mut Ctx, facts: &Facts<'_>) {
    let mut any_destination = false;
    for step in &facts.notify {
        for (j, item) in &step.channels {
            if item.to.is_none() {
                continue;
            }
            any_destination = true;
            if facts.format == 1 {
                cx.push(
                    &format!("{}/channels/{j}", step.ptr),
                    ErrorCode::BadFormat,
                    "a destination needs format_version 2 (22.8 rule 4)".to_owned(),
                );
            }
        }
    }
    if facts.format == 2 && facts.notify_read && !any_destination {
        cx.push(
            "/format_version",
            ErrorCode::BadFormat,
            "format_version 2 needs one destination in notify, and this document has none (22.8 rule 4)".to_owned(),
        );
    }
}
