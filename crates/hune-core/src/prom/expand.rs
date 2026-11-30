// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expansion of a PromQL text and the property PP (7.51 to 7.56). Pure: no I/O, no clock.
//!
//! [`prepare`] reads the text with the lexer one time (T0). It checks the text. It copies each token to the output,
//! and it replaces each macro of code and each placeholder of a matcher value. It never reads an inserted text
//! again. Then it reads the output with the lexer (T1) and checks that T1 has the shape of T0 (PP1 to PP4): each
//! inserted value stays inside the string that holds it.

use std::collections::HashMap;
use std::fmt;

use crate::prom::form::{Form, parse_form};
use crate::prom::lexer::{
    MatcherOp, StringPlace, Token, TokenKind, first_error, lex_all, placeholder_of, string_places,
};
use crate::prom::macros::{MacroValues, PromMacro};
use crate::prom::matcher::{RAW_STRING_REASON, matcher_refusal, matcher_text, push_escaped, selection_refuses_raw};
use crate::prom::plan::{InstantPlan, LabelValuesPlan, LabelsPlan, PromPlan, RangePlan};
use crate::report::shown;
use crate::sql::placeholders::{BraceFault, Format, Found, is_name_byte, next as next_in};
use crate::sql::values::{Resolved, ResolvedValues, ValueRefused};
use crate::sql::{Position, Stage, TimeRange, interval_ms, join_lines};

/// What the text is: the query of a panel (with its type), of a `query` variable, or of an annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromUse {
    /// A panel query or an extra query, or the preview of a panel (7.51). `instant` is the member of 4.15.
    Panel {
        /// The member `instant` of the query.
        instant: bool,
        /// `max_data_points` of the request (7.4), 1 to 10,000.
        max_data_points: u32,
        /// The panel member `min_interval` in milliseconds, or `None` when it is `null` (7.51: then `L` is the
        /// key `scrape_interval`).
        min_interval_ms: Option<u64>,
    },
    /// The query of a `query` variable (7.56).
    Variable,
    /// The query of an annotation (7.58).
    Annotation,
}

/// The input of [`prepare`].
#[derive(Debug, Clone)]
pub struct PromExpandRequest<'a> {
    /// The variables of the document and the checked values of the request (7.7).
    pub values: &'a ResolvedValues,
    /// The checked time range (7.3).
    pub range: TimeRange,
    /// The use of the text.
    pub usage: PromUse,
    /// The key `scrape_interval` of the source, in milliseconds (7.51, 7.54).
    pub scrape_interval_ms: u64,
    /// The key `max_query_size` of the source (7.55, step 6).
    pub max_query_size: u64,
}

/// The error `422 sql_invalid` of the language (7.52 to 7.56).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromInvalid {
    /// The English message. It holds no value of a variable.
    pub message: String,
    /// In the stored text, or in the final text.
    pub stage: Stage,
    /// The index of the SQL line, from 1. The member `line` of the API error.
    pub line: Option<u32>,
    /// The column in the line, in characters, from 1.
    pub column: Option<u32>,
}

impl fmt::Display for PromInvalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// The error of [`prepare`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromExpandError {
    /// `422 sql_invalid`.
    Invalid(PromInvalid),
    /// `400 bad_request`: the text names a variable of the document, and the request has no member for it.
    MissingVariable(String),
    /// `422 variable_value_refused`.
    ValueRefused(ValueRefused),
    /// `422 sql_too_large`: the final text is above the key `max_query_size` (7.55, step 6), or the escaped
    /// selector of a `label_values` request is above `MAX_PROM_URL_QUERY_BYTES` (8d.5).
    TooLarge {
        /// The size in bytes.
        size: u64,
        /// The limit in bytes.
        limit: u64,
    },
}

impl PromExpandError {
    /// Gives the API error code of 6.8.
    pub fn api_code(&self) -> &'static str {
        match self {
            PromExpandError::Invalid(_) => "sql_invalid",
            PromExpandError::MissingVariable(_) => "bad_request",
            PromExpandError::ValueRefused(_) => "variable_value_refused",
            PromExpandError::TooLarge { .. } => "sql_too_large",
        }
    }
}

impl fmt::Display for PromExpandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PromExpandError::Invalid(e) => e.fmt(f),
            PromExpandError::MissingVariable(n) => write!(f, "the request has no value for the variable {n}"),
            PromExpandError::ValueRefused(r) => r.fmt(f),
            PromExpandError::TooLarge { size, limit } => {
                write!(f, "the final query has {size} bytes; the limit is {limit}")
            }
        }
    }
}

impl std::error::Error for PromExpandError {}

/// The bytes of the value of `match[]` of a `label_values` request at most, after the percent escapes of 8d.5.
pub const MAX_PROM_URL_QUERY_BYTES: usize = 16_384;

/// The reason of `variable_value_refused` when a value breaks PP (7.55).
const PP_REASON: &str = "The value changes the structure of the query.";

/// A document fault of the stored text, with its place.
fn stored(text: &str, offset: usize, message: impl Into<String>) -> PromExpandError {
    let p = Position::at(text, offset);
    PromExpandError::Invalid(PromInvalid {
        message: message.into(),
        stage: Stage::Stored,
        line: Some(p.line),
        column: Some(p.column),
    })
}

fn refused(variable: &str, reason: &str) -> PromExpandError {
    PromExpandError::ValueRefused(ValueRefused { variable: variable.to_owned(), reason: reason.to_owned() })
}

/// What T1 must show for a token of T0 (PP2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The same text as the token of T0.
    Same,
    /// A macro: a number token, with the text of the macro.
    Macro,
    /// A string with a placeholder: the same kind and the same quote marks, and a free content.
    Str,
}

/// One inserted text (7.55, step 5): the token of T0, and the byte range in the output.
#[derive(Debug, Clone)]
struct Insert {
    token: usize,
    start: usize,
    end: usize,
    variable: String,
    free: bool,
}

/// The output of the copy: the text, the output range of each token of T0, and the inserted texts.
#[derive(Debug, Default)]
struct Output {
    text: String,
    spans: Vec<(usize, usize)>,
    expect: Vec<Expect>,
    inserts: Vec<Insert>,
}

/// The key of an inserted text: the variable, the format, the operator of the matcher and the quote mark of the
/// string. One key always gives the same text.
type PieceKey<'a> = (&'a str, Option<Format>, MatcherOp, char);

/// The inserted texts of the copy, made one time for each key: the escaped text and its free flag.
type Pieces<'a> = HashMap<PieceKey<'a>, (String, bool)>;

/// The inputs of the copy.
struct Job<'a> {
    text: &'a str,
    tokens: &'a [Token],
    places: &'a [Option<StringPlace>],
    req: &'a PromExpandRequest<'a>,
    macros: Option<MacroValues>,
}

impl Job<'_> {
    fn push(&self, out: &mut String, s: &str) -> Result<(), PromExpandError> {
        let size = out.len().saturating_add(s.len());
        if size as u64 > self.req.max_query_size {
            return Err(PromExpandError::TooLarge { size: size as u64, limit: self.req.max_query_size });
        }
        out.push_str(s);
        Ok(())
    }

    fn resolved(&self, name: &str) -> Result<&Resolved, PromExpandError> {
        self.req.values.get(name).ok_or_else(|| PromExpandError::MissingVariable(name.to_owned()))
    }
}

/// The checks of 7.59 that apply to one text (7.55, step 3), on T0. They give the first fault in the order of the
/// text. A variable of the document that the request does not give is not a fault here: the copy gives
/// `400 bad_request`.
fn check_stored(job: &Job<'_>, usage: PromUse) -> Result<(), PromExpandError> {
    let (text, tokens) = (job.text, job.tokens);
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            TokenKind::Macro => {
                let Some(ph) = placeholder_of(text, t) else { continue };
                if usage == PromUse::Variable {
                    return Err(stored(text, t.start, "a macro is not permitted in the query of a variable"));
                }
                if ph.format.is_some() {
                    return Err(stored(text, t.start, format!("${} takes no format", ph.name)));
                }
                if PromMacro::from_name(ph.name).is_none() {
                    return Err(stored(text, t.start, format!("${} is not a macro of Hune", shown(ph.name))));
                }
                let next = tokens.get(i + 1);
                if next.is_some_and(|n| n.kind == TokenKind::Punct && text.as_bytes()[n.start] == b'(') {
                    return Err(stored(text, t.start, format!("${} takes no argument", ph.name)));
                }
            }
            TokenKind::Placeholder => {
                let Some(ph) = placeholder_of(text, t) else { continue };
                if usage == PromUse::Variable {
                    return Err(stored(
                        text,
                        t.start,
                        "a placeholder is not permitted here in the query of a variable",
                    ));
                }
                let msg = if job.req.values.is_declared(ph.name) {
                    "a placeholder is valid only inside the value of a label matcher"
                } else {
                    "a name that is not a variable of the document is not valid in code"
                };
                return Err(stored(text, t.start, format!("{}: {msg}", shown(&text[t.start..t.end]))));
            }
            TokenKind::String | TokenKind::RawString => check_string(job, i, t)?,
            _ => {}
        }
    }
    Ok(())
}

fn check_string(job: &Job<'_>, i: usize, t: &Token) -> Result<(), PromExpandError> {
    let text = job.text;
    let (lo, hi) = t.content_range().unwrap_or((t.start, t.start));
    let place = job.places[i].unwrap_or(StringPlace::Other);
    let mut at = lo;
    while let Some(found) = next_in(text, at, hi) {
        at = found.end();
        match found {
            Found::BadBrace { start, fault, .. } => {
                // A format that 7.9 does not list, on a variable of the document, in a matcher value (item PR4).
                if let (BraceFault::UnknownFormat(_), StringPlace::Matcher(_)) = (fault, place) {
                    let name: String =
                        text[start + 2..hi].bytes().take_while(|b| is_name_byte(*b)).map(char::from).collect();
                    if job.req.values.is_declared(&name) {
                        return Err(stored(text, start, "the format of the placeholder is not in the list of formats"));
                    }
                }
            }
            Found::Placeholder(ph) => {
                if ph.name.starts_with("__") || !job.req.values.is_declared(ph.name) {
                    continue;
                }
                match place {
                    StringPlace::Other => {
                        return Err(stored(
                            text,
                            ph.start,
                            format!(
                                "{}: a placeholder is valid only inside the value of a label matcher",
                                shown(&text[ph.start..ph.end])
                            ),
                        ));
                    }
                    StringPlace::Matcher(op) => {
                        // The check reads the format and the selection only: it never builds the text of a list.
                        if let Some(r) = job.req.values.get(ph.name)
                            && let Some(reason) = matcher_refusal(op, r, ph.format)
                        {
                            return Err(stored(text, ph.start, reason));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Copies the tokens of T0 to the output (7.55, step 4).
fn copy(job: &Job<'_>) -> Result<Output, PromExpandError> {
    let mut o = Output::default();
    let mut pieces = Pieces::new();
    for (i, t) in job.tokens.iter().enumerate() {
        let start = o.text.len();
        let mut expect = Expect::Same;
        match t.kind {
            TokenKind::Macro => {
                let m = placeholder_of(job.text, t).and_then(|p| PromMacro::from_name(p.name));
                let (Some(m), Some(values)) = (m, job.macros) else {
                    return Err(stored(job.text, t.start, "a macro is not valid here"));
                };
                job.push(&mut o.text, &m.text(&values))?;
                expect = Expect::Macro;
            }
            TokenKind::String | TokenKind::RawString => {
                if let Some(StringPlace::Matcher(op)) = job.places[i] {
                    if string_has_insert(job, t, &mut o, &mut pieces, i, op)? {
                        expect = Expect::Str;
                    }
                } else {
                    job.push(&mut o.text, t.text(job.text))?;
                }
            }
            _ => job.push(&mut o.text, t.text(job.text))?,
        }
        o.spans.push((start, o.text.len()));
        o.expect.push(expect);
    }
    Ok(o)
}

/// Copies one matcher value and expands its placeholders. It tells if an inserted text is in the value. The text of
/// a key of `pieces` is made one time, and each later placeholder with the same key copies it.
fn string_has_insert<'a>(
    job: &Job<'a>,
    t: &Token,
    o: &mut Output,
    pieces: &mut Pieces<'a>,
    i: usize,
    op: MatcherOp,
) -> Result<bool, PromExpandError> {
    let text = job.text;
    let raw = t.kind == TokenKind::RawString;
    let quote = text[t.start..].chars().next().unwrap_or('"');
    let (lo, hi) = t.content_range().unwrap_or((t.start, t.start));
    job.push(&mut o.text, &text[t.start..lo])?;
    let mut inserted = false;
    let mut at = lo;
    while let Some(found) = next_in(text, at, hi) {
        job.push(&mut o.text, &text[at..found.start()])?;
        at = found.end();
        let ph = match found {
            Found::BadBrace { start, end, .. } => {
                job.push(&mut o.text, &text[start..end])?;
                continue;
            }
            Found::Placeholder(ph) => ph,
        };
        if ph.name.starts_with("__") || !job.req.values.is_declared(ph.name) {
            job.push(&mut o.text, &text[ph.start..ph.end])?;
            continue;
        }
        let key: PieceKey<'a> = (ph.name, ph.format, op, quote);
        let (piece, free) = match pieces.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let r = job.resolved(ph.name)?;
                let (plain, free) = matcher_text(op, ph.name, r, ph.format).map_err(|m| stored(text, ph.start, m))?;
                let mut piece = String::with_capacity(plain.len());
                if raw {
                    // A value with a backslash or a backtick, or a text of the format with a backtick (7.53).
                    if selection_refuses_raw(r) || plain.contains('`') {
                        return Err(refused(ph.name, RAW_STRING_REASON));
                    }
                    piece.push_str(&plain);
                } else {
                    push_escaped(&mut piece, &plain, quote);
                }
                e.insert((piece, free))
            }
        };
        let start = o.text.len();
        job.push(&mut o.text, piece)?;
        o.inserts.push(Insert { token: i, start, end: o.text.len(), variable: ph.name.to_owned(), free: *free });
        inserted = true;
    }
    job.push(&mut o.text, &text[at..t.end])?;
    Ok(inserted)
}

/// Why T1 breaks the property PP: the index of the first token that fails, and the first free value in it.
#[derive(Debug, PartialEq, Eq)]
struct PpBreak {
    token: usize,
    variable: Option<String>,
}

/// Checks that T1 has the shape of T0 (7.55, PP1 to PP4). The offsets of the output are known, so T1 must show
/// each token at its place.
fn property_pp(text: &str, t0: &[Token], o: &Output, t1: &[Token]) -> Result<(), PpBreak> {
    let out = o.text.as_bytes();
    let mut failing = None;
    for (i, a) in t0.iter().enumerate() {
        let (s, e) = o.spans[i];
        let ok = t1.get(i).is_some_and(|b| {
            let kind = if a.kind == TokenKind::Macro { TokenKind::Number } else { a.kind };
            b.kind == kind
                && (b.start, b.end) == (s, e)
                && match o.expect[i] {
                    Expect::Same => out[s..e] == text.as_bytes()[a.start..a.end],
                    Expect::Macro => true,
                    // PP4: the same quote mark at both ends.
                    Expect::Str => out[s] == text.as_bytes()[a.start] && out[e - 1] == text.as_bytes()[a.end - 1],
                }
        });
        if !ok {
            failing = Some(i);
            break;
        }
    }
    if failing.is_none() && t1.len() != t0.len() {
        failing = Some(t0.len());
    }
    // PP3: each inserted text is inside the content of the string of its token.
    for ins in &o.inserts {
        let inside = t1.get(ins.token).is_some_and(|b| {
            b.kind.is_closed_string() && b.kind == t0[ins.token].kind && ins.start > b.start && ins.end < b.end
        });
        if !inside {
            failing = Some(failing.map_or(ins.token, |f| f.min(ins.token)));
        }
    }
    let Some(token) = failing else { return Ok(()) };
    let variable = t1.get(token).and_then(|b| {
        o.inserts
            .iter()
            .find(|ins| ins.free && ins.end > ins.start && ins.start < b.end && ins.end > b.start)
            .map(|ins| ins.variable.clone())
    });
    Err(PpBreak { token, variable })
}

fn pp_error(text: &str, t0: &[Token], b: PpBreak) -> PromExpandError {
    match b.variable {
        Some(v) => refused(&v, PP_REASON),
        None => {
            let at = t0.get(b.token).map_or(text.len(), |t| t.start);
            stored(text, at, "the expansion changes the structure of the query")
        }
    }
}

/// The interval `I` of 7.51 or 7.58 in milliseconds.
fn interval(req: &PromExpandRequest<'_>) -> Result<Option<u64>, PromExpandError> {
    let len = u64::try_from(req.range.length_ms()).unwrap_or(1).max(1);
    let g = len.div_ceil(11_000);
    match req.usage {
        PromUse::Panel { max_data_points, min_interval_ms, .. } => {
            let l = min_interval_ms.unwrap_or(req.scrape_interval_ms);
            let i0 = interval_ms(&req.range, max_data_points, l).map_err(|e| {
                PromExpandError::Invalid(PromInvalid {
                    message: e.to_string(),
                    stage: Stage::Expanded,
                    line: None,
                    column: None,
                })
            })?;
            Ok(Some(i0.max(g)))
        }
        PromUse::Annotation => Ok(Some(60_000u64.max(req.scrape_interval_ms).max(g))),
        PromUse::Variable => Ok(None),
    }
}

/// The bytes of a selector after the percent escapes of 8d.5: each byte outside `A-Za-z0-9-._~` is `%XX`.
pub fn escaped_len(s: &str) -> usize {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') { 1 } else { 3 }).sum()
}

/// Runs the steps of 7.55 (or 7.56 for a variable, 7.58 for an annotation) on the SQL lines and gives the plan.
///
/// # Errors
///
/// See [`PromExpandError`].
pub fn prepare<S: AsRef<str>>(lines: &[S], req: &PromExpandRequest<'_>) -> Result<PromPlan, PromExpandError> {
    let text = join_lines(lines);
    // Steps 1 and 2: the lexer.
    let t0 = lex_all(&text);
    if let Some(e) = first_error(&text, &t0) {
        return Err(stored(&text, e.offset, e.kind.message()));
    }
    let places = string_places(&text, &t0);
    let step = interval(req)?;
    let macros = step.map(|i| MacroValues {
        interval_ms: i,
        scrape_ms: req.scrape_interval_ms,
        range_ms: u64::try_from(req.range.length_ms()).unwrap_or(0),
    });
    let job = Job { text: &text, tokens: &t0, places: &places, req, macros };
    // Step 3: the checks of one text.
    check_stored(&job, req.usage)?;
    let form = if req.usage == PromUse::Variable {
        Some(parse_form(&text, &t0).map_err(|f| {
            let at = f.token.map_or(text.len(), |i| t0[i].start);
            stored(&text, at, f.message)
        })?)
    } else {
        None
    };
    // Steps 4 to 6: the copy, the record of the inserted texts and the size.
    let o = copy(&job)?;
    // Step 7: the lexer on the output.
    let t1 = lex_all(&o.text);
    if let Some(bad) = t1.iter().find(|t| t.kind.is_error()) {
        let free = o.inserts.iter().find(|ins| ins.free && ins.end > ins.start && ins.end >= bad.start);
        return Err(match free {
            Some(ins) => refused(&ins.variable, PP_REASON),
            None => PromExpandError::Invalid(PromInvalid {
                message: "the expansion gives a text that PromQL cannot read".to_owned(),
                stage: Stage::Expanded,
                line: None,
                column: None,
            }),
        });
    }
    // Step 8: the property PP.
    property_pp(&text, &t0, &o, &t1).map_err(|b| pp_error(&text, &t0, b))?;
    let (from, to) = (req.range.from_ms(), req.range.to_ms());
    match (req.usage, form) {
        (PromUse::Variable, Some(Form::LabelNames)) => {
            Ok(PromPlan::LabelNames(LabelsPlan { start_ms: from, end_ms: to }))
        }
        (PromUse::Variable, Some(Form::LabelValues { label, selector })) => {
            let selector = selector.map(|(a, b)| o.text[o.spans[a].0..o.spans[b].1].to_owned());
            if let Some(s) = &selector {
                let size = escaped_len(s);
                if size > MAX_PROM_URL_QUERY_BYTES {
                    return Err(PromExpandError::TooLarge {
                        size: size as u64,
                        limit: MAX_PROM_URL_QUERY_BYTES as u64,
                    });
                }
            }
            let label = t0[label].text(&text).to_owned();
            Ok(PromPlan::LabelValues(LabelValuesPlan { label, selector, start_ms: from, end_ms: to }))
        }
        (PromUse::Variable, None) => Err(stored(&text, 0, "the query of a variable has no form")),
        (usage, _) => {
            let i = step.unwrap_or(1).max(1);
            let query = o.text;
            let instant = matches!(usage, PromUse::Panel { instant: true, .. });
            if instant {
                Ok(PromPlan::Instant(InstantPlan { query, time_ms: to, interval_ms: i }))
            } else {
                let si = i64::try_from(i).unwrap_or(i64::MAX);
                Ok(PromPlan::Range(RangePlan {
                    query,
                    start_ms: from.div_euclid(si) * si,
                    end_ms: to.div_euclid(si) * si,
                    step_ms: i,
                    marks: usage == PromUse::Annotation,
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds an output by hand, to test PP against a text that the real expansion never makes.
    fn manual(text: &str, out: &str, spans: &[(usize, usize)], expect: &[Expect], inserts: Vec<Insert>) -> PpBreak {
        let t0 = lex_all(text);
        let t1 = lex_all(out);
        let o = Output { text: out.to_owned(), spans: spans.to_vec(), expect: expect.to_vec(), inserts };
        property_pp(text, &t0, &o, &t1).unwrap_err()
    }

    #[test]
    fn an_unescaped_value_breaks_pp_and_names_the_variable() {
        // `up{job="$job"}` with the free value `a"} or vector(1) #` and no escape.
        let text = r#"up{job="$job"}"#;
        let value = r#"a"} or vector(1) #"#;
        let out = format!("up{{job=\"{value}\"}}");
        let spans = [(0, 2), (2, 3), (3, 6), (6, 7), (7, 7 + 2 + value.len()), (7 + 2 + value.len(), out.len())];
        let ins = Insert { token: 4, start: 8, end: 8 + value.len(), variable: "job".into(), free: true };
        let e = manual(
            text,
            &out,
            &spans,
            &[Expect::Same, Expect::Same, Expect::Same, Expect::Same, Expect::Str, Expect::Same],
            vec![ins],
        );
        assert_eq!(e.variable.as_deref(), Some("job"));
        assert!(matches!(pp_error(text, &lex_all(text), e), PromExpandError::ValueRefused(_)));
    }

    #[test]
    fn a_macro_that_joins_a_number_breaks_pp_with_no_free_value() {
        let text = "5$__interval";
        let t0 = lex_all(text);
        let o = Output {
            text: "520s".to_owned(),
            spans: vec![(0, 1), (1, 4)],
            expect: vec![Expect::Same, Expect::Macro],
            inserts: Vec::new(),
        };
        let b = property_pp(text, &t0, &o, &lex_all("520s")).unwrap_err();
        assert_eq!(b, PpBreak { token: 0, variable: None });
        assert!(matches!(pp_error(text, &t0, b), PromExpandError::Invalid(_)));
    }

    #[test]
    fn the_escaped_length_counts_percent_escapes() {
        assert_eq!(escaped_len("up"), 2);
        assert_eq!(escaped_len("a{b=\"c\"}"), 1 + 3 + 1 + 3 + 3 + 1 + 3 + 3);
        assert_eq!(escaped_len("é"), 6);
        assert_eq!(escaped_len("-._~"), 4);
    }
}
