// SPDX-License-Identifier: MIT OR Apache-2.0
//! The grammar of the Redis query tree (7.82 to 7.86) and the string leaves of 7.87.
//!
//! The grammar is an allowlist. A member that the tables of 7.82 to 7.86 do not list is refused. The module
//! has two jobs:
//!
//! 1. [`check_top`] walks the whole tree. It runs on the stored tree T0, where a placeholder is a value of an
//!    unknown type, and on the expanded tree T1 (the guard of step 6 of 7.87). On T1 with no fault it also
//!    gives the [`RedisPlan`] of step 7.
//! 2. [`classify`] reads one string value (7.87): text, a whole-leaf placeholder, an embedded placeholder or
//!    a fault. The expansion uses the same function, so the check and the expansion cannot disagree.
//!
//! A fault is data ([`Fault`]): the item RQ1 to RQ8 of 7.89, the code of 4.37, the path of the value and a
//! message. The caller turns the path into a position with [`crate::redis::json::locate`].
//!
//! The key places are the only places that take a placeholder (7.87). Each other place is a name place: a
//! placeholder there is the fault RQ6.

use std::collections::HashMap;

use crate::error::ErrorCode;
use crate::mongo::grammar::{MAX_FAULTS, VariableNames, WarnKind, Warning, alert_refusal, scan};
use crate::redis::json::{KValue, Seg, pointer};
use crate::redis::limits::{MAX_FIELDS, MAX_HASH_FIELD_BYTES, MAX_LIMIT, MAX_QUERY_KEYS, MAX_SLOWLOG_COUNT};
use crate::redis::pattern::{Key, KeyLists, KeyRefusal};
use crate::redis::plan::{
    CountPlan, GetPlan, HashField, HashFieldType, HashPlan, InfoField, InfoFieldType, InfoPlan, InfoSection, KeyColumn,
    KeyType, ListPlan, ListRange, RedisPlan, ScanPlan, SetPlan, ValueMode, ZOrder, ZSetPlan,
};
use crate::report::shown;
use crate::sql::SqlUse;
use crate::sql::placeholders::is_name_byte;

// ---- The tables of 7.82 to 7.86 ----

/// The query types of 7.82.
pub const QUERY_TYPES: [&str; 10] =
    ["info", "dbsize", "slowlog", "get", "scan", "count", "hash", "list", "set", "zset"];
/// The members of the object `info` (7.84).
pub const INFO_MEMBERS: [&str; 2] = ["section", "fields"];
/// The members of the object `slowlog` (7.84).
pub const SLOWLOG_MEMBERS: [&str; 1] = ["count"];
/// The members of the object `get` (7.85).
pub const GET_MEMBERS: [&str; 3] = ["keys", "columns", "value"];
/// The members of the object `scan` (7.85).
pub const SCAN_MEMBERS: [&str; 5] = ["pattern", "type", "limit", "columns", "value"];
/// The members of the object `count` (7.85).
pub const COUNT_MEMBERS: [&str; 2] = ["pattern", "type"];
/// The members of the object `hash` (7.86).
pub const HASH_MEMBERS: [&str; 4] = ["key", "fields", "limit", "value"];
/// The members of the object `list` (7.86).
pub const LIST_MEMBERS: [&str; 4] = ["key", "first", "last", "value"];
/// The members of the object `set` (7.86).
pub const SET_MEMBERS: [&str; 3] = ["key", "limit", "value"];
/// The members of the object `zset` (7.86).
pub const ZSET_MEMBERS: [&str; 4] = ["key", "order", "limit", "value"];
/// The members of a field object of `info` and `hash` (7.84, 7.86).
pub const FIELD_MEMBERS: [&str; 2] = ["field", "type"];
/// The columns of `get` and `scan` (7.85), in the order of the table.
pub const KEY_COLUMNS: [(&str, KeyColumn); 5] = [
    ("key", KeyColumn::Key),
    ("type", KeyColumn::Type),
    ("ttl_ms", KeyColumn::TtlMs),
    ("value", KeyColumn::Value),
    ("redacted", KeyColumn::Redacted),
];
/// The types of the option `TYPE` of SCAN (7.85).
pub const KEY_TYPES: [(&str, KeyType); 6] = [
    ("string", KeyType::String),
    ("list", KeyType::List),
    ("set", KeyType::Set),
    ("zset", KeyType::ZSet),
    ("hash", KeyType::Hash),
    ("stream", KeyType::Stream),
];

// ---- Faults and warnings ----

/// The item of 7.89 that a fault belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// A fault of the profile of 7.81, or a limit of 7.81.
    RQ1,
    /// A top object with not exactly one member, or a necessary member that is absent.
    RQ2,
    /// An unknown query type or member.
    RQ3,
    /// A value that breaks its row of 7.84 to 7.86.
    RQ4,
    /// A text `$__` followed by a name.
    RQ5,
    /// A placeholder in a member name or in a name place.
    RQ6,
    /// A format that 7.87 does not list for the place, or a list with no format.
    RQ7,
    /// A key or a pattern that the lists of the source refuse.
    RQ8,
}

impl Item {
    /// Gives the name of the item, for example `RQ6`.
    pub fn as_str(self) -> &'static str {
        match self {
            Item::RQ1 => "RQ1",
            Item::RQ2 => "RQ2",
            Item::RQ3 => "RQ3",
            Item::RQ4 => "RQ4",
            Item::RQ5 => "RQ5",
            Item::RQ6 => "RQ6",
            Item::RQ7 => "RQ7",
            Item::RQ8 => "RQ8",
        }
    }
}

/// One fault of the grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The item of 7.89.
    pub item: Item,
    /// The code of 4.37.
    pub code: ErrorCode,
    /// The path of the value that has the fault.
    pub path: Vec<Seg>,
    /// True when the fault is on the last key of the path, and not on its value.
    pub at_key: bool,
    /// The English message. It holds no value of a variable.
    pub message: String,
    /// For a key that repeats an earlier key: the path of the earlier key. The expansion needs it, because
    /// a value can make either of the two keys.
    pub earlier: Option<Vec<Seg>>,
}

impl Fault {
    /// Gives the JSON pointer inside the query text, for example `/get/keys/2`.
    pub fn pointer(&self) -> String {
        pointer(&self.path)
    }
}

/// The result of [`check_top`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// The faults, in the order of the walk.
    pub faults: Vec<Fault>,
    /// The warnings.
    pub warnings: Vec<Warning>,
    /// True when the walk found more faults than the list holds.
    pub more_faults: bool,
    /// True when the walk found more warnings than the list holds.
    pub more_warnings: bool,
}

/// The most warnings that one walk collects: the room of an empty list of 6.13 (4.35).
const MAX_WALK_WARNINGS: usize = crate::limits::MAX_WARNINGS - 1;

/// The reason that the expansion gives for a key that the lists refuse (PR3).
pub const KEY_REFUSED_REASON: &str = "The value gives a key that the source does not list.";

// ---- The string classes of 7.87 ----

/// The format of a whole-leaf placeholder (7.87).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WholeFormat {
    /// No format, or `text`: one value, a string.
    Text,
    /// `json`: an array of strings.
    Json,
}

impl WholeFormat {
    fn parse(name: Option<&str>) -> Option<WholeFormat> {
        match name {
            None | Some("text") => Some(WholeFormat::Text),
            Some("json") => Some(WholeFormat::Json),
            _ => None,
        }
    }

    /// Gives the name of the format.
    pub fn name(self) -> &'static str {
        match self {
            WholeFormat::Text => "text",
            WholeFormat::Json => "json",
        }
    }
}

/// A part of an embedded string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part<'s> {
    /// Text of the author.
    Text(&'s str),
    /// A placeholder, with no format or the format `text`: one value.
    Var(&'s str),
}

/// The fault of a string, as the parts of a [`Fault`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bad {
    /// The item.
    pub item: Item,
    /// The code.
    pub code: ErrorCode,
    /// The message.
    pub message: String,
}

fn bad(item: Item, code: ErrorCode, message: impl Into<String>) -> Class<'static> {
    Class::Bad(Bad { item, code, message: message.into() })
}

/// What a string value is (7.87).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Class<'s> {
    /// Text with no placeholder.
    Text,
    /// Exactly one placeholder.
    Whole {
        /// The name of the variable.
        name: &'s str,
        /// The format.
        format: WholeFormat,
    },
    /// Text with one placeholder or more.
    Embedded(Vec<Part<'s>>),
    /// A fault.
    Bad(Bad),
}

/// A warning that [`classify`] finds.
pub type ClassWarning = (WarnKind, String);

/// Reads one string value (7.87). `vars` names the variables of the document. With `stored` true, the text
/// `$__name` is the fault RQ5 and the double brackets and the unknown names give warnings. The expanded tree
/// has no placeholder: `stored` is false for it, and every string is text.
///
/// A text `$__` followed by a name is a fault, also inside a longer string. This language has no macro.
pub fn classify<'s>(s: &'s str, vars: &dyn VariableNames, stored: bool, warns: &mut Vec<ClassWarning>) -> Class<'s> {
    if !s.contains('$') && !s.contains("[[") {
        return Class::Text;
    }
    // Warning 2: `[[name]]` with the name of a variable of the document.
    let b = s.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'[' && b[i + 1] == b'[' {
            let mut n = i + 2;
            while n < b.len() && is_name_byte(b[n]) {
                n += 1;
            }
            if n > i + 2
                && b.get(n) == Some(&b']')
                && b.get(n + 1) == Some(&b']')
                && vars.lookup(&s[i + 2..n]).is_some()
            {
                warns.push((
                    WarnKind::DoubleBracket,
                    format!("[[{}]] is not a placeholder: write ${{{}}}", &s[i + 2..n], &s[i + 2..n]),
                ));
            }
        }
        i += 1;
    }
    if !s.contains('$') {
        return Class::Text;
    }
    let mut undeclared = Vec::new();
    let found = scan(s, 0, vars, stored, &mut undeclared);
    for u in undeclared {
        warns.push((WarnKind::UnknownVariable, format!("{} is not a variable of the document", shown(&u))));
    }
    // RQ5: the text `$__name` is never valid.
    if let Some(f) = found.iter().find(|f| f.variable.is_none()) {
        let name = if f.braced { format!("${{{}}}", f.name) } else { format!("${}", f.name) };
        return bad(Item::RQ5, ErrorCode::BadFormat, format!("{name} is not valid: the language has no macro (7.87)"));
    }
    if found.is_empty() {
        return Class::Text;
    }
    let single = found.len() == 1 && found[0].start == 0 && found[0].end == s.len();
    if single {
        let f = &found[0];
        let may_list = f.variable.unwrap_or(false);
        let Some(format) = WholeFormat::parse(f.format) else {
            return bad(
                Item::RQ7,
                ErrorCode::BadFormat,
                format!(
                    "the format {} is not valid when the string is exactly one placeholder: use text or json",
                    f.format.unwrap_or("")
                ),
            );
        };
        if may_list && format != WholeFormat::Json {
            return bad(
                Item::RQ7,
                ErrorCode::BadFormat,
                format!("{} can hold a list: use the format json where the place takes a list", &s[f.start..f.end]),
            );
        }
        return Class::Whole { name: f.name, format };
    }
    let mut parts = Vec::new();
    let mut at = 0;
    for f in &found {
        if !matches!(f.format, None | Some("text")) {
            return bad(
                Item::RQ7,
                ErrorCode::BadFormat,
                format!(
                    "the format {} is not valid in an embedded placeholder: use no format or text",
                    f.format.unwrap_or("")
                ),
            );
        }
        if f.variable == Some(true) {
            return bad(
                Item::RQ7,
                ErrorCode::BadFormat,
                format!("{} can hold a list, and the place takes one value", &s[f.start..f.end]),
            );
        }
        if f.start > at {
            parts.push(Part::Text(&s[at..f.start]));
        }
        parts.push(Part::Var(f.name));
        at = f.end;
    }
    if at < s.len() {
        parts.push(Part::Text(&s[at..]));
    }
    Class::Embedded(parts)
}

/// Tells if a member name holds a placeholder or a `$__` name (a fault: a name holds no `$`, 7.81).
fn key_placeholder(key: &str, vars: &dyn VariableNames, stored: bool) -> bool {
    if !key.contains('$') {
        return false;
    }
    let mut undeclared = Vec::new();
    !scan(key, 0, vars, stored, &mut undeclared).is_empty()
}

// ---- The check ----

/// The tree that the check reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The stored tree T0: a key can be a placeholder.
    Stored,
    /// The expanded tree T1: a string is text, and each key is known.
    Expanded,
}

/// The input of [`check_top`].
pub struct Check<'a> {
    /// The tree that the check reads.
    pub phase: Phase,
    /// The variables of the document, for the classes of the strings.
    pub vars: &'a dyn VariableNames,
    /// The lists `keys` and `redact` of the source (7.83).
    pub lists: &'a KeyLists,
    /// The use of the query. Only the profile "alert" changes a check here: warning 1 is a fault (23.4, A2).
    pub usage: SqlUse,
}

/// The result of [`check_top_limited`].
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The faults and the warnings.
    pub report: Report,
    /// The plan. It is `Some` for an expanded tree with no fault.
    pub plan: Option<RedisPlan>,
}

/// Walks the tree and collects the faults. See [`check_top_limited`].
pub fn check_top(top: &KValue, check: &Check<'_>) -> Checked {
    check_top_limited(top, check, MAX_FAULTS, MAX_WALK_WARNINGS)
}

/// Walks the tree and collects at most `fault_limit` faults and `warning_limit` warnings. The walk goes
/// on after the limit, so the work stays bounded by the tree.
pub fn check_top_limited(top: &KValue, check: &Check<'_>, fault_limit: usize, warning_limit: usize) -> Checked {
    let mut w = Walker {
        check,
        path: Vec::new(),
        faults: Vec::new(),
        warnings: Vec::new(),
        fault_limit,
        warning_limit,
        more_faults: false,
        more_warnings: false,
    };
    let plan = w.top(top);
    let plan = if check.phase == Phase::Expanded && w.faults.is_empty() && !w.more_faults { plan } else { None };
    Checked {
        report: Report {
            faults: w.faults,
            warnings: w.warnings,
            more_faults: w.more_faults,
            more_warnings: w.more_warnings,
        },
        plan,
    }
}

#[derive(Clone, Copy)]
enum Pr<'a> {
    K(&'a str),
    I(usize),
}

struct Walker<'a, 'c> {
    check: &'c Check<'c>,
    path: Vec<Pr<'a>>,
    faults: Vec<Fault>,
    warnings: Vec<Warning>,
    fault_limit: usize,
    warning_limit: usize,
    more_faults: bool,
    more_warnings: bool,
}

/// The state of the columns of `get` and `scan` for the rule of the member `value`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueRule {
    /// The columns have a fault: the rule is not checked.
    Unknown,
    /// The columns hold `value`.
    Needed,
    /// The columns do not hold `value`.
    Refused,
}

impl<'a> Walker<'a, '_> {
    fn owned_path(&self) -> Vec<Seg> {
        self.path
            .iter()
            .map(|p| match p {
                Pr::K(k) => Seg::Key((*k).to_owned()),
                Pr::I(i) => Seg::Index(*i),
            })
            .collect()
    }

    fn fault(&mut self, item: Item, code: ErrorCode, at_key: bool, message: impl Into<String>) {
        if self.faults.len() >= self.fault_limit {
            self.more_faults = true;
            return;
        }
        let path = self.owned_path();
        self.faults.push(Fault { item, code, path, at_key, message: message.into(), earlier: None });
    }

    /// RQ4: a value that breaks its row.
    fn bad_value(&mut self, message: impl Into<String>) {
        self.fault(Item::RQ4, ErrorCode::BadFormat, false, message);
    }

    /// RQ1: a limit of 7.81.
    fn too_large(&mut self, message: impl Into<String>) {
        self.fault(Item::RQ1, ErrorCode::TooLarge, false, message);
    }

    fn stored(&self) -> bool {
        self.check.phase == Phase::Stored
    }

    /// Runs `f` with the member `name` on the path.
    fn at<T>(&mut self, name: &'a str, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        self.path.push(Pr::K(name));
        let r = f(self);
        self.path.pop();
        r
    }

    fn at_index<T>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        self.path.push(Pr::I(i));
        let r = f(self);
        self.path.pop();
        r
    }

    // ---- strings ----

    /// Classifies a string and keeps its warnings (stored tree only). A fault of the class is reported and
    /// gives `None`.
    fn class<'s>(&mut self, s: &'s str) -> Option<Class<'s>> {
        match self.class_raw(s) {
            Class::Bad(b) => {
                self.fault(b.item, b.code, false, b.message);
                None
            }
            other => Some(other),
        }
    }

    /// Classifies a string and keeps its warnings (stored tree only). A fault of the class is in the result.
    fn class_raw<'s>(&mut self, s: &'s str) -> Class<'s> {
        let mut warns = Vec::new();
        let class = classify(s, self.check.vars, self.stored(), &mut warns);
        if self.stored() {
            for (kind, message) in warns {
                // The profile "alert" makes warning 1 a fault (23.4, A2).
                if kind == WarnKind::UnknownVariable && self.check.usage.refuses_unknown_variable() {
                    self.fault(Item::RQ6, ErrorCode::NotPermitted, false, alert_refusal(&message));
                    continue;
                }
                if self.warnings.len() >= self.warning_limit {
                    self.more_warnings = true;
                    break;
                }
                let path = self.owned_path();
                self.warnings.push(Warning { kind, path, message });
            }
        }
        class
    }

    /// A name place: a text with no placeholder. Gives the text.
    fn name_text(&mut self, v: &'a KValue, what: &str) -> Option<&'a str> {
        let KValue::String(s) = v else {
            self.bad_value(format!("{what} must be a text"));
            return None;
        };
        // A name place takes no placeholder, with any format: the fault of the format (RQ7) is the fault RQ6 here.
        let not_permitted = |w: &mut Self| {
            w.fault(
                Item::RQ6,
                ErrorCode::NotPermitted,
                false,
                format!("a placeholder is not permitted in {what} (7.87)"),
            );
        };
        match self.class_raw(s) {
            Class::Text => Some(s),
            Class::Whole { .. } | Class::Embedded(_) => {
                not_permitted(self);
                None
            }
            Class::Bad(b) if b.item == Item::RQ7 => {
                not_permitted(self);
                None
            }
            Class::Bad(b) => {
                self.fault(b.item, b.code, false, b.message);
                None
            }
        }
    }

    // ---- members ----

    /// Checks the member names of an object: an unknown name (RQ3) and a necessary member that is absent
    /// (RQ2). Gives false when there is a fault.
    fn members(&mut self, obj: &'a [(String, KValue)], allowed: &[&str], necessary: &[&str]) -> bool {
        let mut ok = true;
        for (k, _) in obj {
            if !allowed.contains(&k.as_str()) {
                ok = false;
                self.at(k, |w| {
                    w.unknown_name(k);
                    None::<()>
                });
            }
        }
        for n in necessary {
            if !obj.iter().any(|(k, _)| k == n) {
                ok = false;
                self.fault(Item::RQ2, ErrorCode::BadFormat, false, format!("the member {n} is necessary"));
            }
        }
        ok
    }

    /// Reports the member name `k` (the path ends with it) as unknown, or as a placeholder.
    fn unknown_name(&mut self, k: &str) {
        if key_placeholder(k, self.check.vars, self.stored()) {
            self.fault(
                Item::RQ6,
                ErrorCode::NotPermitted,
                true,
                "a placeholder is not permitted in a member name (7.81)",
            );
        } else {
            self.fault(
                Item::RQ3,
                ErrorCode::NotPermitted,
                true,
                format!("the member {} is not permitted here", shown(k)),
            );
        }
    }

    // ---- the top object (7.82) ----

    fn top(&mut self, v: &'a KValue) -> Option<RedisPlan> {
        let KValue::Object(members) = v else {
            self.fault(Item::RQ2, ErrorCode::BadFormat, false, "the text is one object with exactly one member");
            return None;
        };
        if members.len() != 1 {
            self.fault(Item::RQ2, ErrorCode::BadFormat, false, "the top object has exactly one member: the query type");
            return None;
        }
        let (name, value) = (&members[0].0, &members[0].1);
        if !QUERY_TYPES.contains(&name.as_str()) {
            self.at(name, |w| {
                w.unknown_name(name);
                None::<()>
            });
            return None;
        }
        self.at(name, |w| {
            let KValue::Object(obj) = value else {
                w.bad_value(format!("the value of {name} must be an object"));
                return None;
            };
            match name.as_str() {
                "info" => w.info(obj),
                "dbsize" => w.members(obj, &[], &[]).then_some(RedisPlan::DbSize),
                "slowlog" => w.slowlog(obj),
                "get" => w.get(obj),
                "scan" => w.scan(obj),
                "count" => w.count(obj),
                "hash" => w.hash(obj),
                "list" => w.list(obj),
                "set" => w.set(obj),
                _ => w.zset(obj),
            }
        })
    }

    // ---- info, dbsize and slowlog (7.84) ----

    fn info(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &INFO_MEMBERS, &["section"]);
        let (mut section, mut fields) = (None, None);
        for (k, val) in obj {
            match k.as_str() {
                "section" => {
                    section = self.at(k, |w| {
                        let s = w.name_text(val, "section")?;
                        match InfoSection::parse(s) {
                            Some(x) => Some(x),
                            None => {
                                w.bad_value(
                                    "section is server, clients, memory, persistence, stats, replication, cpu, \
                                     commandstats, errorstats or keyspace",
                                );
                                None
                            }
                        }
                    });
                    ok &= section.is_some();
                }
                "fields" => {
                    fields = self.at(k, |w| w.info_fields(val));
                    ok &= fields.is_some();
                }
                _ => {}
            }
        }
        if !ok {
            return None;
        }
        Some(RedisPlan::Info(InfoPlan { section: section?, fields }))
    }

    fn info_fields(&mut self, v: &'a KValue) -> Option<Vec<InfoField>> {
        let items = self.field_list(v, "fields")?;
        let mut out: Vec<InfoField> = Vec::new();
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            match self.at_index(i, |w| w.info_field(item, &out)) {
                Some(f) => out.push(f),
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    /// The array of field objects: 1 to `MAX_FIELDS` items.
    fn field_list(&mut self, v: &'a KValue, what: &str) -> Option<&'a [KValue]> {
        let KValue::Array(items) = v else {
            self.array_fault(v, what, "an array of objects");
            return None;
        };
        if items.is_empty() {
            self.bad_value(format!("{what} has 1 to {MAX_FIELDS} items"));
            return None;
        }
        if items.len() > MAX_FIELDS {
            self.too_large(format!("{what} has more than {MAX_FIELDS} items"));
            return None;
        }
        Some(items)
    }

    fn info_field(&mut self, v: &'a KValue, before: &[InfoField]) -> Option<InfoField> {
        let KValue::Object(obj) = v else {
            self.bad_value("a field is an object with field and type");
            return None;
        };
        let mut ok = self.members(obj, &FIELD_MEMBERS, &FIELD_MEMBERS);
        let (mut name, mut ty) = (None, None);
        for (k, val) in obj {
            match k.as_str() {
                "field" => {
                    name = self.at(k, |w| {
                        let s = w.name_text(val, "the name of a field")?;
                        let valid = !s.is_empty()
                            && s.len() <= 128
                            && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'|' | b'-'));
                        if !valid {
                            w.bad_value("the name of a field matches ^[A-Za-z0-9_.|-]{1,128}$");
                            return None;
                        }
                        if before.iter().any(|f| f.field == s) {
                            w.bad_value("a field is listed two times");
                            return None;
                        }
                        Some(s.to_owned())
                    });
                }
                "type" => {
                    ty = self.at(k, |w| {
                        let s = w.name_text(val, "the type of a field")?;
                        match s {
                            "number" => Some(InfoFieldType::Number),
                            "text" => Some(InfoFieldType::Text),
                            "time_s" => Some(InfoFieldType::TimeS),
                            _ => {
                                w.bad_value("the type of a field is number, text or time_s");
                                None
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        if name.is_none() || ty.is_none() {
            ok = false;
        }
        ok.then(|| InfoField { field: name.unwrap_or_default(), field_type: ty.unwrap_or(InfoFieldType::Text) })
    }

    fn slowlog(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &SLOWLOG_MEMBERS, &["count"]);
        let mut count = None;
        for (k, val) in obj {
            if k == "count" {
                count = self.at(k, |w| w.int_in(val, "count", 1, i64::from(MAX_SLOWLOG_COUNT)));
                ok &= count.is_some();
            }
        }
        if !ok {
            return None;
        }
        Some(RedisPlan::Slowlog { count: u8::try_from(count?).ok()? })
    }

    /// The fault of a value that is not an array in a name place that takes an array. A string that is a
    /// placeholder is the fault RQ6.
    fn array_fault(&mut self, v: &'a KValue, what: &str, form: &str) {
        if let KValue::String(_) = v
            && self.name_text(v, what).is_none()
        {
            return;
        }
        self.bad_value(format!("{what} must be {form}"));
    }

    // ---- numbers and enumerations ----

    /// An integer from `lo` to `hi`. A text is a name place for a number: a placeholder is RQ6.
    fn int_in(&mut self, v: &'a KValue, what: &str, lo: i64, hi: i64) -> Option<i64> {
        match v {
            KValue::Int(n) if (lo..=hi).contains(n) => Some(*n),
            KValue::String(_) => {
                self.name_text(v, what)?;
                self.bad_value(format!("{what} is an integer from {lo} to {hi}"));
                None
            }
            _ => {
                self.bad_value(format!("{what} is an integer from {lo} to {hi}"));
                None
            }
        }
    }

    fn limit(&mut self, v: &'a KValue, what: &str) -> Option<u64> {
        self.int_in(v, what, 1, MAX_LIMIT as i64).map(|n| n as u64)
    }

    /// The member `value`: the decode of a value.
    fn mode(&mut self, v: &'a KValue) -> Option<ValueMode> {
        let s = self.name_text(v, "value")?;
        match s {
            "text" => Some(ValueMode::Text),
            "base64" => Some(ValueMode::Base64),
            _ => {
                self.bad_value("value is text or base64");
                None
            }
        }
    }

    fn key_type(&mut self, v: &'a KValue) -> Option<KeyType> {
        let s = self.name_text(v, "type")?;
        match KEY_TYPES.iter().find(|(n, _)| *n == s) {
            Some((_, t)) => Some(*t),
            None => {
                self.bad_value("type is string, list, set, zset, hash or stream");
                None
            }
        }
    }

    // ---- keys (7.83, 7.85) ----

    /// Checks one key that the lists know (PR3). `content` is true for the queries that read the content of
    /// the key. The stored tree gives the item RQ4 for a length and the item RQ8 for the lists. The
    /// expanded tree gives the item RQ8 for each refusal: the expansion maps it to the reason of PR3.
    fn check_key(&mut self, s: &str, content: bool) -> Option<Key> {
        match self.check.lists.check(s.as_bytes(), content) {
            Ok(k) => Some(k),
            Err(r) => {
                match r {
                    KeyRefusal::Length if self.stored() => {
                        self.bad_value(format!("a key has 1 to {} bytes", crate::redis::limits::MAX_KEY_BYTES));
                    }
                    KeyRefusal::Length => {
                        self.fault(Item::RQ8, ErrorCode::BadReference, false, "a key has 1 to 1024 bytes");
                    }
                    KeyRefusal::Redacted => self.fault(
                        Item::RQ8,
                        ErrorCode::BadReference,
                        false,
                        format!("the key {} matches a pattern of the key redact of the source (7.83)", shown(s)),
                    ),
                    KeyRefusal::NotListed | KeyRefusal::OutsidePattern => self.fault(
                        Item::RQ8,
                        ErrorCode::BadReference,
                        false,
                        format!("the key {} matches no pattern of the key keys of the source (7.83)", shown(s)),
                    ),
                }
                None
            }
        }
    }

    /// A key leaf: a string that is text, a whole-leaf placeholder or an embedded placeholder. A placeholder of
    /// the stored tree leaves the plan open: the walk gives `None` and no fault.
    fn key_leaf(&mut self, v: &'a KValue, what: &str, content: bool) -> Option<Key> {
        let KValue::String(s) = v else {
            self.bad_value(format!("{what} must be a text"));
            return None;
        };
        match self.class(s)? {
            Class::Text => self.check_key(s, content),
            // A placeholder of the stored tree: the value is not known yet. The walk gives no fault and no key.
            Class::Whole { format: WholeFormat::Text, .. } | Class::Embedded(_) => None,
            Class::Whole { format: WholeFormat::Json, .. } => {
                self.fault(
                    Item::RQ7,
                    ErrorCode::BadFormat,
                    false,
                    format!("the format json is not valid in {what}: it takes one value (7.87)"),
                );
                None
            }
            Class::Bad(_) => None,
        }
    }

    /// The member `key` of `hash`, `list`, `set` and `zset`.
    fn content_key(&mut self, v: &'a KValue) -> Option<Key> {
        self.key_leaf(v, "key", true)
    }

    /// The member `keys` of `get`.
    fn get_keys(&mut self, v: &'a KValue) -> Option<Vec<Key>> {
        let items = match v {
            KValue::Array(items) => items,
            KValue::String(s) => {
                return match self.class(s)? {
                    Class::Whole { format: WholeFormat::Json, .. } => None,
                    Class::Whole { format: WholeFormat::Text, .. } => {
                        self.fault(
                            Item::RQ7,
                            ErrorCode::BadFormat,
                            false,
                            "a placeholder in keys takes the format json (7.87)",
                        );
                        None
                    }
                    Class::Embedded(_) => {
                        self.fault(
                            Item::RQ6,
                            ErrorCode::NotPermitted,
                            false,
                            "an embedded placeholder is not permitted in keys (7.87)",
                        );
                        None
                    }
                    Class::Text | Class::Bad(_) => {
                        self.bad_value("the member keys must be an array of texts");
                        None
                    }
                };
            }
            _ => {
                self.bad_value("the member keys must be an array of texts");
                return None;
            }
        };
        if items.is_empty() && self.stored() {
            self.bad_value(format!("the member keys has 1 to {MAX_QUERY_KEYS} items"));
            return None;
        }
        if items.len() > MAX_QUERY_KEYS {
            self.too_large(format!("the member keys has more than {MAX_QUERY_KEYS} items"));
            return None;
        }
        let mut out: Vec<Key> = Vec::with_capacity(items.len());
        let mut seen: HashMap<&str, usize> = HashMap::new();
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            let key = self.at_index(i, |w| w.key_leaf(item, "a key", false));
            if let (KValue::String(s), Some(_)) = (item, &key)
                && let Some(&first) = seen.get(s.as_str())
            {
                ok = false;
                self.at_index(i, |w| {
                    w.duplicate_key(first);
                    None::<()>
                });
            } else if let (KValue::String(s), Some(_)) = (item, &key) {
                seen.insert(s.as_str(), i);
            }
            match key {
                Some(k) => out.push(k),
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    /// A key that repeats the key at index `first` of the same array. The path ends with the later key.
    fn duplicate_key(&mut self, first: usize) {
        if self.faults.len() >= self.fault_limit {
            self.more_faults = true;
            return;
        }
        let mut earlier = self.owned_path();
        if let Some(last) = earlier.last_mut() {
            *last = Seg::Index(first);
        }
        let path = self.owned_path();
        self.faults.push(Fault {
            item: Item::RQ4,
            code: ErrorCode::BadFormat,
            path,
            at_key: false,
            message: "a key is listed two times".to_owned(),
            earlier: Some(earlier),
        });
    }

    /// The member `pattern` of `scan` and `count`: an item of the key `keys` that ends with `*`.
    fn pattern(&mut self, v: &'a KValue) -> Option<crate::redis::pattern::KeyPattern> {
        let s = self.name_text(v, "pattern")?;
        match self.check.lists.scan_pattern(s) {
            Some(p) => Some(p.clone()),
            None => {
                self.fault(
                    Item::RQ8,
                    ErrorCode::BadReference,
                    false,
                    format!(
                        "the pattern {} is not an item of the key keys of the source that ends with * (7.83)",
                        shown(s)
                    ),
                );
                None
            }
        }
    }

    // ---- columns ----

    /// The member `columns` of `get` and `scan`: 1 to 5 names with no name twice.
    fn columns(&mut self, v: &'a KValue) -> Option<Vec<KeyColumn>> {
        let KValue::Array(items) = v else {
            self.array_fault(v, "columns", "an array of names");
            return None;
        };
        if items.is_empty() || items.len() > KEY_COLUMNS.len() {
            self.bad_value("columns has 1 to 5 items");
            return None;
        }
        let mut out: Vec<KeyColumn> = Vec::new();
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            let col = self.at_index(i, |w| {
                let s = w.name_text(item, "a name of columns")?;
                match KEY_COLUMNS.iter().find(|(n, _)| *n == s) {
                    Some((_, c)) => Some(*c),
                    None => {
                        w.bad_value("a name of columns is key, type, ttl_ms, value or redacted");
                        None
                    }
                }
            });
            match col {
                Some(c) => {
                    if out.contains(&c) {
                        ok = false;
                        self.at_index(i, |w| {
                            w.bad_value("a column is listed two times");
                            None::<()>
                        });
                    }
                    out.push(c);
                }
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    /// The rule of the member `value` for `get` and `scan`: it is necessary when `columns` holds `value`, and
    /// refused when it does not.
    fn value_rule(&mut self, obj: &'a [(String, KValue)], rule: ValueRule) -> bool {
        let has = obj.iter().any(|(k, _)| k == "value");
        match (rule, has) {
            (ValueRule::Needed, false) => {
                self.fault(
                    Item::RQ2,
                    ErrorCode::BadFormat,
                    false,
                    "the member value is necessary when columns holds value",
                );
                true
            }
            (ValueRule::Refused, true) => {
                self.at("value", |w| {
                    w.fault(Item::RQ4, ErrorCode::BadFormat, true, "value is permitted only when columns holds value");
                    None::<()>
                });
                true
            }
            _ => false,
        }
    }

    // ---- get, scan and count (7.85) ----

    fn get(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &GET_MEMBERS, &["keys", "columns"]);
        let (mut keys, mut columns, mut value) = (None, None, None);
        for (k, val) in obj {
            match k.as_str() {
                "keys" => {
                    keys = self.at(k, |w| w.get_keys(val));
                    ok &= keys.is_some();
                }
                "columns" => {
                    columns = self.at(k, |w| w.columns(val));
                    ok &= columns.is_some();
                }
                "value" => {
                    value = self.at(k, |w| w.mode(val));
                    ok &= value.is_some();
                }
                _ => {}
            }
        }
        let rule = match &columns {
            Some(c) if c.contains(&KeyColumn::Value) => ValueRule::Needed,
            Some(_) => ValueRule::Refused,
            None => ValueRule::Unknown,
        };
        ok &= !self.value_rule(obj, rule);
        if !ok {
            return None;
        }
        let columns = columns?;
        let value = if columns.contains(&KeyColumn::Value) { Some(value?) } else { None };
        Some(RedisPlan::Get(GetPlan { keys: keys?, columns, value }))
    }

    fn scan(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &SCAN_MEMBERS, &["pattern", "limit", "columns"]);
        let (mut pattern, mut key_type, mut limit, mut columns, mut value) = (None, None, None, None, None);
        for (k, val) in obj {
            match k.as_str() {
                "pattern" => {
                    pattern = self.at(k, |w| w.pattern(val));
                    ok &= pattern.is_some();
                }
                "type" => {
                    key_type = self.at(k, |w| w.key_type(val));
                    ok &= key_type.is_some();
                }
                "limit" => {
                    limit = self.at(k, |w| w.limit(val, "limit"));
                    ok &= limit.is_some();
                }
                "columns" => {
                    columns = self.at(k, |w| w.columns(val));
                    ok &= columns.is_some();
                }
                "value" => {
                    value = self.at(k, |w| w.mode(val));
                    ok &= value.is_some();
                }
                _ => {}
            }
        }
        let rule = match &columns {
            Some(c) if c.contains(&KeyColumn::Value) => ValueRule::Needed,
            Some(_) => ValueRule::Refused,
            None => ValueRule::Unknown,
        };
        ok &= !self.value_rule(obj, rule);
        if !ok {
            return None;
        }
        let columns = columns?;
        let value = if columns.contains(&KeyColumn::Value) { Some(value?) } else { None };
        Some(RedisPlan::Scan(ScanPlan { pattern: pattern?, key_type, limit: limit?, columns, value }))
    }

    fn count(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &COUNT_MEMBERS, &["pattern"]);
        let (mut pattern, mut key_type) = (None, None);
        for (k, val) in obj {
            match k.as_str() {
                "pattern" => {
                    pattern = self.at(k, |w| w.pattern(val));
                    ok &= pattern.is_some();
                }
                "type" => {
                    key_type = self.at(k, |w| w.key_type(val));
                    ok &= key_type.is_some();
                }
                _ => {}
            }
        }
        if !ok {
            return None;
        }
        Some(RedisPlan::Count(CountPlan { pattern: pattern?, key_type }))
    }

    // ---- hash, list, set and zset (7.86) ----

    fn hash(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &HASH_MEMBERS, &["key"]);
        let has_fields = obj.iter().any(|(k, _)| k == "fields");
        let (mut key, mut fields, mut limit, mut value) = (None, None, None, None);
        for (k, val) in obj {
            match k.as_str() {
                "key" => {
                    key = self.at(k, |w| w.content_key(val));
                    ok &= key.is_some();
                }
                "fields" => {
                    fields = self.at(k, |w| w.hash_fields(val));
                    ok &= fields.is_some();
                }
                "limit" if has_fields => {
                    ok = false;
                    self.at(k, |w| {
                        w.fault(Item::RQ4, ErrorCode::BadFormat, true, "limit is refused with fields");
                        None::<()>
                    });
                }
                "value" if has_fields => {
                    ok = false;
                    self.at(k, |w| {
                        w.fault(Item::RQ4, ErrorCode::BadFormat, true, "value is refused with fields");
                        None::<()>
                    });
                }
                "limit" => {
                    limit = self.at(k, |w| w.limit(val, "limit"));
                    ok &= limit.is_some();
                }
                "value" => {
                    value = self.at(k, |w| w.mode(val));
                    ok &= value.is_some();
                }
                _ => {}
            }
        }
        if !has_fields {
            for n in ["limit", "value"] {
                if !obj.iter().any(|(k, _)| k == n) {
                    ok = false;
                    self.fault(
                        Item::RQ2,
                        ErrorCode::BadFormat,
                        false,
                        format!("the member {n} is necessary without fields"),
                    );
                }
            }
        }
        if !ok {
            return None;
        }
        Some(RedisPlan::Hash(match fields {
            Some(fields) => HashPlan::Fields { key: key?, fields },
            None => HashPlan::Scan { key: key?, limit: limit?, value: value? },
        }))
    }

    fn hash_fields(&mut self, v: &'a KValue) -> Option<Vec<HashField>> {
        let items = self.field_list(v, "fields")?;
        let mut out: Vec<HashField> = Vec::new();
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            match self.at_index(i, |w| w.hash_field(item, &out)) {
                Some(f) => out.push(f),
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    fn hash_field(&mut self, v: &'a KValue, before: &[HashField]) -> Option<HashField> {
        let KValue::Object(obj) = v else {
            self.bad_value("a field is an object with field and type");
            return None;
        };
        let mut ok = self.members(obj, &FIELD_MEMBERS, &FIELD_MEMBERS);
        let (mut name, mut ty) = (None, None);
        for (k, val) in obj {
            match k.as_str() {
                "field" => {
                    name = self.at(k, |w| {
                        let s = w.name_text(val, "the name of a field")?;
                        if s.is_empty() || s.len() > MAX_HASH_FIELD_BYTES || s.chars().any(char::is_control) {
                            w.bad_value(format!(
                                "the name of a field has 1 to {MAX_HASH_FIELD_BYTES} bytes and no control character"
                            ));
                            return None;
                        }
                        if before.iter().any(|f| f.field == s) {
                            w.bad_value("a field is listed two times");
                            return None;
                        }
                        Some(s.to_owned())
                    });
                }
                "type" => {
                    ty = self.at(k, |w| {
                        let s = w.name_text(val, "the type of a field")?;
                        match s {
                            "text" => Some(HashFieldType::Text),
                            "base64" => Some(HashFieldType::Base64),
                            "number" => Some(HashFieldType::Number),
                            "time_ms" => Some(HashFieldType::TimeMs),
                            "time_s" => Some(HashFieldType::TimeS),
                            _ => {
                                w.bad_value("the type of a field is text, base64, number, time_ms or time_s");
                                None
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        if name.is_none() || ty.is_none() {
            ok = false;
        }
        ok.then(|| HashField { field: name.unwrap_or_default(), field_type: ty.unwrap_or(HashFieldType::Text) })
    }

    fn list(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &LIST_MEMBERS, &["key", "value"]);
        let (mut key, mut first, mut last, mut value) = (None, None, None, None);
        for (k, val) in obj {
            match k.as_str() {
                "key" => {
                    key = self.at(k, |w| w.content_key(val));
                    ok &= key.is_some();
                }
                "first" => {
                    first = self.at(k, |w| w.limit(val, "first"));
                    ok &= first.is_some();
                }
                "last" => {
                    last = self.at(k, |w| w.limit(val, "last"));
                    ok &= last.is_some();
                }
                "value" => {
                    value = self.at(k, |w| w.mode(val));
                    ok &= value.is_some();
                }
                _ => {}
            }
        }
        let has_first = obj.iter().any(|(k, _)| k == "first");
        let has_last = obj.iter().any(|(k, _)| k == "last");
        if has_first && has_last {
            ok = false;
            self.at("last", |w| {
                w.fault(Item::RQ4, ErrorCode::BadFormat, true, "first and last are not permitted together");
                None::<()>
            });
        } else if !has_first && !has_last {
            ok = false;
            self.fault(Item::RQ2, ErrorCode::BadFormat, false, "one of the members first and last is necessary");
        }
        if !ok {
            return None;
        }
        let range = match (first, last) {
            (Some(n), None) => ListRange::First(n),
            (None, Some(n)) => ListRange::Last(n),
            _ => return None,
        };
        Some(RedisPlan::List(ListPlan { key: key?, range, value: value? }))
    }

    fn set(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &SET_MEMBERS, &["key", "limit", "value"]);
        let (mut key, mut limit, mut value) = (None, None, None);
        for (k, val) in obj {
            match k.as_str() {
                "key" => {
                    key = self.at(k, |w| w.content_key(val));
                    ok &= key.is_some();
                }
                "limit" => {
                    limit = self.at(k, |w| w.limit(val, "limit"));
                    ok &= limit.is_some();
                }
                "value" => {
                    value = self.at(k, |w| w.mode(val));
                    ok &= value.is_some();
                }
                _ => {}
            }
        }
        if !ok {
            return None;
        }
        Some(RedisPlan::Set(SetPlan { key: key?, limit: limit?, value: value? }))
    }

    fn zset(&mut self, obj: &'a [(String, KValue)]) -> Option<RedisPlan> {
        let mut ok = self.members(obj, &ZSET_MEMBERS, &["key", "order", "limit", "value"]);
        let (mut key, mut order, mut limit, mut value) = (None, None, None, None);
        for (k, val) in obj {
            match k.as_str() {
                "key" => {
                    key = self.at(k, |w| w.content_key(val));
                    ok &= key.is_some();
                }
                "order" => {
                    order = self.at(k, |w| {
                        let s = w.name_text(val, "order")?;
                        match s {
                            "lowest_first" => Some(ZOrder::LowestFirst),
                            "highest_first" => Some(ZOrder::HighestFirst),
                            _ => {
                                w.bad_value("order is lowest_first or highest_first");
                                None
                            }
                        }
                    });
                    ok &= order.is_some();
                }
                "limit" => {
                    limit = self.at(k, |w| w.limit(val, "limit"));
                    ok &= limit.is_some();
                }
                "value" => {
                    value = self.at(k, |w| w.mode(val));
                    ok &= value.is_some();
                }
                _ => {}
            }
        }
        if !ok {
            return None;
        }
        Some(RedisPlan::ZSet(ZSetPlan { key: key?, order: order?, limit: limit?, value: value? }))
    }
}
