// SPDX-License-Identifier: MIT OR Apache-2.0
//! The compact JSON text of a record value (7.16f) and the pointer lookup on it (7.42).
//!
//! [`JsonDoc::parse`] reads the bytes of a value of RFC 8259 in UTF-8, with a depth of 64 at most. It
//! writes the text without the blanks between the tokens. The order of the members, the text of each
//! number and the escapes of each string stay as in the bytes. A name that two members of one object
//! share is valid. [`JsonDoc::lookup`] finds the first member with a name.
//!
//! The text is not a `serde_json::Value`: that type sorts the members and it changes the number text.

use std::borrow::Cow;

use crate::kafka::json::scan_number;
use crate::kafka::limits::MAX_VALUE_DEPTH;

#[cfg(test)]
thread_local! {
    /// The count of strings that `unescape` decoded on this thread. The tests read it.
    static UNESCAPES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Gives the count of strings that `unescape` decoded on this thread.
#[cfg(test)]
pub(crate) fn unescape_count() -> usize {
    UNESCAPES.with(std::cell::Cell::get)
}

/// A value that is valid JSON, in its compact text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonDoc {
    text: String,
}

/// The type of a JSON value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonKind {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool,
    /// A number.
    Number,
    /// A string.
    String,
    /// An array.
    Array,
    /// An object.
    Object,
}

/// A value inside a [`JsonDoc`]: a slice of its compact text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonRef<'a> {
    text: &'a str,
}

impl JsonDoc {
    /// Reads the bytes of a value. Gives `None` when the bytes are not one JSON text of RFC 8259 in
    /// UTF-8 with a depth of 64 at most. A byte order mark is not valid.
    pub fn parse(bytes: &[u8]) -> Option<JsonDoc> {
        let src = std::str::from_utf8(bytes).ok()?;
        let mut m = Minifier { b: src.as_bytes(), pos: 0, out: String::with_capacity(src.len()) };
        m.skip_blank();
        m.value(0)?;
        m.skip_blank();
        (m.pos == m.b.len()).then_some(JsonDoc { text: m.out })
    }

    /// Gives the compact text.
    pub fn compact(&self) -> &str {
        &self.text
    }

    /// Gives the whole value.
    pub fn root(&self) -> JsonRef<'_> {
        JsonRef { text: &self.text }
    }

    /// Finds the value at the decoded steps of a pointer. A step is a member name in an object, or an
    /// array index of digits with no 0 before another digit in an array. In an object with a repeated
    /// name, the first member wins. Gives `None` when no value is there.
    pub fn lookup<S: AsRef<str>>(&self, steps: &[S]) -> Option<JsonRef<'_>> {
        let mut cur = self.root();
        for step in steps {
            cur = cur.child(step.as_ref())?;
        }
        Some(cur)
    }
}

impl<'a> JsonRef<'a> {
    /// Gives the compact text of the value.
    pub fn text(&self) -> &'a str {
        self.text
    }

    /// Gives the type of the value.
    pub fn kind(&self) -> JsonKind {
        match self.text.as_bytes().first() {
            Some(b'n') => JsonKind::Null,
            Some(b't' | b'f') => JsonKind::Bool,
            Some(b'"') => JsonKind::String,
            Some(b'[') => JsonKind::Array,
            Some(b'{') => JsonKind::Object,
            _ => JsonKind::Number,
        }
    }

    /// Gives the text of a string value, with the escapes read. `None` for another type.
    pub fn as_string(&self) -> Option<Cow<'a, str>> {
        (self.kind() == JsonKind::String).then(|| unescape(&self.text[1..self.text.len() - 1]))
    }

    /// Gives a boolean value. `None` for another type.
    pub fn as_bool(&self) -> Option<bool> {
        match self.text {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    /// Gives the double of a number value. A literal above the range of a double gives infinity.
    /// `None` for another type.
    pub fn as_f64(&self) -> Option<f64> {
        (self.kind() == JsonKind::Number).then(|| self.text.parse::<f64>().unwrap_or(f64::NAN))
    }

    /// Gives the integer of a number literal that has only digits and an optional `-`: no fraction and no
    /// exponent. `None` for another type or form, or for a value above the range of Int64.
    pub fn as_integer(&self) -> Option<i64> {
        if self.kind() != JsonKind::Number || self.text.bytes().any(|c| matches!(c, b'.' | b'e' | b'E')) {
            return None;
        }
        self.text.parse::<i64>().ok()
    }

    fn child(&self, step: &str) -> Option<JsonRef<'a>> {
        let b = self.text.as_bytes();
        match b.first()? {
            b'{' => {
                let mut pos = 1;
                while b.get(pos) != Some(&b'}') {
                    let key_end = skip_string(b, pos);
                    let key = unescape(&self.text[pos + 1..key_end - 1]);
                    let value_start = key_end + 1;
                    let value_end = skip_value(b, value_start);
                    if key == step {
                        return Some(JsonRef { text: &self.text[value_start..value_end] });
                    }
                    pos = value_end;
                    if b.get(pos) == Some(&b',') {
                        pos += 1;
                    }
                }
                None
            }
            b'[' => {
                let index = array_index(step)?;
                let mut pos = 1;
                let mut n = 0usize;
                while b.get(pos) != Some(&b']') {
                    let end = skip_value(b, pos);
                    if n == index {
                        return Some(JsonRef { text: &self.text[pos..end] });
                    }
                    n += 1;
                    pos = end;
                    if b.get(pos) == Some(&b',') {
                        pos += 1;
                    }
                }
                None
            }
            _ => None,
        }
    }
}

/// Reads an array index: digits, with no 0 before another digit. `None` for another text.
fn array_index(step: &str) -> Option<usize> {
    if step.is_empty() || !step.bytes().all(|c| c.is_ascii_digit()) || (step.len() > 1 && step.starts_with('0')) {
        return None;
    }
    step.parse().ok()
}

/// Gives the end (after the closing quote) of the string that starts at `pos` in compact text.
fn skip_string(b: &[u8], pos: usize) -> usize {
    let mut i = pos + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// Gives the end of the value that starts at `pos` in compact text.
fn skip_value(b: &[u8], pos: usize) -> usize {
    match b.get(pos) {
        Some(b'"') => skip_string(b, pos),
        Some(b'{' | b'[') => {
            let mut depth = 0usize;
            let mut i = pos;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i = skip_string(b, i);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return i + 1;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            b.len()
        }
        _ => {
            let mut i = pos;
            while i < b.len() && !matches!(b[i], b',' | b'}' | b']') {
                i += 1;
            }
            i
        }
    }
}

/// Reads the escapes of the inner text of a valid JSON string.
fn unescape(inner: &str) -> Cow<'_, str> {
    if !inner.contains('\\') {
        return Cow::Borrowed(inner);
    }
    #[cfg(test)]
    UNESCAPES.with(|c| c.set(c.get() + 1));
    let b = inner.as_bytes();
    let mut out = String::with_capacity(inner.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            // Copy a run of plain bytes. The run ends before a backslash, so it ends on a character edge.
            let start = i;
            while i < b.len() && b[i] != b'\\' {
                i += 1;
            }
            out.push_str(&inner[start..i]);
            continue;
        }
        let e = b[i + 1];
        i += 2;
        match e {
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let hi = hex4(b, i);
                i += 4;
                let cp = if (0xD800..0xDC00).contains(&hi) {
                    // The text is valid: a low surrogate follows.
                    let lo = hex4(b, i + 2);
                    i += 6;
                    0x10000 + ((hi - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3ff)
                } else {
                    hi
                };
                out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
            }
            other => out.push(other as char),
        }
    }
    Cow::Owned(out)
}

fn hex4(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |s| s.iter().fold(0u32, |v, &c| v * 16 + (c as char).to_digit(16).unwrap_or(0)))
}

struct Minifier<'a> {
    b: &'a [u8],
    pos: usize,
    out: String,
}

impl Minifier<'_> {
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

    fn word(&mut self, w: &str) -> Option<()> {
        if self.b[self.pos..].starts_with(w.as_bytes()) {
            self.pos += w.len();
            self.out.push_str(w);
            Some(())
        } else {
            None
        }
    }

    fn value(&mut self, depth: usize) -> Option<()> {
        match self.b.get(self.pos)? {
            b'n' => self.word("null"),
            b't' => self.word("true"),
            b'f' => self.word("false"),
            b'"' => self.string(),
            b'[' => self.array(depth + 1),
            b'{' => self.object(depth + 1),
            b'-' | b'0'..=b'9' => {
                let end = scan_number(self.b, self.pos)?;
                // The bytes of a number are ASCII.
                self.out.push_str(std::str::from_utf8(&self.b[self.pos..end]).ok()?);
                self.pos = end;
                Some(())
            }
            _ => None,
        }
    }

    fn array(&mut self, depth: usize) -> Option<()> {
        if depth > MAX_VALUE_DEPTH {
            return None;
        }
        self.pos += 1;
        self.out.push('[');
        self.skip_blank();
        if self.eat(b']') {
            self.out.push(']');
            return Some(());
        }
        loop {
            self.skip_blank();
            self.value(depth)?;
            self.skip_blank();
            if self.eat(b',') {
                self.out.push(',');
                continue;
            }
            if self.eat(b']') {
                self.out.push(']');
                return Some(());
            }
            return None;
        }
    }

    fn object(&mut self, depth: usize) -> Option<()> {
        if depth > MAX_VALUE_DEPTH {
            return None;
        }
        self.pos += 1;
        self.out.push('{');
        self.skip_blank();
        if self.eat(b'}') {
            self.out.push('}');
            return Some(());
        }
        loop {
            self.skip_blank();
            if self.b.get(self.pos) != Some(&b'"') {
                return None;
            }
            self.string()?;
            self.skip_blank();
            if !self.eat(b':') {
                return None;
            }
            self.out.push(':');
            self.skip_blank();
            self.value(depth)?;
            self.skip_blank();
            if self.eat(b',') {
                self.out.push(',');
                continue;
            }
            if self.eat(b'}') {
                self.out.push('}');
                return Some(());
            }
            return None;
        }
    }

    fn hex4_valid(&self, at: usize) -> Option<u32> {
        let s = self.b.get(at..at + 4)?;
        let mut v = 0u32;
        for &c in s {
            v = v * 16 + (c as char).to_digit(16)?;
        }
        Some(v)
    }

    /// Checks a string and copies its bytes as they are. A lone surrogate escape is not valid.
    fn string(&mut self) -> Option<()> {
        let start = self.pos;
        self.pos += 1;
        loop {
            let c = *self.b.get(self.pos)?;
            self.pos += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.b.get(self.pos)?;
                    self.pos += 1;
                    match e {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {}
                        b'u' => {
                            let hi = self.hex4_valid(self.pos)?;
                            self.pos += 4;
                            if (0xDC00..0xE000).contains(&hi) {
                                return None;
                            }
                            if (0xD800..0xDC00).contains(&hi) {
                                if self.b.get(self.pos) != Some(&b'\\') || self.b.get(self.pos + 1) != Some(&b'u') {
                                    return None;
                                }
                                let lo = self.hex4_valid(self.pos + 2)?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return None;
                                }
                                self.pos += 6;
                            }
                        }
                        _ => return None,
                    }
                }
                0x00..=0x1f => return None,
                _ => {}
            }
        }
        // The input is a `str` and the string starts and ends on a quote: the slice is whole UTF-8.
        self.out.push_str(std::str::from_utf8(&self.b[start..self.pos]).ok()?);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(t: &str) -> JsonDoc {
        JsonDoc::parse(t.as_bytes()).unwrap_or_else(|| panic!("{t}"))
    }

    #[test]
    fn compact_text_keeps_order_numbers_and_escapes() {
        let d = doc(" { \"b\" : [ 1 , 2.50 , 1E+2 ] ,\n \"a\" : \"x\\u00e9\\/\" , \"b\" : null } ");
        assert_eq!(d.compact(), r#"{"b":[1,2.50,1E+2],"a":"x\u00e9\/","b":null}"#);
    }

    #[test]
    fn invalid_texts() {
        let bad: [&[u8]; 14] = [
            b"",
            b"{",
            b"[1,]",
            b"{\"a\":1,}",
            b"01",
            b"1 2",
            b"'a'",
            b"\"\\x\"",
            b"\"\xff\"",
            b"\xef\xbb\xbf{}",
            b"\"\\ud800\"",
            b"\"\\udc00\"",
            b"\"a\nb\"",
            b"{\"a\" 1}",
        ];
        for b in bad {
            assert!(JsonDoc::parse(b).is_none(), "{b:?}");
        }
        assert!(JsonDoc::parse(b"\"\\ud83d\\ude00\"").is_some());
        assert!(JsonDoc::parse(b"null").is_some());
        assert!(JsonDoc::parse(b"-0.5e-3").is_some());
    }

    #[test]
    fn depth_is_64_at_most() {
        let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(JsonDoc::parse(nest(64).as_bytes()).is_some());
        assert!(JsonDoc::parse(nest(65).as_bytes()).is_none());
    }

    #[test]
    fn lookup_finds_the_first_member_and_array_items() {
        let d = doc(r#"{"a":{"b":[10,{"c":"d"}]},"a":5,"x/y":1,"e\u0041":true,"01":0}"#);
        assert_eq!(d.lookup(&["a", "b", "0"]).unwrap().text(), "10");
        assert_eq!(d.lookup(&["a", "b", "1", "c"]).unwrap().as_string().unwrap(), "d");
        assert_eq!(d.lookup(&["a"]).unwrap().kind(), JsonKind::Object);
        assert_eq!(d.lookup(&["x/y"]).unwrap().text(), "1");
        assert_eq!(d.lookup(&["eA"]).unwrap().as_bool(), Some(true));
        assert_eq!(d.lookup(&["01"]).unwrap().text(), "0");
        assert!(d.lookup(&["a", "b", "2"]).is_none());
        assert!(d.lookup(&["a", "b", "01"]).is_none());
        assert!(d.lookup(&["a", "b", "-"]).is_none());
        assert!(d.lookup(&["z"]).is_none());
        assert!(d.lookup(&["x/y", "q"]).is_none());
        assert_eq!(d.lookup::<&str>(&[]).unwrap().kind(), JsonKind::Object);
    }

    #[test]
    fn typed_reads() {
        let d = doc(r#"{"i":12,"f":1.5,"big":1e999,"neg":-3,"s":"a\"b\nc","e":"","n":null}"#);
        assert_eq!(d.lookup(&["i"]).unwrap().as_integer(), Some(12));
        assert_eq!(d.lookup(&["f"]).unwrap().as_integer(), None);
        assert_eq!(d.lookup(&["i"]).unwrap().as_f64(), Some(12.0));
        assert_eq!(d.lookup(&["big"]).unwrap().as_f64(), Some(f64::INFINITY));
        assert_eq!(d.lookup(&["neg"]).unwrap().as_integer(), Some(-3));
        assert_eq!(d.lookup(&["s"]).unwrap().as_string().unwrap(), "a\"b\nc");
        assert_eq!(d.lookup(&["e"]).unwrap().as_string().unwrap(), "");
        assert_eq!(d.lookup(&["n"]).unwrap().kind(), JsonKind::Null);
        assert_eq!(d.lookup(&["s"]).unwrap().as_f64(), None);
    }

    #[test]
    fn surrogate_pair_in_a_name_and_value() {
        let d = doc(r#"{"\ud83d\ude00":"\ud83d\ude00"}"#);
        assert_eq!(d.lookup(&["\u{1f600}"]).unwrap().as_string().unwrap(), "\u{1f600}");
    }
}
