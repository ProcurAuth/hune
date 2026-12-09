// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the panel type `clock` (4.33i): the time of day, a countdown or a count-up as lines of text.
//!
//! A clock has no query. The walk, the model, the pattern grammar and the canonical form of the options are in this
//! module. `walk.rs`, `model.rs` and `canonical.rs` call it.

use super::canonical::Out;
use super::grammar::{is_valid_colour, is_valid_zone_name};
use super::json::Json;
use super::model::TextEnum;
use super::read::{Ctx, Field, Obj, TextRule};

use crate::error::ErrorCode;
use crate::limits::{MAX_CLOCK_PATTERN_BYTES, MAX_CLOCK_TARGET_BYTES, MAX_CLOCK_TEXT_CHARS};

/// The largest size of a line, in CSS pixels (4.33i, rule 6).
pub const CLOCK_MAX_SIZE: i64 = 200;
/// The first year of a `target` (4.33i, rule 5).
pub const CLOCK_FIRST_YEAR: u32 = 1970;
/// The last year of a `target` (4.33i, rule 5).
pub const CLOCK_LAST_YEAR: u32 = 2099;

/// The 21 tokens of a pattern, longest first within the same first letter (4.33i, rule 3).
pub const CLOCK_TOKENS: [&str; 21] = [
    "YYYY", "YY", "MMMM", "MMM", "MM", "M", "Do", "DD", "D", "dddd", "ddd", "HH", "H", "hh", "h", "mm", "m", "ss", "s",
    "A", "a",
];

macro_rules! clock_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }

        impl TextEnum for $name {
            const NAMES: &'static [&'static str] = &[$($text),+];
            fn parse(s: &str) -> Option<Self> {
                match s { $($text => Some($name::$variant),)+ _ => None }
            }
            fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }
        }
    };
}

clock_enum! {
    /// The member `mode` of a clock (4.33i).
    ClockMode { Time => "time", Countdown => "countdown", Countup => "countup" }
}
clock_enum! {
    /// The member `tick` of a clock (4.33i).
    ClockTick { Second => "second", Dashboard => "dashboard" }
}
clock_enum! {
    /// The member `zone_format` of a clock (4.33i).
    ClockZoneFormat { Name => "name", Offset => "offset", NameOffset => "name_offset" }
}
clock_enum! {
    /// The member `count_unit` of a clock: the units of 4.20 that write a duration.
    ClockCountUnit { Dtdurations => "dtdurations", Dthms => "dthms", Dtdhms => "dtdhms" }
}

/// Options of `clock` (4.33i).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockOptions {
    /// The time of day, a countdown or a count-up.
    pub mode: ClockMode,
    /// `browser`, `utc`, `dashboard`, a zone name, or one placeholder.
    pub timezone: String,
    /// `second`: the page draws each second. `dashboard`: at each refresh of the dashboard.
    pub tick: ClockTick,
    /// The pattern of the main line with `mode` = `time`.
    pub time_format: String,
    /// The size of the main line: 1 to 200 CSS pixels. `None`: the automatic size.
    pub time_size: Option<u8>,
    /// `true`: the main line has the weight 500.
    pub time_bold: bool,
    /// The pattern of the date line. `None`: no date line.
    pub date_format: Option<String>,
    /// The size of the date line: 1 to 200 CSS pixels. `None`: 20.
    pub date_size: Option<u8>,
    /// `true`: the date line has the weight 500.
    pub date_bold: bool,
    /// The zone line. `None`: no zone line.
    pub zone_format: Option<ClockZoneFormat>,
    /// The caption: 1 to 256 characters. `None`: no caption.
    pub caption: Option<String>,
    /// The end of a countdown or the start of a count-up. `None`: no target.
    pub target: Option<String>,
    /// The unit of the text of a count.
    pub count_unit: ClockCountUnit,
    /// The text of the main line at the edge of a count: 0 to 256 characters.
    pub edge_text: String,
    /// `true`: the lines use the monospace font.
    pub font_mono: bool,
    /// The fill of the body: a colour of 4.19. `None`: the fill of the theme.
    pub background: Option<String>,
}

const OPTION_MEMBERS: [&str; 16] = [
    "mode",
    "timezone",
    "tick",
    "time_format",
    "time_size",
    "time_bold",
    "date_format",
    "date_size",
    "date_bold",
    "zone_format",
    "caption",
    "target",
    "count_unit",
    "edge_text",
    "font_mono",
    "background",
];

/// What is wrong in a pattern (4.33i, rule 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockPatternFault {
    /// An ASCII letter that is not in a token.
    Letter,
    /// A `[` that has no `]`.
    Unclosed,
    /// A `[` directly followed by `]`.
    EmptyBracket,
    /// A `]` outside a bracket text.
    LoneClose,
    /// A control character (U+0000 to U+001F, U+007F).
    Control,
}

fn is_control(c: char) -> bool {
    c <= '\u{1f}' || c == '\u{7f}'
}

/// The token that starts at `rest`, longest first: its length in bytes.
fn token_at(rest: &str) -> Option<usize> {
    CLOCK_TOKENS.iter().filter(|t| rest.starts_with(**t)).map(|t| t.len()).max()
}

/// Checks a pattern of `time_format` or `date_format` with the grammar of 4.33i, rule 3. It does not check the length.
/// The error gives the fault, the place (in characters from 0) and the character.
pub fn check_clock_pattern(s: &str) -> Result<(), (ClockPatternFault, usize, char)> {
    let mut rest = s;
    let mut at = 0usize;
    while let Some(c) = rest.chars().next() {
        if is_control(c) {
            return Err((ClockPatternFault::Control, at, c));
        }
        if c == '[' {
            let after = &rest[1..];
            match after.find(']') {
                None => return Err((ClockPatternFault::Unclosed, at, c)),
                Some(0) => return Err((ClockPatternFault::EmptyBracket, at, c)),
                Some(n) => {
                    let inner = &after[..n];
                    if let Some(bad) = inner.chars().find(|c| is_control(*c)) {
                        return Err((
                            ClockPatternFault::Control,
                            at + 1 + inner.chars().take_while(|c| !is_control(*c)).count(),
                            bad,
                        ));
                    }
                    let width = 1 + inner.len() + 1;
                    at += 2 + inner.chars().count();
                    rest = &rest[width..];
                    continue;
                }
            }
        }
        if c == ']' {
            return Err((ClockPatternFault::LoneClose, at, c));
        }
        if let Some(len) = token_at(rest) {
            at += rest[..len].chars().count();
            rest = &rest[len..];
            continue;
        }
        if c.is_ascii_alphabetic() {
            return Err((ClockPatternFault::Letter, at, c));
        }
        at += 1;
        rest = &rest[c.len_utf8()..];
    }
    Ok(())
}

/// Tells if a year is a leap year of the Gregorian calendar.
fn leap(y: u32) -> bool {
    (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400)
}

/// Tells if a text matches the grammar of a `target` (4.33i, rule 5): `YYYY-MM-DD`, `T` or a space, `HH:mm:ss`.
/// The date MUST exist, the year MUST be 1970 to 2099, and the time MUST be a time of day.
pub fn is_clock_target(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 19 || !matches!(b[10], b'T' | b' ') {
        return false;
    }
    let digits = |from: usize, to: usize| -> Option<u32> {
        let part = b.get(from..to)?;
        if part.iter().all(u8::is_ascii_digit) {
            part.iter().try_fold(0u32, |a, d| a.checked_mul(10)?.checked_add(u32::from(d - b'0')))
        } else {
            None
        }
    };
    if b[4] != b'-' || b[7] != b'-' || b[13] != b':' || b[16] != b':' {
        return false;
    }
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(se)) =
        (digits(0, 4), digits(5, 7), digits(8, 10), digits(11, 13), digits(14, 16), digits(17, 19))
    else {
        return false;
    };
    let days = match mo {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => return false,
    };
    (CLOCK_FIRST_YEAR..=CLOCK_LAST_YEAR).contains(&y) && (1..=days).contains(&d) && h < 24 && mi < 60 && se < 60
}

/// Tells if a text is one placeholder of a variable: `$name` or `${name}` with a name of 1 to 64 letters, digits
/// and `_` (4.33i, rule 4; 4.3).
pub fn is_whole_placeholder(s: &str) -> bool {
    let name = if let Some(inner) = s.strip_prefix("${") { inner.strip_suffix('}') } else { s.strip_prefix('$') };
    name.is_some_and(|n| (1..=64).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
}

/// A text with a length rule that gives `too_large` above the maximum and `out_of_range` below the minimum.
/// A control character gives `bad_format`; U+0009 is permitted with `tab`.
fn text_in(cx: &mut Ctx, f: &Field<'_>, min: usize, max: usize, bytes: bool, tab: bool) -> Option<String> {
    let rule = TextRule { min: 0, max: usize::MAX, bytes, allow_tab: tab, allow_lf: false };
    let s = f.check_text(cx, rule)?;
    let len = if bytes { s.len() } else { s.chars().count() };
    let unit = if bytes { "bytes" } else { "characters" };
    if len > max {
        f.fail(cx, ErrorCode::TooLarge, &format!("must be {min} to {max} {unit}"));
        return None;
    }
    if len < min {
        f.fail(cx, ErrorCode::OutOfRange, &format!("must be {min} to {max} {unit}"));
        return None;
    }
    Some(s.to_owned())
}

fn pattern(cx: &mut Ctx, f: &Field<'_>) -> Option<String> {
    // The length comes first, then the grammar. The grammar finds a control character with its place, so the message names it (4.33i, rule 3).
    let s = match f.json {
        Json::Str(s) if s.len() > MAX_CLOCK_PATTERN_BYTES => {
            f.fail(cx, ErrorCode::TooLarge, &format!("must be 1 to {MAX_CLOCK_PATTERN_BYTES} bytes"));
            return None;
        }
        Json::Str(s) if s.is_empty() => {
            f.fail(cx, ErrorCode::OutOfRange, &format!("must be 1 to {MAX_CLOCK_PATTERN_BYTES} bytes"));
            return None;
        }
        Json::Str(s) => s.clone(),
        _ => text_in(cx, f, 1, MAX_CLOCK_PATTERN_BYTES, true, false)?,
    };
    match check_clock_pattern(&s) {
        Ok(()) => Some(s),
        Err((fault, at, c)) => {
            let what = match fault {
                ClockPatternFault::Letter => format!("has the letter {c} at position {at}: use [{c}] for a text"),
                ClockPatternFault::Unclosed => format!("has a [ with no ] at position {at}"),
                ClockPatternFault::EmptyBracket => format!("has an empty [] at position {at}"),
                ClockPatternFault::LoneClose => format!("has a ] with no [ at position {at}"),
                ClockPatternFault::Control => format!("has a control character at position {at}"),
            };
            f.fail(cx, ErrorCode::BadFormat, &what);
            None
        }
    }
}

fn size(cx: &mut Ctx, obj: &mut Obj<'_>, name: &str) -> Option<Option<u8>> {
    obj.get(cx, name).and_then(|f| f.nullable(|f| f.int(cx, 1, CLOCK_MAX_SIZE).and_then(|v| u8::try_from(v).ok())))
}

fn timezone(cx: &mut Ctx, obj: &mut Obj<'_>) -> Option<String> {
    let f = obj.get(cx, "timezone")?;
    let s = f.check_text(cx, TextRule::bytes(0, usize::MAX))?;
    if matches!(s, "browser" | "utc" | "dashboard") || is_valid_zone_name(s) || is_whole_placeholder(s) {
        Some(s.to_owned())
    } else {
        f.fail(cx, ErrorCode::BadFormat, "must be browser, utc, dashboard, a zone name (4.6) or one placeholder");
        None
    }
}

fn target(cx: &mut Ctx, obj: &mut Obj<'_>) -> Option<Option<String>> {
    let f = obj.get(cx, "target")?;
    f.nullable(|f| {
        // An empty text has no `$`, so it fails the grammar with `bad_format` (4.33i, rule 5).
        let s = text_in(cx, f, 0, MAX_CLOCK_TARGET_BYTES, true, false)?;
        if s.contains('$') || is_clock_target(&s) {
            Some(s)
        } else {
            f.fail(
                cx,
                ErrorCode::BadFormat,
                "must be YYYY-MM-DDTHH:mm:ss, with the space also valid in place of T (4.33i)",
            );
            None
        }
    })
}

fn background(cx: &mut Ctx, obj: &mut Obj<'_>) -> Option<Option<String>> {
    let f = obj.get(cx, "background")?;
    f.nullable(|f| {
        let s = f.check_text(cx, TextRule::bytes(0, usize::MAX))?;
        if is_valid_colour(s) {
            Some(s.to_owned())
        } else {
            f.fail(cx, ErrorCode::BadFormat, "must be a colour (4.19)");
            None
        }
    })
}

/// Reads the `options` of a `clock` (4.33i). Each member is necessary, and the object is closed.
pub(super) fn options(cx: &mut Ctx, f: &Field<'_>) -> Option<ClockOptions> {
    let mut obj = f.object(cx, "options")?;
    let mode = obj.en::<ClockMode>(cx, "mode");
    let timezone = timezone(cx, &mut obj);
    let tick = obj.en::<ClockTick>(cx, "tick");
    let time_format = obj.get(cx, "time_format").and_then(|f| pattern(cx, &f));
    let time_size = size(cx, &mut obj, "time_size");
    let time_bold = obj.boolean(cx, "time_bold");
    let date_format = obj.get(cx, "date_format").and_then(|f| f.nullable(|f| pattern(cx, f)));
    let date_size = size(cx, &mut obj, "date_size");
    let date_bold = obj.boolean(cx, "date_bold");
    let zone_format = obj.get(cx, "zone_format").and_then(|f| f.nullable(|f| f.en::<ClockZoneFormat>(cx)));
    let caption =
        obj.get(cx, "caption").and_then(|f| f.nullable(|f| text_in(cx, f, 1, MAX_CLOCK_TEXT_CHARS, false, true)));
    let target = target(cx, &mut obj);
    let count_unit = obj.en::<ClockCountUnit>(cx, "count_unit");
    let edge_text = obj.get(cx, "edge_text").and_then(|f| text_in(cx, &f, 0, MAX_CLOCK_TEXT_CHARS, false, true));
    let font_mono = obj.boolean(cx, "font_mono");
    let background = background(cx, &mut obj);
    obj.finish(cx, &OPTION_MEMBERS);
    Some(ClockOptions {
        mode: mode?,
        timezone: timezone?,
        tick: tick?,
        time_format: time_format?,
        time_size: time_size?,
        time_bold: time_bold?,
        date_format: date_format?,
        date_size: date_size?,
        date_bold: date_bold?,
        zone_format: zone_format?,
        caption: caption?,
        target: target?,
        count_unit: count_unit?,
        edge_text: edge_text?,
        font_mono: font_mono?,
        background: background?,
    })
}

fn text_or_null(v: &Option<String>) -> Out {
    v.as_deref().map_or(Out::Null, |s| Out::Str(s.to_owned()))
}

fn size_or_null(v: Option<u8>) -> Out {
    v.map_or(Out::Null, |n| Out::Int(i64::from(n)))
}

/// The canonical form of the options (4.38): the members in the order of the table of 4.33i. The writer leaves out no member.
pub(super) fn canonical(o: &ClockOptions) -> Out {
    Out::Obj(vec![
        ("mode", Out::Str(o.mode.as_str().to_owned())),
        ("timezone", Out::Str(o.timezone.clone())),
        ("tick", Out::Str(o.tick.as_str().to_owned())),
        ("time_format", Out::Str(o.time_format.clone())),
        ("time_size", size_or_null(o.time_size)),
        ("time_bold", Out::Bool(o.time_bold)),
        ("date_format", text_or_null(&o.date_format)),
        ("date_size", size_or_null(o.date_size)),
        ("date_bold", Out::Bool(o.date_bold)),
        ("zone_format", o.zone_format.map_or(Out::Null, |z| Out::Str(z.as_str().to_owned()))),
        ("caption", text_or_null(&o.caption)),
        ("target", text_or_null(&o.target)),
        ("count_unit", Out::Str(o.count_unit.as_str().to_owned())),
        ("edge_text", Out::Str(o.edge_text.clone())),
        ("font_mono", Out::Bool(o.font_mono)),
        ("background", text_or_null(&o.background)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_enums_read_and_write_their_texts() {
        for v in [ClockMode::Time, ClockMode::Countdown, ClockMode::Countup] {
            assert_eq!(ClockMode::parse(v.as_str()), Some(v));
        }
        for v in [ClockTick::Second, ClockTick::Dashboard] {
            assert_eq!(ClockTick::parse(v.as_str()), Some(v));
        }
        for v in [ClockZoneFormat::Name, ClockZoneFormat::Offset, ClockZoneFormat::NameOffset] {
            assert_eq!(ClockZoneFormat::parse(v.as_str()), Some(v));
        }
        for v in [ClockCountUnit::Dtdurations, ClockCountUnit::Dthms, ClockCountUnit::Dtdhms] {
            assert_eq!(ClockCountUnit::parse(v.as_str()), Some(v));
        }
        assert_eq!(OPTION_MEMBERS.len(), 16);
        assert_eq!(CLOCK_TOKENS.len(), 21);
    }

    #[test]
    fn the_pattern_grammar_takes_the_longest_token() {
        for ok in
            ["HH:mm:ss", "h:mm:ss A", "YYYY-MM-DD", "dddd, MMMM Do YYYY, h:mm:ss a", "[Today is] dddd", "é 12:", "[x]"]
        {
            assert!(check_clock_pattern(ok).is_ok(), "{ok}");
        }
        assert_eq!(check_clock_pattern("HH:mm:sx"), Err((ClockPatternFault::Letter, 7, 'x')));
        assert_eq!(check_clock_pattern("d"), Err((ClockPatternFault::Letter, 0, 'd')));
        assert_eq!(check_clock_pattern("dd"), Err((ClockPatternFault::Letter, 0, 'd')));
        assert_eq!(check_clock_pattern("[abc"), Err((ClockPatternFault::Unclosed, 0, '[')));
        assert_eq!(check_clock_pattern("[]"), Err((ClockPatternFault::EmptyBracket, 0, '[')));
        assert_eq!(check_clock_pattern("HH]"), Err((ClockPatternFault::LoneClose, 2, ']')));
        assert_eq!(check_clock_pattern("H\tH"), Err((ClockPatternFault::Control, 1, '\t')));
    }

    #[test]
    fn the_target_grammar_checks_the_calendar() {
        for ok in [
            "2026-12-01T09:00:00",
            "2026-12-01 09:00:00",
            "2028-02-29T00:00:00",
            "1970-01-01T23:59:59",
            "2099-12-31T00:00:00",
        ] {
            assert!(is_clock_target(ok), "{ok}");
        }
        for bad in [
            "2026-02-29T00:00:00",
            "2026-13-01T00:00:00",
            "2026-12-01T24:00:00",
            "2026-12-01T09:60:00",
            "2026-12-01T09:00:60",
            "1969-12-31T00:00:00",
            "2100-01-01T00:00:00",
            "2026-12-01t09:00:00",
            "2026-12-01T09:00",
            "2026-12-01T09:00:00Z",
            "２026-12-01T09:00:00",
        ] {
            assert!(!is_clock_target(bad), "{bad}");
        }
    }

    #[test]
    fn a_whole_placeholder_has_a_name_and_nothing_else() {
        for ok in ["$tz", "${tz}", "$a_1", "${A}"] {
            assert!(is_whole_placeholder(ok), "{ok}");
        }
        for bad in ["", "$", "${}", "$a$b", "$a b", "x$a", "$a ", "${a:text}", "$é"] {
            assert!(!is_whole_placeholder(bad), "{bad}");
        }
        assert!(is_whole_placeholder(&format!("${}", "a".repeat(64))));
        assert!(!is_whole_placeholder(&format!("${}", "a".repeat(65))));
    }
}
