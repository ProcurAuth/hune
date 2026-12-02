// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks at save of a PromQL text (7.59). Pure.
//!
//! [`save_checks`] gives data: the items PR1 to PR6 and the warnings 1 to 3. [`save_checks_into`] puts them into the
//! bounded lists of a [`SaveReport`]. The item PR7 (the member `instant` on another kind) is a check of the
//! query, not of the text: [`instant_fault`] makes its item. Warning 4 (a placeholder in a display text) is a check of
//! the page texts. The caller runs item 9 of 7.18 (an unknown source id) with `crate::sql::check_source`.

use std::collections::{BinaryHeap, HashMap};

use crate::error::{ErrorCode, ValidationError};
use crate::limits::{MAX_ERRORS, MAX_WARNINGS};
use crate::prom::form::parse_form;
use crate::prom::lexer::{StringPlace, Token, TokenKind, error_kind, lex_all, placeholder_of, string_places};
use crate::prom::macros::{MACRO_NAMES, PromMacro};
use crate::prom::matcher::{format_refusal, raw_string_refuses};
use crate::report::{SaveReport, Warning, shown};
use crate::sql::placeholders::{BraceFault, Found, is_name_byte, next as next_in, next_double_bracket};
use crate::sql::values::{VariableDef, VariableKind};
use crate::sql::{PositionCursor, SaveFault, SqlUse, join_lines};

/// The input of [`save_checks_into`]: the variables of the document and the use of the text.
#[derive(Debug, Clone, Copy)]
pub struct SaveContext<'a> {
    /// All variables of the document.
    pub variables: &'a [VariableDef],
    /// A panel, a `query` variable or an annotation (7.56 for a variable).
    pub usage: SqlUse,
}

/// The item of 7.59 that a fault belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromItem {
    /// PR1: a lexer error.
    Pr1,
    /// PR2: a macro or a placeholder that code cannot hold, and that is not valid.
    Pr2,
    /// PR3: a placeholder of a variable of the document in code, or in a string that is not a matcher value.
    Pr3,
    /// PR4: a format that the table of 7.53 refuses, or a placeholder of an `adhoc` variable.
    Pr4,
    /// PR5: a query of a variable that is not one of the forms of 7.56.
    Pr5,
    /// PR6: a raw string with a placeholder whose author text holds a backslash or a backtick.
    Pr6,
}

/// The kind of a warning of 7.59.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromWarning {
    /// Warning 1: a `$name` or `${name}` in a string whose name is not a variable of the document.
    UnknownVariable,
    /// Warning 2: a `[[name]]` whose name is a variable of the document.
    DoubleBracket,
    /// Warning 3: a macro name of 7.54 in a string or in a comment.
    MacroInText,
}

/// One warning of 7.59. A warning never stops a save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromSaveWarning {
    /// The kind.
    pub kind: PromWarning,
    /// The index of the SQL line, from 0.
    pub line_index: usize,
    /// The column in the line, in characters, from 1.
    pub column: usize,
    /// The English message, without the column.
    pub message: String,
}

impl PromSaveWarning {
    /// Gives the pointer and the message of the member `warnings` (6.13).
    pub fn to_pointer_message(&self, sql_pointer: &str) -> (String, String) {
        (format!("{sql_pointer}/{}", self.line_index), format!("column {}: {}", self.column, self.message))
    }
}

/// The result of [`save_checks`]. Each list holds at most `MAX_ERRORS` minus 1 or `MAX_WARNINGS` minus 1 items
/// (4.35): the items of the lowest positions in the text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PromSaveResult {
    /// The faults, in the order of their position in the text.
    pub faults: Vec<(PromItem, SaveFault)>,
    /// The warnings, in the order of their position in the text.
    pub warnings: Vec<PromSaveWarning>,
    /// True when the text has more faults than the list holds.
    pub more_faults: bool,
    /// True when the text has more warnings than the list holds.
    pub more_warnings: bool,
}

/// Makes the item PR7 of 7.59: the member `instant` with the value `true` on a query whose source has another
/// kind. `pointer` is the pointer of the member `instant`, for example `/sections/0/panels/2/data/query/instant`.
pub fn instant_fault(pointer: &str) -> ValidationError {
    ValidationError::new(
        pointer,
        ErrorCode::NotPermitted,
        "the member instant is valid only on a query of a prometheus source (7.51)",
    )
}

/// One item that a check keeps, with its byte offset and the order in which the check made it.
struct Kept<T> {
    offset: usize,
    seq: usize,
    item: T,
}

impl<T> PartialEq for Kept<T> {
    fn eq(&self, other: &Self) -> bool {
        (self.offset, self.seq) == (other.offset, other.seq)
    }
}

impl<T> Eq for Kept<T> {}

impl<T> PartialOrd for Kept<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Kept<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.offset, self.seq).cmp(&(other.offset, other.seq))
    }
}

/// The items of the `limit` lowest positions, in a heap of at most `limit` items.
struct Lowest<T> {
    limit: usize,
    seq: usize,
    more: bool,
    heap: BinaryHeap<Kept<T>>,
}

impl<T> Lowest<T> {
    fn new(limit: usize) -> Lowest<T> {
        Lowest { limit, seq: 0, more: false, heap: BinaryHeap::new() }
    }

    /// Offers the item that `make` gives. `make` runs only when the item is kept.
    fn offer_with(&mut self, offset: usize, make: impl FnOnce() -> T) {
        let seq = self.seq;
        self.seq += 1;
        if self.heap.len() < self.limit {
            self.heap.push(Kept { offset, seq, item: make() });
            return;
        }
        self.more = true;
        if self.heap.peek().is_some_and(|top| offset < top.offset) {
            self.heap.pop();
            self.heap.push(Kept { offset, seq, item: make() });
        }
    }

    fn into_sorted(self) -> Vec<Kept<T>> {
        self.heap.into_sorted_vec()
    }
}

/// Tells if an option of the variable is author text with a backslash or a backtick (item PR6): an option of a
/// closed `custom` variable, an `all_value` and the value of a `constant`.
fn author_raw_fault(def: &VariableDef) -> bool {
    let has = raw_string_refuses;
    if let Some(l) = def.list_options()
        && l.all_value.as_deref().is_some_and(has)
    {
        return true;
    }
    match &def.kind {
        VariableKind::Custom { list, options } => !list.open && options.iter().any(|o| has(o)),
        VariableKind::Constant { value } => has(value),
        _ => false,
    }
}

struct Checker<'a> {
    text: &'a str,
    tokens: &'a [Token],
    places: Vec<Option<StringPlace>>,
    ctx: &'a SaveContext<'a>,
    adhoc: &'a [&'a str],
    faults: Lowest<(PromItem, ErrorCode, String)>,
    warnings: Lowest<(PromWarning, String)>,
    /// The result of [`author_raw_fault`] for each variable that a raw string names: the check reads the author
    /// text of a variable one time.
    raw_fault: HashMap<&'a str, bool>,
}

impl<'a> Checker<'a> {
    fn var(&self, name: &str) -> Option<&'a VariableDef> {
        self.ctx.variables.iter().find(|v| v.name == name)
    }

    /// [`author_raw_fault`] of `def`, read one time for each variable.
    fn author_raw_fault(&mut self, def: &'a VariableDef) -> bool {
        *self.raw_fault.entry(def.name.as_str()).or_insert_with(|| author_raw_fault(def))
    }

    fn fault(&mut self, item: PromItem, code: ErrorCode, at: usize, message: impl FnOnce() -> String) {
        self.faults.offer_with(at, || (item, code, message()));
    }

    fn warn(&mut self, kind: PromWarning, at: usize, message: impl FnOnce() -> String) {
        self.warnings.offer_with(at, || (kind, message()));
    }

    fn walk(&mut self) {
        let (text, tokens) = (self.text, self.tokens);
        let variable = self.ctx.usage == SqlUse::Variable;
        for (i, t) in tokens.iter().enumerate() {
            match t.kind {
                k if k.is_error() => {
                    if let Some(kind) = error_kind(text, t) {
                        self.fault(PromItem::Pr1, ErrorCode::BadFormat, t.start, || kind.message().to_owned());
                    }
                }
                TokenKind::Macro => {
                    let Some(ph) = placeholder_of(text, t) else { continue };
                    if variable {
                        self.fault(PromItem::Pr5, ErrorCode::BadFormat, t.start, || {
                            "a macro is not permitted in the query of a variable (7.56)".to_owned()
                        });
                    } else if ph.format.is_some() {
                        self.fault(PromItem::Pr2, ErrorCode::BadFormat, t.start, || {
                            format!("${} takes no format", shown(ph.name))
                        });
                    } else if PromMacro::from_name(ph.name).is_none() {
                        self.fault(PromItem::Pr2, ErrorCode::BadFormat, t.start, || {
                            format!("${} is not a macro of Hune", shown(ph.name))
                        });
                    } else if tokens
                        .get(i + 1)
                        .is_some_and(|n| n.kind == TokenKind::Punct && text.as_bytes()[n.start] == b'(')
                    {
                        self.fault(PromItem::Pr2, ErrorCode::BadFormat, t.start, || {
                            format!("${} takes no argument", ph.name)
                        });
                    }
                }
                TokenKind::Placeholder => {
                    let Some(ph) = placeholder_of(text, t) else { continue };
                    let written = || shown(&text[t.start..t.end]).into_owned();
                    if variable {
                        self.fault(PromItem::Pr5, ErrorCode::BadFormat, t.start, || {
                            format!(
                                "{}: a placeholder is not permitted here in the query of a variable (7.56)",
                                written()
                            )
                        });
                    } else if self.adhoc.contains(&ph.name) {
                        self.fault(PromItem::Pr4, ErrorCode::NotPermitted, t.start, || {
                            format!("{} names an adhoc variable: a query cannot use it", written())
                        });
                    } else if self.var(ph.name).is_none() {
                        self.fault(PromItem::Pr2, ErrorCode::BadFormat, t.start, || {
                            format!("{} is not a variable of the document, and code has no $", written())
                        });
                    } else {
                        self.fault(PromItem::Pr3, ErrorCode::NotPermitted, t.start, || {
                            format!(
                                "{}: a placeholder is valid only inside the value of a label matcher (7.53)",
                                written()
                            )
                        });
                    }
                }
                TokenKind::String | TokenKind::RawString => self.string(i, t),
                TokenKind::Comment => self.comment(t),
                _ => {}
            }
        }
        self.double_brackets();
        if variable {
            self.form();
        }
    }

    fn string(&mut self, i: usize, t: &Token) {
        let text = self.text;
        let (lo, hi) = t.content_range().unwrap_or((t.start, t.start));
        let place = self.places[i].unwrap_or(StringPlace::Other);
        let raw = t.kind == TokenKind::RawString;
        let mut at = lo;
        while let Some(found) = next_in(text, at, hi) {
            at = found.end();
            match found {
                Found::BadBrace { start, fault, .. } => {
                    if let (BraceFault::UnknownFormat(_), StringPlace::Matcher(_)) = (&fault, place) {
                        let name: String =
                            text[start + 2..hi].bytes().take_while(|b| is_name_byte(*b)).map(char::from).collect();
                        if self.var(&name).is_some() {
                            self.fault(PromItem::Pr4, ErrorCode::NotPermitted, start, || {
                                format!("the format of ${{{}}} is not in the list of formats of 7.9", shown(&name))
                            });
                        }
                    }
                }
                Found::Placeholder(ph) => {
                    let written = || shown(&text[ph.start..ph.end]).into_owned();
                    if ph.name.starts_with("__") {
                        if MACRO_NAMES.contains(&ph.name) {
                            self.macro_warning(ph.start, ph.name);
                        }
                        continue;
                    }
                    if self.adhoc.contains(&ph.name) {
                        self.fault(PromItem::Pr4, ErrorCode::NotPermitted, ph.start, || {
                            format!("{} names an adhoc variable: a query cannot use it", written())
                        });
                        continue;
                    }
                    let Some(def) = self.var(ph.name) else {
                        if ph.name.bytes().all(|b| b.is_ascii_digit()) {
                            continue;
                        }
                        // The profile "alert" makes warning 1 a fault (23.4, A2).
                        if self.ctx.usage.refuses_unknown_variable() {
                            self.fault(PromItem::Pr3, ErrorCode::NotPermitted, ph.start, || {
                                format!(
                                    "{} is not a variable of the document; {}",
                                    written(),
                                    crate::sql::checks::ALERT_REFUSES
                                )
                            });
                        } else {
                            self.warn(PromWarning::UnknownVariable, ph.start, || {
                                format!("{} is not a variable of the document", written())
                            });
                        }
                        continue;
                    };
                    let (list, raw_fault) = (def.may_be_list(), raw && self.author_raw_fault(def));
                    match place {
                        StringPlace::Other => {
                            self.fault(PromItem::Pr3, ErrorCode::NotPermitted, ph.start, || {
                                format!(
                                    "{}: a placeholder is valid only inside the value of a label matcher (7.53)",
                                    written()
                                )
                            });
                        }
                        StringPlace::Matcher(op) => {
                            if let Some(reason) = format_refusal(op, ph.format, list) {
                                self.fault(PromItem::Pr4, ErrorCode::NotPermitted, ph.start, || {
                                    format!("{}: {reason}", written())
                                });
                            } else if raw_fault {
                                self.fault(PromItem::Pr6, ErrorCode::BadFormat, ph.start, || {
                                    format!(
                                        "{}: the author text of the variable holds a backslash or a backtick, and a raw string cannot hold it",
                                        written()
                                    )
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    fn macro_warning(&mut self, at: usize, name: &str) {
        self.warn(PromWarning::MacroInText, at, || {
            format!("${name} stays text inside a string or a comment: only code expands a macro")
        });
    }

    fn comment(&mut self, t: &Token) {
        let (text, hi) = (self.text, t.end);
        let mut at = t.start;
        while let Some(found) = next_in(text, at, hi) {
            at = found.end();
            if let Found::Placeholder(ph) = found
                && MACRO_NAMES.contains(&ph.name)
            {
                self.macro_warning(ph.start, ph.name);
            }
        }
    }

    /// Warning 2: `[[name]]` with the name of a variable of the document, outside a comment.
    fn double_brackets(&mut self) {
        let (text, tokens) = (self.text, self.tokens);
        let mut at = 0;
        while let Some((p, name)) = next_double_bracket(text, at, text.len()) {
            at = p + 2;
            let idx = tokens.partition_point(|t| t.end <= p);
            if tokens.get(idx).is_some_and(|t| t.kind == TokenKind::Comment) {
                continue;
            }
            if self.var(name).is_some() {
                self.warn(PromWarning::DoubleBracket, p, || {
                    format!("[[{name}]] is not a placeholder: write ${{{name}}}")
                });
            }
        }
    }

    /// Item PR5: the query of a variable has one of the forms of 7.56.
    fn form(&mut self) {
        let (text, tokens) = (self.text, self.tokens);
        if let Err(f) = parse_form(text, tokens) {
            let at = f.token.map_or(text.len(), |i| tokens[i].start);
            // A macro, a placeholder or a lexer error is already an item at its place.
            let reported = f.token.is_some_and(|i| {
                matches!(tokens[i].kind, TokenKind::Macro | TokenKind::Placeholder) || tokens[i].kind.is_error()
            });
            if !reported {
                self.fault(PromItem::Pr5, ErrorCode::BadFormat, at, || f.message.to_owned());
            }
        }
    }
}

/// Runs the items PR1 to PR6 and the warnings 1 to 3 of 7.59 on the SQL lines.
pub fn save_checks<S: AsRef<str>>(lines: &[S], ctx: &SaveContext<'_>) -> PromSaveResult {
    save_checks_adhoc(lines, ctx, &[])
}

/// Runs [`save_checks`] with the names of the `adhoc` variables of the document: a placeholder of one of them is an
/// item PR4.
pub fn save_checks_adhoc<S: AsRef<str>>(lines: &[S], ctx: &SaveContext<'_>, adhoc: &[&str]) -> PromSaveResult {
    check_bounded(&join_lines(lines), ctx, adhoc, MAX_ERRORS - 1, MAX_WARNINGS - 1)
}

/// Runs [`save_checks`] and puts the items into the lists of `report` (6.13, 7.59). `sql_pointer` is the pointer of
/// the member `sql`, for example `/sections/0/panels/2/data/query/sql`.
///
/// The check keeps only the items that the lists can take: the items of the lowest positions in the text. When the
/// text has more items than the room of a list, the list stops with its last item.
pub fn save_checks_into<S: AsRef<str>>(lines: &[S], ctx: &SaveContext<'_>, sql_pointer: &str, report: &mut SaveReport) {
    save_checks_into_adhoc(lines, ctx, &[], sql_pointer, report);
}

/// Runs [`save_checks_into`] with the names of the `adhoc` variables of the document.
pub fn save_checks_into_adhoc<S: AsRef<str>>(
    lines: &[S],
    ctx: &SaveContext<'_>,
    adhoc: &[&str],
    sql_pointer: &str,
    report: &mut SaveReport,
) {
    let result = check_bounded(&join_lines(lines), ctx, adhoc, report.error_room(), report.warning_room());
    for (_, f) in &result.faults {
        report.push_error(f.to_validation_error(sql_pointer));
    }
    if result.more_faults {
        report.stop_errors();
    }
    for w in &result.warnings {
        let (pointer, message) = w.to_pointer_message(sql_pointer);
        report.push_warning(Warning { pointer, message });
    }
    if result.more_warnings {
        report.stop_warnings();
    }
}

fn check_bounded(
    text: &str,
    ctx: &SaveContext<'_>,
    adhoc: &[&str],
    fault_room: usize,
    warning_room: usize,
) -> PromSaveResult {
    let tokens = lex_all(text);
    let places = string_places(text, &tokens);
    let mut c = Checker {
        text,
        tokens: &tokens,
        places,
        ctx,
        adhoc,
        faults: Lowest::new(fault_room),
        warnings: Lowest::new(warning_room),
        raw_fault: HashMap::new(),
    };
    c.walk();
    let (more_faults, more_warnings) = (c.faults.more, c.warnings.more);
    let (faults, warnings) = (c.faults.into_sorted(), c.warnings.into_sorted());
    let mut cursor = PositionCursor::new(text);
    let faults = faults
        .into_iter()
        .map(|k| {
            let p = cursor.at(k.offset);
            let (item, code, message) = k.item;
            (item, SaveFault { code, line_index: p.line as usize - 1, column: p.column as usize, message })
        })
        .collect();
    let mut cursor = PositionCursor::new(text);
    let warnings = warnings
        .into_iter()
        .map(|k| {
            let p = cursor.at(k.offset);
            let (kind, message) = k.item;
            PromSaveWarning { kind, line_index: p.line as usize - 1, column: p.column as usize, message }
        })
        .collect();
    PromSaveResult { faults, warnings, more_faults, more_warnings }
}
