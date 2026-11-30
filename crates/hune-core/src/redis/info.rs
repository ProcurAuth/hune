// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reader of the reply of INFO and the frame of a query `info` (7.84).
//!
//! The reply is one bulk string of lines that end with CR LF. The reader skips an empty line and a line that
//! starts with `#`. It splits each other line at the first `:`. A line with no `:`, a name that two lines
//! share, and a value of a sub-field of another form are faults of the server ([`BuildFault::BadReply`]).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::frame::{Frame, FrameStats};
use crate::redis::frame::{
    BuildFault, Cell, FrameCaps, Rows, Ty, finish_rows, info_ty, name_in_message, number_cell, time_s_cell,
};
use crate::redis::plan::{InfoField, InfoPlan, InfoSection};

/// One field of the reply: its name and its value, as the server gives them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoEntry<'a> {
    /// The name. A sub-field has the name `<name>.<k>`.
    pub name: String,
    /// The bytes of the value.
    pub value: &'a [u8],
}

fn bad(message: &str) -> BuildFault {
    BuildFault::bad_reply(message.to_owned())
}

/// True when the value of the line holds sub-fields (7.84, rule 3).
fn has_subfields(section: InfoSection, name: &str) -> bool {
    match section {
        InfoSection::Keyspace | InfoSection::Commandstats | InfoSection::Errorstats => true,
        InfoSection::Replication => {
            name.strip_prefix("slave").is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        }
        _ => false,
    }
}

/// Reads the reply of `INFO <section>` into its fields, in the order of the reply.
///
/// # Errors
///
/// [`BuildFault::BadReply`] for a reply that does not end with CR LF, a line with a bare CR or LF, a line with
/// no `:`, a name that is not valid UTF-8 or empty, a name that two lines or two sub-fields share, and a value
/// of sub-fields of another form.
pub fn parse_info(section: InfoSection, reply: &[u8]) -> Result<Vec<InfoEntry<'_>>, BuildFault> {
    let mut out: Vec<InfoEntry<'_>> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut rest = reply;
    while !rest.is_empty() {
        let Some(lf) = rest.iter().position(|&c| c == b'\n') else {
            return Err(bad("the reply of INFO does not end with CR LF"));
        };
        if lf == 0 || rest[lf - 1] != b'\r' {
            return Err(bad("a line of the reply of INFO does not end with CR LF"));
        }
        let line = &rest[..lf - 1];
        rest = &rest[lf + 1..];
        if line.contains(&b'\r') {
            return Err(bad("a line of the reply of INFO holds a bare CR"));
        }
        if line.is_empty() || line[0] == b'#' {
            continue;
        }
        let Some(colon) = line.iter().position(|&c| c == b':') else {
            return Err(bad("a line of the reply of INFO has no colon"));
        };
        let Ok(name) = std::str::from_utf8(&line[..colon]) else {
            return Err(bad("a name of the reply of INFO is not valid UTF-8"));
        };
        if name.is_empty() {
            return Err(bad("a name of the reply of INFO is empty"));
        }
        let value = &line[colon + 1..];
        if has_subfields(section, name) {
            for item in value.split(|&c| c == b',') {
                let Some(eq) = item.iter().position(|&c| c == b'=') else {
                    return Err(bad("a sub-field of the reply of INFO has no equal sign"));
                };
                let k = &item[..eq];
                if k.is_empty() || !k.iter().all(|c| c.is_ascii_lowercase() || *c == b'_') {
                    return Err(bad("the name of a sub-field of the reply of INFO is not valid"));
                }
                let full = format!("{name}.{}", String::from_utf8_lossy(k));
                if !seen.insert(full.clone()) {
                    return Err(bad("the reply of INFO holds a name two times"));
                }
                out.push(InfoEntry { name: full, value: &item[eq + 1..] });
            }
        } else {
            if !seen.insert(name.to_owned()) {
                return Err(bad("the reply of INFO holds a name two times"));
            }
            out.push(InfoEntry { name: name.to_owned(), value });
        }
    }
    Ok(out)
}

/// The frame of a query `info` (7.84) from the reply of `INFO <section>`.
///
/// Without `fields`, the frame has one row for each field of the reply, in the order of the reply, with the
/// columns `name`, `value` (the number rule, or `null`) and `text` (the value as the server gives it). With
/// `fields`, the frame has one row and one column for each field object, in the order of `fields`. A field
/// that the reply does not hold gives `null`.
///
/// # Errors
///
/// [`BuildFault::BadReply`] for a reply that [`parse_info`] refuses, and for a value that is not valid UTF-8
/// where the frame shows its text. [`BuildFault::FieldType`] for a value that does not fit its type: the
/// message names the field and the section, and it holds no value. A cap of the rows or of the bytes gives
/// its fault.
pub fn info_frame(
    plan: &InfoPlan,
    reply: &[u8],
    caps: FrameCaps,
    query_id: String,
    stats: FrameStats,
) -> Result<Frame, BuildFault> {
    let entries = parse_info(plan.section, reply)?;
    let mut rows = Rows::new(caps);
    match &plan.fields {
        None => {
            for e in &entries {
                let Ok(text) = std::str::from_utf8(e.value) else {
                    return Err(bad("a value of the reply of INFO is not valid UTF-8"));
                };
                let number = number_cell(e.value);
                rows.push(&[
                    Cell::Text(&e.name),
                    number.as_deref().map_or(Cell::Null, |n| Cell::Plain(Cow::Borrowed(n))),
                    Cell::Text(text),
                ])?;
            }
            finish_rows(
                rows,
                ["name", "value", "text"].iter().map(|s| (*s).to_owned()).collect(),
                &[Ty::Text, Ty::Number, Ty::Text],
                query_id,
                stats,
            )
        }
        Some(fields) => {
            let by_name: HashMap<&str, &[u8]> = entries.iter().map(|e| (e.name.as_str(), e.value)).collect();
            let mut texts: Vec<Option<String>> = Vec::with_capacity(fields.len());
            let mut types = Vec::with_capacity(fields.len());
            for f in fields {
                types.push(info_ty(f.field_type).0);
                texts.push(match by_name.get(f.field.as_str()) {
                    None => None,
                    Some(v) => Some(field_text(plan.section, f, v)?),
                });
            }
            let cells: Vec<Cell<'_>> =
                texts.iter().map(|t| t.as_deref().map_or(Cell::Null, |t| Cell::Plain(Cow::Borrowed(t)))).collect();
            // A text field is a JSON string: the cell escapes it.
            let cells: Vec<Cell<'_>> = fields
                .iter()
                .zip(texts.iter())
                .zip(cells)
                .map(|((f, t), c)| match (f.field_type, t) {
                    (crate::redis::plan::InfoFieldType::Text, Some(t)) => Cell::Text(t),
                    _ => c,
                })
                .collect();
            rows.push(&cells)?;
            finish_rows(rows, fields.iter().map(|f| f.field.clone()).collect(), &types, query_id, stats)
        }
    }
}

/// The text of the cell of a field: the number, the time, or the text itself.
fn field_text(section: InfoSection, f: &InfoField, value: &[u8]) -> Result<String, BuildFault> {
    use crate::redis::plan::InfoFieldType;
    let (_, type_name) = info_ty(f.field_type);
    let fail = || BuildFault::FieldType {
        message: format!(
            "The field {} of the section {} does not fit its type {type_name} in the query info.",
            name_in_message(&f.field),
            section.as_str()
        ),
    };
    match f.field_type {
        InfoFieldType::Number => number_cell(value).ok_or_else(fail),
        InfoFieldType::TimeS => time_s_cell(value).ok_or_else(fail),
        InfoFieldType::Text => std::str::from_utf8(value).map(str::to_owned).map_err(|_| fail()),
    }
}
