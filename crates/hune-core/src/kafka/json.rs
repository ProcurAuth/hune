// SPDX-License-Identifier: MIT OR Apache-2.0
//! The strict JSON parser of a Kafka query text (7.39) and the writer of the compact text T1.
//!
//! The text follows the profile J of 7.28 with the changes of 7.39:
//!
//! - J1: no byte order mark, no comment, no comma before the end of a list, no value after the first one, and a blank
//!   byte is space, TAB, LF or CR.
//! - J2: a duplicate member name in one object is an error.
//! - J3: a string and a member name hold no U+0000, also when it comes from the escape `\u0000`.
//! - J4: an integer literal is an Int64 when it is in the range of Int64. A larger literal is an error.
//! - J5: a literal with a fraction or an exponent is a finite Double.
//! - A member name that starts with `$` is an error. No typed object exists in this language.
//!
//! The limits of 7.39 (depth, values, string size) apply while the parser reads. The parser gives a
//! [`Span`] tree, so that a later check can name the position of a fault in the text.

use std::collections::HashSet;

use crate::kafka::limits::{MAX_QUERY_DEPTH, MAX_QUERY_NODES, MAX_QUERY_STRING_BYTES};
pub use crate::mongo::json::{JsonError, JsonErrorKind, Seg, Span, pointer};

/// A value of the query tree (7.39): null, boolean, Int64, Double, string, array or object.
#[derive(Debug, Clone, PartialEq)]
pub enum KValue {
    /// `null`.
    Null,
    /// A boolean.
    Bool(bool),
    /// An integer in the range of Int64.
    Int(i64),
    /// A finite double.
    Double(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<KValue>),
    /// An object, with its members in the order of the text. No name repeats.
    Object(Vec<(String, KValue)>),
}

impl KValue {
    /// Gives the value of the member `name` of an object, or `None`.
    pub fn get(&self, name: &str) -> Option<&KValue> {
        match self {
            KValue::Object(m) => m.iter().find(|(k, _)| k == name).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Gives the depth of objects and arrays. A scalar has depth 0.
    pub fn depth(&self) -> usize {
        let mut max = 0;
        let mut stack = vec![(self, 0usize)];
        while let Some((v, d)) = stack.pop() {
            match v {
                KValue::Array(items) => {
                    max = max.max(d + 1);
                    stack.extend(items.iter().map(|i| (i, d + 1)));
                }
                KValue::Object(members) => {
                    max = max.max(d + 1);
                    stack.extend(members.iter().map(|(_, i)| (i, d + 1)));
                }
                _ => {}
            }
        }
        max
    }

    /// Gives the number of values of the tree: this value and each value below it.
    pub fn node_count(&self) -> usize {
        let mut n = 0;
        let mut stack = vec![self];
        while let Some(v) = stack.pop() {
            n += 1;
            match v {
                KValue::Array(items) => stack.extend(items.iter()),
                KValue::Object(members) => stack.extend(members.iter().map(|(_, i)| i)),
                _ => {}
            }
        }
        n
    }
}

/// Gives the byte offset of the value at `path` in `root`. With `at_key`, the offset of the last key is
/// given. A path that the tree does not hold gives the offset of the last value found.
pub fn locate(span: &Span, root: &KValue, path: &[Seg], at_key: bool) -> usize {
    let mut span = span;
    let mut value = root;
    let mut offset = span.start;
    for (n, seg) in path.iter().enumerate() {
        let step = match (seg, value) {
            (Seg::Key(k), KValue::Object(d)) => d.iter().position(|(dk, _)| dk == k).map(|i| (i, &d[i].1)),
            (Seg::Index(i), KValue::Array(a)) => a.get(*i).map(|v| (*i, v)),
            _ => None,
        };
        let Some((i, v)) = step else { return offset };
        let Some(child) = span.children.get(i) else { return offset };
        let last = n + 1 == path.len();
        offset = if last && at_key { child.key_start } else { child.start };
        span = child;
        value = v;
    }
    offset
}

/// The result of [`parse_text`].
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    /// The value.
    pub value: KValue,
    /// Its positions.
    pub span: Span,
}

/// The limits of the parser: the depth, the values and the size of one string. Each language that uses
/// the profile gives its own constants (7.39 for Kafka, 7.81 for Redis).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseLimits {
    /// The depth of objects and arrays. The top object has depth 1.
    pub depth: usize,
    /// The values of the tree.
    pub nodes: usize,
    /// One string value or member name, in bytes.
    pub string_bytes: usize,
}

/// The limits of 7.39.
pub const KAFKA_LIMITS: ParseLimits =
    ParseLimits { depth: MAX_QUERY_DEPTH, nodes: MAX_QUERY_NODES, string_bytes: MAX_QUERY_STRING_BYTES };

/// Reads a query text with the profile of 7.39.
///
/// # Errors
///
/// A fault of the profile or a limit of 7.39 gives a [`JsonError`] with the byte offset.
pub fn parse_text(text: &str) -> Result<Parsed, JsonError> {
    parse_text_with(text, KAFKA_LIMITS)
}

/// Reads a query text with the profile of 7.39 and the limits of the caller.
///
/// # Errors
///
/// A fault of the profile or a limit gives a [`JsonError`] with the byte offset.
pub fn parse_text_with(text: &str, limits: ParseLimits) -> Result<Parsed, JsonError> {
    let mut p = Reader { b: text.as_bytes(), pos: 0, nodes: 0, limits };
    if text.starts_with('\u{feff}') {
        return Err(p.err(JsonErrorKind::BadFormat, "the text starts with a byte order mark"));
    }
    p.skip_blank();
    let (value, span) = p.value(0)?;
    p.skip_blank();
    if p.pos != p.b.len() {
        return Err(p.err(JsonErrorKind::BadFormat, "a value after the first one"));
    }
    Ok(Parsed { value, span })
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
    nodes: usize,
    limits: ParseLimits,
}

impl Reader<'_> {
    fn err(&self, kind: JsonErrorKind, message: impl Into<String>) -> JsonError {
        JsonError { kind, offset: self.pos, message: message.into() }
    }

    fn bad(&self, message: impl Into<String>) -> JsonError {
        self.err(JsonErrorKind::BadFormat, message)
    }

    fn skip_blank(&mut self) {
        while matches!(self.b.get(self.pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.b.get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn count_node(&mut self) -> Result<(), JsonError> {
        self.nodes += 1;
        if self.nodes > self.limits.nodes {
            let n = self.limits.nodes;
            return Err(self.err(JsonErrorKind::TooLarge, format!("the tree has more than {n} values")));
        }
        Ok(())
    }

    fn word(&mut self, w: &str, v: KValue) -> Result<KValue, JsonError> {
        if self.b[self.pos..].starts_with(w.as_bytes()) {
            self.pos += w.len();
            Ok(v)
        } else {
            Err(self.bad("an invalid literal"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<(KValue, Span), JsonError> {
        self.count_node()?;
        let start = self.pos;
        let v = match self.b.get(self.pos) {
            None => return Err(self.bad("the text ends before a value")),
            Some(b'n') => self.word("null", KValue::Null)?,
            Some(b't') => self.word("true", KValue::Bool(true))?,
            Some(b'f') => self.word("false", KValue::Bool(false))?,
            Some(b'"') => KValue::String(self.string("a string")?),
            Some(b'[') => return self.array(depth + 1),
            Some(b'{') => return self.object(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.number()?,
            Some(_) => return Err(self.bad("an unexpected byte")),
        };
        Ok((v, Span { key_start: start, start, children: Vec::new() }))
    }

    fn array(&mut self, depth: usize) -> Result<(KValue, Span), JsonError> {
        if depth > self.limits.depth {
            let d = self.limits.depth;
            return Err(self.err(JsonErrorKind::TooDeep, format!("the depth of objects and arrays is above {d}")));
        }
        let start = self.pos;
        self.pos += 1;
        let mut items = Vec::new();
        let mut children = Vec::new();
        self.skip_blank();
        if self.eat(b']') {
            return Ok((KValue::Array(items), Span { key_start: start, start, children }));
        }
        loop {
            self.skip_blank();
            let (v, s) = self.value(depth)?;
            items.push(v);
            children.push(s);
            self.skip_blank();
            if self.eat(b',') {
                continue;
            }
            if self.eat(b']') {
                return Ok((KValue::Array(items), Span { key_start: start, start, children }));
            }
            return Err(self.bad("expected a comma or the end of the array"));
        }
    }

    fn object(&mut self, depth: usize) -> Result<(KValue, Span), JsonError> {
        if depth > self.limits.depth {
            let d = self.limits.depth;
            return Err(self.err(JsonErrorKind::TooDeep, format!("the depth of objects and arrays is above {d}")));
        }
        let start = self.pos;
        self.pos += 1;
        let mut members: Vec<(String, KValue)> = Vec::new();
        let mut children: Vec<Span> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        self.skip_blank();
        if self.eat(b'}') {
            return Ok((KValue::Object(members), Span { key_start: start, start, children }));
        }
        loop {
            self.skip_blank();
            let key_start = self.pos;
            if self.b.get(self.pos) != Some(&b'"') {
                return Err(self.bad("expected a member name"));
            }
            let key = self.string("a member name")?;
            if key.starts_with('$') {
                self.pos = key_start;
                return Err(self.bad("a member name starts with $ (7.39)"));
            }
            if !seen.insert(key.clone()) {
                self.pos = key_start;
                return Err(self.bad("a duplicate member name in one object"));
            }
            self.skip_blank();
            if !self.eat(b':') {
                return Err(self.bad("expected a colon"));
            }
            self.skip_blank();
            let (v, mut s) = self.value(depth)?;
            s.key_start = key_start;
            members.push((key, v));
            children.push(s);
            self.skip_blank();
            if self.eat(b',') {
                continue;
            }
            if self.eat(b'}') {
                break;
            }
            return Err(self.bad("expected a comma or the end of the object"));
        }
        Ok((KValue::Object(members), Span { key_start: start, start, children }))
    }

    fn number(&mut self) -> Result<KValue, JsonError> {
        let start = self.pos;
        let end = scan_number(self.b, start).ok_or_else(|| self.bad("an invalid number"))?;
        self.pos = end;
        let text = std::str::from_utf8(&self.b[start..end]).map_err(|_| self.bad("an invalid number"))?;
        let float = text.bytes().any(|c| matches!(c, b'.' | b'e' | b'E'));
        if float {
            return match text.parse::<f64>() {
                Ok(f) if f.is_finite() => Ok(KValue::Double(f)),
                _ => Err(self.bad("the number is not finite")),
            };
        }
        match text.parse::<i64>() {
            Ok(n) => Ok(KValue::Int(n)),
            Err(_) => Err(self.bad("the integer is above the range of Int64")),
        }
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let s = self.b.get(self.pos..self.pos + 4).ok_or_else(|| self.bad("an invalid escape"))?;
        let mut v = 0u32;
        for &c in s {
            v = v * 16 + (c as char).to_digit(16).ok_or_else(|| self.bad("an invalid escape"))?;
        }
        self.pos += 4;
        Ok(v)
    }

    /// Reads a string or a member name: at most `MAX_QUERY_STRING_BYTES` bytes, with no U+0000.
    fn string(&mut self, what: &str) -> Result<String, JsonError> {
        self.pos += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.b.get(self.pos) else {
                return Err(self.bad("the string has no end"));
            };
            self.pos += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let Some(&e) = self.b.get(self.pos) else {
                        return Err(self.bad("an invalid escape"));
                    };
                    self.pos += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hi = self.hex4()?;
                            let cp = if (0xD800..0xDC00).contains(&hi) {
                                if !(self.eat(b'\\') && self.eat(b'u')) {
                                    return Err(self.bad("an invalid surrogate pair"));
                                }
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return Err(self.bad("an invalid surrogate pair"));
                                }
                                0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                            } else {
                                hi
                            };
                            char::from_u32(cp).ok_or_else(|| self.bad("an invalid escape"))?
                        }
                        _ => return Err(self.bad("an invalid escape")),
                    };
                    if ch == '\0' {
                        return Err(self.bad(format!("{what} holds U+0000 (J3)")));
                    }
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                0x00..=0x1f => return Err(self.bad("a control character in a string")),
                _ => out.push(c),
            }
            if out.len() > self.limits.string_bytes {
                let n = self.limits.string_bytes;
                return Err(self.err(JsonErrorKind::TooLarge, format!("{what} has more than {n} bytes")));
            }
        }
        // The input is a `str` and the escapes give whole characters, so the bytes are UTF-8.
        String::from_utf8(out).map_err(|_| self.bad("the string is not UTF-8"))
    }
}

/// Finds the end of the JSON number (RFC 8259) that starts at `start`. Gives `None` for a number that
/// breaks the grammar: a zero before another digit, no digit after a sign or a point, a lone sign.
pub(crate) fn scan_number(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    if b.get(i) == Some(&b'-') {
        i += 1;
    }
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        _ => return None,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        let s = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == s {
            return None;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let s = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == s {
            return None;
        }
    }
    Some(i)
}

/// Writes a tree as compact JSON, in document order. The parser of this file reads the text back to the
/// same tree. A Double keeps a fraction or an exponent, so it stays a Double.
pub fn to_query_json(v: &KValue) -> String {
    let mut out = String::new();
    write_value(v, &mut out);
    out
}

fn write_string(s: &str, out: &mut String) {
    // `serde_json` escapes the quote, the backslash and the control characters.
    out.push_str(&serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned()));
}

fn write_value(v: &KValue, out: &mut String) {
    match v {
        KValue::Null => out.push_str("null"),
        KValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        KValue::Int(n) => out.push_str(&n.to_string()),
        KValue::Double(f) => match serde_json::Number::from_f64(*f) {
            Some(n) => {
                let t = n.to_string();
                out.push_str(&t);
                // `serde_json` writes 3.0 as `3.0` and 1e21 as `1e21`: a Double stays a Double.
                if !t.bytes().any(|c| matches!(c, b'.' | b'e' | b'E')) {
                    out.push_str(".0");
                }
            }
            None => out.push_str("null"),
        },
        KValue::String(s) => write_string(s, out),
        KValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        KValue::Object(members) => {
            out.push('{');
            for (i, (k, item)) in members.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(k, out);
                out.push(':');
                write_value(item, out);
            }
            out.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> KValue {
        parse_text(text).unwrap_or_else(|e| panic!("{text}: {e}")).value
    }

    #[test]
    fn numbers_follow_j4_and_j5() {
        assert_eq!(ok("5"), KValue::Int(5));
        assert_eq!(ok("-0"), KValue::Int(0));
        assert_eq!(ok("2147483648"), KValue::Int(2_147_483_648));
        assert_eq!(ok("9223372036854775807"), KValue::Int(i64::MAX));
        assert_eq!(ok("-9223372036854775808"), KValue::Int(i64::MIN));
        assert!(parse_text("9223372036854775808").is_err());
        assert_eq!(ok("1.0"), KValue::Double(1.0));
        assert_eq!(ok("1e2"), KValue::Double(100.0));
        assert!(parse_text("1e999").is_err());
        for bad in ["01", "+1", ".5", "1.", "1e", "-", "--1"] {
            assert!(parse_text(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn member_name_with_dollar_is_an_error() {
        assert!(parse_text(r#"{"$a":1}"#).is_err());
        assert!(parse_text(r#"{"$date":"2026-01-01T00:00:00Z"}"#).is_err());
        assert!(parse_text(r#"{"a$":1}"#).is_ok());
        // The value of a string may start with `$`.
        assert_eq!(ok(r#""$x""#), KValue::String("$x".to_owned()));
    }

    #[test]
    fn profile_rules() {
        assert!(parse_text("\u{feff}{}").is_err());
        assert!(parse_text(r#"{"a":1,"a":2}"#).is_err());
        assert!(parse_text(r#"{"a":1,}"#).is_err());
        assert!(parse_text(r#"[1,]"#).is_err());
        assert!(parse_text(r#"{} {}"#).is_err());
        assert!(parse_text(r#"{} // x"#).is_err());
        assert!(parse_text("\"a\\u0000b\"").is_err());
        assert!(parse_text("\"a\u{0}b\"").is_err());
        assert!(parse_text("{\"a\u{c}\":1}").is_err());
        assert!(parse_text("{\u{b}}").is_err());
        assert_eq!(ok("\"\\ud83d\\ude00\""), KValue::String("\u{1f600}".to_owned()));
        assert!(parse_text("\"\\ud83d\"").is_err());
    }

    #[test]
    fn limits_of_7_39() {
        let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(parse_text(&nest(16)).is_ok());
        let e = parse_text(&nest(17)).unwrap_err();
        assert_eq!(e.kind, JsonErrorKind::TooDeep);
        let nodes = |n: usize| format!("[{}]", vec!["0"; n - 1].join(","));
        assert!(parse_text(&nodes(10_000)).is_ok());
        assert_eq!(parse_text(&nodes(10_001)).unwrap_err().kind, JsonErrorKind::TooLarge);
        assert!(parse_text(&format!("\"{}\"", "a".repeat(4096))).is_ok());
        assert_eq!(parse_text(&format!("\"{}\"", "a".repeat(4097))).unwrap_err().kind, JsonErrorKind::TooLarge);
    }

    #[test]
    fn round_trip_and_spans() {
        let t = r#"{"a":[1,2.5,3.0,"xé\n",null,true],"b":{},"c":-7}"#;
        let v = ok(t);
        assert_eq!(ok(&to_query_json(&v)), v);
        assert_eq!(to_query_json(&v), t);
        let t = "{\"a\": [1,\n  {\"b\": 2}]}";
        let p = parse_text(t).unwrap();
        let path = [Seg::Key("a".into()), Seg::Index(1), Seg::Key("b".into())];
        assert_eq!(locate(&p.span, &p.value, &path, true), t.find("\"b\"").unwrap());
        assert_eq!(locate(&p.span, &p.value, &path, false), t.find('2').unwrap());
    }

    #[test]
    fn depth_and_node_count() {
        let v = ok(r#"{"a":[1,{"b":2}]}"#);
        assert_eq!(v.depth(), 3);
        assert_eq!(v.node_count(), 5);
        assert_eq!(ok("1").depth(), 0);
    }
}
