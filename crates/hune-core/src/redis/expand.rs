// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expansion of a Redis query and the property PR (7.87).
//!
//! The engine never writes a value in the text of the query. It parses the text one time (7.81). It checks
//! the grammar of the stored tree T0. Then it replaces each key that is a placeholder by a typed value, and
//! so it makes the tree T1. A free value stays inside its key:
//!
//! - PR1: T1 and T0 have the same member names and the same structure of objects. The only change is a key
//!   that holds a value. The array of a format `json` replaces the member `keys` of `get`.
//! - PR2: a free value is never in a name place. The check of the grammar refuses the place.
//! - PR3: each key of T1 has 1 to `MAX_KEY_BYTES` bytes and matches a pattern of `keys`. A key of `hash`,
//!   `list`, `set` or `zset` matches no pattern of `redact`.
//! - PR4: the client sends each key as one bulk string. This is a property of the encoder of `hune-source`.
//!
//! [`prepare`] does the steps 1 to 7 of 7.87 on the SQL lines. A fault of the text, of the grammar or of the
//! lists in the stored text gives `422 sql_invalid` ([`RedisExpandError::Invalid`]). A value that breaks PR
//! or its place gives `422 variable_value_refused`. A variable that the request does not give gives
//! `400 bad_request`.

use std::fmt;

use crate::mongo::expand::{join_lines, line_column};
use crate::mongo::grammar::{NoVariables, ResolvedNames};
use crate::redis::grammar::{
    Check, Class, Fault, Item, KEY_REFUSED_REASON, Part, Phase, WholeFormat, check_top, classify,
};
use crate::redis::json::{JsonError, JsonErrorKind, KValue, Seg, Span, locate, parse_text, pointer, to_query_json};
use crate::redis::limits::{MAX_KEY_BYTES, MAX_QUERY_KEYS, MAX_QUERY_NODES};
use crate::redis::pattern::KeyLists;
use crate::redis::plan::RedisPlan;
use crate::sql::values::{Resolved, ResolvedValues, Selection, ValueRefused};
use crate::sql::{SqlUse, Stage};

/// The cause of a `sql_invalid` error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidKind {
    /// A fault of the profile of 7.81.
    Json,
    /// A limit of 7.81.
    Limit,
    /// The top object breaks 7.82, or a necessary member is absent.
    Top,
    /// A member or a value that 7.82 to 7.86 refuse.
    Grammar,
    /// A text `$__` followed by a name (7.87).
    Reserved,
    /// A placeholder in a place or with a format that 7.87 refuses, or a list with no format.
    Placeholder,
    /// A literal key or a pattern that the lists of the source refuse (7.83).
    Reference,
    /// The check of the expanded tree failed (step 6 of 7.87).
    Guard,
}

/// The error `422 sql_invalid` of the language (7.81, 7.87).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedisInvalid {
    /// The cause.
    pub kind: InvalidKind,
    /// The English message. It holds no value of a variable.
    pub message: String,
    /// The JSON pointer inside the query text, for example `/get/keys/2`. It is empty when the fault has no
    /// place in the tree.
    pub pointer: String,
    /// In the stored text, or in the expanded tree (which has no position).
    pub stage: Stage,
    /// The index of the SQL line, from 1. The member `line` of the API error.
    pub line: Option<u32>,
    /// The column in the line, in characters, from 1.
    pub column: Option<u32>,
}

impl fmt::Display for RedisInvalid {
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
pub enum RedisExpandError {
    /// `422 sql_invalid`.
    Invalid(RedisInvalid),
    /// `400 bad_request`: the query names a variable of the document, and the request has no member for it.
    MissingVariable(String),
    /// `422 variable_value_refused`.
    ValueRefused(ValueRefused),
}

impl RedisExpandError {
    /// Gives the API error code of 6.8.
    pub fn api_code(&self) -> &'static str {
        match self {
            RedisExpandError::Invalid(_) => "sql_invalid",
            RedisExpandError::MissingVariable(_) => "bad_request",
            RedisExpandError::ValueRefused(_) => "variable_value_refused",
        }
    }
}

impl fmt::Display for RedisExpandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RedisExpandError::Invalid(e) => e.fmt(f),
            RedisExpandError::MissingVariable(n) => write!(f, "the request has no value for the variable {n}"),
            RedisExpandError::ValueRefused(r) => r.fmt(f),
        }
    }
}

impl std::error::Error for RedisExpandError {}

/// The input of [`prepare`].
#[derive(Debug, Clone)]
pub struct RedisExpandRequest<'a> {
    /// The variables of the document and the checked values of the request (7.7).
    pub values: &'a ResolvedValues,
}

/// The result of [`prepare`]: the plan of step 7 and the text of the member `inspect` (6.20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedisPrepared {
    /// The typed plan of 8f.6.
    pub plan: RedisPlan,
    /// The compact JSON text of the tree T1. It holds each key with its value.
    pub t1_json: String,
}

/// Where a fault is in the stored text.
struct Locator<'a> {
    span: &'a Span,
    text: &'a str,
}

fn invalid_kind(item: Item) -> InvalidKind {
    match item {
        Item::RQ1 => InvalidKind::Limit,
        Item::RQ2 => InvalidKind::Top,
        Item::RQ3 | Item::RQ4 => InvalidKind::Grammar,
        Item::RQ5 => InvalidKind::Reserved,
        Item::RQ6 | Item::RQ7 => InvalidKind::Placeholder,
        Item::RQ8 => InvalidKind::Reference,
    }
}

fn invalid_from_fault(f: &Fault, top: &KValue, loc: Option<&Locator<'_>>, stage: Stage) -> RedisInvalid {
    let (line, column) = match loc {
        Some(l) => {
            let (a, b) = line_column(l.text, locate(l.span, top, &f.path, f.at_key));
            (Some(a), Some(b))
        }
        None => (None, None),
    };
    RedisInvalid { kind: invalid_kind(f.item), message: f.message.clone(), pointer: f.pointer(), stage, line, column }
}

/// Gives the first fault in the order of the text.
fn first_fault<'f>(faults: &'f [Fault], top: &KValue, loc: Option<&Locator<'_>>) -> Option<&'f Fault> {
    match loc {
        Some(l) => faults.iter().min_by_key(|f| locate(l.span, top, &f.path, f.at_key)),
        None => faults.first(),
    }
}

fn json_invalid(text: &str, e: &JsonError) -> RedisInvalid {
    let (line, column) = line_column(text, e.offset);
    let kind = match e.kind {
        JsonErrorKind::BadFormat => InvalidKind::Json,
        JsonErrorKind::TooDeep | JsonErrorKind::TooLarge => InvalidKind::Limit,
    };
    RedisInvalid {
        kind,
        message: e.message.clone(),
        pointer: String::new(),
        stage: Stage::Stored,
        line: Some(line),
        column: Some(column),
    }
}

/// Steps 1 to 7 of 7.87 on the SQL lines of a panel: join, parse, check the grammar of T0 with the lists, expand,
/// check PR for each inserted value, check the grammar of T1 with each key now known, and build the plan.
///
/// A literal key outside the list `keys`, or a literal key of `hash`, `list`, `set` and `zset` inside the list
/// `redact`, gives `sql_invalid`. A key that a value gives gets `variable_value_refused` with the reason of
/// PR3 ([`KEY_REFUSED_REASON`]).
///
/// # Errors
///
/// See [`RedisExpandError`].
pub fn prepare<S: AsRef<str>>(
    lines: &[S],
    req: &RedisExpandRequest<'_>,
    lists: &KeyLists,
) -> Result<RedisPrepared, RedisExpandError> {
    let text = join_lines(lines);
    let parsed = parse_text(&text).map_err(|e| RedisExpandError::Invalid(json_invalid(&text, &e)))?;
    let loc = Locator { span: &parsed.span, text: &text };
    run(&parsed.value, Some(&loc), req, lists)
}

fn run(
    top: &KValue,
    loc: Option<&Locator<'_>>,
    req: &RedisExpandRequest<'_>,
    lists: &KeyLists,
) -> Result<RedisPrepared, RedisExpandError> {
    let vars = ResolvedNames(req.values);
    // The run keeps no warning, and the use changes a warning only (23.4, A2): the use of a panel keeps the faults.
    let check = Check { phase: Phase::Stored, vars: &vars, lists, usage: SqlUse::Panel };
    let checked = check_top(top, &check);
    if let Some(f) = first_fault(&checked.report.faults, top, loc) {
        return Err(RedisExpandError::Invalid(invalid_from_fault(f, top, loc, Stage::Stored)));
    }
    // Steps 4 and 5: the expansion and the property PR for each inserted value.
    let mut ex = Ex { req, path: Vec::new(), inserted: Vec::new(), nodes: top.node_count() };
    let t1 = ex.walk(top)?;
    let guard = |message: String, pointer: String| {
        RedisExpandError::Invalid(RedisInvalid {
            kind: InvalidKind::Guard,
            message,
            pointer,
            stage: Stage::Expanded,
            line: None,
            column: None,
        })
    };
    // Step 6: the check of the expanded tree. PR1 first.
    if !same_structure(top, &t1, "") {
        return Err(match ex.inserted.first() {
            Some((_, variable)) => pr_fail(variable),
            None => guard("the expansion changed the structure of the query".to_owned(), String::new()),
        });
    }
    let check1 = Check { phase: Phase::Expanded, vars: &NoVariables, lists, usage: SqlUse::Panel };
    let checked1 = check_top(&t1, &check1);
    if let Some(f) = checked1.report.faults.first() {
        // A fault at an inserted leaf is a fault of the value, and not of the document.
        // For a key that repeats an earlier key, either of the two keys can come from a value.
        let at = |path: &[Seg]| ex.inserted.iter().find(|(p, _)| path.starts_with(p));
        if let Some((_, variable)) = at(&f.path).or_else(|| f.earlier.as_deref().and_then(at)) {
            let reason = if f.item == Item::RQ8 {
                KEY_REFUSED_REASON.to_owned()
            } else {
                format!("The value does not fit its place: {}.", f.message)
            };
            return Err(RedisExpandError::ValueRefused(ValueRefused { variable: variable.clone(), reason }));
        }
        return Err(guard(f.message.clone(), f.pointer()));
    }
    // Step 7: the plan.
    match checked1.plan {
        Some(plan) => Ok(RedisPrepared { plan, t1_json: to_query_json(&t1) }),
        None => Err(guard("the expanded tree gives no plan".to_owned(), String::new())),
    }
}

/// Checks PR1: the same names, the same structure, and a change only where a string leaf became a typed
/// value. An array replaces a string only as the member `keys`.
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
                if key != "keys" {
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
    req: &'a RedisExpandRequest<'a>,
    path: Vec<Pr<'a>>,
    /// The path and the first variable of each leaf that the expansion replaced.
    inserted: Vec<(Vec<Seg>, String)>,
    nodes: usize,
}

fn refused(variable: &str, reason: &str) -> RedisExpandError {
    RedisExpandError::ValueRefused(ValueRefused { variable: variable.to_owned(), reason: reason.to_owned() })
}

fn pr_fail(variable: &str) -> RedisExpandError {
    refused(variable, "The value changes the structure of the query.")
}

fn placeholder_error(message: &str, pointer: String) -> RedisExpandError {
    RedisExpandError::Invalid(RedisInvalid {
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

    fn walk(&mut self, v: &'a KValue) -> Result<KValue, RedisExpandError> {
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

    /// Counts the values that an insertion adds, and checks the bound of 7.81.
    fn account(&mut self, variable: &str, value: &KValue) -> Result<(), RedisExpandError> {
        self.nodes += value.node_count().saturating_sub(1);
        if self.nodes > MAX_QUERY_NODES {
            return Err(refused(variable, "The values make the query have more than 1000 values."));
        }
        Ok(())
    }

    fn record(&mut self, variable: &str) {
        let p = self.owned_path();
        self.inserted.push((p, variable.to_owned()));
    }

    fn resolved(&self, name: &str) -> Result<&'a Resolved, RedisExpandError> {
        self.req.values.get(name).ok_or_else(|| RedisExpandError::MissingVariable(name.to_owned()))
    }

    fn string(&mut self, s: &'a str) -> Result<KValue, RedisExpandError> {
        let vars = ResolvedNames(self.req.values);
        let mut warns = Vec::new();
        match classify(s, &vars, true, &mut warns) {
            Class::Text => Ok(KValue::String(s.to_owned())),
            Class::Whole { name, format } => {
                let v = self.whole(name, format)?;
                self.record(name);
                self.account(name, &v)?;
                Ok(v)
            }
            Class::Embedded(parts) => {
                let v = self.embedded(&parts)?;
                if let Some(Part::Var(name)) = parts.iter().find(|p| matches!(p, Part::Var(_))) {
                    self.record(name);
                }
                Ok(v)
            }
            Class::Bad(b) => Err(placeholder_error(&b.message, pointer(&self.owned_path()))),
        }
    }

    /// The one value of a selection: a value, the `all_value`, or the empty text. A list is refused.
    fn one(&self, name: &str, r: &'a Resolved) -> Result<&'a str, RedisExpandError> {
        match &r.selection {
            Selection::Single { value, .. } => Ok(value.as_str()),
            Selection::AllValue(t) => Ok(t.as_str()),
            Selection::Empty => Ok(""),
            Selection::List { .. } => Err(refused(name, "The variable gives a list, and the place takes one value.")),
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

    fn whole(&self, name: &str, format: WholeFormat) -> Result<KValue, RedisExpandError> {
        let r = self.resolved(name)?;
        match format {
            WholeFormat::Text => key_leaf(name, self.one(name, r)?),
            WholeFormat::Json => {
                let items = Self::items(r);
                if items.len() > MAX_QUERY_KEYS {
                    return Err(refused(name, "The list has more than 64 items."));
                }
                let out: Result<Vec<KValue>, RedisExpandError> = items.into_iter().map(|t| key_leaf(name, t)).collect();
                Ok(KValue::Array(out?))
            }
        }
    }

    fn embedded(&self, parts: &[Part<'_>]) -> Result<KValue, RedisExpandError> {
        let mut out = String::new();
        let mut first_var = "";
        for part in parts {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Var(name) => {
                    if first_var.is_empty() {
                        first_var = name;
                    }
                    let r = self.resolved(name)?;
                    let v = self.one(name, r)?;
                    if out.len().saturating_add(v.len()) > MAX_KEY_BYTES {
                        return Err(refused(first_var, KEY_REFUSED_REASON));
                    }
                    out.push_str(v);
                }
            }
            if out.len() > MAX_KEY_BYTES {
                return Err(refused(first_var, KEY_REFUSED_REASON));
            }
        }
        Ok(KValue::String(out))
    }
}

/// A key leaf from a value. A value above `MAX_KEY_BYTES` is refused before the copy (PR3).
fn key_leaf(name: &str, text: &str) -> Result<KValue, RedisExpandError> {
    if text.len() > MAX_KEY_BYTES {
        return Err(refused(name, KEY_REFUSED_REASON));
    }
    Ok(KValue::String(text.to_owned()))
}
