// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expansion of a Kafka query and the property PK (7.45, 7.46).
//!
//! The engine never writes a value in the text of the query. It parses the text one time (7.39). It
//! checks the grammar of the stored tree T0. Then it replaces each string leaf that is a macro or a
//! placeholder by a typed value, and so it makes the tree T1. A free value stays inside its leaf:
//!
//! - PK1: T1 and T0 have the same member names and the same structure of objects. The only change is a
//!   leaf that becomes a typed value. The array of a format `json` or `json_number` replaces the
//!   operand of one `in`.
//! - PK2: a free value is never in a name place. The check of the grammar refuses the place.
//! - PK3: a value of the format `number` or `bool` follows the grammar of its format.
//! - PK4: an operand of T1 holds at most `MAX_QUERY_STRING_BYTES`, and an `in` of T1 holds at most
//!   `MAX_IN_ITEMS` items.
//!
//! [`prepare`] does the steps 1 to 7 of 7.46 on the SQL lines. A fault of the text, of the grammar or of the
//! lists gives `422 sql_invalid` ([`KafkaExpandError::Invalid`]). A value that breaks PK or its format gives
//! `422 variable_value_refused`. A variable that the request does not give gives `400 bad_request`.

use std::fmt;

use crate::kafka::grammar::{Check, Class, Fault, Item, Macro, Part, Phase, WholeFormat, check_top, classify};
use crate::kafka::json::{JsonError, JsonErrorKind, KValue, Seg, Span, locate, parse_text, pointer, to_query_json};
use crate::kafka::limits::{MAX_IN_ITEMS, MAX_QUERY_NODES, MAX_QUERY_STRING_BYTES};
use crate::kafka::plan::KafkaPlan;
use crate::mongo::expand::{join_lines, line_column};
use crate::mongo::grammar::{EmbFormat, NoVariables, ResolvedNames};
use crate::sql::formats::{self, Subject};
use crate::sql::values::{Resolved, ResolvedValues, Selection, ValueRefused, is_number_text};
use crate::sql::{SqlUse, Stage, TimeRange};

/// The cause of a `sql_invalid` error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidKind {
    /// A fault of the profile of 7.39.
    Json,
    /// A limit of 7.39.
    Limit,
    /// The top object breaks 7.40, or a necessary member is absent.
    Top,
    /// A member or a value that 7.40 to 7.43 refuse.
    Grammar,
    /// A macro that is not valid (7.45).
    Macro,
    /// A placeholder in a place or with a format that 7.45 refuses, or a list with no format.
    Placeholder,
    /// A topic or a group that the source does not list (7.44).
    Reference,
    /// The check of the expanded tree failed (step 6 of 7.46).
    Guard,
}

/// The error `422 sql_invalid` of the language (7.39, 7.46).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KafkaInvalid {
    /// The cause.
    pub kind: InvalidKind,
    /// The English message. It holds no value of a variable.
    pub message: String,
    /// The JSON pointer inside the query text, for example `/messages/filter/and/2/key`. It is empty when
    /// the fault has no place in the tree.
    pub pointer: String,
    /// In the stored text, or in the expanded tree (which has no position).
    pub stage: Stage,
    /// The index of the SQL line, from 1. The member `line` of the API error.
    pub line: Option<u32>,
    /// The column in the line, in characters, from 1.
    pub column: Option<u32>,
}

impl fmt::Display for KafkaInvalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.pointer.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.pointer, self.message)
        }
    }
}

/// The error of [`prepare`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KafkaExpandError {
    /// `422 sql_invalid`.
    Invalid(KafkaInvalid),
    /// `400 bad_request`: the query names a variable of the document, and the request has no member for it.
    MissingVariable(String),
    /// `422 variable_value_refused`.
    ValueRefused(ValueRefused),
}

impl KafkaExpandError {
    /// Gives the API error code of 6.8.
    pub fn api_code(&self) -> &'static str {
        match self {
            KafkaExpandError::Invalid(_) => "sql_invalid",
            KafkaExpandError::MissingVariable(_) => "bad_request",
            KafkaExpandError::ValueRefused(_) => "variable_value_refused",
        }
    }
}

impl fmt::Display for KafkaExpandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KafkaExpandError::Invalid(e) => e.fmt(f),
            KafkaExpandError::MissingVariable(n) => write!(f, "the request has no value for the variable {n}"),
            KafkaExpandError::ValueRefused(r) => r.fmt(f),
        }
    }
}

impl std::error::Error for KafkaExpandError {}

/// The input of [`prepare`].
#[derive(Debug, Clone)]
pub struct KafkaExpandRequest<'a> {
    /// The variables of the document and the checked values of the request (7.7).
    pub values: &'a ResolvedValues,
    /// The checked time range (7.3).
    pub range: TimeRange,
    /// The key `topics` of the source (7.44).
    pub topics: &'a [String],
    /// The key `groups` of the source. `None` for a source with no key `groups`.
    pub groups: Option<&'a [String]>,
}

/// Where a fault is in the stored text.
struct Locator<'a> {
    span: &'a Span,
    text: &'a str,
}

fn invalid_kind(item: Item) -> InvalidKind {
    match item {
        Item::KQ1 => InvalidKind::Limit,
        Item::KQ2 => InvalidKind::Top,
        Item::KQ3 | Item::KQ4 => InvalidKind::Grammar,
        Item::KQ5 => InvalidKind::Macro,
        Item::KQ6 | Item::KQ7 => InvalidKind::Placeholder,
        Item::KQ8 => InvalidKind::Reference,
    }
}

fn invalid_from_fault(f: &Fault, top: &KValue, loc: Option<&Locator<'_>>, stage: Stage) -> KafkaInvalid {
    let (line, column) = match loc {
        Some(l) => {
            let (a, b) = line_column(l.text, locate(l.span, top, &f.path, f.at_key));
            (Some(a), Some(b))
        }
        None => (None, None),
    };
    KafkaInvalid { kind: invalid_kind(f.item), message: f.message.clone(), pointer: f.pointer(), stage, line, column }
}

/// Gives the first fault in the order of the text.
fn first_fault<'f>(faults: &'f [Fault], top: &KValue, loc: Option<&Locator<'_>>) -> Option<&'f Fault> {
    match loc {
        Some(l) => faults.iter().min_by_key(|f| locate(l.span, top, &f.path, f.at_key)),
        None => faults.first(),
    }
}

fn json_invalid(text: &str, e: &JsonError) -> KafkaInvalid {
    let (line, column) = line_column(text, e.offset);
    let kind = match e.kind {
        JsonErrorKind::BadFormat => InvalidKind::Json,
        JsonErrorKind::TooDeep | JsonErrorKind::TooLarge => InvalidKind::Limit,
    };
    KafkaInvalid {
        kind,
        message: e.message.clone(),
        pointer: String::new(),
        stage: Stage::Stored,
        line: Some(line),
        column: Some(column),
    }
}

/// Steps 1 to 7 of 7.46 on the SQL lines of a panel: join, parse, check the grammar of T0, expand, check PK,
/// check the grammar of T1 and build the plan.
///
/// # Errors
///
/// See [`KafkaExpandError`].
pub fn prepare<S: AsRef<str>>(lines: &[S], req: &KafkaExpandRequest<'_>) -> Result<KafkaPlan, KafkaExpandError> {
    let text = join_lines(lines);
    let parsed = parse_text(&text).map_err(|e| KafkaExpandError::Invalid(json_invalid(&text, &e)))?;
    let loc = Locator { span: &parsed.span, text: &text };
    run(&parsed.value, Some(&loc), req)
}

fn run(top: &KValue, loc: Option<&Locator<'_>>, req: &KafkaExpandRequest<'_>) -> Result<KafkaPlan, KafkaExpandError> {
    let vars = ResolvedNames(req.values);
    // The run keeps no warning, and the use changes a warning only (23.4, A2): the use of a panel keeps the faults.
    let check =
        Check { phase: Phase::Stored, vars: &vars, topics: req.topics, groups: req.groups, usage: SqlUse::Panel };
    let checked = check_top(top, &check);
    if let Some(f) = first_fault(&checked.report.faults, top, loc) {
        return Err(KafkaExpandError::Invalid(invalid_from_fault(f, top, loc, Stage::Stored)));
    }
    // Step 4 and 5: the expansion and the property PK for each inserted value.
    let mut ex = Ex { req, path: Vec::new(), inserted: Vec::new(), nodes: top.node_count() };
    let t1 = ex.walk(top)?;
    let guard = |message: String, pointer: String| {
        KafkaExpandError::Invalid(KafkaInvalid {
            kind: InvalidKind::Guard,
            message,
            pointer,
            stage: Stage::Expanded,
            line: None,
            column: None,
        })
    };
    // Step 6: the check of the expanded tree. PK1 first.
    if !same_structure(top, &t1, "") {
        return Err(match ex.inserted.first() {
            Some((_, variable)) => pk_fail(variable),
            None => guard("the expansion changed the structure of the query".to_owned(), String::new()),
        });
    }
    let check1 = Check {
        phase: Phase::Expanded,
        vars: &NoVariables,
        topics: req.topics,
        groups: req.groups,
        usage: SqlUse::Panel,
    };
    let checked1 = check_top(&t1, &check1);
    if let Some(f) = checked1.report.faults.first() {
        // A fault at an inserted leaf is a fault of the value, and not of the document.
        if let Some((_, variable)) = ex.inserted.iter().find(|(p, _)| f.path.starts_with(p)) {
            return Err(KafkaExpandError::ValueRefused(ValueRefused {
                variable: variable.clone(),
                reason: format!("The value does not fit its place: {}.", f.message),
            }));
        }
        return Err(guard(f.message.clone(), f.pointer()));
    }
    // Step 7: the plan.
    match checked1.body {
        Some(body) => Ok(KafkaPlan { body, t1_json: to_query_json(&t1) }),
        None => Err(guard("the expanded tree gives no plan".to_owned(), String::new())),
    }
}

/// Checks PK1: the same names, the same structure, and a change only where a string leaf became a typed
/// value. An array replaces a string only as the operand of `in`.
fn same_structure(a: &KValue, b: &KValue, parent: &str) -> bool {
    let mut stack = vec![(a, b, parent)];
    while let Some((x, y, key)) = stack.pop() {
        match (x, y) {
            (KValue::Object(p), KValue::Object(q)) => {
                if p.len() != q.len() || p.iter().zip(q).any(|((k1, _), (k2, _))| k1 != k2) {
                    return false;
                }
                stack.extend(p.iter().zip(q).map(|((k, v1), (_, v2))| (v1, v2, k.as_str())));
            }
            (KValue::Array(p), KValue::Array(q)) => {
                if p.len() != q.len() {
                    return false;
                }
                stack.extend(p.iter().zip(q).map(|(v1, v2)| (v1, v2, key)));
            }
            (KValue::String(_), KValue::Array(_)) => {
                if key != "in" {
                    return false;
                }
            }
            (KValue::String(_), KValue::Object(_)) => return false,
            (KValue::String(_), _) => {}
            (KValue::Object(_) | KValue::Array(_), _) | (_, KValue::Object(_) | KValue::Array(_)) => return false,
            (p, q) => {
                if p != q {
                    return false;
                }
            }
        }
    }
    true
}

// ---- The expansion ----

#[derive(Clone, Copy)]
enum Pr<'a> {
    K(&'a str),
    I(usize),
}

struct Ex<'a> {
    req: &'a KafkaExpandRequest<'a>,
    path: Vec<Pr<'a>>,
    /// The path and the first variable of each leaf that the expansion replaced.
    inserted: Vec<(Vec<Seg>, String)>,
    nodes: usize,
}

fn refused(variable: &str, reason: &str) -> KafkaExpandError {
    KafkaExpandError::ValueRefused(ValueRefused { variable: variable.to_owned(), reason: reason.to_owned() })
}

fn pk_fail(variable: &str) -> KafkaExpandError {
    refused(variable, "The value changes the structure of the query.")
}

fn placeholder_error(message: &str, pointer: String) -> KafkaExpandError {
    KafkaExpandError::Invalid(KafkaInvalid {
        kind: InvalidKind::Placeholder,
        message: message.to_owned(),
        pointer,
        stage: Stage::Stored,
        line: None,
        column: None,
    })
}

impl<'a> Ex<'a> {
    fn owned_path(&self) -> Vec<Seg> {
        self.path
            .iter()
            .map(|p| match p {
                Pr::K(k) => Seg::Key((*k).to_owned()),
                Pr::I(i) => Seg::Index(*i),
            })
            .collect()
    }

    fn walk(&mut self, v: &'a KValue) -> Result<KValue, KafkaExpandError> {
        Ok(match v {
            KValue::Object(d) => {
                let mut out = Vec::with_capacity(d.len());
                for (k, val) in d {
                    self.path.push(Pr::K(k));
                    let nv = self.walk(val)?;
                    self.path.pop();
                    out.push((k.clone(), nv));
                }
                KValue::Object(out)
            }
            KValue::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for (i, val) in items.iter().enumerate() {
                    self.path.push(Pr::I(i));
                    let nv = self.walk(val)?;
                    self.path.pop();
                    out.push(nv);
                }
                KValue::Array(out)
            }
            KValue::String(s) => self.string(s)?,
            other => other.clone(),
        })
    }

    /// Counts the values that an insertion adds, and checks the bound of 7.39.
    fn account(&mut self, variable: &str, value: &KValue) -> Result<(), KafkaExpandError> {
        self.nodes += value.node_count().saturating_sub(1);
        if self.nodes > MAX_QUERY_NODES {
            return Err(refused(variable, "The values make the query have more than 10000 values."));
        }
        Ok(())
    }

    fn record(&mut self, variable: &str) {
        let p = self.owned_path();
        self.inserted.push((p, variable.to_owned()));
    }

    fn resolved(&self, name: &str) -> Result<&'a Resolved, KafkaExpandError> {
        self.req.values.get(name).ok_or_else(|| KafkaExpandError::MissingVariable(name.to_owned()))
    }

    fn string(&mut self, s: &'a str) -> Result<KValue, KafkaExpandError> {
        let vars = ResolvedNames(self.req.values);
        let mut warns = Vec::new();
        match classify(s, &vars, true, &mut warns) {
            Class::Text => Ok(KValue::String(s.to_owned())),
            Class::Macro(m) => Ok(match m {
                Macro::From => KValue::Int(self.req.range.from_ms()),
                Macro::To => KValue::Int(self.req.range.to_ms()),
            }),
            Class::Whole { name, format } => {
                let v = self.whole(name, format)?;
                self.record(name);
                self.account(name, &v)?;
                Ok(v)
            }
            Class::Embedded(parts) => {
                let v = self.embedded(&parts)?;
                if let Some(Part::Var { name, .. }) = parts.iter().find(|p| matches!(p, Part::Var { .. })) {
                    self.record(name);
                }
                Ok(v)
            }
            Class::Bad(b) => Err(placeholder_error(&b.message, pointer(&self.owned_path()))),
        }
    }

    /// The one value of a selection: a value, the `all_value`, or the empty text. A list is an error.
    fn one(&self, name: &str, r: &'a Resolved) -> Result<&'a str, KafkaExpandError> {
        match &r.selection {
            Selection::Single { value, .. } => Ok(value.as_str()),
            Selection::AllValue(t) => Ok(t.as_str()),
            Selection::Empty => Ok(""),
            Selection::List { .. } => Err(placeholder_error(
                &format!("the variable {name} gives a list: use the format json or json_number"),
                pointer(&self.owned_path()),
            )),
        }
    }

    /// The values of a selection, as a list.
    fn items(r: &'a Resolved) -> Vec<&'a str> {
        match &r.selection {
            Selection::Single { value, .. } => vec![value.as_str()],
            Selection::AllValue(t) => vec![t.as_str()],
            Selection::Empty => Vec::new(),
            Selection::List { values, .. } => values.iter().map(String::as_str).collect(),
        }
    }

    fn whole(&self, name: &str, format: WholeFormat) -> Result<KValue, KafkaExpandError> {
        let r = self.resolved(name)?;
        match format {
            WholeFormat::Text => text_leaf(name, self.one(name, r)?),
            WholeFormat::Number => {
                parse_number(self.one(name, r)?).ok_or_else(|| refused(name, "The value is not a number."))
            }
            WholeFormat::Bool => match self.one(name, r)? {
                "true" => Ok(KValue::Bool(true)),
                "false" => Ok(KValue::Bool(false)),
                _ => Err(refused(name, "The value is not true or false.")),
            },
            WholeFormat::Json => {
                let out: Result<Vec<KValue>, KafkaExpandError> =
                    Self::items(r).into_iter().map(|t| text_leaf(name, t)).collect();
                list_leaf(name, out?)
            }
            WholeFormat::JsonNumber => {
                let out: Result<Vec<KValue>, KafkaExpandError> = Self::items(r)
                    .into_iter()
                    .map(|t| parse_number(t).ok_or_else(|| refused(name, "A value is not a number.")))
                    .collect();
                list_leaf(name, out?)
            }
        }
    }

    fn embedded(&self, parts: &[Part<'_>]) -> Result<KValue, KafkaExpandError> {
        let mut out = String::new();
        let mut first_var = "";
        for part in parts {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Var { name, format, .. } => {
                    if first_var.is_empty() {
                        first_var = name;
                    }
                    let r = self.resolved(name)?;
                    out.push_str(&self.render(name, *format, r)?);
                }
            }
            if out.len() > MAX_QUERY_STRING_BYTES {
                return Err(refused(first_var, "The text is longer than 4096 bytes."));
            }
        }
        Ok(KValue::String(out))
    }

    /// Renders one embedded placeholder (7.45).
    fn render(&self, name: &str, format: EmbFormat, r: &'a Resolved) -> Result<String, KafkaExpandError> {
        let subject = match &r.selection {
            Selection::Single { value, .. } => Subject::One(value),
            Selection::Empty => Subject::One(""),
            Selection::AllValue(t) => Subject::AllValue(t),
            Selection::List { values, .. } => Subject::List { values, all: r.all },
        };
        Ok(match format {
            EmbFormat::None | EmbFormat::Raw | EmbFormat::Csv => match subject {
                Subject::One(v) | Subject::AllValue(v) => v.to_owned(),
                Subject::List { values, .. } if format == EmbFormat::Csv => values.join(","),
                Subject::List { .. } => {
                    return Err(placeholder_error(
                        &format!("the variable {name} gives a list: use the format csv or another format of a list"),
                        pointer(&self.owned_path()),
                    ));
                }
            },
            EmbFormat::Std(f) => formats::render(f, name, subject).unwrap_or_default(),
        })
    }
}

/// A string leaf from a value. The operand holds at most `MAX_QUERY_STRING_BYTES` (PK4).
fn text_leaf(name: &str, text: &str) -> Result<KValue, KafkaExpandError> {
    if text.len() > MAX_QUERY_STRING_BYTES {
        return Err(refused(name, "The text is longer than 4096 bytes."));
    }
    Ok(KValue::String(text.to_owned()))
}

fn list_leaf(name: &str, items: Vec<KValue>) -> Result<KValue, KafkaExpandError> {
    if items.len() > MAX_IN_ITEMS {
        return Err(refused(name, "The list has more than 1000 items."));
    }
    Ok(KValue::Array(items))
}

/// The format `number` (7.45): the grammar `^-?[0-9]+(\.[0-9]+)?$`. An integer in the range of Int64 gives an
/// Int64. Else it is a Double that MUST be finite.
pub fn parse_number(text: &str) -> Option<KValue> {
    if !is_number_text(text) {
        return None;
    }
    if !text.contains('.')
        && let Ok(n) = text.parse::<i64>()
    {
        return Some(KValue::Int(n));
    }
    match text.parse::<f64>() {
        Ok(f) if f.is_finite() => Some(KValue::Double(f)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_format() {
        assert_eq!(parse_number("12"), Some(KValue::Int(12)));
        assert_eq!(parse_number("-0"), Some(KValue::Int(0)));
        assert_eq!(parse_number("3000000000"), Some(KValue::Int(3_000_000_000)));
        assert_eq!(parse_number("12.5"), Some(KValue::Double(12.5)));
        assert!(matches!(parse_number("99999999999999999999"), Some(KValue::Double(_))));
        assert_eq!(parse_number("12abc"), None);
        assert_eq!(parse_number("1e5"), None);
        assert_eq!(parse_number(&format!("1{}", "0".repeat(400))), None);
    }
}
