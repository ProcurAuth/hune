// SPDX-License-Identifier: MIT OR Apache-2.0
//! The value text of 9.15: the Rust copy of the function `formatNumber` of `web/js/units.js` (28.11).
//!
//! An alert message writes the value of a series with the unit of the alert (28.11). The page writes a value with
//! `formatNumber`. The two copies read the same vector files: `FE-06-units.json`, `FE-06-units-h.json` and
//! `FE-202-alert-value-text.json` (32.4). Thus a change of one copy that the other copy does not follow fails a test.
//!
//! The copy follows the rules of JavaScript (28.11, rule 4):
//!
//! - The text of a number (`String(v)`) is the text of 4.38, rule 9.
//! - `Math.round` gives the nearest integer, and a half goes to positive infinity.
//! - `Math.log` and `Math.log10` are ports of the functions `__ieee754_log` and `__ieee754_log10` of fdlibm. The
//!   JavaScript engines of Chrome, Node and Firefox use these functions. The `log` of the C library gives another
//!   last bit for some values, and then another number of decimals: 9.999999999999967e-12 is one such value.
//! - `10^d` is the double nearest to the exact power. It is exact for `d` from 0 to 22.
//!
//! The copy has no exact path of 9.15 (28.11, rule 3). The units `locale`, `dateTimeAsIso` and `dateTimeFromNow`
//! need a browser, so the copy uses the rules of a message for them (28.11, rule 5).
//!
//! This module does no I/O. It does not read a clock.

use crate::document::number_text;
use crate::time::civil_from_days;

/// The three parts of a value text (9.15): a prefix, a text and a suffix.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Parts {
    /// The text before the number, for example `$` or `-€`.
    pub prefix: String,
    /// The number.
    pub text: String,
    /// The text after the number, for example ` KiB` or `%`.
    pub suffix: String,
}

impl Parts {
    fn text(text: String) -> Parts {
        Parts { prefix: String::new(), text, suffix: String::new() }
    }

    fn with_suffix(text: String, suffix: &str) -> Parts {
        Parts { prefix: String::new(), text, suffix: suffix.to_owned() }
    }

    /// Joins the three parts with nothing between them, as the function `joinParts` of the page does.
    pub fn joined(&self) -> String {
        format!("{}{}{}", self.prefix, self.text, self.suffix)
    }
}

/// Gives the value text of a series in a message (28.11, rule 1).
///
/// The text is the joined parts of [`format_number`] with no decimals. The function removes each space (U+0020) at
/// the start and at the end, as the alert pages do (30a.7). For example, `sishort` gives `1` for 1.
pub fn value_text(v: f64, unit: &str) -> String {
    format_number(v, unit, None).joined().trim_matches(' ').to_owned()
}

/// Formats a number with a unit and decimals into its three parts (9.15). `None` means no decimals.
///
/// The function is the copy of `formatNumber` of `web/js/units.js`, with the rules of a message for the units
/// `locale`, `dateTimeAsIso` and `dateTimeFromNow` (28.11, rule 5). An empty unit is `none`.
pub fn format_number(v: f64, unit: &str, decimals: Option<u32>) -> Parts {
    let u = if unit.is_empty() { "none" } else { unit };
    let d = decimals;
    match u {
        // 28.11, rule 5: the server has no language, so `locale` has the rule of `none`.
        "none" | "locale" => return Parts::text(to_fixed(v, d)),
        "percent" => return Parts::with_suffix(to_fixed(v, d), "%"),
        _ => {}
    }
    if let Some(suffix) = u.strip_prefix("suffix:") {
        return Parts::with_suffix(to_fixed(v, d), suffix);
    }
    if let Some(prefix) = u.strip_prefix("prefix:") {
        return Parts { prefix: prefix.to_owned(), text: to_fixed(v, d), suffix: String::new() };
    }
    match u {
        "string" => return Parts::text(js_string(v)),
        "bool" | "bool_yes_no" | "bool_on_off" => return Parts::text(bool_word(u, v).to_owned()),
        // 28.11, rule 5: the time of a message is in UTC, and a relative time is false when a person reads it later.
        "dateTimeAsIso" | "dateTimeFromNow" => return Parts::text(date_text(v, d)),
        _ => {}
    }
    if !v.is_finite() {
        return Parts::with_suffix(to_fixed(v, d), if u == "percentunit" { "%" } else { "" });
    }
    if let Some(scale) = scale_of(u) {
        return scale.apply(v, d);
    }
    match u {
        "percentunit" => Parts::with_suffix(to_fixed(100.0 * v, d), "%"),
        "dthms" => clock(v, false),
        "dtdhms" => clock(v, true),
        "ms" => ladder(v, &MS_ROWS, d),
        "s" if v == 0.0 => Parts::with_suffix("0".to_owned(), " s"),
        "s" => ladder(v, &S_ROWS, d),
        "ns" => ladder(v, &NS_ROWS, d),
        "\u{b5}s" => ladder(v, &US_ROWS, d),
        "m" => ladder(v, &M_ROWS, d),
        "h" => ladder(v, &H_ROWS, d),
        "d" => ladder(v, &D_ROWS, d),
        "dtdurationms" => duration_words(v, 1.0, decimals),
        "dtdurations" => duration_words(v, 1000.0, decimals),
        "currencyUSD" | "currencyEUR" => {
            let symbol = if u == "currencyUSD" { "$" } else { "\u{20ac}" };
            let mut parts = Scale { base: 1000.0, names: &COUNT_SCALE, start: 0, unit: "" }.apply(v.abs(), d);
            parts.prefix = format!("{}{symbol}", if v < 0.0 { "-" } else { "" });
            parts
        }
        // A unit outside the list of 4.20 is not valid in a document. The page then shows the plain number.
        _ => Parts::text(to_fixed(v, d)),
    }
}

/// Gives the fixed text of 9.15 (`to_fixed`): the automatic decimals of [`auto_decimals`] when `decimals` is `None`.
pub fn to_fixed(v: f64, decimals: Option<u32>) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v == f64::INFINITY {
        return "\u{221e}".to_owned();
    }
    if v == f64::NEG_INFINITY {
        return "-\u{221e}".to_owned();
    }
    let d = decimals.unwrap_or_else(|| auto_decimals(v));
    let zeros = |n: u32| "0".repeat(usize::try_from(n).unwrap_or(0));
    if v == 0.0 {
        // `(0).toFixed(d)`.
        return if d == 0 { "0".to_owned() } else { format!("0.{}", zeros(d)) };
    }
    let factor = pow10(i32::try_from(d).unwrap_or(i32::MAX));
    let text = js_string(js_round(v * factor) / factor);
    if text.contains('e') {
        return text;
    }
    let precision = text.find('.').map_or(0, |pos| text.len() - pos - 1);
    let precision = u32::try_from(precision).unwrap_or(u32::MAX);
    if precision < d {
        let dot = if precision == 0 { "." } else { "" };
        return format!("{text}{dot}{}", zeros(d - precision));
    }
    text
}

/// Gives the automatic decimals of a value (9.15, `auto_decimals`).
///
/// The function computes `log10(|v|)` as `ln(|v|) / LN10`, as the page and Grafana do. Thus `99.99999999999999`
/// gives 1 decimal and the text `100.0`.
pub fn auto_decimals(v: f64) -> u32 {
    if !v.is_finite() || v.fract() == 0.0 {
        return 0;
    }
    let abs = v.abs();
    let mut dec = -(js_log(abs) / std::f64::consts::LN_10).floor() + 1.0;
    // `dec` is between -307 and 326, so the cast keeps the value.
    let norm = abs / pow10(-(dec as i32));
    if norm > 2.25 {
        dec += 1.0;
    }
    dec.max(0.0) as u32
}

/// Gives the text `YYYY-MM-DD HH:mm:ss` of an epoch time in milliseconds, in UTC (`formatTime` of the page).
///
/// A value that is not finite gives the empty text. A value outside the range of a JavaScript date (8.64e15 ms
/// from the epoch) gives `None`: the page then has no text. A year before the year 1 has the number of its era, as
/// the page writes it: the year 0 is `0001`.
pub fn format_time_utc(ms: f64) -> Option<String> {
    if !ms.is_finite() {
        return Some(String::new());
    }
    let whole = ms.floor();
    if whole.abs() > 8.64e15 {
        return None;
    }
    // The range check keeps the value inside i64.
    let whole = whole as i64;
    let seconds = whole.div_euclid(1000);
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let in_day = seconds.rem_euclid(86_400);
    let year = if year <= 0 { 1 - year } else { year };
    Some(format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", in_day / 3600, in_day % 3600 / 60, in_day % 60))
}

/// The text of a date unit in a message (28.11, rule 5). The page has no text for a time outside the range of a
/// JavaScript date: the copy then gives the text of `none`, so that a message always holds the value.
fn date_text(v: f64, d: Option<u32>) -> String {
    format_time_utc(v).unwrap_or_else(|| to_fixed(v, d))
}

fn bool_word(unit: &str, v: f64) -> &'static str {
    let (yes, no) = match unit {
        "bool_yes_no" => ("Yes", "No"),
        "bool_on_off" => ("On", "Off"),
        _ => ("True", "False"),
    };
    if v.is_nan() {
        "NaN"
    } else if v == 0.0 {
        no
    } else {
        yes
    }
}

// ------------------------------------------------------------------ the scales

const SHORT: [&str; 9] = ["", " K", " Mil", " Bil", " Tri", " Quadr", " Quint", " Sext", " Sept"];
const BIN: [&str; 9] = [" ", " Ki", " Mi", " Gi", " Ti", " Pi", " Ei", " Zi", " Yi"];
/// The SI prefixes of the steps -5 to 8. The step 0 has none.
const SI: [&str; 14] = [" f", " p", " n", " \u{b5}", " m", " ", " k", " M", " G", " T", " P", " E", " Z", " Y"];
const COUNT_SCALE: [&str; 5] = ["", "K", "M", "B", "T"];

/// A scaled unit of Grafana 12.4.2 (its `scaledUnits`, 9.15).
struct Scale {
    /// 1000 or 1024.
    base: f64,
    /// The names of the steps.
    names: &'static [&'static str],
    /// The start step: the position of the name of the value 1 in `names`.
    start: usize,
    /// The text after the name of the step.
    unit: &'static str,
}

impl Scale {
    /// The step is `floor(log10|v| / log10(base))`, 0 for `v = 0`, kept between `-start` and the last name.
    fn apply(&self, v: f64, d: Option<u32>) -> Parts {
        let step = if v == 0.0 { 0.0 } else { (js_log10(v.abs()) / js_log10(self.base)).floor() };
        let lowest = -(self.start as f64);
        let highest = (self.names.len() - self.start - 1) as f64;
        // The step is between -5 and 8, so the cast keeps the value.
        let k = step.max(lowest).min(highest) as i32;
        let power = if self.base == 1024.0 { 2f64.powi(10 * k) } else { pow10(3 * k) };
        let name = self.names[usize::try_from(i64::from(k) + self.start as i64).unwrap_or(0)];
        Parts::with_suffix(to_fixed(v / power, d), &format!("{name}{}", self.unit))
    }
}

/// Gives the scale of a scaled unit, or `None` for another unit. The table is the table `SCALED` of the page.
fn scale_of(unit: &str) -> Option<Scale> {
    let scale = |base, names: &'static [&'static str], start, unit| Some(Scale { base, names, start, unit });
    match unit {
        "short" => scale(1000.0, &SHORT, 0, ""),
        "bytes" => scale(1024.0, &BIN, 0, "B"),
        "kbytes" => scale(1024.0, &BIN, 1, "B"),
        "mbytes" => scale(1024.0, &BIN, 2, "B"),
        "gbytes" => scale(1024.0, &BIN, 3, "B"),
        "tbytes" => scale(1024.0, &BIN, 4, "B"),
        "bits" => scale(1024.0, &BIN, 0, "b"),
        "binBps" => scale(1024.0, &BIN, 0, "B/s"),
        "decbytes" => scale(1000.0, &SI, 5, "B"),
        "deckbytes" => scale(1000.0, &SI, 6, "B"),
        "decmbytes" => scale(1000.0, &SI, 7, "B"),
        "decgbytes" => scale(1000.0, &SI, 8, "B"),
        "dectbytes" => scale(1000.0, &SI, 9, "B"),
        "decbits" => scale(1000.0, &SI, 5, "b"),
        "bps" => scale(1000.0, &SI, 5, "b/s"),
        "Kbits" => scale(1000.0, &SI, 6, "b/s"),
        "Mbits" => scale(1000.0, &SI, 7, "b/s"),
        "Gbits" => scale(1000.0, &SI, 8, "b/s"),
        "Bps" => scale(1000.0, &SI, 5, "B/s"),
        "KBs" => scale(1000.0, &SI, 6, "B/s"),
        "MBs" => scale(1000.0, &SI, 7, "B/s"),
        "GBs" => scale(1000.0, &SI, 8, "B/s"),
        "hertz" => scale(1000.0, &SI, 5, "Hz"),
        "sishort" => scale(1000.0, &SI, 5, ""),
        // The counts of Grafana (`simpleCountUnit`): the steps ``, `K`, `M`, `B`, `T`, then a space and the word.
        "reqps" => scale(1000.0, &COUNT_SCALE, 0, " req/s"),
        "ops" => scale(1000.0, &COUNT_SCALE, 0, " ops/s"),
        "rps" => scale(1000.0, &COUNT_SCALE, 0, " rd/s"),
        "iops" => scale(1000.0, &COUNT_SCALE, 0, " io/s"),
        "rowsps" => scale(1000.0, &COUNT_SCALE, 0, " rows/s"),
        "rowspm" => scale(1000.0, &COUNT_SCALE, 0, " rows/m"),
        "recps" => scale(1000.0, &COUNT_SCALE, 0, " rec/s"),
        "cps" => scale(1000.0, &COUNT_SCALE, 0, " c/s"),
        "wps" => scale(1000.0, &COUNT_SCALE, 0, " wr/s"),
        "opm" => scale(1000.0, &COUNT_SCALE, 0, " ops/m"),
        "reqpm" => scale(1000.0, &COUNT_SCALE, 0, " req/m"),
        "rpm" => scale(1000.0, &COUNT_SCALE, 0, " rd/m"),
        _ => None,
    }
}

// ------------------------------------------------------------------ the time units

/// One row of a time unit: below `bound` (on `|v|`), the text is `v * factor` (`mul`) or `v / factor`, then `suffix`.
/// A row with `word` takes the plural form when the scaled value is more than 1 in size.
struct Row {
    bound: f64,
    mul: bool,
    factor: f64,
    suffix: &'static str,
    word: bool,
}

const fn div(bound: f64, factor: f64, suffix: &'static str, word: bool) -> Row {
    Row { bound, mul: false, factor, suffix, word }
}

const fn mul(bound: f64, factor: f64, suffix: &'static str) -> Row {
    Row { bound, mul: true, factor, suffix, word: false }
}

const MS_ROWS: [Row; 6] = [
    div(1000.0, 1.0, " ms", false),
    div(60000.0, 1000.0, " s", false),
    div(3_600_000.0, 60000.0, " min", true),
    div(86_400_000.0, 3_600_000.0, " hour", true),
    div(31_536_000_000.0, 86_400_000.0, " day", true),
    div(f64::INFINITY, 31_536_000_000.0, " year", true),
];
const S_ROWS: [Row; 9] = [
    mul(0.000001, 1e9, " ns"),
    mul(0.001, 1e6, " \u{b5}s"),
    mul(1.0, 1000.0, " ms"),
    div(60.0, 1.0, " s", false),
    div(3600.0, 60.0, " min", true),
    div(86400.0, 3600.0, " hour", true),
    div(604_800.0, 86400.0, " day", true),
    div(31_536_000.0, 604_800.0, " week", true),
    div(f64::INFINITY, 31_556_900.0, " year", true),
];
const NS_ROWS: [Row; 7] = [
    div(1000.0, 1.0, " ns", false),
    div(1e6, 1000.0, " \u{b5}s", false),
    div(1e9, 1e6, " ms", false),
    div(6e10, 1e9, " s", false),
    div(3.6e12, 6e10, " min", true),
    div(8.64e13, 3.6e12, " hour", true),
    div(f64::INFINITY, 8.64e13, " day", true),
];
const US_ROWS: [Row; 3] =
    [div(1000.0, 1.0, " \u{b5}s", false), div(1e6, 1000.0, " ms", false), div(f64::INFINITY, 1e6, " s", false)];
// The first rows of `m` and `h` have a word with no plural form.
const M_ROWS: [Row; 5] = [
    div(60.0, 1.0, " min", false),
    div(1440.0, 60.0, " hour", true),
    div(10080.0, 1440.0, " day", true),
    div(604_800.0, 10080.0, " week", true),
    div(f64::INFINITY, 525_948.0, " year", true),
];
const H_ROWS: [Row; 4] = [
    div(24.0, 1.0, " hour", false),
    div(168.0, 24.0, " day", true),
    div(8760.0, 168.0, " week", true),
    div(f64::INFINITY, 8760.0, " year", true),
];
const D_ROWS: [Row; 3] =
    [div(7.0, 1.0, " day", true), div(365.0, 7.0, " week", true), div(f64::INFINITY, 365.0, " year", true)];

/// The first row whose bound is above `|v|`. The test of the plural form uses the value before the round.
fn ladder(v: f64, rows: &[Row], d: Option<u32>) -> Parts {
    let abs = v.abs();
    for row in rows {
        if abs < row.bound {
            let size = if row.mul { v * row.factor } else { v / row.factor };
            let plural = if row.word && size.abs() > 1.0 { "s" } else { "" };
            return Parts::with_suffix(to_fixed(size, d), &format!("{}{plural}", row.suffix));
        }
    }
    // The last bound of each table is infinite, and the caller gives a finite value.
    Parts::text(to_fixed(v, d))
}

/// The clock of `v` seconds of `dthms` and `dtdhms` (9.15).
fn clock(v: f64, with_days: bool) -> Parts {
    let a = v.abs();
    let days = if with_days { (a / 86400.0).floor() } else { 0.0 };
    // Above 1e22 s the difference can be below 0: Grafana writes its size.
    let s = (a - days * 24.0 * 3600.0).abs();
    let two = |n: f64| if n > 9.0 { js_string(n) } else { format!("0{}", js_string(n)) };
    let day_text = if days > 0.0 { format!("{} d ", js_string(days)) } else { String::new() };
    let text = format!(
        "{day_text}{}:{}:{}",
        two((s / 3600.0).floor()),
        two(((s % 3600.0) / 60.0).floor()),
        two(((s % 3600.0) % 60.0).floor())
    );
    Parts::with_suffix(text, if v < 0.0 { " ago" } else { "" })
}

/// The parts of a duration in words, with their size in milliseconds (9.15).
const DURATION_PARTS: [(&str, f64); 8] = [
    ("year", 365.0 * 86_400_000.0),
    ("month", 30.0 * 86_400_000.0),
    ("week", 7.0 * 86_400_000.0),
    ("day", 86_400_000.0),
    ("hour", 3_600_000.0),
    ("minute", 60000.0),
    ("second", 1000.0),
    ("millisecond", 1.0),
];

/// The duration in words of `dtdurationms` and `dtdurations`: `decimals + 1` parts, from the first part that is 1 or
/// more (9.15). `per_unit` is 1 for milliseconds and 1000 for seconds.
fn duration_words(v: f64, per_unit: f64, decimals: Option<u32>) -> Parts {
    if v == 0.0 {
        return Parts::text(if per_unit == 1.0 { "0 milliseconds" } else { "0 seconds" }.to_owned());
    }
    let mut rest = v.abs() * per_unit;
    let start = DURATION_PARTS.iter().position(|&(_, size)| rest >= size).unwrap_or(DURATION_PARTS.len() - 1);
    let want = usize::try_from(decimals.unwrap_or(0)).unwrap_or(usize::MAX).saturating_add(1);
    let mut out = Vec::new();
    for &(word, size) in DURATION_PARTS.iter().skip(start).take(want) {
        let n = (rest / size).floor();
        rest -= n * size;
        out.push(format!("{} {word}{}", js_string(n), if n == 1.0 { "" } else { "s" }));
    }
    Parts::with_suffix(out.join(", "), if v < 0.0 { " ago" } else { "" })
}

// ------------------------------------------------------------------ the rules of JavaScript

/// `String(v)` of JavaScript: the text of 4.38, rule 9, for a finite value.
fn js_string(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_owned()
    } else if v == f64::INFINITY {
        "Infinity".to_owned()
    } else if v == f64::NEG_INFINITY {
        "-Infinity".to_owned()
    } else {
        number_text(v)
    }
}

/// `Math.round` of JavaScript: the nearest integer, and a half goes to positive infinity. The result keeps the sign
/// of a zero: -0.4 gives -0.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    // For each double, `x - floor` is exact, or it is at least 0.5 when its exact value is at least 0.5.
    let r = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    if r == 0.0 { 0.0f64.copysign(x) } else { r }
}

/// The double nearest to `10^k`. It is exact for `k` from 0 to 22 (28.11, rule 4). It is infinite above about 10^308.
fn pow10(k: i32) -> f64 {
    const EXACT: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19,
        1e20, 1e21, 1e22,
    ];
    match usize::try_from(k) {
        Ok(i) if i < EXACT.len() => EXACT[i],
        // The parse of a decimal text gives the nearest double. The text `1e<k>` always parses.
        _ => format!("1e{k}").parse().unwrap_or(f64::NAN),
    }
}

// The two functions below are ports of the functions `__ieee754_log` (e_log.c) and `__ieee754_log10` (e_log10.c)
// of fdlibm 5.3. The JavaScript engines use them for `Math.log` and `Math.log10`. The notice of fdlibm:
//
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//
// Developed at SunPro, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.

/// The high word of a double, with its sign.
fn high_word(x: f64) -> i32 {
    // The cast keeps the 32 bits: the sign bit becomes the sign.
    (x.to_bits() >> 32) as u32 as i32
}

/// The low word of a double.
fn low_word(x: f64) -> u32 {
    // The cast keeps the low 32 bits.
    x.to_bits() as u32
}

/// The double `x` with the high word `high`.
fn with_high_word(x: f64, high: i32) -> f64 {
    // The cast keeps the 32 bits of `high`.
    f64::from_bits((u64::from(high as u32) << 32) | (x.to_bits() & 0xffff_ffff))
}

const TWO54: f64 = 1.801_439_850_948_198_4e16;

/// `Math.log` of JavaScript: the natural logarithm of fdlibm.
#[allow(clippy::excessive_precision)]
fn js_log(x: f64) -> f64 {
    const LN2_HI: f64 = 6.93147180369123816490e-01;
    const LN2_LO: f64 = 1.90821492927058770002e-10;
    const LG1: f64 = 6.666666666666735130e-01;
    const LG2: f64 = 3.999999999940941908e-01;
    const LG3: f64 = 2.857142874366239149e-01;
    const LG4: f64 = 2.222219843214978396e-01;
    const LG5: f64 = 1.818357216161805012e-01;
    const LG6: f64 = 1.531383769920937332e-01;
    const LG7: f64 = 1.479819860511658591e-01;
    let mut x = x;
    let mut hx = high_word(x);
    let lx = low_word(x);
    let mut k: i32 = 0;
    if hx < 0x0010_0000 {
        // x < 2^-1022.
        if ((hx & 0x7fff_ffff) as u32 | lx) == 0 {
            return f64::NEG_INFINITY;
        }
        if hx < 0 {
            return f64::NAN;
        }
        // A subnormal number: scale x up.
        k -= 54;
        x *= TWO54;
        hx = high_word(x);
    }
    if hx >= 0x7ff0_0000 {
        return x + x;
    }
    k += (hx >> 20) - 1023;
    hx &= 0x000f_ffff;
    let i = (hx + 0x95f64) & 0x0010_0000;
    // Normalize x or x/2.
    x = with_high_word(x, hx | (i ^ 0x3ff0_0000));
    k += i >> 20;
    let f = x - 1.0;
    let dk = f64::from(k);
    if (0x000f_ffff & (2 + hx)) < 3 {
        // -2^-20 <= f < 2^-20.
        if f == 0.0 {
            return if k == 0 { 0.0 } else { dk * LN2_HI + dk * LN2_LO };
        }
        let r = f * f * (0.5 - 0.333_333_333_333_333_33 * f);
        return if k == 0 { f - r } else { dk * LN2_HI - ((r - dk * LN2_LO) - f) };
    }
    let s = f / (2.0 + f);
    let z = s * s;
    let w = z * z;
    let t1 = w * (LG2 + w * (LG4 + w * LG6));
    let t2 = z * (LG1 + w * (LG3 + w * (LG5 + w * LG7)));
    let r = t2 + t1;
    if ((hx - 0x6147a) | (0x6b851 - hx)) > 0 {
        let hfsq = 0.5 * f * f;
        if k == 0 { f - (hfsq - s * (hfsq + r)) } else { dk * LN2_HI - ((hfsq - (s * (hfsq + r) + dk * LN2_LO)) - f) }
    } else if k == 0 {
        f - s * (f - r)
    } else {
        dk * LN2_HI - ((s * (f - r) - dk * LN2_LO) - f)
    }
}

/// `Math.log10` of JavaScript: the logarithm to base 10 of fdlibm.
#[allow(clippy::excessive_precision)]
fn js_log10(x: f64) -> f64 {
    // 1 / ln(10): the constant `ivln10` of fdlibm, 0x3FDBCB7B1526E50E.
    const IVLN10: f64 = std::f64::consts::LOG10_E;
    const LOG10_2HI: f64 = 3.01029995663611771306e-01;
    const LOG10_2LO: f64 = 3.69423907715893078616e-13;
    let mut x = x;
    let mut hx = high_word(x);
    let lx = low_word(x);
    let mut k: i32 = 0;
    if hx < 0x0010_0000 {
        if ((hx & 0x7fff_ffff) as u32 | lx) == 0 {
            return f64::NEG_INFINITY;
        }
        if hx < 0 {
            return f64::NAN;
        }
        k -= 54;
        x *= TWO54;
        hx = high_word(x);
    }
    if hx >= 0x7ff0_0000 {
        return x + x;
    }
    k += (hx >> 20) - 1023;
    let i = i32::from(k < 0);
    hx = (hx & 0x000f_ffff) | ((0x3ff - i) << 20);
    let y = f64::from(k + i);
    x = with_high_word(x, hx);
    let z = y * LOG10_2LO + IVLN10 * js_log(x);
    z + y * LOG10_2HI
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_round_sends_a_half_to_positive_infinity() {
        for (x, want) in [
            (2.5, 3.0),
            (-2.5, -2.0),
            (-1234.5, -1234.0),
            (0.49999999999999994, 0.0),
            (-0.5000000000000001, -1.0),
            (4_503_599_627_370_495.5, 4_503_599_627_370_496.0),
            (1e300, 1e300),
            (f64::INFINITY, f64::INFINITY),
        ] {
            assert_eq!(js_round(x).to_bits(), f64::to_bits(want), "{x}");
        }
        assert!(js_round(f64::NAN).is_nan());
        assert_eq!(js_round(-0.4).to_bits(), (-0.0f64).to_bits());
        assert_eq!(js_round(-0.5).to_bits(), (-0.0f64).to_bits());
    }

    #[test]
    fn the_logarithms_are_the_logarithms_of_the_engines() {
        // The values of Node 22 (V8): `Math.log(x) / Math.LN10` and `Math.log10(x)`.
        assert_eq!(js_log(1000.0) / std::f64::consts::LN_10, 2.9999999999999996);
        assert_eq!(js_log10(1000.0), 3.0);
        assert_eq!(js_log10(1024.0), 3.010299956639812);
        // The `log` of the C library gives -12 here, and V8 gives -11.
        assert_eq!((js_log(9.999999999999967e-12) / std::f64::consts::LN_10).floor(), -11.0);
        assert_eq!(js_log(0.0), f64::NEG_INFINITY);
        assert!(js_log(-1.0).is_nan());
        assert_eq!(js_log(1.0), 0.0);
        assert_eq!(js_log(f64::INFINITY), f64::INFINITY);
        assert_eq!(js_log10(5e-324), -323.3062153431158);
    }

    #[test]
    fn auto_decimals_uses_the_math_log_of_the_engines() {
        // `autoDecimals` of the page on Node 22. With the `log` of the C library, the copy gives 14 and 19.
        assert_eq!(auto_decimals(9.999999999999967e-12), 13);
        assert_eq!(auto_decimals(9.999999999999954e-18), 20);
    }

    #[test]
    fn pow10_is_the_nearest_double() {
        assert_eq!(pow10(0), 1.0);
        assert_eq!(pow10(22), 1e22);
        assert_eq!(pow10(23), 1e23);
        assert_eq!(pow10(-4), 0.0001);
        assert_eq!(pow10(309), f64::INFINITY);
        assert_eq!(pow10(-400), 0.0);
    }

    #[test]
    fn a_tiny_value_gives_the_text_of_the_page() {
        // 28.11, rule 7: below about 1e-307, 10^d is infinite, and the text is NaN and a run of zeros.
        let text = to_fixed(5e-324, None);
        assert_eq!(text.len(), 330);
        assert!(text.starts_with("NaN.000"));
    }

    #[test]
    fn a_date_outside_the_range_of_a_javascript_date_gives_the_number() {
        assert_eq!(format_time_utc(8.64e15).as_deref(), Some("275760-09-13 00:00:00"));
        assert_eq!(format_time_utc(-8.64e15).as_deref(), Some("271822-04-20 00:00:00"));
        assert_eq!(format_time_utc(-62_135_596_800_001.0).as_deref(), Some("0001-12-31 23:59:59"));
        assert_eq!(format_time_utc(f64::NAN).as_deref(), Some(""));
        assert_eq!(format_time_utc(8.64e15 + 1.0), None);
        assert_eq!(value_text(1e20, "dateTimeAsIso"), "100000000000000000000");
        // The page takes the floor of the milliseconds: -1.5 is -2 ms.
        assert_eq!(value_text(-1.5, "dateTimeFromNow"), "1969-12-31 23:59:59");
    }
}
