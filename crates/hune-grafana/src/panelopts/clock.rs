// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the plugin `grafana-clock-panel` (15.6, 4.33i): the mode, the lines, the zone, the target of a
//! count and the look.
//!
//! The plugin keeps the settings of both count modes, and it reads the mode in use only. The importer reads the
//! same way: a member of the other mode is metadata. A query source (the target or the description from a query) has
//! no equal in Hune, because a clock has no query (4.33i, rule 2): its fallback names the replacement.

use hune_core::document::{
    CLOCK_MAX_SIZE, check_clock_pattern, is_clock_target, is_valid_colour, is_valid_zone_name, is_whole_placeholder,
};
use hune_core::limits::{MAX_CLOCK_PATTERN_BYTES, MAX_CLOCK_TARGET_BYTES, MAX_CLOCK_TEXT_CHARS};
use serde_json::Value;

use super::{Ctx, Fallback, Node, OptWalk, Out, bool_opt};
use crate::item::is_trivial;
use crate::util::{as_flag, chars};
use crate::walk::Walk;

/// The default pattern of the main line, of a plugin with the clock type `24 hour`.
const TIME_DEFAULT: &str = "HH:mm:ss";
/// The default pattern of the date line.
const DATE_DEFAULT: &str = "YYYY-MM-DD";
/// The size of the zone line and of the caption in Hune: the plugin default.
const FIXED_SIZE: &str = "12px";
/// The default texts of the plugin, which are metadata.
const NO_VALUE: &str = "no value found";
const INVALID_VALUE: &str = "invalid value";
const NO_DESCRIPTION: &str = "no description found";

/// The replacement that a query source needs (4.33i, rule 2).
const QUERY_HINT: &str = "a hidden variable of the kind query (4.8) can give the time: write $name in the target";

/// A text that has no control character other than a tab, with at most `max` characters.
fn plain_text(s: &str, max: usize) -> bool {
    chars(s) <= max && !s.chars().any(|c| (c <= '\u{1f}' && c != '\t') || c == '\u{7f}')
}

/// The pattern of 4.33i, rule 3, with its length. The error text names the first fault.
fn pattern_fault(s: &str) -> Option<String> {
    if s.is_empty() || s.len() > MAX_CLOCK_PATTERN_BYTES {
        return Some(format!("the pattern must have 1 to {MAX_CLOCK_PATTERN_BYTES} bytes"));
    }
    check_clock_pattern(s)
        .err()
        .map(|(_, at, c)| format!("the pattern has the character {c:?} at position {at}, which 4.33i does not have"))
}

/// Maps a text of the form `<n>px` with a whole `n` from 1 to 200 (the plugin writes the size as CSS text).
fn px(text: &str) -> Option<i64> {
    let digits = text.strip_suffix("px")?;
    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i64>().ok().filter(|n| (1..=CLOCK_MAX_SIZE).contains(n))
}

/// Maps the size of a line that has a size member in Hune: `time_size` and `date_size`.
fn size_out(ctx: &mut Ctx, node: Option<&Node>) -> Out {
    let Some(node) = node else { return Out::Null };
    match node.str().and_then(px) {
        Some(n) => {
            ctx.ok();
            Out::Int(n)
        }
        None => {
            let reason = format!("the size must be a text <n>px with a whole n from 1 to {CLOCK_MAX_SIZE}");
            ctx.unsupported(&node.ptr, Some(node.v), &reason, Fallback::MemberRemoved);
            Out::Null
        }
    }
}

/// The weight of a line that has a bold member in Hune. `bold` is `changed`: the bold of Hune has the weight 500.
fn bold_out(ctx: &mut Ctx, node: Option<&Node>) -> Out {
    let Some(node) = node else { return Out::Bool(false) };
    match node.str() {
        Some("normal") => {
            ctx.ok();
            Out::Bool(false)
        }
        Some("bold") => {
            ctx.changed(&node.ptr, Some(node.v), "the bold of Hune has the weight 500, and the plugin has 700");
            Out::Bool(true)
        }
        _ => {
            ctx.unsupported(&node.ptr, Some(node.v), "the weight must be normal or bold", Fallback::other("false"));
            Out::Bool(false)
        }
    }
}

/// The size and the weight of a line that has a fixed look in Hune (the zone line and the caption): 12 px, weight 400.
/// The plugin defaults are metadata. Another value is `changed`.
fn fixed_look(ctx: &mut Ctx, size: Option<&Node>, weight: Option<&Node>) {
    if let Some(n) = size {
        if n.str() == Some(FIXED_SIZE) {
            ctx.meta();
        } else {
            ctx.changed(&n.ptr, Some(n.v), "the zone line and the caption have the fixed size 12 px (9.19k)");
        }
    }
    if let Some(n) = weight {
        if n.str() == Some("normal") {
            ctx.meta();
        } else {
            ctx.changed(&n.ptr, Some(n.v), "the zone line and the caption have the fixed weight 400 (9.19k)");
        }
    }
}

/// Marks each member of an object as metadata. A member that the table does not name is an item.
fn all_meta(ctx: &mut Ctx, node: Option<Node>, keys: &[&str]) {
    let Some(node) = node.filter(|n| !n.is_null()) else { return };
    match Walk::new(&node) {
        Some(mut w) => {
            w.meta(ctx, keys);
            w.finish(ctx);
        }
        None => ctx.unsupported(&node.ptr, Some(node.v), "the settings must be an object", Fallback::MemberRemoved),
    }
}

fn mode_out(ctx: &mut Ctx, node: Option<&Node>) -> &'static str {
    let Some(node) = node else {
        ctx.ok();
        return "time";
    };
    match node.str() {
        Some("time") => {
            ctx.ok();
            "time"
        }
        Some("countdown") => {
            ctx.ok();
            "countdown"
        }
        Some("countup") => {
            ctx.ok();
            "countup"
        }
        _ => {
            ctx.unsupported(
                &node.ptr,
                Some(node.v),
                "the mode must be time, countdown or countup",
                Fallback::other("time"),
            );
            "time"
        }
    }
}

fn style_out(ctx: &mut Ctx, node: Option<&Node>) {
    let Some(node) = node else { return };
    match node.str() {
        Some("text") => ctx.meta(),
        Some("digital") => {
            ctx.changed(&node.ptr, Some(node.v), "Hune has the text style only: the clock keeps its lines as text")
        }
        _ => ctx.unsupported(
            &node.ptr,
            Some(node.v),
            "the style must be text or digital",
            Fallback::other("the text style"),
        ),
    }
}

/// `digitalSettings`: metadata at the plugin defaults. The plugin ignores them with the style `text`, so another value is dropped.
fn digital_out(ctx: &mut Ctx, node: Option<Node>) {
    let Some(node) = node.filter(|n| !n.is_null()) else { return };
    let Some(mut w) = Walk::new(&node) else {
        ctx.unsupported(&node.ptr, Some(node.v), "the settings must be an object", Fallback::MemberRemoved);
        return;
    };
    let defaults = [
        ("fillColor", Value::from("orange")),
        ("strokeColor", Value::from("dark-orange")),
        ("strokeWidth", Value::from(0)),
        ("glowSize", Value::from(0)),
    ];
    for (key, default) in defaults {
        if let Some(n) = w.take(key) {
            if *n.v == default {
                ctx.meta();
            } else {
                ctx.dropped(
                    &n.ptr,
                    Some(n.v),
                    "Hune has no digital style: the plugin ignores this member with the style text",
                );
            }
        }
    }
    w.finish(ctx);
}

fn tick_out(ctx: &mut Ctx, node: Option<&Node>) -> Out {
    let Some(node) = node else {
        ctx.ok();
        return Out::s("second");
    };
    match node.str() {
        Some("sec") => {
            ctx.ok();
            Out::s("second")
        }
        Some("dashboard") => {
            ctx.ok();
            Out::s("dashboard")
        }
        _ => {
            ctx.unsupported(&node.ptr, Some(node.v), "the refresh must be sec or dashboard", Fallback::other("second"));
            Out::s("second")
        }
    }
}

fn background_out(ctx: &mut Ctx, node: Option<&Node>) -> Out {
    let Some(node) = node else { return Out::Null };
    match node.str() {
        Some("") => {
            ctx.ok();
            Out::Null
        }
        Some(c) if is_valid_colour(c) => {
            ctx.changed(
                &node.ptr,
                Some(node.v),
                "the ink of the text follows the fill in Hune (9.19k): the plugin keeps one ink",
            );
            Out::s(c)
        }
        _ => {
            ctx.unsupported(
                &node.ptr,
                Some(node.v),
                "the background must be a colour of 4.19",
                Fallback::MemberRemoved,
            );
            Out::Null
        }
    }
}

fn timezone_out(ctx: &mut Ctx, node: Option<&Node>) -> Out {
    let Some(node) = node else {
        ctx.ok();
        return Out::s("browser");
    };
    match node.str() {
        Some("") | Some("browser") => {
            ctx.ok();
            Out::s("browser")
        }
        Some("UTC") | Some("utc") => {
            ctx.ok();
            Out::s("utc")
        }
        Some(z) if z == "dashboard" || is_whole_placeholder(z) || is_valid_zone_name(z) => {
            ctx.ok();
            Out::s(z)
        }
        _ => {
            let reason = "the zone must be a name of the form area/place, utc, dashboard or one placeholder (4.33i)";
            ctx.unsupported(&node.ptr, Some(node.v), reason, Fallback::other("browser"));
            Out::s("browser")
        }
    }
}

/// `clockType` and `timeSettings` give `time_format`, `time_size` and `time_bold`.
fn time_out(ctx: &mut Ctx, clock_type: Option<&Node>, settings: Option<Node>) -> (Out, Out, Out) {
    let mut w = OptWalk::new(ctx, settings, "timeSettings");
    let custom = w.take("customFormat");
    let size = w.take("fontSize");
    let weight = w.take("fontWeight");
    w.finish(ctx);
    let format = match clock_type.map(|n| (n, n.str())) {
        None | Some((_, Some("24 hour"))) => {
            ctx.ok();
            TIME_DEFAULT.to_owned()
        }
        Some((_, Some("12 hour"))) => {
            ctx.ok();
            "h:mm:ss A".to_owned()
        }
        Some((_, Some("custom"))) => custom_pattern(ctx, custom.as_ref()),
        Some((n, _)) => {
            ctx.changed(&n.ptr, Some(n.v), "the plugin shows the 24-hour clock for this clock type");
            TIME_DEFAULT.to_owned()
        }
    };
    if !matches!(clock_type.and_then(Node::str), Some("custom"))
        && let Some(n) = &custom
    {
        if is_trivial(n.v) {
            ctx.meta();
        } else {
            ctx.dropped(&n.ptr, Some(n.v), "the plugin ignores the pattern when the clock type is not custom");
        }
    }
    (Out::Str(format), size_out(ctx, size.as_ref()), bold_out(ctx, weight.as_ref()))
}

/// The pattern of the clock type `custom`. An empty or absent pattern gives the 24-hour clock, as in the plugin.
fn custom_pattern(ctx: &mut Ctx, node: Option<&Node>) -> String {
    let Some(node) = node.filter(|n| !n.is_null()) else {
        ctx.ok();
        return TIME_DEFAULT.to_owned();
    };
    match node.str() {
        Some("") => {
            ctx.ok();
            TIME_DEFAULT.to_owned()
        }
        Some(p) => match pattern_fault(p) {
            None => {
                ctx.ok();
                p.to_owned()
            }
            Some(reason) => {
                ctx.unsupported(&node.ptr, Some(node.v), &reason, Fallback::other(TIME_DEFAULT));
                TIME_DEFAULT.to_owned()
            }
        },
        None => {
            ctx.unsupported(&node.ptr, Some(node.v), "the pattern must be a text", Fallback::other(TIME_DEFAULT));
            TIME_DEFAULT.to_owned()
        }
    }
}

/// `dateSettings` give `date_format`, `date_size` and `date_bold`. With `showDate` off the plugin shows no date line, so the
/// other members have no effect.
fn date_out(ctx: &mut Ctx, settings: Option<Node>) -> (Out, Out, Out) {
    let mut w = OptWalk::new(ctx, settings, "dateSettings");
    let show = w.take("showDate");
    let format = w.take("dateFormat");
    let locale = w.take("locale");
    let size = w.take("fontSize");
    let weight = w.take("fontWeight");
    w.finish(ctx);
    let on = match show.as_ref().map(|n| (n, as_flag(n.v))) {
        None => false,
        Some((_, Some(b))) => {
            ctx.ok();
            b
        }
        Some((n, None)) => {
            ctx.unsupported(&n.ptr, Some(n.v), "the value must be true or false", Fallback::other("false"));
            false
        }
    };
    if !on {
        for _ in [&format, &locale, &size, &weight].into_iter().flatten() {
            ctx.meta();
        }
        return (Out::Null, Out::Null, Out::Bool(false));
    }
    let pattern = match format.as_ref() {
        None => {
            ctx.ok();
            DATE_DEFAULT.to_owned()
        }
        Some(n) => match n.str().map(|p| (p, pattern_fault(p))) {
            Some((p, None)) => {
                ctx.ok();
                p.to_owned()
            }
            Some((_, Some(reason))) => {
                ctx.unsupported(&n.ptr, Some(n.v), &reason, Fallback::other(DATE_DEFAULT));
                DATE_DEFAULT.to_owned()
            }
            None => {
                ctx.unsupported(&n.ptr, Some(n.v), "the pattern must be a text", Fallback::other(DATE_DEFAULT));
                DATE_DEFAULT.to_owned()
            }
        },
    };
    if let Some(n) = &locale {
        let english = n.str().is_some_and(|l| {
            let l = l.to_ascii_lowercase();
            l.is_empty() || l == "en" || (l.starts_with("en-") && l[3..].bytes().all(|b| b.is_ascii_alphabetic()))
        });
        if english {
            ctx.meta();
        } else {
            ctx.changed(&n.ptr, Some(n.v), "the names of the months and of the days are English in Hune");
        }
    }
    (Out::Str(pattern), size_out(ctx, size.as_ref()), bold_out(ctx, weight.as_ref()))
}

/// `timezoneSettings` give `zone_format`.
fn zone_out(ctx: &mut Ctx, settings: Option<Node>) -> Out {
    let mut w = OptWalk::new(ctx, settings, "timezoneSettings");
    let show = w.take("showTimezone");
    let format = w.take("zoneFormat");
    let size = w.take("fontSize");
    let weight = w.take("fontWeight");
    w.finish(ctx);
    let on = match show.as_ref().map(|n| (n, as_flag(n.v))) {
        None => false,
        Some((_, Some(b))) => {
            ctx.ok();
            b
        }
        Some((n, None)) => {
            ctx.unsupported(&n.ptr, Some(n.v), "the value must be true or false", Fallback::other("false"));
            false
        }
    };
    if !on {
        for _ in [&format, &size, &weight].into_iter().flatten() {
            ctx.meta();
        }
        return Out::Null;
    }
    fixed_look(ctx, size.as_ref(), weight.as_ref());
    // The plugin default is `offsetAbbv`. Its `name` branch also serves a value that it does not know.
    let value = match format.as_ref().map(|n| (n, n.str())) {
        None => {
            ctx.changed(
                &format!("{}/zoneFormat", w_ptr(&show)),
                None,
                "the plugin shows the offset and the abbreviation: Hune shows the offset (UTC+02:00) and no abbreviation",
            );
            "offset"
        }
        Some((_, Some("name"))) => {
            ctx.ok();
            "name"
        }
        Some((n, Some("nameOffset"))) => {
            ctx.changed(&n.ptr, Some(n.v), "Hune has no zone abbreviation: the second line has the offset only");
            "name_offset"
        }
        Some((n, Some("offsetAbbv" | "offset" | "abbv"))) => {
            ctx.changed(&n.ptr, Some(n.v), "Hune shows the offset (UTC+02:00) and no abbreviation");
            "offset"
        }
        Some((n, _)) => {
            ctx.unsupported(&n.ptr, Some(n.v), "the zone format is not a value of the plugin", Fallback::other("name"));
            "name"
        }
    };
    Out::s(value)
}

/// The pointer of the object that holds a node, from the pointer of one of its members.
fn w_ptr(node: &Option<Node>) -> String {
    node.as_ref().map_or_else(String::new, |n| n.ptr.rsplit_once('/').map_or_else(String::new, |(a, _)| a.to_owned()))
}

/// `descriptionSettings` give `caption`. The source `query` has no equal in Hune.
fn description_out(ctx: &mut Ctx, settings: Option<Node>) -> Out {
    let mut w = OptWalk::new(ctx, settings, "descriptionSettings");
    let source = w.take("source");
    let text = w.take("descriptionText");
    let query_field = w.take("queryField");
    let no_value = w.take("noValueText");
    let size = w.take("fontSize");
    let weight = w.take("fontWeight");
    w.finish(ctx);
    let kind = source.as_ref().and_then(Node::str);
    let on = !matches!(kind, None | Some("none"));
    let caption = match (source.as_ref(), kind) {
        (None, _) | (_, Some("none")) => {
            if source.is_some() {
                ctx.ok();
            }
            if text.is_some() {
                ctx.meta();
            }
            Out::Null
        }
        (_, Some("input")) => {
            ctx.ok();
            match text.as_ref().map(|n| (n, n.str())) {
                None | Some((_, Some(""))) => {
                    if text.is_some() {
                        ctx.ok();
                    }
                    Out::Null
                }
                Some((_, Some(t))) if plain_text(t, MAX_CLOCK_TEXT_CHARS) => {
                    ctx.ok();
                    Out::s(t)
                }
                Some((n, _)) => {
                    let reason = format!(
                        "the caption must be a text of 1 to {MAX_CLOCK_TEXT_CHARS} characters, with no line end"
                    );
                    ctx.unsupported(&n.ptr, Some(n.v), &reason, Fallback::other("null"));
                    Out::Null
                }
            }
        }
        (Some(n), Some("query")) => {
            let reason = "a clock has no query (4.33i): the description cannot come from a query";
            ctx.unsupported(&n.ptr, Some(n.v), reason, Fallback::other("null"));
            if text.is_some() {
                ctx.meta();
            }
            Out::Null
        }
        (Some(n), _) => {
            ctx.unsupported(&n.ptr, Some(n.v), "the source must be none, input or query", Fallback::other("null"));
            Out::Null
        }
    };
    if let Some(n) = &query_field {
        if kind != Some("query") || is_trivial(n.v) {
            ctx.meta();
        } else {
            ctx.dropped(&n.ptr, Some(n.v), "a clock has no query (4.33i)");
        }
    }
    if let Some(n) = &no_value {
        if kind != Some("query") || n.str() == Some(NO_DESCRIPTION) {
            ctx.meta();
        } else {
            ctx.dropped(&n.ptr, Some(n.v), "a clock has no query (4.33i)");
        }
    }
    if on {
        fixed_look(ctx, size.as_ref(), weight.as_ref());
    } else {
        for _ in [&size, &weight].into_iter().flatten() {
            ctx.meta();
        }
    }
    caption
}

/// The members that a count mode reads, with the names of the plugin: the target, the text at the edge, the format.
struct CountKeys {
    object: &'static str,
    target: &'static str,
    edge: &'static str,
}

const COUNTDOWN: CountKeys = CountKeys { object: "countdownSettings", target: "endCountdownTime", edge: "endText" };
const COUNTUP: CountKeys = CountKeys { object: "countupSettings", target: "beginCountupTime", edge: "beginText" };
/// The members of a count object (the keys of 15.6): a mode that is not in use leaves them with no effect.
const COUNT_MEMBERS: [&str; 10] = [
    "source",
    "endCountdownTime",
    "beginCountupTime",
    "queryCalculation",
    "queryField",
    "endText",
    "beginText",
    "noValueText",
    "invalidValueText",
    "customFormat",
];

/// The mapped members of a count: `target`, `count_unit` and `edge_text`.
struct Count {
    target: Out,
    unit: &'static str,
    edge: Out,
}

/// Splits a time text into its parts and gives the form of 4.33i, rule 5. The offset or `Z` after the time is removed:
/// the second value tells it.
fn normal_target(s: &str) -> Option<(String, bool)> {
    let b = s.as_bytes();
    let digits = |from: usize, len: usize| b.get(from..from + len).is_some_and(|p| p.iter().all(u8::is_ascii_digit));
    if b.len() < 10 || !(digits(0, 4) && b[4] == b'-' && digits(5, 2) && b[7] == b'-' && digits(8, 2)) {
        return None;
    }
    if b.len() == 10 {
        return Some((format!("{s}T00:00:00"), false));
    }
    if !matches!(b[10], b'T' | b' ') || !(digits(11, 2) && b.get(13) == Some(&b':') && digits(14, 2)) {
        return None;
    }
    let (head, rest) =
        if b.get(16) == Some(&b':') && digits(17, 2) { (&s[..19], &s[19..]) } else { (&s[..16], &s[16..]) };
    let head = if head.len() == 16 { format!("{head}:00") } else { head.to_owned() };
    let rest = rest.as_bytes();
    let offset = match rest {
        [] => false,
        [b'Z'] => true,
        [b'+' | b'-', a, b2] if a.is_ascii_digit() && b2.is_ascii_digit() => true,
        [b'+' | b'-', a, b2, c, d] if [a, b2, c, d].iter().all(|x| x.is_ascii_digit()) => true,
        [b'+' | b'-', a, b2, b':', c, d] if [a, b2, c, d].iter().all(|x| x.is_ascii_digit()) => true,
        _ => return None,
    };
    Some((head, offset))
}

fn target_out(ctx: &mut Ctx, node: Option<&Node>) -> Out {
    let Some(node) = node.filter(|n| !n.is_null()) else { return Out::Null };
    let Some(text) = node.str() else {
        ctx.unsupported(&node.ptr, Some(node.v), "the time must be a text", Fallback::other("null"));
        return Out::Null;
    };
    if text.is_empty() {
        ctx.ok();
        return Out::Null;
    }
    if text.contains('$') {
        if text.len() <= MAX_CLOCK_TARGET_BYTES && !text.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
            ctx.ok();
            return Out::s(text);
        }
        let reason = format!(
            "a time with a placeholder must have {MAX_CLOCK_TARGET_BYTES} bytes or less, and no control character"
        );
        ctx.unsupported(&node.ptr, Some(node.v), &reason, Fallback::other("null"));
        return Out::Null;
    }
    match normal_target(text) {
        Some((form, offset)) if is_clock_target(&form) => {
            if offset {
                let reason = "the offset is removed: Hune reads the clock time in the zone of the clock, as the plugin does for the browser of the author";
                ctx.changed(&node.ptr, Some(node.v), reason);
            } else {
                ctx.ok();
            }
            Out::Str(form)
        }
        _ => {
            let reason = "the time must be YYYY-MM-DDTHH:mm:ss, a date or a time without seconds; 4.33i, rule 5";
            ctx.unsupported(&node.ptr, Some(node.v), reason, Fallback::other("null"));
            Out::Null
        }
    }
}

/// The unit of a custom duration pattern: `dthms` for `hh:mm:ss`, `dtdhms` with the days before. The texts in brackets and the
/// blanks do not count.
fn unit_of_pattern(p: &str) -> Option<&'static str> {
    let mut core = String::new();
    let mut inside = false;
    for c in p.chars() {
        match c {
            '[' => inside = true,
            ']' => inside = false,
            c if inside || c.is_whitespace() => {}
            c => core.push(c),
        }
    }
    let clocks = ["hh:mm:ss", "h:mm:ss", "HH:mm:ss"];
    if clocks.contains(&core.as_str()) {
        return Some("dthms");
    }
    let rest = core.strip_prefix(['d', 'D'])?;
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    clocks.contains(&rest).then_some("dtdhms")
}

/// Maps the settings of the mode in use.
fn count_out(ctx: &mut Ctx, keys: &CountKeys, settings: Option<Node>, object_ptr: &str) -> Count {
    let mut w = OptWalk::new(ctx, settings, keys.object);
    let source = w.take("source");
    let target = w.take(keys.target);
    let calc = w.take("queryCalculation");
    let field = w.take("queryField");
    let edge = w.take(keys.edge);
    let no_value = w.take("noValueText");
    let invalid = w.take("invalidValueText");
    let custom = w.take("customFormat");
    // The members of the other mode that sit in this object do not exist in the plugin: the walk reports them.
    w.finish(ctx);
    let query = match source.as_ref().map(|n| (n, n.str())) {
        None | Some((_, Some("input"))) => {
            if source.is_some() {
                ctx.meta();
            }
            false
        }
        Some((n, Some("query"))) => {
            let reason = format!("a clock has no query (4.33i, rule 2): {}", QUERY_HINT);
            ctx.unsupported(&n.ptr, Some(n.v), &reason, Fallback::other("options.target = null"));
            true
        }
        Some((n, _)) => {
            ctx.unsupported(&n.ptr, Some(n.v), "the source must be input or query", Fallback::other("input"));
            false
        }
    };
    let target_out = if query {
        if target.is_some() {
            ctx.meta();
        }
        Out::Null
    } else {
        target_out(ctx, target.as_ref())
    };
    for n in [&calc, &field].into_iter().flatten() {
        // The default `last` of `queryCalculation` is metadata (15.6).
        if query && !is_trivial(n.v) && n.v.as_str() != Some("last") {
            ctx.dropped(&n.ptr, Some(n.v), "a clock has no query (4.33i)");
        } else {
            ctx.meta();
        }
    }
    let edge_out = match edge.as_ref() {
        None => Out::s("00:00:00"),
        Some(n) => match n.str() {
            Some(t) if plain_text(t, MAX_CLOCK_TEXT_CHARS) => {
                ctx.ok();
                Out::s(t)
            }
            _ => {
                let reason = format!("the text must have 0 to {MAX_CLOCK_TEXT_CHARS} characters, with no line end");
                ctx.unsupported(&n.ptr, Some(n.v), &reason, Fallback::other("00:00:00"));
                Out::s("00:00:00")
            }
        },
    };
    for (n, default) in [(&no_value, NO_VALUE), (&invalid, INVALID_VALUE)] {
        if let Some(n) = n {
            if n.str() == Some(default) {
                ctx.meta();
            } else {
                ctx.changed(&n.ptr, Some(n.v), "the clock shows these two texts, fixed (9.19k, section 3)");
            }
        }
    }
    let unit = match custom.as_ref().filter(|n| !n.is_null()).map(|n| (n, n.str())) {
        None | Some((_, Some(""))) => {
            let ptr = custom.as_ref().map_or_else(|| format!("{object_ptr}/customFormat"), |n| n.ptr.clone());
            let reason = "the words of Hune follow the units of 9.15: weeks, and the month of 30 days";
            ctx.changed(&ptr, custom.as_ref().map(|n| n.v), reason);
            "dtdurations"
        }
        Some((n, Some(p))) => match unit_of_pattern(p) {
            Some(unit) => {
                let reason =
                    "Hune shows every part, with no thousands separator, no plural and no text from the pattern";
                ctx.changed(&n.ptr, Some(n.v), reason);
                unit
            }
            None => {
                let reason = "Hune has the three units of 4.20: dtdurations, dthms and dtdhms";
                ctx.unsupported(&n.ptr, Some(n.v), reason, Fallback::other("dtdurations"));
                "dtdurations"
            }
        },
        Some((n, None)) => {
            ctx.unsupported(&n.ptr, Some(n.v), "the format must be a text", Fallback::other("dtdurations"));
            "dtdurations"
        }
    };
    Count { target: target_out, unit, edge: edge_out }
}

/// Maps the `options` of a clock to the member `options` of 4.33i.
pub(crate) fn clock_options(ctx: &mut Ctx, options: Option<Node>, options_ptr: &str) -> Out {
    let mut w = OptWalk::new(ctx, options, "options");
    let mode = w.take("mode");
    let style = w.take("style");
    let digital = w.take("digitalSettings");
    let refresh = w.take("refresh");
    let bg = w.take("bgColor");
    let mono = w.take("fontMono");
    let clock_type = w.take("clockType");
    let timezone = w.take("timezone");
    let countdown = w.take("countdownSettings");
    let countup = w.take("countupSettings");
    let description = w.take("descriptionSettings");
    let time = w.take("timeSettings");
    let zone = w.take("timezoneSettings");
    let date = w.take("dateSettings");
    w.finish(ctx);
    let mode = mode_out(ctx, mode.as_ref());
    style_out(ctx, style.as_ref());
    digital_out(ctx, digital);
    let (time_format, time_size, time_bold) = time_out(ctx, clock_type.as_ref(), time);
    let (date_format, date_size, date_bold) = date_out(ctx, date);
    let zone_format = zone_out(ctx, zone);
    let caption = description_out(ctx, description);
    let (used, other, used_keys) = match mode {
        "countdown" => (countdown, countup, Some(&COUNTDOWN)),
        "countup" => (countup, countdown, Some(&COUNTUP)),
        _ => (countdown, countup, None),
    };
    let count = match used_keys {
        Some(keys) => {
            let object_ptr = used.as_ref().map_or_else(|| format!("{options_ptr}/{}", keys.object), |n| n.ptr.clone());
            count_out(ctx, keys, used, &object_ptr)
        }
        None => {
            all_meta(ctx, used, &COUNT_MEMBERS);
            Count { target: Out::Null, unit: "dtdurations", edge: Out::s("00:00:00") }
        }
    };
    all_meta(ctx, other, &COUNT_MEMBERS);
    let tick = tick_out(ctx, refresh.as_ref());
    let font_mono = bool_opt(ctx, mono.as_ref(), false);
    let background = background_out(ctx, bg.as_ref());
    Out::members(vec![
        ("mode", Out::s(mode)),
        ("timezone", timezone_out(ctx, timezone.as_ref())),
        ("tick", tick),
        ("time_format", time_format),
        ("time_size", time_size),
        ("time_bold", time_bold),
        ("date_format", date_format),
        ("date_size", date_size),
        ("date_bold", date_bold),
        ("zone_format", zone_format),
        ("caption", caption),
        ("target", count.target),
        ("count_unit", Out::s(count.unit)),
        ("edge_text", count.edge),
        ("font_mono", font_mono),
        ("background", background),
    ])
}

/// Tells if the targets of the panel carry no query: each target has the members `refId`, `datasource` and the wrapper
/// members of the v2 forms only (4.33i, 15.6).
fn is_empty_query(v: &Value) -> bool {
    match v {
        Value::Array(items) => items.iter().all(is_empty_query),
        Value::Object(m) => m.iter().all(|(k, v)| match k.as_str() {
            "refId" | "datasource" | "kind" | "group" | "version" | "uid" | "type" | "name" => true,
            "hidden" => v == &Value::Bool(false),
            "spec" | "query" => v.is_object() && is_empty_query(v),
            _ => is_trivial(v),
        }),
        other => is_trivial(other),
    }
}

/// Maps the members of the panel that a clock does not use: the queries, the data source, the transformations, the field
/// configuration and the query options. The form of a new panel of the plugin is metadata.
pub(crate) fn drop_member(ctx: &mut Ctx, node: Option<&Node>, targets_empty: bool) {
    let Some(node) = node else { return };
    if is_trivial(node.v) || (targets_empty && is_empty_query(node.v)) {
        ctx.meta();
    } else {
        ctx.dropped(&node.ptr, Some(node.v), "a clock has no query and no field (4.33i)");
    }
}

/// Tells if the queries of a clock panel carry no query text, so that the data source and the targets are metadata.
pub(crate) fn queries_empty(queries: Option<&Node>) -> bool {
    queries.is_none_or(|n| is_empty_query(n.v))
}
