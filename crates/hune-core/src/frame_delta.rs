// SPDX-License-Identifier: MIT OR Apache-2.0
//! The delta codec of a column of a frame (7.16a).
//!
//! A column of the kind `time`, `number` or `number_text` can go as its first value and then the change from the
//! previous value. All the arithmetic is exact decimal arithmetic on the digits of the values, so the codec loses
//! nothing. The encoder runs the decoder on its own output and keeps the plain column when the result differs.

use crate::frame::{Column, FrameValue, Kind};

/// The least number of values that a column needs to go through the codec. A shorter column gains nothing.
pub const MIN_VALUES: usize = 4;

/// The most digits of a value that the codec reads. The arithmetic uses `i128`.
const MAX_DIGITS: usize = 36;

/// A decimal: `m` divided by `10^s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dec {
    m: i128,
    s: u32,
}

fn pow10(n: u32) -> Option<i128> {
    10i128.checked_pow(n)
}

/// Reads `^-?[0-9]+(\.[0-9]+)?$` with at most [`MAX_DIGITS`] digits. Gives the decimal and its number of decimals.
fn parse(text: &str) -> Option<Dec> {
    let (neg, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() || !digits(int) || !digits(frac) || (body.contains('.') && frac.is_empty()) {
        return None;
    }
    if int.len() + frac.len() > MAX_DIGITS {
        return None;
    }
    let mut m: i128 = 0;
    for b in int.bytes().chain(frac.bytes()) {
        m = m.checked_mul(10)?.checked_add(i128::from(b - b'0'))?;
    }
    Some(Dec { m: if neg { -m } else { m }, s: u32::try_from(frac.len()).ok()? })
}

/// The mantissa of `d` at the scale `s`, which is at least `d.s`.
fn at_scale(d: Dec, s: u32) -> Option<i128> {
    d.m.checked_mul(pow10(s - d.s)?)
}

/// The text of `m / 10^s`. With `keep`, it has exactly `s` decimals. Else it has no trailing zero decimal.
fn format(m: i128, s: u32, keep: bool) -> String {
    let neg = m < 0;
    let digits = m.unsigned_abs().to_string();
    let s = s as usize;
    let padded = if digits.len() <= s { format!("{}{}", "0".repeat(s + 1 - digits.len()), digits) } else { digits };
    let (int, frac) = padded.split_at(padded.len() - s);
    let mut frac = frac.to_owned();
    if !keep {
        while frac.ends_with('0') {
            frac.pop();
        }
    }
    let sign = if neg { "-" } else { "" };
    if frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
}

fn same_value(a: Dec, b: Dec) -> bool {
    let s = a.s.max(b.s);
    matches!((at_scale(a, s), at_scale(b, s)), (Some(x), Some(y)) if x == y)
}

/// Decodes the cells of a coded column: the first non-null cell is the first value, each next non-null cell is the
/// change from the previous value. `number_text` gives the exact text with the decimals of the first value. The other
/// kinds give the shortest text. A cell that is not a decimal gives `None`.
pub fn decode_cells(kind: Kind, cells: &[Option<&str>]) -> Option<Vec<Option<String>>> {
    let mut out = Vec::with_capacity(cells.len());
    let mut acc: Option<Dec> = None;
    let mut keep_scale = 0;
    for cell in cells {
        let Some(text) = cell else {
            out.push(None);
            continue;
        };
        let d = parse(text)?;
        let next = match acc {
            None => {
                keep_scale = d.s;
                d
            }
            Some(a) => {
                let s = a.s.max(d.s);
                Dec { m: at_scale(a, s)?.checked_add(at_scale(d, s)?)?, s }
            }
        };
        acc = Some(next);
        out.push(Some(match kind {
            Kind::NumberText => format(at_scale(next, keep_scale.max(next.s))?, keep_scale.max(next.s), true),
            _ => format(next.m, next.s, false),
        }));
    }
    Some(out)
}

/// Encodes the values of a column. `None` keeps the column plain: the kind has no codec, a value is not a plain
/// decimal, the column is short, the coded form is not smaller, or the decoder does not give the values back.
pub fn encode_cells(kind: Kind, values: &[Option<&str>]) -> Option<Vec<Option<String>>> {
    if !matches!(kind, Kind::Time | Kind::Number | Kind::NumberText) {
        return None;
    }
    let present: Vec<(usize, Dec)> =
        values.iter().enumerate().filter_map(|(i, v)| v.map(|t| parse(t).map(|d| (i, d)))).collect::<Option<_>>()?;
    if present.len() < MIN_VALUES {
        return None;
    }
    let scale = present.iter().map(|(_, d)| d.s).max()?;
    if kind == Kind::NumberText && present.iter().any(|(_, d)| d.s != present[0].1.s) {
        return None;
    }
    let mut cells: Vec<Option<String>> = vec![None; values.len()];
    let mut prev: Option<i128> = None;
    for (i, d) in &present {
        let m = at_scale(*d, scale)?;
        cells[*i] = Some(match prev {
            None => values[*i]?.to_owned(),
            Some(p) => format(m.checked_sub(p)?, scale, false),
        });
        prev = Some(m);
    }
    // Each coded cell is a JSON text with two quote marks. A plain `number_text` cell has them too.
    let plain: usize = values.iter().flatten().map(|t| t.len() + if kind == Kind::NumberText { 2 } else { 0 }).sum();
    let coded: usize = cells.iter().flatten().map(|t| t.len() + 2).sum();
    if coded >= plain {
        return None;
    }
    let refs: Vec<Option<&str>> = cells.iter().map(|c| c.as_deref()).collect();
    let back = decode_cells(kind, &refs)?;
    for (orig, got) in values.iter().zip(&back) {
        let ok = match (orig, got) {
            (None, None) => true,
            (Some(a), Some(b)) if kind == Kind::NumberText => a == b,
            (Some(a), Some(b)) => matches!((parse(a), parse(b)), (Some(x), Some(y)) if same_value(x, y)),
            _ => false,
        };
        if !ok {
            return None;
        }
    }
    Some(cells)
}

/// Encodes a column of a frame. Same rules as [`encode_cells`].
pub fn encode_column(column: &Column) -> Option<Vec<Option<String>>> {
    let mut texts: Vec<Option<&str>> = Vec::with_capacity(column.len());
    for v in column.values() {
        texts.push(match v {
            FrameValue::Null => None,
            FrameValue::Number(t) | FrameValue::Text(t) => Some(t),
            FrameValue::Bool(_) => return None,
        });
    }
    encode_cells(column.kind, &texts)
}
