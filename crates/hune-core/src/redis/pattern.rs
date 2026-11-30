// SPDX-License-Identifier: MIT OR Apache-2.0
//! The key patterns, the lists `keys` and `redact`, and the type [`Key`] (7.83, 13.13).
//!
//! A key pattern is 1 to 512 bytes of printable ASCII (`!` to `~`). It holds no `*`, `?`, `[`, `]` or `\`,
//! except one `*` as its last byte. A pattern with no `*` names one key. A pattern that ends with `*` names
//! each key that starts with its prefix. Only [`KeyLists`] makes a [`Key`], so a command can name no key
//! outside the list `keys` (8f.5).

use std::fmt;

/// The most bytes of one key pattern (13.13).
pub const MAX_PATTERN_BYTES: usize = 512;

/// The list that a pattern belongs to. A pattern of `keys` needs a prefix of 1 byte or more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternUse {
    /// An item of the key `keys`.
    Keys,
    /// An item of the key `redact`: `*` alone is valid.
    Redact,
}

/// The fault of a pattern text (13.13). The `Display` text is the `expected ..., found ...` message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternError {
    /// The text breaks the grammar of 7.83.
    Grammar(String),
    /// An item of `keys` with no byte before its `*`.
    NoPrefix(String),
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatternError::Grammar(t) => write!(
                f,
                "expected a key pattern of 1 to 512 printable ASCII bytes with at most one final \"*\", found {t:?}"
            ),
            PatternError::NoPrefix(t) => {
                write!(f, "expected a key pattern with a prefix of 1 byte or more, found {t:?}")
            }
        }
    }
}

/// One key pattern of 7.83.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyPattern {
    text: String,
    wildcard: bool,
}

impl KeyPattern {
    /// Parses a pattern text of the configuration (13.13).
    pub fn parse(text: &str, usage: PatternUse) -> Result<KeyPattern, PatternError> {
        let bytes = text.as_bytes();
        if bytes.is_empty() || bytes.len() > MAX_PATTERN_BYTES {
            return Err(PatternError::Grammar(text.to_owned()));
        }
        let last = bytes.len() - 1;
        for (i, &b) in bytes.iter().enumerate() {
            let printable = (b'!'..=b'~').contains(&b);
            let special = matches!(b, b'*' | b'?' | b'[' | b']' | b'\\');
            let final_star = b == b'*' && i == last;
            if !printable || (special && !final_star) {
                return Err(PatternError::Grammar(text.to_owned()));
            }
        }
        let wildcard = bytes[last] == b'*';
        if usage == PatternUse::Keys && wildcard && bytes.len() == 1 {
            return Err(PatternError::NoPrefix(text.to_owned()));
        }
        Ok(KeyPattern { text: text.to_owned(), wildcard })
    }

    /// The text of the pattern, as the configuration gives it. It is also the argument of `MATCH`.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// True when the pattern ends with `*`: a prefix pattern, valid for `scan` and `count`.
    pub fn is_prefix(&self) -> bool {
        self.wildcard
    }

    /// The prefix of a prefix pattern, or the whole key of an exact pattern.
    pub fn stem(&self) -> &[u8] {
        let b = self.text.as_bytes();
        if self.wildcard { &b[..b.len() - 1] } else { b }
    }

    /// True when the key matches: equal bytes, or a key that starts with the prefix. No fold of case.
    pub fn matches(&self, key: &[u8]) -> bool {
        if self.wildcard { key.starts_with(self.stem()) } else { key == self.stem() }
    }
}

/// The refusal of a key (7.83, PR3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRefusal {
    /// The key has 0 bytes or more than `MAX_KEY_BYTES`.
    Length,
    /// No pattern of `keys` matches the key.
    NotListed,
    /// The key matches a pattern of `redact`, in a query that reads the content of the key.
    Redacted,
    /// A key of a reply of SCAN does not start with the prefix of the pattern of the walk.
    OutsidePattern,
}

/// One key that a query can read. Only [`KeyLists`] makes it.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    bytes: Vec<u8>,
    redacted: bool,
}

impl Key {
    /// The bytes of the key: one bulk string of a command.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// True when a pattern of `redact` matches the key: Hune never reads its value.
    pub fn is_redacted(&self) -> bool {
        self.redacted
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The bytes of a key are data of the server: the debug text shows the length only.
        f.debug_struct("Key").field("len", &self.bytes.len()).field("redacted", &self.redacted).finish()
    }
}

/// The lists `keys` and `redact` of one source block (7.83).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyLists {
    keys: Vec<KeyPattern>,
    redact: Vec<KeyPattern>,
}

impl KeyLists {
    /// Makes the lists from the parsed patterns of the configuration.
    pub fn new(keys: Vec<KeyPattern>, redact: Vec<KeyPattern>) -> KeyLists {
        KeyLists { keys, redact }
    }

    /// The patterns of `keys`.
    pub fn keys(&self) -> &[KeyPattern] {
        &self.keys
    }

    /// The patterns of `redact`.
    pub fn redact(&self) -> &[KeyPattern] {
        &self.redact
    }

    /// True when a pattern of `redact` matches the key.
    pub fn is_redacted(&self, key: &[u8]) -> bool {
        self.redact.iter().any(|p| p.matches(key))
    }

    /// Checks one key of a query (7.83, PR3). `content` is true for `hash`, `list`, `set` and `zset`:
    /// such a query refuses a redacted key.
    pub fn check(&self, key: &[u8], content: bool) -> Result<Key, KeyRefusal> {
        if key.is_empty() || key.len() > super::limits::MAX_KEY_BYTES {
            return Err(KeyRefusal::Length);
        }
        if !self.keys.iter().any(|p| p.matches(key)) {
            return Err(KeyRefusal::NotListed);
        }
        let redacted = self.is_redacted(key);
        if content && redacted {
            return Err(KeyRefusal::Redacted);
        }
        Ok(Key { bytes: key.to_vec(), redacted })
    }

    /// The pattern of a query `scan` or `count`: an item of `keys` that ends with `*`, with the same text.
    pub fn scan_pattern(&self, text: &str) -> Option<&KeyPattern> {
        self.keys.iter().find(|p| p.is_prefix() && p.as_str() == text)
    }

    /// Admits one key of a reply of SCAN for the walk of `pattern` (7.85). A key outside the prefix is a
    /// fault of the server (`502 source_bad_response`). The key length has no cap here: the caps of 8f.7
    /// bound the reply.
    pub fn admit_scanned(&self, pattern: &KeyPattern, key: Vec<u8>) -> Result<Key, KeyRefusal> {
        if key.is_empty() || !pattern.matches(&key) {
            return Err(KeyRefusal::OutsidePattern);
        }
        let redacted = self.is_redacted(&key);
        Ok(Key { bytes: key, redacted })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pat(t: &str) -> KeyPattern {
        KeyPattern::parse(t, PatternUse::Keys).unwrap()
    }

    #[test]
    fn grammar_of_a_pattern() {
        assert!(KeyPattern::parse("rpc:ban:*", PatternUse::Keys).is_ok());
        assert!(KeyPattern::parse("hb:flow-a", PatternUse::Keys).is_ok());
        for bad in ["", "a b", "a*b*", "*a", "a?", "a[1]", "a\\*", "é*", "a\u{7f}"] {
            assert!(matches!(KeyPattern::parse(bad, PatternUse::Keys), Err(PatternError::Grammar(_))), "{bad}");
        }
        assert!(matches!(KeyPattern::parse("*", PatternUse::Keys), Err(PatternError::NoPrefix(_))));
        assert!(KeyPattern::parse("*", PatternUse::Redact).is_ok());
        assert!(KeyPattern::parse(&"a".repeat(513), PatternUse::Keys).is_err());
        assert!(KeyPattern::parse(&"a".repeat(512), PatternUse::Keys).is_ok());
    }

    #[test]
    fn match_is_bytes_with_no_fold() {
        let p = pat("rpc:ban:*");
        assert!(p.matches(b"rpc:ban:"));
        assert!(p.matches(b"rpc:ban:x*?"));
        assert!(!p.matches(b"RPC:ban:x"));
        assert!(!p.matches(b"rpc:ba"));
        let e = pat("hb:a");
        assert!(e.matches(b"hb:a"));
        assert!(!e.matches(b"hb:ab"));
    }

    #[test]
    fn lists_check_keys_and_redaction() {
        let lists = KeyLists::new(
            vec![pat("rpc:*"), pat("hb:a")],
            vec![KeyPattern::parse("rpc:token:*", PatternUse::Redact).unwrap()],
        );
        assert_eq!(lists.check(b"outside:1", false), Err(KeyRefusal::NotListed));
        assert_eq!(lists.check(b"", false), Err(KeyRefusal::Length));
        let k = lists.check(b"rpc:token:1", false).unwrap();
        assert!(k.is_redacted());
        assert_eq!(lists.check(b"rpc:token:1", true), Err(KeyRefusal::Redacted));
        assert!(!lists.check(b"rpc:ban:1", true).unwrap().is_redacted());
        assert!(lists.scan_pattern("rpc:*").is_some());
        assert!(lists.scan_pattern("hb:a").is_none());
        assert!(lists.scan_pattern("rpc:b*").is_none());
        let p = lists.scan_pattern("rpc:*").unwrap().clone();
        assert_eq!(lists.admit_scanned(&p, b"hb:a".to_vec()), Err(KeyRefusal::OutsidePattern));
        assert!(lists.admit_scanned(&p, b"rpc:token:9".to_vec()).unwrap().is_redacted());
    }

    #[test]
    fn debug_of_a_key_holds_no_byte() {
        let lists = KeyLists::new(vec![pat("s:*")], vec![]);
        let k = lists.check(b"s:secret-token", false).unwrap();
        assert!(!format!("{k:?}").contains("secret"));
    }
}
