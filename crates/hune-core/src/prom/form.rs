// SPDX-License-Identifier: MIT OR Apache-2.0
//! The three forms of the query of a variable (7.56). The query is not PromQL: this reader works on the tokens of
//! the lexer. Blanks and comments can stand between the tokens.

use crate::prom::lexer::{MatcherOp, Token, TokenKind};

/// The most matchers in the block of a selector (7.56).
pub const MAX_SELECTOR_MATCHERS: usize = 32;
/// The most bytes of a label (7.56).
pub const MAX_LABEL_BYTES: usize = 1024;

/// A form of 7.56. The numbers are indexes in the token list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `label_names()`.
    LabelNames,
    /// `label_values(<label>)` and `label_values(<selector>, <label>)`.
    LabelValues {
        /// The token of the label.
        label: usize,
        /// The first and the last token of the selector.
        selector: Option<(usize, usize)>,
    },
}

/// A fault of the form: the token where it is, and the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormFault {
    /// The index of the token, or `None` when the text ends too soon.
    pub token: Option<usize>,
    /// The English message.
    pub message: &'static str,
}

/// Tells if a word is a label of 7.56: `^[A-Za-z_][A-Za-z0-9_]{0,1023}$`.
pub fn is_label(word: &str) -> bool {
    let b = word.as_bytes();
    !b.is_empty()
        && b.len() <= MAX_LABEL_BYTES
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

struct Cursor<'a> {
    src: &'a str,
    tokens: &'a [Token],
    sig: Vec<usize>,
    at: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<usize> {
        self.sig.get(self.at).copied()
    }

    fn kind(&self) -> Option<TokenKind> {
        self.peek().map(|i| self.tokens[i].kind)
    }

    fn text(&self) -> &str {
        self.peek().map_or("", |i| self.tokens[i].text(self.src))
    }

    fn is_punct(&self, p: &str) -> bool {
        self.kind() == Some(TokenKind::Punct) && self.text() == p
    }

    fn fault(&self, message: &'static str) -> FormFault {
        FormFault { token: self.peek(), message }
    }
}

/// Reads the tokens of a variable query. It gives the form, or the first fault.
///
/// # Errors
///
/// A text that is not one of the three forms of 7.56.
pub fn parse_form(src: &str, tokens: &[Token]) -> Result<Form, FormFault> {
    let sig: Vec<usize> = tokens.iter().enumerate().filter(|(_, t)| !t.kind.is_trivia()).map(|(i, _)| i).collect();
    let mut c = Cursor { src, tokens, sig, at: 0 };
    let form = match (c.kind(), c.text()) {
        (Some(TokenKind::Word), "label_names") => {
            c.at += 1;
            expect_punct(&mut c, "(", "label_names needs a (")?;
            expect_punct(&mut c, ")", "label_names takes no argument")?;
            Form::LabelNames
        }
        (Some(TokenKind::Word), "label_values") => {
            c.at += 1;
            expect_punct(&mut c, "(", "label_values needs a (")?;
            label_values(&mut c)?
        }
        _ => return Err(c.fault("the query must be label_names() or label_values(...)")),
    };
    match c.peek() {
        None => Ok(form),
        Some(_) => Err(c.fault("the query has text after its last )")),
    }
}

fn expect_punct(c: &mut Cursor<'_>, p: &str, message: &'static str) -> Result<(), FormFault> {
    if c.is_punct(p) {
        c.at += 1;
        Ok(())
    } else {
        Err(c.fault(message))
    }
}

fn label_values(c: &mut Cursor<'_>) -> Result<Form, FormFault> {
    let first = c.peek();
    let mut last = None;
    let mut metric = false;
    if c.kind() == Some(TokenKind::Word) {
        metric = true;
        last = c.peek();
        c.at += 1;
    }
    if c.is_punct("{") {
        block(c)?;
        last = c.sig.get(c.at - 1).copied();
    } else if !metric {
        return Err(c.fault("label_values needs a label or a selector"));
    }
    // One word and then `)` is the form with a label only.
    if metric && last == first && c.is_punct(")") {
        let label = first.unwrap_or(0);
        if !is_label(c.tokens[label].text(c.src)) {
            return Err(FormFault {
                token: Some(label),
                message: "the label must match [A-Za-z_][A-Za-z0-9_]* and have 1024 bytes at most",
            });
        }
        c.at += 1;
        return Ok(Form::LabelValues { label, selector: None });
    }
    expect_punct(c, ",", "the selector must be followed by , and a label")?;
    if c.kind() != Some(TokenKind::Word) {
        return Err(c.fault("the label must be a word"));
    }
    let label = c.peek().unwrap_or(0);
    if !is_label(c.text()) {
        return Err(c.fault("the label must match [A-Za-z_][A-Za-z0-9_]* and have 1024 bytes at most"));
    }
    c.at += 1;
    expect_punct(c, ")", "the label must be followed by )")?;
    match (first, last) {
        (Some(a), Some(b)) => Ok(Form::LabelValues { label, selector: Some((a, b)) }),
        _ => Err(c.fault("label_values needs a selector")),
    }
}

/// Reads `{ matcher, ... }`. The cursor is on the `{`.
fn block(c: &mut Cursor<'_>) -> Result<(), FormFault> {
    c.at += 1;
    let mut count = 0usize;
    loop {
        if c.is_punct("}") {
            if count == 0 {
                return Err(c.fault("the block of a selector needs 1 matcher at least"));
            }
            c.at += 1;
            return Ok(());
        }
        if !matches!(c.kind(), Some(TokenKind::Word | TokenKind::String)) {
            return Err(c.fault("a matcher starts with a label name"));
        }
        c.at += 1;
        if c.kind() != Some(TokenKind::Operator) || MatcherOp::parse(c.text()).is_none() {
            return Err(c.fault("a matcher needs one of the operators =, !=, =~ and !~"));
        }
        c.at += 1;
        if !matches!(c.kind(), Some(TokenKind::String | TokenKind::RawString)) {
            return Err(c.fault("the value of a matcher must be a string"));
        }
        c.at += 1;
        count += 1;
        if count > MAX_SELECTOR_MATCHERS {
            return Err(c.fault("a selector has 32 matchers at most"));
        }
        if c.is_punct(",") {
            c.at += 1;
        } else if !c.is_punct("}") {
            return Err(c.fault("two matchers are separated by ,"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prom::lexer::lex_all;

    fn form(t: &str) -> Result<Form, FormFault> {
        parse_form(t, &lex_all(t))
    }

    #[test]
    fn the_three_forms() {
        assert_eq!(form("label_names()"), Ok(Form::LabelNames));
        assert!(matches!(form("label_values(job)"), Ok(Form::LabelValues { selector: None, .. })));
        assert!(matches!(form("label_values(up, job)"), Ok(Form::LabelValues { selector: Some(_), .. })));
        assert!(matches!(form("label_values(up{a=\"b\"}, job)"), Ok(Form::LabelValues { selector: Some(_), .. })));
        assert!(matches!(form("label_values({a=\"b\",}, job)"), Ok(Form::LabelValues { selector: Some(_), .. })));
        assert!(matches!(form(" label_values( # c\n up , job ) # d"), Ok(Form::LabelValues { .. })));
    }

    #[test]
    fn the_faults() {
        for t in [
            "",
            "label_names",
            "label_names(x)",
            "label_values()",
            "label_values(up{}, job)",
            "label_values(up, )",
            "label_values(up, job) x",
            "label_values(up{a=1}, job)",
            "label_values(up{a=\"b\" c=\"d\"}, job)",
            "label_values(a:b)",
            "label_values(up, a:b)",
            "label_values(up, \"a\")",
            "metrics(x)",
            "label_values(up",
        ] {
            assert!(form(t).is_err(), "{t:?}");
        }
        let many = format!("label_values(up{{{}}}, job)", vec!["a=\"b\""; 33].join(","));
        assert!(form(&many).is_err());
        let ok = format!("label_values(up{{{}}}, job)", vec!["a=\"b\""; 32].join(","));
        assert!(form(&ok).is_ok());
    }

    #[test]
    fn the_label_grammar() {
        assert!(is_label("_a1"));
        assert!(!is_label(""));
        assert!(!is_label("1a"));
        assert!(!is_label("a:b"));
        assert!(is_label(&"a".repeat(1024)));
        assert!(!is_label(&"a".repeat(1025)));
    }
}
