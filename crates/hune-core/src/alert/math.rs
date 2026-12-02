// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text of a Math expression of an alert (23.16): the limits of the text, the lexer, the parser and the tree.
//!
//! [`parse`] reads one text. The lexer reads the text from the left and stops at its first fault. Then the parser
//! reads the tokens and stops at its first fault. A fault has a code of 4.37 and the column of the fault in the
//! text, in characters from 1 (22.6). The text has one line, so a fault has no line.
//!
//! The tree is the input of the evaluator of 23.15 and 23.17. This module does not compute a value.

use crate::error::ErrorCode;
use crate::limits::{MAX_MATH_BYTES, MAX_MATH_DEPTH, MAX_MATH_TOKENS};
use std::fmt;

/// A unary operator (23.15, precedence 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// `-`: the negation.
    Neg,
    /// `!`: 1 when the value is 0, else 0.
    Not,
}

/// A binary operator of 23.15.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// `||`
    Or,
    /// `&&`
    And,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`: the remainder of the truncated division.
    Rem,
    /// `**`: the function `pow`.
    Pow,
}

impl BinaryOp {
    /// Gives the text of the operator.
    pub fn as_str(self) -> &'static str {
        match self {
            BinaryOp::Or => "||",
            BinaryOp::And => "&&",
            BinaryOp::Eq => "==",
            BinaryOp::Ne => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::Le => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::Ge => ">=",
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Rem => "%",
            BinaryOp::Pow => "**",
        }
    }
}

/// A function of 23.17. Each function takes one argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// `abs`
    Abs,
    /// `ceil`
    Ceil,
    /// `floor`
    Floor,
    /// `round`: a half goes away from zero.
    Round,
    /// `log`: the natural logarithm.
    Log,
    /// `is_nan`
    IsNan,
    /// `is_inf`
    IsInf,
    /// `is_null`
    IsNull,
    /// `is_number`
    IsNumber,
}

impl Function {
    /// The nine functions, in the order of 23.17.
    pub const ALL: [Function; 9] = [
        Function::Abs,
        Function::Ceil,
        Function::Floor,
        Function::Round,
        Function::Log,
        Function::IsNan,
        Function::IsInf,
        Function::IsNull,
        Function::IsNumber,
    ];

    /// Gives the name of the function.
    pub fn as_str(self) -> &'static str {
        match self {
            Function::Abs => "abs",
            Function::Ceil => "ceil",
            Function::Floor => "floor",
            Function::Round => "round",
            Function::Log => "log",
            Function::IsNan => "is_nan",
            Function::IsInf => "is_inf",
            Function::IsNull => "is_null",
            Function::IsNumber => "is_number",
        }
    }

    /// Reads a name. Only the nine names in lower case are functions (L5).
    pub fn parse(name: &str) -> Option<Function> {
        Function::ALL.into_iter().find(|f| f.as_str() == name)
    }
}

/// A `$REF` of a Math text: the name of the ref and the column of its `$`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathRef {
    /// The name after `$`. It matches the ref grammar of 4.3.
    pub name: String,
    /// The column of the `$` in the text, in characters from 1.
    pub column: u32,
}

/// A node of the tree of a Math text.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// A number of the text: its nearest double. It is finite (L3).
    Number(f64),
    /// A `$REF`.
    Ref(MathRef),
    /// A unary operator and its operand.
    Unary(UnaryOp, Box<Node>),
    /// A binary operator and its two operands.
    Binary(BinaryOp, Box<Node>, Box<Node>),
    /// A function and its argument.
    Call(Function, Box<Node>),
}

impl fmt::Display for Node {
    /// Writes the tree in the prefix notation of 23.29: `(+ $A (* 2 3))`, `(neg $A)`, `(! $A)`, `(abs $A)`. A number is
    /// the shortest text of its double (4.38, rule 9).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Number(v) => f.write_str(&crate::document::canonical::number_text(*v)),
            Node::Ref(r) => write!(f, "${}", r.name),
            Node::Unary(UnaryOp::Neg, a) => write!(f, "(neg {a})"),
            Node::Unary(UnaryOp::Not, a) => write!(f, "(! {a})"),
            Node::Binary(op, l, r) => write!(f, "({} {l} {r})", op.as_str()),
            Node::Call(func, a) => write!(f, "({} {a})", func.as_str()),
        }
    }
}

/// A Math text that passed the checks of 23.16: the tree and the `$REF` of the text in text order.
#[derive(Debug, Clone, PartialEq)]
pub struct MathTree {
    /// The tree of the text.
    pub root: Node,
    /// Each `$REF` of the text, in text order. A name can occur more than one time.
    pub refs: Vec<MathRef>,
}

/// The first fault of a Math text (23.16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathFault {
    /// `out_of_range`, `too_large`, `too_deep` or `bad_format`.
    pub code: ErrorCode,
    /// The column of the fault in characters from 1. `None` for a text that is empty or too large (rule 1).
    pub column: Option<u32>,
    /// One English sentence.
    pub message: String,
}

impl MathFault {
    fn at(code: ErrorCode, column: u32, message: impl Into<String>) -> MathFault {
        MathFault { code, column: Some(column), message: message.into() }
    }
}

/// The kind of a token.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Number(f64),
    Ref,
    Function(Function),
    Op(BinaryOp),
    /// `!`: a unary operator only.
    Bang,
    Open,
    Close,
}

/// A token with its place: the column of its first character and its range of bytes.
#[derive(Debug, Clone, Copy)]
struct Token {
    tok: Tok,
    column: u32,
    start: usize,
    end: usize,
}

/// Tells if a text is a ref of the grammar of 4.3: `^[A-Za-z][A-Za-z0-9_]{0,15}$`.
fn is_ref_name(s: &str) -> bool {
    crate::document::is_valid_query_ref(s)
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Gives each name after a `$` of a text, in text order: the longest run of `[A-Za-z0-9_]` after the `$` (L4). The
/// run can be empty, and it can break the ref grammar. The rule X7 of 23.22 reads these names whatever the result of
/// the checks of the text.
pub fn dollar_names(text: &str) -> impl Iterator<Item = &str> {
    let b = text.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() {
            if b[i] == b'$' {
                let start = i + 1;
                let mut end = start;
                while end < b.len() && is_word_byte(b[end]) {
                    end += 1;
                }
                i = end;
                return text.get(start..end);
            }
            i += 1;
        }
        None
    })
}

/// The lexer of 23.16, rules L1 to L7.
fn lex(text: &str) -> Result<Vec<Token>, MathFault> {
    let b = text.as_bytes();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0usize;
    // The column of the byte `i`. A token holds ASCII characters only, and the lexer stops at the first character
    // outside ASCII (L6). Thus the bytes before a place that the lexer reads are ASCII: one byte is one character.
    let column_of = |i: usize| -> u32 {
        debug_assert!(text.get(..i).is_some_and(str::is_ascii));
        u32::try_from(i + 1).unwrap_or(u32::MAX)
    };
    while i < b.len() {
        let c = b[i];
        let column = column_of(i);
        if c == b' ' {
            i += 1;
            continue;
        }
        let start = i;
        let tok = if c.is_ascii_digit() {
            let (value, end) = lex_number(text, i, column_of)?;
            i = end;
            Tok::Number(value)
        } else if c == b'$' {
            let mut end = i + 1;
            while end < b.len() && is_word_byte(b[end]) {
                end += 1;
            }
            let name = text.get(i + 1..end).unwrap_or_default();
            if !is_ref_name(name) {
                return Err(MathFault::at(
                    ErrorCode::BadFormat,
                    column,
                    "a $ must be followed by a ref of 1 to 16 characters that matches ^[A-Za-z][A-Za-z0-9_]{0,15}$ (L4)",
                ));
            }
            i = end;
            Tok::Ref
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let mut end = i + 1;
            while end < b.len() && is_word_byte(b[end]) {
                end += 1;
            }
            let name = text.get(i..end).unwrap_or_default();
            let Some(function) = Function::parse(name) else {
                return Err(MathFault::at(
                    ErrorCode::BadFormat,
                    column,
                    format!(
                        "{} is not a function; the functions are abs, ceil, floor, round, log, is_nan, is_inf, is_null \
                         and is_number (L5)",
                        crate::document::read::quoted(name)
                    ),
                ));
            };
            i = end;
            Tok::Function(function)
        } else {
            let two = b.get(i..i + 2).unwrap_or_default();
            let op2 = match two {
                b"**" => Some(BinaryOp::Pow),
                b"<=" => Some(BinaryOp::Le),
                b">=" => Some(BinaryOp::Ge),
                b"==" => Some(BinaryOp::Eq),
                b"!=" => Some(BinaryOp::Ne),
                b"&&" => Some(BinaryOp::And),
                b"||" => Some(BinaryOp::Or),
                _ => None,
            };
            if let Some(op) = op2 {
                i += 2;
                Tok::Op(op)
            } else {
                let tok = match c {
                    b'+' => Tok::Op(BinaryOp::Add),
                    b'-' => Tok::Op(BinaryOp::Sub),
                    b'*' => Tok::Op(BinaryOp::Mul),
                    b'/' => Tok::Op(BinaryOp::Div),
                    b'%' => Tok::Op(BinaryOp::Rem),
                    b'<' => Tok::Op(BinaryOp::Lt),
                    b'>' => Tok::Op(BinaryOp::Gt),
                    b'!' => Tok::Bang,
                    b'(' => Tok::Open,
                    b')' => Tok::Close,
                    _ => {
                        let shown = text.get(i..).and_then(|r| r.chars().next()).unwrap_or('?');
                        return Err(MathFault::at(
                            ErrorCode::BadFormat,
                            column,
                            format!("the character U+{:04X} is not permitted in a Math text (L6)", shown as u32),
                        ));
                    }
                };
                i += 1;
                tok
            }
        };
        if tokens.len() == MAX_MATH_TOKENS {
            return Err(MathFault::at(
                ErrorCode::TooLarge,
                column,
                format!(
                    "a Math text must have at most {MAX_MATH_TOKENS} tokens; this is the token {}",
                    MAX_MATH_TOKENS + 1
                ),
            ));
        }
        tokens.push(Token { tok, column, start, end: i });
    }
    Ok(tokens)
}

/// Reads a number at byte `i` (L2, L3). Gives its double and the end of its bytes.
fn lex_number(text: &str, i: usize, column_of: impl Fn(usize) -> u32) -> Result<(f64, usize), MathFault> {
    let b = text.as_bytes();
    let digit = |k: usize| b.get(k).is_some_and(u8::is_ascii_digit);
    let mut end = i + 1;
    // int = "0" / ( %x31-39 *DIGIT )
    if b[i] != b'0' {
        while digit(end) {
            end += 1;
        }
    }
    // frac = "." 1*DIGIT
    if b.get(end) == Some(&b'.') && digit(end + 1) {
        end += 2;
        while digit(end) {
            end += 1;
        }
    }
    // exp = ( "e" / "E" ) [ "+" / "-" ] 1*DIGIT
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        if digit(end + 1 + sign) {
            end += 2 + sign;
            while digit(end) {
                end += 1;
            }
        }
    }
    if let Some(&next) = b.get(end)
        && (next.is_ascii_alphanumeric() || matches!(next, b'_' | b'.' | b'$'))
    {
        return Err(MathFault::at(
            ErrorCode::BadFormat,
            column_of(end),
            "a number must not be followed by a digit, a letter, _, . or $ (L2)",
        ));
    }
    let digits = text.get(i..end).unwrap_or_default();
    match digits.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok((v, end)),
        _ => Err(MathFault::at(
            ErrorCode::OutOfRange,
            column_of(i),
            format!("the number {digits} is outside the range of a double (L3)"),
        )),
    }
}

/// The parser of 23.16, rules P1 to P3.
struct Parser<'a> {
    text: &'a str,
    tokens: &'a [Token],
    next: usize,
    depth: usize,
    /// The column after the end of the text: the place of a fault at the end (P1).
    end_column: u32,
    refs: Vec<MathRef>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.next).copied()
    }

    /// The fault of P1 at the next token, or at the end of the text.
    fn unexpected(&self, wanted: &str) -> MathFault {
        match self.peek() {
            Some(t) => MathFault::at(
                ErrorCode::BadFormat,
                t.column,
                format!(
                    "{} is not permitted here; the grammar needs {wanted} (P1)",
                    crate::document::read::quoted(self.text.get(t.start..t.end).unwrap_or_default())
                ),
            ),
            None => MathFault::at(
                ErrorCode::BadFormat,
                self.end_column,
                format!("the text ends where the grammar needs {wanted} (P1)"),
            ),
        }
    }

    /// Takes the next token when it is one of the binary operators of `ops`.
    fn take_op(&mut self, ops: &[BinaryOp]) -> Option<BinaryOp> {
        match self.peek() {
            Some(Token { tok: Tok::Op(op), .. }) if ops.contains(&op) => {
                self.next += 1;
                Some(op)
            }
            _ => None,
        }
    }

    /// One level of left-associative binary operators over the level `below`.
    fn left(&mut self, ops: &[BinaryOp], below: fn(&mut Self) -> Result<Node, MathFault>) -> Result<Node, MathFault> {
        let mut node = below(self)?;
        while let Some(op) = self.take_op(ops) {
            let right = below(self)?;
            node = Node::Binary(op, Box::new(node), Box::new(right));
        }
        Ok(node)
    }

    fn or_expr(&mut self) -> Result<Node, MathFault> {
        self.left(&[BinaryOp::Or], Self::and_expr)
    }

    fn and_expr(&mut self) -> Result<Node, MathFault> {
        self.left(&[BinaryOp::And], Self::eq_expr)
    }

    fn eq_expr(&mut self) -> Result<Node, MathFault> {
        self.left(&[BinaryOp::Eq, BinaryOp::Ne], Self::rel_expr)
    }

    fn rel_expr(&mut self) -> Result<Node, MathFault> {
        self.left(&[BinaryOp::Lt, BinaryOp::Le, BinaryOp::Gt, BinaryOp::Ge], Self::add_expr)
    }

    fn add_expr(&mut self) -> Result<Node, MathFault> {
        self.left(&[BinaryOp::Add, BinaryOp::Sub], Self::mul_expr)
    }

    fn mul_expr(&mut self) -> Result<Node, MathFault> {
        self.left(&[BinaryOp::Mul, BinaryOp::Div, BinaryOp::Rem], Self::unary)
    }

    /// `unary = ( "-" / "!" ) unary / power`. The limit of the tokens bounds the nest (P3).
    fn unary(&mut self) -> Result<Node, MathFault> {
        let op = match self.peek().map(|t| t.tok) {
            Some(Tok::Op(BinaryOp::Sub)) => Some(UnaryOp::Neg),
            Some(Tok::Bang) => Some(UnaryOp::Not),
            _ => None,
        };
        match op {
            Some(op) => {
                self.next += 1;
                Ok(Node::Unary(op, Box::new(self.unary()?)))
            }
            None => self.power(),
        }
    }

    /// `power = primary [ "**" unary ]`: `**` is right-associative, and its right operand can have a sign.
    fn power(&mut self) -> Result<Node, MathFault> {
        let base = self.primary()?;
        if self.take_op(&[BinaryOp::Pow]).is_some() {
            let exponent = self.unary()?;
            return Ok(Node::Binary(BinaryOp::Pow, Box::new(base), Box::new(exponent)));
        }
        Ok(base)
    }

    /// Takes a `(` and adds 1 to the depth (P2).
    fn open(&mut self) -> Result<(), MathFault> {
        match self.peek() {
            Some(t) if t.tok == Tok::Open => {
                self.depth += 1;
                if self.depth > MAX_MATH_DEPTH {
                    return Err(MathFault::at(
                        ErrorCode::TooDeep,
                        t.column,
                        format!("a Math text must have a depth of ( of at most {MAX_MATH_DEPTH} (P2)"),
                    ));
                }
                self.next += 1;
                Ok(())
            }
            _ => Err(self.unexpected("(")),
        }
    }

    /// Takes a `)` and removes 1 from the depth.
    fn close(&mut self) -> Result<(), MathFault> {
        match self.peek() {
            Some(t) if t.tok == Tok::Close => {
                self.depth -= 1;
                self.next += 1;
                Ok(())
            }
            _ => Err(self.unexpected("an operator or )")),
        }
    }

    /// `primary = number / ref / call / "(" or-expr ")"`.
    fn primary(&mut self) -> Result<Node, MathFault> {
        let Some(t) = self.peek() else { return Err(self.unexpected("a number, a $REF, a function or (")) };
        match t.tok {
            Tok::Number(v) => {
                self.next += 1;
                Ok(Node::Number(v))
            }
            Tok::Ref => {
                self.next += 1;
                let name = self.text.get(t.start + 1..t.end).unwrap_or_default().to_owned();
                let r = MathRef { name, column: t.column };
                self.refs.push(r.clone());
                Ok(Node::Ref(r))
            }
            Tok::Function(function) => {
                self.next += 1;
                self.open()?;
                let argument = self.or_expr()?;
                self.close()?;
                Ok(Node::Call(function, Box::new(argument)))
            }
            Tok::Open => {
                self.open()?;
                let inner = self.or_expr()?;
                self.close()?;
                Ok(inner)
            }
            Tok::Op(_) | Tok::Bang | Tok::Close => Err(self.unexpected("a number, a $REF, a function or (")),
        }
    }
}

/// Checks a Math text with the rules 1 to 5 of 23.16, and gives its tree and its `$REF` in text order.
///
/// Rule 1 comes first: an empty text gives `out_of_range`, and a text of more than `MAX_MATH_BYTES` bytes gives
/// `too_large`, both with no column. Then the lexer and the parser give the first fault with its column. A text with
/// no `$REF` gives `bad_format` at the column 1 (rule 5). Rule 4, the names of the refs, needs the alert: the caller
/// checks it with [`MathTree::refs`].
pub fn parse(text: &str) -> Result<MathTree, MathFault> {
    if text.is_empty() {
        return Err(MathFault {
            code: ErrorCode::OutOfRange,
            column: None,
            message: "expression must have 1 to 1024 bytes; value 0 bytes".to_owned(),
        });
    }
    if text.len() > MAX_MATH_BYTES {
        return Err(MathFault {
            code: ErrorCode::TooLarge,
            column: None,
            message: format!("expression must have at most {MAX_MATH_BYTES} bytes; value {} bytes", text.len()),
        });
    }
    let tokens = lex(text)?;
    let end_column = u32::try_from(text.chars().count() + 1).unwrap_or(u32::MAX);
    let mut p = Parser { text, tokens: &tokens, next: 0, depth: 0, end_column, refs: Vec::new() };
    let root = p.or_expr()?;
    if p.next < tokens.len() {
        return Err(p.unexpected("the end of the text or an operator"));
    }
    if p.refs.is_empty() {
        return Err(MathFault::at(
            ErrorCode::BadFormat,
            1,
            "a Math text must name one ref or more with $REF: a constant cannot tell the state of a source (23.16)",
        ));
    }
    Ok(MathTree { root, refs: p.refs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(text: &str) -> String {
        parse(text).unwrap_or_else(|e| panic!("{text}: {e:?}")).root.to_string()
    }

    fn fault(text: &str) -> (ErrorCode, Option<u32>) {
        let e = parse(text).expect_err(text);
        (e.code, e.column)
    }

    #[test]
    fn the_dollar_names_follow_l4() {
        let names: Vec<&str> = dollar_names("$C * (${B} == $1x + $) $long_name_9").collect();
        assert_eq!(names, ["C", "", "1x", "", "long_name_9"]);
    }

    #[test]
    fn the_refs_come_in_text_order_with_their_column() {
        let t = parse("$C * ($B == 1) + $C").unwrap();
        let refs: Vec<(&str, u32)> = t.refs.iter().map(|r| (r.name.as_str(), r.column)).collect();
        assert_eq!(refs, [("C", 1), ("B", 7), ("C", 18)]);
    }

    #[test]
    fn a_two_character_operator_comes_first() {
        assert_eq!(tree("$A<=1"), "(<= $A 1)");
        assert_eq!(tree("$A**2"), "(** $A 2)");
        assert_eq!(tree("!$A != 1"), "(!= (! $A) 1)");
        assert_eq!(fault("$A & 1"), (ErrorCode::BadFormat, Some(4)));
        assert_eq!(fault("$A | 1"), (ErrorCode::BadFormat, Some(4)));
        assert_eq!(fault("$A\t+ 1"), (ErrorCode::BadFormat, Some(3)));
    }

    #[test]
    fn numbers_follow_the_grammar() {
        assert_eq!(tree("$A + 0.5"), "(+ $A 0.5)");
        assert_eq!(tree("$A + 1E-2"), "(+ $A 0.01)");
        assert_eq!(tree("$A + 2e+3"), "(+ $A 2000)");
        assert_eq!(tree("$A + 1e-400"), "(+ $A 0)");
        assert_eq!(fault("$A + 1e"), (ErrorCode::BadFormat, Some(7)));
        assert_eq!(fault("$A + 1_000"), (ErrorCode::BadFormat, Some(7)));
        assert_eq!(fault("$A + 1$B"), (ErrorCode::BadFormat, Some(7)));
        assert_eq!(fault("1.5.5 + $A"), (ErrorCode::BadFormat, Some(4)));
    }

    #[test]
    fn the_empty_and_the_long_text() {
        assert_eq!(fault(""), (ErrorCode::OutOfRange, None));
        assert_eq!(fault(&format!("$A{}", " ".repeat(1023))), (ErrorCode::TooLarge, None));
        assert!(parse(&format!("$A{}", " ".repeat(1022))).is_ok());
    }

    #[test]
    fn a_column_counts_characters() {
        // The lexer stops at the first character outside ASCII, so the text before it has one byte per character.
        assert_eq!(fault("$A + ü + é"), (ErrorCode::BadFormat, Some(6)));
    }

    #[test]
    fn the_depth_counts_a_call_too() {
        let ok = format!("{}$A{}", "abs(".repeat(32), ")".repeat(32));
        assert!(parse(&ok).is_ok());
        let deep = format!("{}abs($A){}", "(".repeat(32), ")".repeat(32));
        assert_eq!(fault(&deep), (ErrorCode::TooDeep, Some(36)));
    }
}
