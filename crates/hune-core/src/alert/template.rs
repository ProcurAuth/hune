// SPDX-License-Identifier: MIT OR Apache-2.0
//! The template of the members `message` and `series_line` of an alert (22.2, 28.3 rules 20 to 28), and the worst
//! case of its length.
//!
//! The functions are pure. They read no clock, no configuration and no I/O. The validator of the alert uses them at
//! save. The renderer of the engine and the page use the same functions and the same constants, so the server and
//! the page give the same sizes (AL-V73 to AL-V76).
//!
//! - [`parse`] reads the text of a template. It refuses each fault of rule 21 and each name that rule 23 does not
//!   give for the member (rule 22). It never repairs a template.
//! - [`worst_message_units`] and [`worst_line_units`] give the longest text that a template can make for a type
//!   of channel (rule 27). [`LengthFault`] is the breach of rule 28.
//!
//! A unit is a UTF-16 code unit (28.1). The text of the author counts as it is. Each variable counts at its bound.

use super::message::{ChannelType, DISCORD_LIMIT, TELEGRAM_LIMIT, units};

/// The member that holds a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Member {
    /// `message`: the header of a text (22.2). It can hold LF (U+000A).
    Message,
    /// `series_line`: the line of each listed series (22.2). It holds no control character.
    SeriesLine,
}

impl Member {
    /// The name of the member of the document.
    pub fn name(self) -> &'static str {
        match self {
            Member::Message => "message",
            Member::SeriesLine => "series_line",
        }
    }

    /// The JSON pointer of the member.
    pub fn pointer(self) -> &'static str {
        match self {
            Member::Message => "/message",
            Member::SeriesLine => "/series_line",
        }
    }
}

/// A variable of a template (28.3 rule 23). `label.<name>` holds the name of the label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variable<'a> {
    /// `{{title}}`: the title of the alert.
    Title,
    /// `{{uid}}`: the uid.
    Uid,
    /// `{{word}}`: the word of the row.
    Word,
    /// `{{step}}`: `<k> of <n>`.
    Step,
    /// `{{since}}`: the time at which the incident opened.
    Since,
    /// `{{at}}`: the time of the first attempt of the row.
    At,
    /// `{{link}}`: the link of the alert.
    Link,
    /// `{{count}}`: the number of series that the message can list.
    Count,
    /// `{{max}}`: the value text of the first series of the list.
    Max,
    /// `{{max_key}}`: the key of the first series of the list.
    MaxKey,
    /// `{{level}}`: the level of the incident (`message`) or of the series (`series_line`).
    Level,
    /// `{{key}}`: the key of the series (`series_line` only).
    Key,
    /// `{{value}}`: the value text of the series (`series_line` only).
    Value,
    /// `{{raw}}`: the last value as a JSON number (`series_line` only).
    Raw,
    /// `{{unit}}`: the member `unit` of the alert (`series_line` only).
    Unit,
    /// `{{label.<name>}}`: the value of a label of the series (`series_line` only).
    Label(&'a str),
}

/// The longest name of a label (28.3 rule 23).
pub const MAX_LABEL_NAME_CHARS: usize = 64;

/// Tells if `name` matches `^[A-Za-z_][A-Za-z0-9_]{0,63}$`, the name of a label.
pub fn is_label_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.len() <= MAX_LABEL_NAME_CHARS
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl<'a> Variable<'a> {
    /// Reads the name inside `{{` and `}}`. `None` for a name that rule 23 does not list, and for a label name that
    /// breaks its grammar.
    pub fn parse(name: &'a str) -> Option<Variable<'a>> {
        Some(match name {
            "title" => Variable::Title,
            "uid" => Variable::Uid,
            "word" => Variable::Word,
            "step" => Variable::Step,
            "since" => Variable::Since,
            "at" => Variable::At,
            "link" => Variable::Link,
            "count" => Variable::Count,
            "max" => Variable::Max,
            "max_key" => Variable::MaxKey,
            "level" => Variable::Level,
            "key" => Variable::Key,
            "value" => Variable::Value,
            "raw" => Variable::Raw,
            "unit" => Variable::Unit,
            other => Variable::Label(other.strip_prefix("label.").filter(|n| is_label_name(n))?),
        })
    }

    /// The name inside `{{` and `}}`, for a message.
    pub fn name(&self) -> String {
        match self {
            Variable::Title => "title".to_owned(),
            Variable::Uid => "uid".to_owned(),
            Variable::Word => "word".to_owned(),
            Variable::Step => "step".to_owned(),
            Variable::Since => "since".to_owned(),
            Variable::At => "at".to_owned(),
            Variable::Link => "link".to_owned(),
            Variable::Count => "count".to_owned(),
            Variable::Max => "max".to_owned(),
            Variable::MaxKey => "max_key".to_owned(),
            Variable::Level => "level".to_owned(),
            Variable::Key => "key".to_owned(),
            Variable::Value => "value".to_owned(),
            Variable::Raw => "raw".to_owned(),
            Variable::Unit => "unit".to_owned(),
            Variable::Label(name) => format!("label.{name}"),
        }
    }

    /// Tells if the variable is in the list of the member (28.3 rule 23). The first group is for both members. The
    /// second group, `key`, `value`, `raw`, `unit` and `label.<name>`, is for `series_line` only.
    pub fn applies_to(&self, member: Member) -> bool {
        match self {
            Variable::Key | Variable::Value | Variable::Raw | Variable::Unit | Variable::Label(_) => {
                member == Member::SeriesLine
            }
            _ => true,
        }
    }
}

/// One part of a template: a text of the author, or a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part<'a> {
    /// A text of the author. Hune never escapes it (28.3 rule 26).
    Text(&'a str),
    /// A variable.
    Variable(Variable<'a>),
}

/// A template that passed [`parse`]: its parts in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template<'a> {
    /// The parts. A text part is never empty.
    pub parts: Vec<Part<'a>>,
}

/// The cause of a fault of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaultKind {
    /// A `{{` that does not start a variable (rule 21): no name, a space or another character inside, or no `}}`.
    NoVariable,
    /// A `}}` outside a variable (rule 21).
    StrayClose,
    /// A name that rule 23 does not list. The text is the name as written.
    UnknownName(String),
    /// A name that rule 23 lists for the other member. The text is the name.
    OtherMember(String),
}

/// A fault of a template with its place: the `{{` or the `}}` that is at fault, in the text of the member (22.6
/// rule 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The line of the place, from 1. A line ends at LF.
    pub line: u32,
    /// The column of the place in characters, from 1.
    pub column: u32,
    /// The cause.
    pub kind: FaultKind,
}

impl Fault {
    /// The sentence of the error `bad_format` (23.25). It names the variable when there is one.
    pub fn message(&self, member: Member) -> String {
        let name = member.name();
        match &self.kind {
            FaultKind::NoVariable => {
                format!(
                    "{name} has a {{{{ that does not start a variable; a variable is {{{{name}}}} with no space inside"
                )
            }
            FaultKind::StrayClose => format!("{name} has a }}}} outside a variable"),
            FaultKind::UnknownName(n) => {
                format!("{name} has the variable {{{{{n}}}}} that is not in the list of 28.3 rule 23")
            }
            FaultKind::OtherMember(n) => {
                format!("{name} has the variable {{{{{n}}}}} that is for series_line only (28.3 rule 23)")
            }
        }
    }
}

/// The line and the column of the byte `at` in `text`, from 1. The column counts characters.
fn place(text: &str, at: usize) -> (u32, u32) {
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (u32::try_from(line).unwrap_or(u32::MAX), u32::try_from(column).unwrap_or(u32::MAX))
}

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.'
}

/// Reads the text of a template (28.3 rules 21 to 23). A variable is `{{`, a name and `}}`, with no space inside. The
/// name is a run of ASCII letters, digits, `_` and `.`. A `{{` that does not start a variable, and a `}}` outside a
/// variable, are faults. A name that rule 23 does not give for `member` is a fault. The function gives the first
/// fault, and it never repairs the text. It does not check the length or the control characters: the member check of
/// the document does.
pub fn parse(text: &str, member: Member) -> Result<Template<'_>, Fault> {
    let bytes = text.as_bytes();
    let fault = |at: usize, kind: FaultKind| {
        let (line, column) = place(text, at);
        Fault { line, column, kind }
    };
    let mut parts = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < bytes.len() {
        let pair = |b: u8| bytes[i] == b && bytes.get(i + 1) == Some(&b);
        if pair(b'{') {
            let name_at = i + 2;
            let mut end = name_at;
            while end < bytes.len() && is_name_byte(bytes[end]) {
                end += 1;
            }
            if end == name_at || !(bytes.get(end) == Some(&b'}') && bytes.get(end + 1) == Some(&b'}')) {
                return Err(fault(i, FaultKind::NoVariable));
            }
            let name = &text[name_at..end];
            let Some(variable) = Variable::parse(name) else {
                return Err(fault(i, FaultKind::UnknownName(name.to_owned())));
            };
            if !variable.applies_to(member) {
                return Err(fault(i, FaultKind::OtherMember(name.to_owned())));
            }
            if start < i {
                parts.push(Part::Text(&text[start..i]));
            }
            parts.push(Part::Variable(variable));
            i = end + 2;
            start = i;
        } else if pair(b'}') {
            return Err(fault(i, FaultKind::StrayClose));
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        parts.push(Part::Text(&text[start..]));
    }
    Ok(Template { parts })
}

// ------------------------------------------------------------------ the worst case of the length (28.3 rule 27)

/// The units that stay with a Message: `until:` 31, `closed:` 22, `reason:` 408 and `and <M> more` 29, with 4 line
/// ends. The prefix `[TEST] ` has 7 more units. The total is 501 (28.3 rule 27, 28.10 rule 6).
pub const MESSAGE_KEPT_UNITS: usize = 501;

/// The limit of a template in units for a type of channel: 4,096 for `telegram` and 2,000 for `discord`. The types
/// `email`, `webhook` and `portal` have no limit for a template (28.3 rule 27).
pub fn template_limit(ty: ChannelType) -> Option<usize> {
    match ty {
        ChannelType::Telegram => Some(TELEGRAM_LIMIT),
        ChannelType::Discord => Some(DISCORD_LIMIT),
        ChannelType::Email | ChannelType::Webhook | ChannelType::Portal => None,
    }
}

/// The bound of a variable in units for a type of channel: the table of 28.3 rule 27. A `discord` value counts after
/// the escape, so its bound is higher. `None` for a type that has no limit.
pub fn variable_bound(variable: &Variable<'_>, ty: ChannelType) -> Option<usize> {
    let discord = match ty {
        ChannelType::Discord => true,
        ChannelType::Telegram => false,
        ChannelType::Email | ChannelType::Webhook | ChannelType::Portal => return None,
    };
    let pick = |telegram: usize, escaped: usize| if discord { escaped } else { telegram };
    Some(match variable {
        Variable::Title => pick(128, 256),
        Variable::Uid => pick(40, 80),
        Variable::Word => 9,
        Variable::Level => 8,
        Variable::Step => 6,
        Variable::Since | Variable::At => 24,
        Variable::Link => 566,
        Variable::Count => 20,
        Variable::Max | Variable::Value => 400,
        Variable::MaxKey | Variable::Key | Variable::Label(_) => pick(512, 1024),
        Variable::Raw => 24,
        Variable::Unit => pick(39, 78),
    })
}

/// The units of a template when each variable has its bound: the text of the author as it is, and each variable at
/// its bound for `ty`. `None` for a type with no limit.
pub fn template_units(template: &Template<'_>, ty: ChannelType) -> Option<usize> {
    template_limit(ty)?;
    let mut total = 0usize;
    for part in &template.parts {
        total += match part {
            Part::Text(text) => units(text),
            Part::Variable(v) => variable_bound(v, ty)?,
        };
    }
    Some(total)
}

/// The size of a Message (28.3 rule 27): [`template_units`] plus [`MESSAGE_KEPT_UNITS`]. `None` for a type with no
/// limit.
pub fn worst_message_units(template: &Template<'_>, ty: ChannelType) -> Option<usize> {
    template_units(template, ty).map(|n| n + MESSAGE_KEPT_UNITS)
}

/// The size of a Line (28.3 rule 27): [`template_units`]. `None` for a type with no limit.
pub fn worst_line_units(template: &Template<'_>, ty: ChannelType) -> Option<usize> {
    template_units(template, ty)
}

/// The size of the template of `member` for `ty`: [`worst_message_units`] or [`worst_line_units`].
pub fn worst_units(member: Member, template: &Template<'_>, ty: ChannelType) -> Option<usize> {
    match member {
        Member::Message => worst_message_units(template, ty),
        Member::SeriesLine => worst_line_units(template, ty),
    }
}

/// The breach of the limit of a channel (28.3 rule 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LengthFault {
    /// `<W>`: the size of the template in units.
    pub worst: usize,
    /// `<L>`: the limit of the channel in units.
    pub limit: usize,
    /// The name of the channel.
    pub channel: String,
    /// The type of the channel.
    pub ty: ChannelType,
}

/// A number with a comma between the groups of three digits: `2,556`.
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl LengthFault {
    /// The sentence of the error `out_of_range` (28.3 rule 28):
    /// `the longest text is <W> units, above the limit <L> of the channel <name> (<type>)`. The numbers have a comma
    /// between the groups of three digits.
    pub fn message(&self) -> String {
        use crate::document::TextEnum;
        format!(
            "the longest text is {} units, above the limit {} of the channel {} ({})",
            grouped(self.worst),
            grouped(self.limit),
            self.channel,
            self.ty.as_str()
        )
    }
}

/// Checks a template against the channels in order and gives the first breach (28.3 rule 28). `channels` are the
/// name and the type of each channel of `notify`, in the order of the document. A type with no limit is skipped.
pub fn first_length_fault<'c>(
    member: Member,
    template: &Template<'_>,
    channels: impl IntoIterator<Item = (&'c str, ChannelType)>,
) -> Option<LengthFault> {
    channels.into_iter().find_map(|(name, ty)| {
        let limit = template_limit(ty)?;
        let worst = worst_units(member, template, ty)?;
        (worst > limit).then(|| LengthFault { worst, limit, channel: name.to_owned(), ty })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(member: Member, text: &str, ty: ChannelType) -> usize {
        worst_units(member, &parse(text, member).unwrap(), ty).unwrap()
    }

    #[test]
    fn a_text_with_variables_reads_as_parts() {
        let t = parse("a {{title}} b {{label.host}}", Member::SeriesLine).unwrap();
        assert_eq!(
            t.parts,
            vec![
                Part::Text("a "),
                Part::Variable(Variable::Title),
                Part::Text(" b "),
                Part::Variable(Variable::Label("host"))
            ]
        );
        assert!(parse("", Member::Message).unwrap().parts.is_empty());
        assert_eq!(parse("{ } }", Member::Message).unwrap().parts, vec![Part::Text("{ } }")]);
    }

    #[test]
    fn each_fault_of_rule_21_and_22_has_its_place() {
        let at = |text: &str, member| parse(text, member).unwrap_err();
        let f = at("{{lag}} late", Member::Message);
        assert_eq!((f.line, f.column, f.kind), (1, 1, FaultKind::UnknownName("lag".to_owned())));
        let f = at("{{key}}", Member::Message);
        assert_eq!(f.kind, FaultKind::OtherMember("key".to_owned()));
        let f = at("{{title}}x{{", Member::SeriesLine);
        assert_eq!((f.line, f.column, f.kind), (1, 11, FaultKind::NoVariable));
        let f = at("a\nbb }} c", Member::Message);
        assert_eq!((f.line, f.column, f.kind), (2, 4, FaultKind::StrayClose));
        for text in ["{{ title }}", "{{}}", "{{title", "{{{title}}}", "{{title }}", "{{ti-tle}}"] {
            assert!(parse(text, Member::Message).is_err(), "{text:?}");
        }
        // A column counts characters, not bytes.
        let f = at("\u{e9}\u{e9} {{nope}}", Member::Message);
        assert_eq!((f.line, f.column), (1, 4));
        for bad in ["label.", "label.1a", "label.a-b", "labels.a", "Label.a"] {
            assert!(parse(&format!("{{{{{bad}}}}}"), Member::SeriesLine).is_err(), "{bad}");
        }
        assert!(parse(&format!("{{{{label.{}}}}}", "a".repeat(64)), Member::SeriesLine).is_ok());
        assert!(parse(&format!("{{{{label.{}}}}}", "a".repeat(65)), Member::SeriesLine).is_err());
    }

    /// AL-V73 to AL-V76: the sizes of 28.3 rule 27.
    #[test]
    fn the_sizes_of_the_vectors() {
        let eight = ["{{title}}"; 8].join(" ");
        assert_eq!(size(Member::Message, &eight, ChannelType::Discord), 2_556);
        assert_eq!(size(Member::Message, &eight, ChannelType::Telegram), 1_532);
        let five = ["{{title}}"; 5].join(" ");
        let text = |n: usize| format!("{five}{}", "x".repeat(n));
        assert_eq!(size(Member::Message, &text(215), ChannelType::Discord), 2_000);
        assert_eq!(size(Member::Message, &text(216), ChannelType::Discord), 2_001);
        let keys = "{{key}} {{key}} {{key}}";
        assert_eq!(size(Member::SeriesLine, keys, ChannelType::Discord), 3_074);
        assert_eq!(size(Member::SeriesLine, keys, ChannelType::Telegram), 1_538);
        assert_eq!(worst_message_units(&parse("x", Member::Message).unwrap(), ChannelType::Email), None);
    }

    #[test]
    fn the_first_breach_in_the_order_of_the_channels_is_given() {
        let text = ["{{title}}"; 8].join(" ");
        let t = parse(&text, Member::Message).unwrap();
        let channels = [("mail", ChannelType::Email), ("tg", ChannelType::Telegram), ("dc", ChannelType::Discord)];
        let f = first_length_fault(Member::Message, &t, channels).unwrap();
        assert_eq!(f.message(), "the longest text is 2,556 units, above the limit 2,000 of the channel dc (discord)");
        assert_eq!(first_length_fault(Member::Message, &t, channels.into_iter().take(2)), None);
    }

    #[test]
    fn units_count_utf16_code_units_of_the_text_of_the_author() {
        // U+1F600 has two UTF-16 code units.
        assert_eq!(size(Member::SeriesLine, "\u{1f600}{{raw}}", ChannelType::Telegram), 2 + 24);
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn the_bounds_follow_the_table_of_rule_27() {
        let all = [
            Variable::Title,
            Variable::Uid,
            Variable::Word,
            Variable::Level,
            Variable::Step,
            Variable::Since,
            Variable::At,
            Variable::Link,
            Variable::Count,
            Variable::Max,
            Variable::Value,
            Variable::MaxKey,
            Variable::Key,
            Variable::Label("a"),
            Variable::Raw,
            Variable::Unit,
        ];
        let discord: Vec<usize> = all.iter().map(|v| variable_bound(v, ChannelType::Discord).unwrap()).collect();
        let telegram: Vec<usize> = all.iter().map(|v| variable_bound(v, ChannelType::Telegram).unwrap()).collect();
        assert_eq!(discord, [256, 80, 9, 8, 6, 24, 24, 566, 20, 400, 400, 1024, 1024, 1024, 24, 78]);
        assert_eq!(telegram, [128, 40, 9, 8, 6, 24, 24, 566, 20, 400, 400, 512, 512, 512, 24, 39]);
        assert_eq!(variable_bound(&Variable::Title, ChannelType::Portal), None);
    }
}
