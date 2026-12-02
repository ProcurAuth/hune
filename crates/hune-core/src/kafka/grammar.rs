// SPDX-License-Identifier: MIT OR Apache-2.0
//! The grammar of the Kafka query tree (7.40 to 7.44) and the string leaves of 7.45.
//!
//! The grammar is an allowlist. A member that the tables of 7.40 to 7.43 do not list is refused. The
//! module has two jobs:
//!
//! 1. [`check_top`] walks the whole tree. It runs on the stored tree T0, where a placeholder is a value
//!    of an unknown type, and on the expanded tree T1 (the guard of step 6 of 7.46). On T1 with no fault
//!    it also gives the [`PlanBody`] of step 7.
//! 2. [`classify`] reads one string value (7.45): a macro, a whole-leaf placeholder, an embedded
//!    placeholder or text. The expansion uses the same function, so the check and the expansion cannot
//!    disagree.
//!
//! A fault is data ([`Fault`]): the item KQ1 to KQ8 of 7.47, the code of 4.37, the path of the value and a
//! message. The caller turns the path into a position with [`crate::kafka::json::locate`].

use std::collections::HashSet;

use crate::error::ErrorCode;
use crate::kafka::json::{KValue, Seg, pointer};
use crate::kafka::limits::{
    MAX_FIELDS, MAX_FILTER_DEPTH, MAX_FILTER_NODES, MAX_HEADER_NAME_BYTES, MAX_IN_ITEMS, MAX_LIMIT, MAX_LOGIC_ITEMS,
    MAX_PARTITION_ITEMS, MAX_POINTER_BYTES, MAX_POINTER_STEPS, MAX_QUERY_NAMES, MAX_TIME_MS,
};
use crate::kafka::plan::{
    BaseColumn, BytesMatch, FieldSpec, FieldType, Filter, FromSpec, JsonMatch, JsonScalar, KeyMode, LagBy, LagPlan,
    MessagesPlan, OffsetsPlan, Order, PlanBody, Pointer, UntilSpec, ValueMode,
};
use crate::mongo::grammar::{EmbFormat, MAX_FAULTS, VariableNames, WarnKind, Warning, alert_refusal, scan};
use crate::report::shown;
use crate::sql::SqlUse;
use crate::sql::placeholders::{Format, is_name_byte};

// ---- The tables of 7.40 to 7.43 ----

/// The query types of 7.40.
pub const QUERY_TYPES: [&str; 3] = ["messages", "offsets", "lag"];
/// The members of the object `messages` (7.41).
pub const MESSAGES_MEMBERS: [&str; 11] =
    ["topic", "partitions", "from", "until", "limit", "order", "filter", "key", "value", "columns", "fields"];
/// The necessary members of the object `messages`.
pub const MESSAGES_NECESSARY: [&str; 5] = ["topic", "from", "until", "limit", "value"];
/// The members of the object `offsets` (7.43).
pub const OFFSETS_MEMBERS: [&str; 2] = ["topic", "partitions"];
/// The members of the object `lag` (7.43).
pub const LAG_MEMBERS: [&str; 3] = ["groups", "topics", "by"];
/// The base columns of a query `messages` (7.41), in the order of the default.
pub const BASE_COLUMNS: [(&str, BaseColumn); 6] = [
    ("time", BaseColumn::Time),
    ("partition", BaseColumn::Partition),
    ("offset", BaseColumn::Offset),
    ("value", BaseColumn::Value),
    ("key", BaseColumn::Key),
    ("headers", BaseColumn::Headers),
];
/// The operators of a match (7.42).
pub const OPERATORS: [&str; 6] = ["eq", "ne", "in", "prefix", "contains", "exists"];
/// The operators that only a match on JSON permits (7.42).
pub const NUMBER_OPERATORS: [&str; 4] = ["gt", "gte", "lt", "lte"];
/// The members of a filter object (7.42).
pub const FILTER_MEMBERS: [&str; 7] = ["and", "or", "not", "key", "value", "header", "field"];

// ---- Faults and warnings ----

/// The item of 7.47 that a fault belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// A fault of the profile of 7.39, or a limit of 7.39.
    KQ1,
    /// A top object with not exactly one member, or a necessary member that is absent.
    KQ2,
    /// An unknown query type or member.
    KQ3,
    /// A value that breaks its row of 7.41 to 7.43.
    KQ4,
    /// A `$__name` that is not a macro, or a macro in a place that refuses it.
    KQ5,
    /// A placeholder in a member name or in a name place.
    KQ6,
    /// A format that 7.45 does not list for the place, or a list with no format in a whole-leaf placeholder.
    KQ7,
    /// A topic or a group that the source does not list.
    KQ8,
}

impl Item {
    /// Gives the name of the item, for example `KQ6`.
    pub fn as_str(self) -> &'static str {
        match self {
            Item::KQ1 => "KQ1",
            Item::KQ2 => "KQ2",
            Item::KQ3 => "KQ3",
            Item::KQ4 => "KQ4",
            Item::KQ5 => "KQ5",
            Item::KQ6 => "KQ6",
            Item::KQ7 => "KQ7",
            Item::KQ8 => "KQ8",
        }
    }
}

/// One fault of the grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The item of 7.47.
    pub item: Item,
    /// The code of 4.37.
    pub code: ErrorCode,
    /// The path of the value that has the fault.
    pub path: Vec<Seg>,
    /// True when the fault is on the last key of the path, and not on its value.
    pub at_key: bool,
    /// The English message. It holds no value of a variable.
    pub message: String,
}

impl Fault {
    /// Gives the JSON pointer inside the query text, for example `/messages/filter/and/2/key`.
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

// ---- The macros and the string classes of 7.45 ----

/// A macro of 7.45.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Macro {
    /// `$__from`: the Int64 `from_ms`.
    From,
    /// `$__to`: the Int64 `to_ms`.
    To,
}

impl Macro {
    /// Reads a macro name, with the two underscores at the start and without the `$`.
    pub fn from_name(name: &str) -> Option<Macro> {
        match name {
            "__from" => Some(Macro::From),
            "__to" => Some(Macro::To),
            _ => None,
        }
    }

    /// Gives the name with the `$`.
    pub fn name(self) -> &'static str {
        match self {
            Macro::From => "$__from",
            Macro::To => "$__to",
        }
    }
}

/// The format of a whole-leaf placeholder (7.45).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WholeFormat {
    /// No format, or `text`: a string.
    Text,
    /// `number`: an Int64 or a Double.
    Number,
    /// `bool`: a boolean.
    Bool,
    /// `json`: an array of strings.
    Json,
    /// `json_number`: an array of numbers.
    JsonNumber,
}

impl WholeFormat {
    fn parse(name: Option<&str>) -> Option<WholeFormat> {
        Some(match name {
            None | Some("text") => WholeFormat::Text,
            Some("number") => WholeFormat::Number,
            Some("bool") => WholeFormat::Bool,
            Some("json") => WholeFormat::Json,
            Some("json_number") => WholeFormat::JsonNumber,
            _ => return None,
        })
    }

    /// Gives the name of the format.
    pub fn name(self) -> &'static str {
        match self {
            WholeFormat::Text => "text",
            WholeFormat::Number => "number",
            WholeFormat::Bool => "bool",
            WholeFormat::Json => "json",
            WholeFormat::JsonNumber => "json_number",
        }
    }

    /// Tells if the format gives an array.
    pub fn is_list(self) -> bool {
        matches!(self, WholeFormat::Json | WholeFormat::JsonNumber)
    }
}

/// A part of an embedded string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part<'s> {
    /// Text of the author.
    Text(&'s str),
    /// A placeholder.
    Var {
        /// The name of the variable.
        name: &'s str,
        /// The format.
        format: EmbFormat,
        /// True when a selection of the variable can be a list.
        may_list: bool,
    },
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

/// What a string value is (7.45).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Class<'s> {
    /// Text with no placeholder and no macro.
    Text,
    /// Exactly one macro.
    Macro(Macro),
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

fn emb_format(name: Option<&str>) -> Result<EmbFormat, String> {
    let Some(name) = name else { return Ok(EmbFormat::None) };
    match name {
        "raw" => Ok(EmbFormat::Raw),
        "csv" => Ok(EmbFormat::Csv),
        "singlequote" | "sqlstring" => Err(format!("the format {name} is not valid in a Kafka query")),
        "number" | "bool" | "json_number" => {
            Err(format!("the format {name} is valid only when the string is exactly one placeholder"))
        }
        other => match Format::parse(other) {
            Some(f) if f.literal_only() => Ok(EmbFormat::Std(f)),
            _ => Err(format!("the format {other} is not in the list of formats")),
        },
    }
}

/// Reads one string value (7.45). `vars` names the variables of the document. With `macros_on`, the names
/// `$__x` are macros. The expanded tree has no macro and no variable.
///
/// A macro name inside a longer string stays text and gives the warning 3. Another `$__name` is a fault,
/// also inside a longer string.
pub fn classify<'s>(s: &'s str, vars: &dyn VariableNames, macros_on: bool, warns: &mut Vec<ClassWarning>) -> Class<'s> {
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
    let found = scan(s, 0, vars, macros_on, &mut undeclared);
    for u in undeclared {
        warns.push((WarnKind::UnknownVariable, format!("{} is not a variable of the document", shown(&u))));
    }
    let single = found.len() == 1 && found[0].start == 0 && found[0].end == s.len();
    // A macro candidate: a known macro stays text in a longer string. Another name is a fault.
    for f in found.iter().filter(|f| f.variable.is_none()) {
        let shown_name = if f.braced { format!("${{{}}}", f.name) } else { format!("${}", f.name) };
        if f.format.is_some() {
            return bad(Item::KQ5, ErrorCode::BadFormat, format!("{shown_name} takes no format"));
        }
        if Macro::from_name(f.name).is_none() {
            return bad(Item::KQ5, ErrorCode::BadFormat, format!("${} is not a macro of Hune", f.name));
        }
        if !single {
            warns.push((WarnKind::MacroInText, format!("{shown_name} stays text in a longer string")));
        }
    }
    if single {
        let f = &found[0];
        return match f.variable {
            Some(may_list) => {
                let Some(format) = WholeFormat::parse(f.format) else {
                    return bad(
                        Item::KQ7,
                        ErrorCode::BadFormat,
                        format!(
                            "the format {} is not valid when the string is exactly one placeholder",
                            f.format.unwrap_or("")
                        ),
                    );
                };
                if may_list && !format.is_list() {
                    return bad(
                        Item::KQ7,
                        ErrorCode::BadFormat,
                        format!("{} can hold a list: use the format json or json_number", &s[f.start..f.end]),
                    );
                }
                Class::Whole { name: f.name, format }
            }
            None => match Macro::from_name(f.name) {
                Some(m) => Class::Macro(m),
                None => bad(Item::KQ5, ErrorCode::BadFormat, format!("${} is not a macro of Hune", f.name)),
            },
        };
    }
    let mut parts = Vec::new();
    let mut at = 0;
    let mut any = false;
    for f in found.iter().filter(|f| f.variable.is_some()) {
        let may_list = f.variable.unwrap_or(false);
        let format = match emb_format(f.format) {
            Ok(x) => x,
            Err(m) => return bad(Item::KQ7, ErrorCode::BadFormat, m),
        };
        if may_list && matches!(format, EmbFormat::None | EmbFormat::Raw) {
            return bad(
                Item::KQ7,
                ErrorCode::BadFormat,
                format!("{} can hold a list: use a format such as csv or json", &s[f.start..f.end]),
            );
        }
        if f.start > at {
            parts.push(Part::Text(&s[at..f.start]));
        }
        parts.push(Part::Var { name: f.name, format, may_list });
        at = f.end;
        any = true;
    }
    if !any {
        return Class::Text;
    }
    if at < s.len() {
        parts.push(Part::Text(&s[at..]));
    }
    Class::Embedded(parts)
}

/// Tells if a member name holds a placeholder or a macro name (a fault: a name holds no `$`, 7.39).
fn key_placeholder(key: &str, vars: &dyn VariableNames, macros_on: bool) -> bool {
    if !key.contains('$') {
        return false;
    }
    let mut undeclared = Vec::new();
    !scan(key, 0, vars, macros_on, &mut undeclared).is_empty()
}

// ---- The check ----

/// The tree that the check reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The stored tree T0: a string can be a macro or a placeholder.
    Stored,
    /// The expanded tree T1: a string is text, and an `in` can have no item.
    Expanded,
}

/// The input of [`check_top`].
pub struct Check<'a> {
    /// The tree that the check reads.
    pub phase: Phase,
    /// The variables of the document, for the classes of the strings.
    pub vars: &'a dyn VariableNames,
    /// The key `topics` of the source (7.44).
    pub topics: &'a [String],
    /// The key `groups` of the source. `None` for a source with no key `groups`.
    pub groups: Option<&'a [String]>,
    /// The use of the query. Only the profile "alert" changes a check here: warning 1 is a fault (23.4, A2).
    pub usage: SqlUse,
}

/// The result of [`check_top_limited`].
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The faults and the warnings.
    pub report: Report,
    /// The body of the plan. It is `Some` for an expanded tree with no fault.
    pub body: Option<PlanBody>,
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
        filter_nodes: 0,
        filter_nodes_reported: false,
        value_json: None,
        column_names: Vec::new(),
    };
    let body = w.top(top);
    let body = if check.phase == Phase::Expanded && w.faults.is_empty() && !w.more_faults { body } else { None };
    Checked {
        report: Report {
            faults: w.faults,
            warnings: w.warnings,
            more_faults: w.more_faults,
            more_warnings: w.more_warnings,
        },
        body,
    }
}

#[derive(Clone, Copy)]
enum Pr<'a> {
    K(&'a str),
    I(usize),
}

/// What a string leaf of an operand place is.
enum Operand<'s> {
    /// Plain text.
    Text(&'s str),
    /// A macro, a whole-leaf placeholder or an embedded placeholder: the value is not known yet.
    Unknown,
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
    filter_nodes: usize,
    filter_nodes_reported: bool,
    /// `Some(true)` when the member `value` is `"json"`, `Some(false)` for another valid mode.
    value_json: Option<bool>,
    /// The names of the base columns that the frame has.
    column_names: Vec<&'static str>,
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
        self.faults.push(Fault { item, code, path, at_key, message: message.into() });
    }

    /// KQ4: a value that breaks its row.
    fn bad_value(&mut self, message: impl Into<String>) {
        self.fault(Item::KQ4, ErrorCode::BadFormat, false, message);
    }

    fn too_large(&mut self, message: impl Into<String>) {
        self.fault(Item::KQ1, ErrorCode::TooLarge, false, message);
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
        let mut warns = Vec::new();
        let class = classify(s, self.check.vars, self.stored(), &mut warns);
        if self.stored() {
            for (kind, message) in warns {
                // The profile "alert" makes warning 1 a fault (23.4, A2).
                if kind == WarnKind::UnknownVariable && self.check.usage.refuses_unknown_variable() {
                    self.fault(Item::KQ6, ErrorCode::NotPermitted, false, alert_refusal(&message));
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
        match class {
            Class::Bad(b) => {
                self.fault(b.item, b.code, false, b.message);
                None
            }
            other => Some(other),
        }
    }

    /// A place that takes a text and no placeholder and no macro (a name place). Gives the text.
    fn name_text(&mut self, v: &'a KValue, what: &str) -> Option<&'a str> {
        let KValue::String(s) = v else {
            self.bad_value(format!("{what} must be a text"));
            return None;
        };
        match self.class(s)? {
            Class::Text => Some(s),
            Class::Macro(_) => {
                self.fault(
                    Item::KQ5,
                    ErrorCode::BadFormat,
                    false,
                    format!("a macro is not permitted in {what} (7.45)"),
                );
                None
            }
            Class::Whole { .. } | Class::Embedded(_) => {
                self.fault(
                    Item::KQ6,
                    ErrorCode::NotPermitted,
                    false,
                    format!("a placeholder is not permitted in {what} (7.45)"),
                );
                None
            }
            Class::Bad(_) => None,
        }
    }

    /// A string leaf of an operand place. `whole` lists the formats of a whole-leaf placeholder that the
    /// place takes. `embedded` tells if an embedded placeholder is permitted, and `macro_ok` if a macro is.
    fn operand_text<'s>(
        &mut self,
        s: &'s str,
        whole: &[WholeFormat],
        embedded: bool,
        macro_ok: bool,
    ) -> Option<Operand<'s>> {
        match self.class(s)? {
            Class::Text => Some(Operand::Text(s)),
            Class::Macro(m) => {
                if macro_ok {
                    Some(Operand::Unknown)
                } else {
                    self.fault(
                        Item::KQ5,
                        ErrorCode::BadFormat,
                        false,
                        format!("{} is not permitted in this place (7.45)", m.name()),
                    );
                    None
                }
            }
            Class::Whole { format, .. } => {
                if whole.contains(&format) {
                    Some(Operand::Unknown)
                } else {
                    self.fault(
                        Item::KQ7,
                        ErrorCode::BadFormat,
                        false,
                        format!("the format {} is not valid in this place (7.45)", format.name()),
                    );
                    None
                }
            }
            Class::Embedded(_) => {
                if embedded {
                    Some(Operand::Unknown)
                } else {
                    self.fault(
                        Item::KQ6,
                        ErrorCode::NotPermitted,
                        false,
                        "an embedded placeholder is not permitted in this place (7.45)",
                    );
                    None
                }
            }
            Class::Bad(_) => None,
        }
    }

    // ---- members ----

    /// Checks the member names of an object: an unknown name (KQ3) and a necessary member that is absent
    /// (KQ2). Gives false when there is a fault.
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
                self.fault(Item::KQ2, ErrorCode::BadFormat, false, format!("the member {n} is necessary"));
            }
        }
        ok
    }

    /// Reports the member name `k` (the path ends with it) as unknown, or as a placeholder.
    fn unknown_name(&mut self, k: &str) {
        if key_placeholder(k, self.check.vars, self.stored()) {
            self.fault(
                Item::KQ6,
                ErrorCode::NotPermitted,
                true,
                "a placeholder is not permitted in a member name (7.39)",
            );
        } else {
            self.fault(
                Item::KQ3,
                ErrorCode::NotPermitted,
                true,
                format!("the member {} is not permitted here", shown(k)),
            );
        }
    }

    // ---- the top object (7.40) ----

    fn top(&mut self, v: &'a KValue) -> Option<PlanBody> {
        let KValue::Object(members) = v else {
            self.fault(Item::KQ2, ErrorCode::BadFormat, false, "the text is one object with exactly one member");
            return None;
        };
        if members.len() != 1 {
            self.fault(Item::KQ2, ErrorCode::BadFormat, false, "the top object has exactly one member: the query type");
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
                "messages" => w.messages(obj).map(PlanBody::Messages),
                "offsets" => w.offsets(obj).map(PlanBody::Offsets),
                _ => w.lag(obj).map(PlanBody::Lag),
            }
        })
    }

    // ---- topics, groups and partitions (7.41, 7.43, 7.44) ----

    /// Reads a topic and checks it against the list of the source (7.44).
    fn topic(&mut self, v: &'a KValue, what: &str) -> Option<String> {
        let s = self.name_text(v, what)?;
        if !self.check.topics.iter().any(|t| t == s) {
            self.fault(
                Item::KQ8,
                ErrorCode::BadReference,
                false,
                format!("the topic {} is not on the list topics of the source (7.44)", shown(s)),
            );
            return None;
        }
        Some(s.to_owned())
    }

    fn partitions(&mut self, v: &'a KValue) -> Option<Vec<i32>> {
        let KValue::Array(items) = v else {
            self.bad_value("partitions must be an array of integers");
            return None;
        };
        if items.is_empty() {
            self.bad_value("partitions has 1 to 1024 items");
            return None;
        }
        if items.len() > MAX_PARTITION_ITEMS {
            self.too_large("partitions has more than 1024 items");
            return None;
        }
        let mut out = Vec::with_capacity(items.len());
        let mut seen = HashSet::new();
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            let p = self.at_index(i, |w| match item {
                KValue::Int(n) if (0..=i64::from(i32::MAX)).contains(n) => Some(*n as i32),
                KValue::Int(_) => {
                    w.bad_value("a partition is an integer from 0 to 2147483647");
                    None
                }
                KValue::String(_) => {
                    w.name_text(item, "a partition")?;
                    w.bad_value("a partition is an integer from 0 to 2147483647");
                    None
                }
                _ => {
                    w.bad_value("a partition is an integer from 0 to 2147483647");
                    None
                }
            });
            match p {
                Some(p) => {
                    if !seen.insert(p) {
                        ok = false;
                        self.at_index(i, |w| {
                            w.bad_value("a partition is listed two times");
                            None::<()>
                        });
                    }
                    out.push(p);
                }
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    /// An array of 1 to 64 texts with no duplicate. `list` is the key of the source that holds the names,
    /// or `None` when the source has no such key.
    fn names(&mut self, v: &'a KValue, what: &str, list: Option<&[String]>, list_key: &str) -> Option<Vec<String>> {
        let KValue::Array(items) = v else {
            self.bad_value(format!("{what} must be an array of texts"));
            return None;
        };
        if items.is_empty() {
            self.bad_value(format!("{what} has 1 to 64 items"));
            return None;
        }
        if items.len() > MAX_QUERY_NAMES {
            self.too_large(format!("{what} has more than 64 items"));
            return None;
        }
        if list.is_none() {
            self.fault(
                Item::KQ8,
                ErrorCode::BadReference,
                true,
                format!("the source has no key {list_key}: a query lag is refused (7.44)"),
            );
            return None;
        }
        let list = list.unwrap_or(&[]);
        let mut out: Vec<String> = Vec::with_capacity(items.len());
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            let name = self.at_index(i, |w| {
                let s = w.name_text(item, "a name of a query")?;
                if !list.iter().any(|t| t == s) {
                    w.fault(
                        Item::KQ8,
                        ErrorCode::BadReference,
                        false,
                        format!("{} is not on the list {list_key} of the source (7.44)", shown(s)),
                    );
                    return None;
                }
                Some(s.to_owned())
            });
            match name {
                Some(n) => {
                    if out.contains(&n) {
                        ok = false;
                        self.at_index(i, |w| {
                            w.bad_value("a name is listed two times");
                            None::<()>
                        });
                    }
                    out.push(n);
                }
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    // ---- offsets and lag (7.43) ----

    fn offsets(&mut self, obj: &'a [(String, KValue)]) -> Option<OffsetsPlan> {
        let mut ok = self.members(obj, &OFFSETS_MEMBERS, &["topic"]);
        let mut topic = None;
        let mut partitions = None;
        for (k, v) in obj {
            match k.as_str() {
                "topic" => topic = self.at(k, |w| w.topic(v, "the topic")),
                "partitions" => partitions = Some(self.at(k, |w| w.partitions(v))),
                _ => {}
            }
        }
        let partitions = match partitions {
            Some(Some(p)) => Some(p),
            Some(None) => {
                ok = false;
                None
            }
            None => None,
        };
        if topic.is_none() {
            ok = false;
        }
        ok.then(|| OffsetsPlan { topic: topic.unwrap_or_default(), partitions })
    }

    fn lag(&mut self, obj: &'a [(String, KValue)]) -> Option<LagPlan> {
        let mut ok = self.members(obj, &LAG_MEMBERS, &["groups", "topics"]);
        let (mut groups, mut topics, mut by) = (None, None, Some(LagBy::Partition));
        for (k, v) in obj {
            match k.as_str() {
                "groups" => groups = self.at(k, |w| w.names(v, "groups", w.check.groups, "groups")),
                "topics" => topics = self.at(k, |w| w.names(v, "topics", Some(w.check.topics), "topics")),
                "by" => {
                    by = self.at(k, |w| {
                        let s = w.name_text(v, "by")?;
                        match s {
                            "partition" => Some(LagBy::Partition),
                            "topic" => Some(LagBy::Topic),
                            "group" => Some(LagBy::Group),
                            _ => {
                                w.bad_value("by is partition, topic or group");
                                None
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        if groups.is_none() || topics.is_none() || by.is_none() {
            ok = false;
        }
        ok.then(|| LagPlan {
            groups: groups.unwrap_or_default(),
            topics: topics.unwrap_or_default(),
            by: by.unwrap_or(LagBy::Partition),
        })
    }

    // ---- messages (7.41) ----

    fn messages(&mut self, obj: &'a [(String, KValue)]) -> Option<MessagesPlan> {
        let mut ok = self.members(obj, &MESSAGES_MEMBERS, &MESSAGES_NECESSARY);
        let find = |name: &str| obj.iter().find(|(k, _)| k == name).map(|(k, v)| (k.as_str(), v));
        // The mode of the value comes first: `fields` and `field` need it.
        let value = find("value").and_then(|(k, v)| self.at(k, |w| w.mode(v, "value", true)));
        self.value_json = value.map(|m| m == ValueMode::Json);
        let key = match find("key") {
            Some((k, v)) => self.at(k, |w| w.key_mode(v)),
            None => Some(KeyMode::Text),
        };
        let topic = find("topic").and_then(|(k, v)| self.at(k, |w| w.topic(v, "the topic")));
        let partitions = match find("partitions") {
            Some((k, v)) => self.at(k, |w| w.partitions(v)).map(Some),
            None => Some(None),
        };
        let from = find("from").and_then(|(k, v)| self.at(k, |w| w.from(v)));
        let until = find("until").and_then(|(k, v)| self.at(k, |w| w.until(v)));
        let limit = find("limit").and_then(|(k, v)| self.at(k, |w| w.limit(v)));
        let order = match find("order") {
            Some((k, v)) => self.at(k, |w| w.order(v)),
            None => Some(Order::OldestFirst),
        };
        let columns = match find("columns") {
            Some((k, v)) => self.at(k, |w| w.columns(v)),
            None => Some(BASE_COLUMNS.iter().map(|(_, c)| *c).collect()),
        };
        self.column_names = match &columns {
            Some(cols) => BASE_COLUMNS.iter().filter(|(_, c)| cols.contains(c)).map(|(n, _)| *n).collect(),
            None => Vec::new(),
        };
        let fields = match find("fields") {
            Some((k, v)) => self.at(k, |w| w.fields(v)),
            None => Some(Vec::new()),
        };
        let filter = match find("filter") {
            Some((k, v)) => self.at(k, |w| w.filter(v, 0)).map(Some),
            None => Some(None),
        };
        for present in [
            topic.is_some(),
            partitions.is_some(),
            from.is_some(),
            until.is_some(),
            limit.is_some(),
            order.is_some(),
            columns.is_some(),
            fields.is_some(),
            filter.is_some(),
            value.is_some(),
            key.is_some(),
        ] {
            ok &= present;
        }
        if !ok {
            return None;
        }
        Some(MessagesPlan {
            topic: topic?,
            partitions: partitions?,
            from: from?,
            until: until?,
            limit: limit?,
            order: order?,
            filter: filter?,
            key: key?,
            value: value?,
            columns: columns?,
            fields: fields?,
        })
    }

    /// The member `value` and `key`: an enumeration of texts.
    fn mode(&mut self, v: &'a KValue, what: &str, allow_json: bool) -> Option<ValueMode> {
        let s = self.name_text(v, what)?;
        match s {
            "text" => Some(ValueMode::Text),
            "json" if allow_json => Some(ValueMode::Json),
            "base64" => Some(ValueMode::Base64),
            _ => {
                let list = if allow_json { "text, json or base64" } else { "text or base64" };
                self.bad_value(format!("{what} is {list}"));
                None
            }
        }
    }

    fn key_mode(&mut self, v: &'a KValue) -> Option<KeyMode> {
        match self.mode(v, "key", false)? {
            ValueMode::Text => Some(KeyMode::Text),
            _ => Some(KeyMode::Base64),
        }
    }

    fn order(&mut self, v: &'a KValue) -> Option<Order> {
        let s = self.name_text(v, "order")?;
        match s {
            "oldest_first" => Some(Order::OldestFirst),
            "newest_first" => Some(Order::NewestFirst),
            _ => {
                self.bad_value("order is oldest_first or newest_first");
                None
            }
        }
    }

    fn limit(&mut self, v: &'a KValue) -> Option<u64> {
        match v {
            KValue::Int(n) if (1..=MAX_LIMIT as i64).contains(n) => Some(*n as u64),
            KValue::String(_) => {
                self.name_text(v, "limit")?;
                self.bad_value("limit is an integer from 1 to 1000000000");
                None
            }
            _ => {
                self.bad_value("limit is an integer from 1 to 1000000000");
                None
            }
        }
    }

    /// A non-negative offset of the forms `offset`.
    fn offset(&mut self, v: &'a KValue) -> Option<i64> {
        match v {
            KValue::Int(n) if *n >= 0 => Some(*n),
            KValue::String(_) => {
                self.name_text(v, "an offset")?;
                self.bad_value("an offset is an integer from 0 to 9223372036854775807");
                None
            }
            _ => {
                self.bad_value("an offset is an integer from 0 to 9223372036854775807");
                None
            }
        }
    }

    /// The time `T` of a form: an integer from 0 to 253402300799999 or a macro. A macro gives 0 in the
    /// stored tree, where the value is not known.
    fn time(&mut self, v: &'a KValue) -> Option<i64> {
        match v {
            KValue::Int(n) if (0..=MAX_TIME_MS).contains(n) => Some(*n),
            KValue::String(s) => match self.class(s)? {
                Class::Macro(_) => Some(0),
                Class::Text => {
                    self.bad_value("a time is an integer from 0 to 253402300799999 or a macro");
                    None
                }
                _ => {
                    self.fault(
                        Item::KQ6,
                        ErrorCode::NotPermitted,
                        false,
                        "a placeholder is not permitted in a time of a range (7.45)",
                    );
                    None
                }
            },
            _ => {
                self.bad_value("a time is an integer from 0 to 253402300799999 or a macro");
                None
            }
        }
    }

    /// The object of a form of `from` or `until`: exactly one member among `names`.
    fn form(&mut self, obj: &'a [(String, KValue)], names: &[&str], what: &str) -> Option<(&'a str, &'a KValue)> {
        if obj.len() != 1 {
            self.bad_value(format!("a form of {what} has exactly one member"));
            return None;
        }
        let (k, v) = (&obj[0].0, &obj[0].1);
        if !names.contains(&k.as_str()) {
            self.at(k, |w| {
                w.unknown_name(k);
                None::<()>
            });
            return None;
        }
        Some((k, v))
    }

    fn from(&mut self, v: &'a KValue) -> Option<FromSpec> {
        match v {
            KValue::String(_) => {
                let s = self.name_text(v, "from")?;
                if s == "earliest" {
                    Some(FromSpec::Earliest)
                } else {
                    self.bad_value("from is earliest, or an object with offset, time or last");
                    None
                }
            }
            KValue::Object(obj) => {
                let (k, val) = self.form(obj, &["offset", "time", "last"], "from")?;
                self.at(k, |w| match k {
                    "offset" => w.offset(val).map(FromSpec::Offset),
                    "time" => w.time(val).map(FromSpec::Time),
                    _ => match val {
                        KValue::Int(n) if (1..=MAX_LIMIT as i64).contains(n) => Some(FromSpec::Last(*n)),
                        KValue::String(_) => {
                            w.name_text(val, "last")?;
                            w.bad_value("last is an integer from 1 to 1000000000");
                            None
                        }
                        _ => {
                            w.bad_value("last is an integer from 1 to 1000000000");
                            None
                        }
                    },
                })
            }
            _ => {
                self.bad_value("from is earliest, or an object with offset, time or last");
                None
            }
        }
    }

    fn until(&mut self, v: &'a KValue) -> Option<UntilSpec> {
        match v {
            KValue::String(_) => {
                let s = self.name_text(v, "until")?;
                if s == "end" {
                    Some(UntilSpec::End)
                } else {
                    self.bad_value("until is end, or an object with offset or time");
                    None
                }
            }
            KValue::Object(obj) => {
                let (k, val) = self.form(obj, &["offset", "time"], "until")?;
                self.at(k, |w| match k {
                    "offset" => w.offset(val).map(UntilSpec::Offset),
                    _ => w.time(val).map(UntilSpec::Time),
                })
            }
            _ => {
                self.bad_value("until is end, or an object with offset or time");
                None
            }
        }
    }

    fn columns(&mut self, v: &'a KValue) -> Option<Vec<BaseColumn>> {
        let KValue::Array(items) = v else {
            self.bad_value("columns must be an array of names");
            return None;
        };
        if items.is_empty() || items.len() > BASE_COLUMNS.len() {
            self.bad_value("columns has 1 to 6 items");
            return None;
        }
        let mut out: Vec<BaseColumn> = Vec::new();
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            let col = self.at_index(i, |w| {
                let s = w.name_text(item, "a name of columns")?;
                match BASE_COLUMNS.iter().find(|(n, _)| *n == s) {
                    Some((_, c)) => Some(*c),
                    None => {
                        w.bad_value("a name of columns is time, partition, offset, value, key or headers");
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

    fn fields(&mut self, v: &'a KValue) -> Option<Vec<FieldSpec>> {
        if self.value_json == Some(false) {
            self.fault(Item::KQ4, ErrorCode::BadFormat, true, "fields is permitted only with \"value\": \"json\"");
            return None;
        }
        let KValue::Array(items) = v else {
            self.bad_value("fields must be an array of objects");
            return None;
        };
        if items.is_empty() {
            self.bad_value("fields has 1 to 64 items");
            return None;
        }
        if items.len() > MAX_FIELDS {
            self.too_large("fields has more than 64 items");
            return None;
        }
        let mut out: Vec<FieldSpec> = Vec::new();
        let mut ok = true;
        for (i, item) in items.iter().enumerate() {
            match self.at_index(i, |w| w.field_object(item, &out)) {
                Some(f) => out.push(f),
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    fn field_object(&mut self, v: &'a KValue, before: &[FieldSpec]) -> Option<FieldSpec> {
        let KValue::Object(obj) = v else {
            self.bad_value("a field is an object with name, path and type");
            return None;
        };
        let mut ok = self.members(obj, &["name", "path", "type"], &["name", "path", "type"]);
        let (mut name, mut ptr, mut ty) = (None, None, None);
        for (k, val) in obj {
            match k.as_str() {
                "name" => {
                    name = self.at(k, |w| {
                        let s = w.name_text(val, "the name of a field")?;
                        w.field_name(s, before)
                    });
                }
                "path" => ptr = self.at(k, |w| w.pointer_member(val)),
                "type" => {
                    ty = self.at(k, |w| {
                        let s = w.name_text(val, "the type of a field")?;
                        match s {
                            "text" => Some(FieldType::Text),
                            "number" => Some(FieldType::Number),
                            "bool" => Some(FieldType::Bool),
                            "time_ms" => Some(FieldType::TimeMs),
                            "time_s" => Some(FieldType::TimeS),
                            "json" => Some(FieldType::Json),
                            _ => {
                                w.bad_value("the type of a field is text, number, bool, time_ms, time_s or json");
                                None
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        if name.is_none() || ptr.is_none() || ty.is_none() {
            ok = false;
        }
        ok.then(|| FieldSpec {
            name: name.unwrap_or_default(),
            pointer: ptr.unwrap_or(Pointer { text: String::new(), steps: Vec::new() }),
            ty: ty.unwrap_or(FieldType::Json),
        })
    }

    fn field_name(&mut self, s: &str, before: &[FieldSpec]) -> Option<String> {
        let b = s.as_bytes();
        let ok = !b.is_empty()
            && b.len() <= 64
            && (b[0].is_ascii_alphabetic() || b[0] == b'_')
            && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
        if !ok {
            self.bad_value("the name of a field matches ^[A-Za-z_][A-Za-z0-9_]{0,63}$");
            return None;
        }
        if self.column_names.contains(&s) {
            self.bad_value("the name of a field is the name of a column");
            return None;
        }
        if before.iter().any(|f| f.name == s) {
            self.bad_value("the name of a field is the name of another field");
            return None;
        }
        Some(s.to_owned())
    }

    // ---- the pointer (7.42) ----

    fn pointer_member(&mut self, v: &'a KValue) -> Option<Pointer> {
        let s = self.name_text(v, "a path")?;
        self.parse_pointer(s)
    }

    fn parse_pointer(&mut self, s: &str) -> Option<Pointer> {
        if s.len() > MAX_POINTER_BYTES {
            self.too_large("a path has more than 256 bytes");
            return None;
        }
        if s.is_empty() {
            self.bad_value("the empty path is refused");
            return None;
        }
        let Some(rest) = s.strip_prefix('/') else {
            self.bad_value("a path starts with /");
            return None;
        };
        let raw: Vec<&str> = rest.split('/').collect();
        if raw.len() > MAX_POINTER_STEPS {
            self.bad_value("a path has 1 to 16 steps");
            return None;
        }
        let mut steps = Vec::with_capacity(raw.len());
        for r in raw {
            let b = r.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'~' && !matches!(b.get(i + 1), Some(b'0' | b'1')) {
                    self.bad_value("a path holds ~ only as ~0 or ~1");
                    return None;
                }
                i += 1;
            }
            steps.push(r.replace("~1", "/").replace("~0", "~"));
        }
        Some(Pointer { text: s.to_owned(), steps })
    }

    // ---- the filter (7.42) ----

    /// `logic` is the count of `and`, `or` and `not` objects above this filter.
    fn filter(&mut self, v: &'a KValue, logic: usize) -> Option<Filter> {
        self.filter_nodes += 1;
        if self.filter_nodes > MAX_FILTER_NODES {
            if !self.filter_nodes_reported {
                self.filter_nodes_reported = true;
                self.too_large("a filter has more than 64 conditions and logic objects");
            }
            return None;
        }
        let KValue::Object(obj) = v else {
            self.bad_value("a filter is an object with exactly one member");
            return None;
        };
        if obj.len() != 1 {
            self.bad_value("a filter is an object with exactly one member");
            return None;
        }
        let (k, val) = (&obj[0].0, &obj[0].1);
        if !FILTER_MEMBERS.contains(&k.as_str()) {
            self.at(k, |w| {
                w.unknown_name(k);
                None::<()>
            });
            return None;
        }
        self.at(k, |w| match k.as_str() {
            "and" | "or" => {
                if logic + 1 > MAX_FILTER_DEPTH {
                    w.fault(Item::KQ1, ErrorCode::TooDeep, true, "a filter has more than 8 levels of and, or and not");
                    return None;
                }
                let KValue::Array(items) = val else {
                    w.bad_value(format!("{k} is an array of 1 to 32 filters"));
                    return None;
                };
                if items.is_empty() || items.len() > MAX_LOGIC_ITEMS {
                    w.bad_value(format!("{k} is an array of 1 to 32 filters"));
                    return None;
                }
                let mut out = Vec::with_capacity(items.len());
                let mut ok = true;
                for (i, item) in items.iter().enumerate() {
                    match w.at_index(i, |w| w.filter(item, logic + 1)) {
                        Some(f) => out.push(f),
                        None => ok = false,
                    }
                }
                ok.then(|| if k == "and" { Filter::And(out) } else { Filter::Or(out) })
            }
            "not" => {
                if logic + 1 > MAX_FILTER_DEPTH {
                    w.fault(Item::KQ1, ErrorCode::TooDeep, true, "a filter has more than 8 levels of and, or and not");
                    return None;
                }
                w.filter(val, logic + 1).map(|f| Filter::Not(Box::new(f)))
            }
            "key" => w.match_bytes(val, false).map(|(_, m)| Filter::Key(m)),
            "value" => w.match_bytes(val, false).map(|(_, m)| Filter::Value(m)),
            "header" => w
                .match_bytes(val, true)
                .map(|(name, matcher)| Filter::Header { name: name.unwrap_or_default(), matcher }),
            _ => {
                if w.value_json == Some(false) {
                    w.fault(
                        Item::KQ4,
                        ErrorCode::BadFormat,
                        true,
                        "a field filter is permitted only with \"value\": \"json\"",
                    );
                    return None;
                }
                w.match_json(val).map(|(pointer, matcher)| Filter::Field { pointer, matcher })
            }
        })
    }

    /// Reads a match object: the extra member (`name` or `path`), and the one operator with its value.
    fn match_object(
        &mut self,
        v: &'a KValue,
        extra: Option<&'static str>,
        json: bool,
    ) -> Option<(Option<&'a KValue>, &'a str, &'a KValue)> {
        let KValue::Object(obj) = v else {
            self.bad_value("a match is an object with one operator");
            return None;
        };
        let mut ok = true;
        let mut ops: Vec<(&'a str, &'a KValue)> = Vec::new();
        let mut extra_value = None;
        for (k, val) in obj {
            let name = k.as_str();
            if Some(name) == extra {
                extra_value = Some((k.as_str(), val));
            } else if OPERATORS.contains(&name) {
                ops.push((k, val));
            } else if NUMBER_OPERATORS.contains(&name) {
                if json {
                    ops.push((k, val));
                } else {
                    ok = false;
                    self.at(k, |w| {
                        w.fault(
                            Item::KQ4,
                            ErrorCode::BadFormat,
                            true,
                            format!("the operator {name} is permitted only in a match on JSON"),
                        );
                        None::<()>
                    });
                }
            } else {
                ok = false;
                self.at(k, |w| {
                    w.unknown_name(k);
                    None::<()>
                });
            }
        }
        if let Some(e) = extra
            && extra_value.is_none()
        {
            ok = false;
            self.fault(Item::KQ2, ErrorCode::BadFormat, false, format!("the member {e} is necessary"));
        }
        if ok && ops.len() != 1 {
            ok = false;
            self.bad_value("a match has exactly one operator");
        }
        if !ok {
            return None;
        }
        let (op, opv) = ops[0];
        Some((extra_value.map(|(_, v)| v), op, opv))
    }

    /// A match on bytes. Gives the header name for a `header` match.
    fn match_bytes(&mut self, v: &'a KValue, header: bool) -> Option<(Option<Vec<u8>>, BytesMatch)> {
        let (extra, op, opv) = self.match_object(v, header.then_some("name"), false)?;
        let mut ok = true;
        let mut name = None;
        if header {
            match extra {
                Some(nv) => {
                    name = self.at("name", |w| w.header_name(nv));
                    ok &= name.is_some();
                }
                None => ok = false,
            }
        }
        let m = self.at(op, |w| w.bytes_operator(op, opv));
        if !ok {
            return None;
        }
        m.map(|m| (name, m))
    }

    fn header_name(&mut self, v: &'a KValue) -> Option<Vec<u8>> {
        let s = self.name_text(v, "the name of a header")?;
        if s.is_empty() || s.len() > MAX_HEADER_NAME_BYTES {
            self.bad_value("the name of a header has 1 to 256 bytes");
            return None;
        }
        Some(s.as_bytes().to_vec())
    }

    fn exists_operand(&mut self, v: &'a KValue) -> Option<bool> {
        match v {
            KValue::Bool(b) => Some(*b),
            KValue::String(_) => {
                self.name_text(v, "the operand of exists")?;
                self.bad_value("the operand of exists is true or false");
                None
            }
            _ => {
                self.bad_value("the operand of exists is true or false");
                None
            }
        }
    }

    fn bytes_operator(&mut self, op: &str, v: &'a KValue) -> Option<BytesMatch> {
        match op {
            "exists" => self.exists_operand(v).map(BytesMatch::Exists),
            "eq" | "ne" | "prefix" | "contains" => {
                let KValue::String(s) = v else {
                    self.bad_value(format!("the operand of {op} is a text"));
                    return None;
                };
                let bytes = match self.operand_text(s, &[WholeFormat::Text], true, false)? {
                    Operand::Text(t) => {
                        if matches!(op, "prefix" | "contains") && t.is_empty() {
                            self.bad_value(format!("the operand of {op} has 1 byte or more"));
                            return None;
                        }
                        t.as_bytes().to_vec()
                    }
                    Operand::Unknown => Vec::new(),
                };
                Some(match op {
                    "eq" => BytesMatch::Eq(bytes),
                    "ne" => BytesMatch::Ne(bytes),
                    "prefix" => BytesMatch::Prefix(bytes),
                    _ => BytesMatch::Contains(bytes),
                })
            }
            _ => self.bytes_in(v),
        }
    }

    fn bytes_in(&mut self, v: &'a KValue) -> Option<BytesMatch> {
        match v {
            KValue::String(s) => match self.operand_text(s, &[WholeFormat::Json], false, false)? {
                Operand::Unknown => Some(BytesMatch::In(Vec::new())),
                Operand::Text(_) => {
                    self.bad_value("the operand of in is an array of texts");
                    None
                }
            },
            KValue::Array(items) => {
                if let Some(()) = self.in_size(items.len()) {
                    return None;
                }
                let mut out = Vec::with_capacity(items.len());
                let mut ok = true;
                for (i, item) in items.iter().enumerate() {
                    let r = self.at_index(i, |w| match item {
                        KValue::String(_) => {
                            w.name_text(item, "an item of in of a match on bytes").map(|t| t.as_bytes().to_vec())
                        }
                        _ => {
                            w.bad_value("an item of in of a match on bytes is a text");
                            None
                        }
                    });
                    match r {
                        Some(b) => out.push(b),
                        None => ok = false,
                    }
                }
                ok.then_some(BytesMatch::In(out))
            }
            _ => {
                self.bad_value("the operand of in is an array of texts");
                None
            }
        }
    }

    /// Checks the number of items of an `in`. It gives `Some(())` after a fault.
    fn in_size(&mut self, n: usize) -> Option<()> {
        if n > MAX_IN_ITEMS {
            self.too_large("an in has more than 1000 items");
            return Some(());
        }
        if n == 0 && self.stored() {
            self.bad_value("an in has 1 to 1000 items");
            return Some(());
        }
        None
    }

    /// A match on JSON. Gives the pointer and the match.
    fn match_json(&mut self, v: &'a KValue) -> Option<(Pointer, JsonMatch)> {
        let (extra, op, opv) = self.match_object(v, Some("path"), true)?;
        let ptr = match extra {
            Some(pv) => self.at("path", |w| w.pointer_member(pv)),
            None => None,
        };
        let m = self.at(op, |w| w.json_operator(op, opv));
        Some((ptr?, m?))
    }

    /// A scalar operand of `eq`, `ne` and an item of `in`.
    fn json_scalar(&mut self, v: &'a KValue) -> Option<JsonScalar> {
        match v {
            KValue::Null => Some(JsonScalar::Null),
            KValue::Bool(b) => Some(JsonScalar::Bool(*b)),
            KValue::Int(n) => Some(JsonScalar::Number(*n as f64)),
            KValue::Double(f) => Some(JsonScalar::Number(*f)),
            KValue::String(s) => {
                let whole = [WholeFormat::Text, WholeFormat::Number, WholeFormat::Bool];
                match self.operand_text(s, &whole, true, true)? {
                    Operand::Text(t) => Some(JsonScalar::String(t.to_owned())),
                    Operand::Unknown => Some(JsonScalar::Null),
                }
            }
            _ => {
                self.bad_value("an operand is a text, a number, a boolean or null");
                None
            }
        }
    }

    fn json_operator(&mut self, op: &str, v: &'a KValue) -> Option<JsonMatch> {
        match op {
            "exists" => self.exists_operand(v).map(JsonMatch::Exists),
            "eq" => self.json_scalar(v).map(JsonMatch::Eq),
            "ne" => self.json_scalar(v).map(JsonMatch::Ne),
            "in" => self.json_in(v),
            "prefix" | "contains" => {
                let KValue::String(s) = v else {
                    self.bad_value(format!("the operand of {op} is a text"));
                    return None;
                };
                let text = match self.operand_text(s, &[WholeFormat::Text], true, false)? {
                    Operand::Text(t) => {
                        if t.is_empty() {
                            self.bad_value(format!("the operand of {op} has 1 byte or more"));
                            return None;
                        }
                        t.to_owned()
                    }
                    Operand::Unknown => String::new(),
                };
                Some(if op == "prefix" { JsonMatch::Prefix(text) } else { JsonMatch::Contains(text) })
            }
            _ => {
                let n = match v {
                    KValue::Int(n) => *n as f64,
                    KValue::Double(f) => *f,
                    KValue::String(s) => match self.operand_text(s, &[WholeFormat::Number], false, true)? {
                        Operand::Unknown => 0.0,
                        Operand::Text(_) => {
                            self.bad_value(format!("the operand of {op} is a number"));
                            return None;
                        }
                    },
                    _ => {
                        self.bad_value(format!("the operand of {op} is a number"));
                        return None;
                    }
                };
                Some(match op {
                    "gt" => JsonMatch::Gt(n),
                    "gte" => JsonMatch::Gte(n),
                    "lt" => JsonMatch::Lt(n),
                    _ => JsonMatch::Lte(n),
                })
            }
        }
    }

    fn json_in(&mut self, v: &'a KValue) -> Option<JsonMatch> {
        match v {
            KValue::String(s) => {
                match self.operand_text(s, &[WholeFormat::Json, WholeFormat::JsonNumber], false, false)? {
                    Operand::Unknown => Some(JsonMatch::In(Vec::new())),
                    Operand::Text(_) => {
                        self.bad_value("the operand of in is an array");
                        None
                    }
                }
            }
            KValue::Array(items) => {
                if let Some(()) = self.in_size(items.len()) {
                    return None;
                }
                let mut out = Vec::with_capacity(items.len());
                let mut ok = true;
                for (i, item) in items.iter().enumerate() {
                    match self.at_index(i, |w| w.json_scalar(item)) {
                        Some(s) => out.push(s),
                        None => ok = false,
                    }
                }
                ok.then_some(JsonMatch::In(out))
            }
            _ => {
                self.bad_value("the operand of in is an array");
                None
            }
        }
    }
}
