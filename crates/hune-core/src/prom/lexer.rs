// SPDX-License-Identifier: MIT OR Apache-2.0
//! The PromQL lexer (7.52) and the places of the strings.
//!
//! The lexer follows `promql/parser/lex.go` of Prometheus 3.16.0 for the boundaries of strings and comments. It
//! reads the other code more loosely, because the server parses the text and refuses each fault. A position is a
//! byte offset. The tokens joined in order give the text again, with no gap. The browser copy
//! `web/js/promql_lex.js` follows the same rules. The vectors are in `tests/fixtures/promql-lex-vectors.json`.
//!
//! [`lex_all`] never fails: an error is a token of the kind [`TokenKind::Unknown`], [`TokenKind::OpenString`] or
//! [`TokenKind::OpenRawString`]. [`lex`] gives the first error as an `Err`. Each function is linear in the text.

use crate::sql::placeholders::{Found, Placeholder, next as next_in};

/// The kind of a token (7.52). [`TokenKind::letter`] gives the letter of the vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// `_`: a run of space, TAB, LF and CR.
    Blank,
    /// `L`: from `#` to before the next LF or CR.
    Comment,
    /// `S`: a closed string with `"` or `'`.
    String,
    /// `s`: a string that a LF or the end of the text closes. A lexer error.
    OpenString,
    /// `R`: a closed raw string.
    RawString,
    /// `r`: a raw string with no closing backtick. A lexer error.
    OpenRawString,
    /// `N`: a number or a duration.
    Number,
    /// `W`: a word.
    Word,
    /// `O`: an operator.
    Operator,
    /// `P`: a punctuation.
    Punct,
    /// `M`: a macro: `$__name` or `${__name}` with an optional format.
    Macro,
    /// `V`: a placeholder of 7.6 in code.
    Placeholder,
    /// `U`: an unknown byte, or a `${` that matches no form of 7.6. A lexer error.
    Unknown,
}

impl TokenKind {
    /// The letter of the vectors of 7.52.
    pub fn letter(self) -> char {
        match self {
            TokenKind::Blank => '_',
            TokenKind::Comment => 'L',
            TokenKind::String => 'S',
            TokenKind::OpenString => 's',
            TokenKind::RawString => 'R',
            TokenKind::OpenRawString => 'r',
            TokenKind::Number => 'N',
            TokenKind::Word => 'W',
            TokenKind::Operator => 'O',
            TokenKind::Punct => 'P',
            TokenKind::Macro => 'M',
            TokenKind::Placeholder => 'V',
            TokenKind::Unknown => 'U',
        }
    }

    /// Tells if the token is a string or a raw string, open or closed.
    pub fn is_string_like(self) -> bool {
        matches!(self, TokenKind::String | TokenKind::OpenString | TokenKind::RawString | TokenKind::OpenRawString)
    }

    /// Tells if the token is a closed string or a closed raw string.
    pub fn is_closed_string(self) -> bool {
        matches!(self, TokenKind::String | TokenKind::RawString)
    }

    /// Tells if the token is a lexer error.
    pub fn is_error(self) -> bool {
        matches!(self, TokenKind::Unknown | TokenKind::OpenString | TokenKind::OpenRawString)
    }

    /// Tells if the token is a blank or a comment: a token that no rule counts.
    pub fn is_trivia(self) -> bool {
        matches!(self, TokenKind::Blank | TokenKind::Comment)
    }
}

/// One token: its kind and its byte range in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// The kind.
    pub kind: TokenKind,
    /// The offset of the first byte.
    pub start: usize,
    /// The offset after the last byte.
    pub end: usize,
}

impl Token {
    /// Gives the text of the token.
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        src.get(self.start..self.end).unwrap_or("")
    }

    /// The range of the content of a closed or open string: after the opening quote, and before the closing
    /// quote when the token has one. It gives `None` for another kind.
    pub fn content_range(&self) -> Option<(usize, usize)> {
        let closed = match self.kind {
            TokenKind::String | TokenKind::RawString => true,
            TokenKind::OpenString | TokenKind::OpenRawString => false,
            _ => return None,
        };
        let hi = if closed { self.end.saturating_sub(1).max(self.start + 1) } else { self.end };
        Some((self.start + 1, hi))
    }
}

/// The cause of a lexer error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexErrorKind {
    /// A byte or a character that no token starts with.
    UnknownByte,
    /// A `$` that starts no form of 7.6.
    BareDollar,
    /// A `${` that matches no form of 7.6.
    BadBrace,
    /// A string with no closing quote before a LF or the end of the text.
    OpenString,
    /// A raw string with no closing backtick.
    OpenRawString,
}

impl LexErrorKind {
    /// The English message. It holds no byte of the text.
    pub fn message(self) -> &'static str {
        match self {
            LexErrorKind::UnknownByte => "the text holds a character that PromQL does not read here",
            LexErrorKind::BareDollar => "a $ that starts no placeholder or macro",
            LexErrorKind::BadBrace => "a ${ does not match ${name} or ${name:format}",
            LexErrorKind::OpenString => "a string has no closing quote mark before the end of the line",
            LexErrorKind::OpenRawString => "a raw string has no closing backtick",
        }
    }
}

/// The first lexer error of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// The byte offset of the token that fails.
    pub offset: usize,
    /// The cause.
    pub kind: LexErrorKind,
}

/// Gives the cause of a lexer error token, or `None` for a token that is not an error.
pub fn error_kind(src: &str, t: &Token) -> Option<LexErrorKind> {
    match t.kind {
        TokenKind::OpenString => Some(LexErrorKind::OpenString),
        TokenKind::OpenRawString => Some(LexErrorKind::OpenRawString),
        TokenKind::Unknown => Some(match t.text(src) {
            "$" => LexErrorKind::BareDollar,
            "${" => LexErrorKind::BadBrace,
            _ => LexErrorKind::UnknownByte,
        }),
        _ => None,
    }
}

/// Reads the text and gives the tokens, or the first lexer error.
///
/// # Errors
///
/// An unknown token, an open string or an open raw string.
pub fn lex(text: &str) -> Result<Vec<Token>, LexError> {
    let tokens = lex_all(text);
    match first_error(text, &tokens) {
        Some(e) => Err(e),
        None => Ok(tokens),
    }
}

/// Gives the first lexer error among the tokens.
pub fn first_error(src: &str, tokens: &[Token]) -> Option<LexError> {
    tokens.iter().find_map(|t| error_kind(src, t).map(|kind| LexError { offset: t.start, kind }))
}

fn is_word_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b':'
}

/// The length in bytes of the UTF-8 character with this first byte.
fn char_len(first: u8) -> usize {
    match first {
        0..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

/// Reads the text with the rules of 7.52. It never fails: each fault is a token of an error kind.
pub fn lex_all(text: &str) -> Vec<Token> {
    let b = text.as_bytes();
    let n = b.len();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < n {
        let c = b[i];
        let start = i;
        let kind = match c {
            b' ' | b'\t' | b'\n' | b'\r' => {
                while i < n && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
                    i += 1;
                }
                TokenKind::Blank
            }
            b'#' => {
                while i < n && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
                TokenKind::Comment
            }
            b'"' | b'\'' => {
                i += 1;
                let mut closed = false;
                while i < n {
                    match b[i] {
                        q if q == c => {
                            i += 1;
                            closed = true;
                            break;
                        }
                        b'\\' => {
                            i += 1;
                            if i < n {
                                i = (i + char_len(b[i])).min(n);
                            }
                        }
                        b'\n' => break,
                        _ => i += 1,
                    }
                }
                if closed { TokenKind::String } else { TokenKind::OpenString }
            }
            b'`' => {
                i += 1;
                while i < n && b[i] != b'`' {
                    i += 1;
                }
                if i < n {
                    i += 1;
                    TokenKind::RawString
                } else {
                    TokenKind::OpenRawString
                }
            }
            b'0'..=b'9' => {
                i = number_end(b, i);
                TokenKind::Number
            }
            b'.' if b.get(i + 1).is_some_and(u8::is_ascii_digit) => {
                i = number_end(b, i);
                TokenKind::Number
            }
            _ if is_word_start(c) => {
                while i < n && is_word_byte(b[i]) {
                    i += 1;
                }
                TokenKind::Word
            }
            b'$' => {
                let braced = b.get(i + 1) == Some(&b'{');
                let named = b.get(i + 1).is_some_and(|x| x.is_ascii_alphanumeric() || *x == b'_');
                if braced || named {
                    match next_in(text, i, n) {
                        Some(Found::Placeholder(p)) if p.start == i => {
                            i = p.end;
                            if p.name.starts_with("__") { TokenKind::Macro } else { TokenKind::Placeholder }
                        }
                        Some(Found::BadBrace { start, end, .. }) if start == i => {
                            i = end;
                            TokenKind::Unknown
                        }
                        _ => {
                            i += 1;
                            TokenKind::Unknown
                        }
                    }
                } else {
                    i += 1;
                    TokenKind::Unknown
                }
            }
            b'(' | b')' | b'{' | b'}' | b'[' | b']' | b',' | b':' => {
                i += 1;
                TokenKind::Punct
            }
            b'=' => {
                i += 1;
                if matches!(b.get(i), Some(b'=' | b'~')) {
                    i += 1;
                }
                TokenKind::Operator
            }
            b'!' => {
                i += 1;
                if matches!(b.get(i), Some(b'=' | b'~')) {
                    i += 1;
                    TokenKind::Operator
                } else {
                    TokenKind::Unknown
                }
            }
            b'<' | b'>' => {
                i += 1;
                if b.get(i) == Some(&b'=') {
                    i += 1;
                }
                TokenKind::Operator
            }
            b'+' | b'-' | b'*' | b'/' | b'%' | b'^' | b'@' => {
                i += 1;
                TokenKind::Operator
            }
            _ => {
                i = (i + char_len(c)).min(n);
                TokenKind::Unknown
            }
        };
        out.push(Token { kind, start, end: i });
    }
    out
}

/// The end of the number that starts at `i`.
fn number_end(b: &[u8], mut i: usize) -> usize {
    let hex = b[i] == b'0' && matches!(b.get(i + 1), Some(b'x' | b'X'));
    while let Some(&c) = b.get(i) {
        if !(c.is_ascii_alphanumeric() || c == b'_' || c == b'.') {
            break;
        }
        i += 1;
        if !hex && matches!(c, b'e' | b'E') && matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
    }
    i
}

/// Gives the placeholder or the macro that a token of the kind `Placeholder` or `Macro` holds.
pub fn placeholder_of<'a>(src: &'a str, t: &Token) -> Option<Placeholder<'a>> {
    if !matches!(t.kind, TokenKind::Placeholder | TokenKind::Macro) {
        return None;
    }
    match next_in(src, t.start, t.end) {
        Some(Found::Placeholder(p)) if p.start == t.start => Some(p),
        _ => None,
    }
}

/// The operator of a label matcher (7.52).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatcherOp {
    /// `=`
    Eq,
    /// `!=`
    Ne,
    /// `=~`
    Re,
    /// `!~`
    Nre,
}

impl MatcherOp {
    /// Reads the text of an operator token.
    pub fn parse(text: &str) -> Option<MatcherOp> {
        match text {
            "=" => Some(MatcherOp::Eq),
            "!=" => Some(MatcherOp::Ne),
            "=~" => Some(MatcherOp::Re),
            "!~" => Some(MatcherOp::Nre),
            _ => None,
        }
    }

    /// Tells if the operator is `=~` or `!~`.
    pub fn is_regex(self) -> bool {
        matches!(self, MatcherOp::Re | MatcherOp::Nre)
    }
}

/// The place of a string token (7.52).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringPlace {
    /// A matcher value, with the operator of its matcher.
    Matcher(MatcherOp),
    /// Any other string: a quoted name, a quoted metric name, an argument of a function.
    Other,
}

/// Gives the place of each string token, aligned with `tokens`: `Some` for a string, an open string, a raw
/// string and an open raw string, `None` for another token.
///
/// The function counts the `(`, `[` and `{` that are code, and their pairs. A string is in braces when the last
/// bracket that is open before it is a `{`. A string in braces is a matcher value when the code token before it is
/// `=`, `!=`, `=~` or `!~`. Blanks and comments do not count.
pub fn string_places(src: &str, tokens: &[Token]) -> Vec<Option<StringPlace>> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut open: Vec<u8> = Vec::new();
    let mut previous: Option<usize> = None;
    for (i, t) in tokens.iter().enumerate() {
        let mut place = None;
        match t.kind {
            TokenKind::Punct => match src.as_bytes()[t.start] {
                c @ (b'(' | b'[' | b'{') => open.push(c),
                b')' | b']' | b'}' => {
                    open.pop();
                }
                _ => {}
            },
            k if k.is_string_like() => {
                let op = previous
                    .filter(|_| open.last() == Some(&b'{'))
                    .map(|p| &tokens[p])
                    .filter(|p| p.kind == TokenKind::Operator)
                    .and_then(|p| MatcherOp::parse(p.text(src)));
                place = Some(op.map_or(StringPlace::Other, StringPlace::Matcher));
            }
            _ => {}
        }
        out.push(place);
        if !t.kind.is_trivia() {
            previous = Some(i);
        }
    }
    out
}

/// The names that a text references in a string or in a raw string, with the offset of each `$`, in the order of the
/// text (7.19). The lexer finds the strings, open ones included, and the content of each one is read for the
/// forms of 7.6. A comment holds none. A `${` that matches no form gives no name.
///
/// A placeholder in code gives no name. In PromQL it is always a fault (7.53), so a text with one never runs. The
/// readers of the SQL kinds find it, and a SQL text with `-- $a` thus holds no extra name from this reader. A
/// matcher value is the one place where a variable is valid, so this reader finds each name that a run needs.
pub fn placeholder_names(text: &str) -> Vec<(usize, String)> {
    let tokens = lex_all(text);
    let mut out = Vec::new();
    for t in tokens.iter().filter(|t| t.kind.is_string_like()) {
        let Some((lo, hi)) = t.content_range() else { continue };
        let mut at = lo;
        while let Some(found) = next_in(text, at, hi) {
            at = found.end();
            if let Found::Placeholder(p) = found {
                out.push((p.start, p.name.to_owned()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> String {
        lex_all(text).iter().map(|t| t.kind.letter()).collect()
    }

    #[test]
    fn the_table_of_7_52() {
        assert_eq!(letters("up{job=\"api\"}"), "WPWOSP");
        assert_eq!(letters("a # c\nb"), "W_L_W");
        assert_eq!(letters("rate(x[5m])"), "WPWPNPP");
        assert_eq!(letters(r#""a\"b""#), "S");
        assert_eq!(letters(r"'it\'s'"), "S");
        assert_eq!(letters("`a\\`"), "R");
        assert_eq!(letters("\"a\n\""), "s_s");
        assert_eq!(letters("x{a=~\"$v\"}"), "WPWOSP");
        assert_eq!(letters("$v"), "V");
        assert_eq!(letters("[$__interval]"), "PMP");
        assert_eq!(letters("a:b:c"), "W");
        assert_eq!(letters("[5m:1m]"), "PNPNP");
        assert_eq!(letters("1e-3"), "N");
        assert_eq!(letters("0x1e-3"), "NON");
        assert_eq!(letters("a != b"), "W_O_W");
        assert_eq!(letters("a !b"), "W_UW");
        assert_eq!(letters("a ;"), "W_U");
        assert_eq!(letters("x\u{a0}"), "WU");
    }

    #[test]
    fn tokens_join_to_the_text() {
        for t in ["up{a=\"b\\\"}", "é\u{2028}`x", "$ ${ ${a:zz} $a$b", "\"\\", "5$__interval", "a\r\nb#c\rd"] {
            let joined: String = lex_all(t).iter().map(|k| k.text(t)).collect();
            assert_eq!(joined, t);
        }
    }

    #[test]
    fn places() {
        let t = "up{a=\"x\", \"b\"=~'y'} + f(x{c!=`z`}, \"w\")";
        let tokens = lex_all(t);
        let places = string_places(t, &tokens);
        let got: Vec<StringPlace> = places.into_iter().flatten().collect();
        assert_eq!(
            got,
            [
                StringPlace::Matcher(MatcherOp::Eq),
                StringPlace::Other,
                StringPlace::Matcher(MatcherOp::Re),
                StringPlace::Matcher(MatcherOp::Ne),
                StringPlace::Other,
            ]
        );
    }

    #[test]
    fn scan_is_linear_on_dollars() {
        let t = "$ ".repeat(100_000) + &"${a".repeat(50_000);
        assert_eq!(lex_all(&t).len(), 300_000);
    }
}
