// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reader of the JSON answer of a Prometheus server (8d.6). Pure: no I/O.
//!
//! The reader uses `serde` seeds and visitors, so no `serde_json::Value` exists for a series. A sample time
//! is read from its exact JSON text, and a sample value is a double at once: a sample takes 16 bytes.
//! The reader keeps at most `max_series` series. An answer with more series is counted, and the reader drops
//! the series that it holds, so the memory stays bounded. Each fault has a fixed English reason that holds no
//! byte of the answer.

use serde::Deserialize;
use serde::Deserializer as _;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;
use std::cell::{Cell, RefCell};
use std::fmt;

/// The greatest `warning` text or `error` text that the reader keeps: the first line, cut at this length.
pub(crate) const MESSAGE_CUT_BYTES: usize = 1000;

/// The greatest time of a sample, in milliseconds: 4294967295.999 seconds (8d.6).
const MAX_TIME_MS: i64 = 4_294_967_295_999;

/// One sample: the time in epoch milliseconds and the value.
pub(crate) type Sample = (i64, f64);

/// One series: its labels, sorted by name with no duplicate, and its samples.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Series {
    pub labels: Vec<(String, String)>,
    pub samples: Vec<Sample>,
}

/// The result type that the reader accepts for a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A range query: `matrix` only.
    Range,
    /// An instant query: `matrix`, `vector`, `scalar` or `string`.
    Instant,
    /// `labels` and `label_values`: an array of texts.
    Names,
}

/// The data of an answer that the reader keeps.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Payload {
    /// A `matrix` or a `vector`. `count` is the number of series of the answer. `series` is empty when `count`
    /// is above `max_series`. `native` is true when one series holds a native histogram. `matrix` is true for a
    /// `matrix`.
    Series { series: Vec<Series>, count: u64, native: bool, matrix: bool },
    /// A `scalar`.
    Scalar(Sample),
    /// A `string`: its time and its text.
    Text(i64, String),
    /// The names of `labels` or `label_values`.
    Names(Vec<String>),
}

/// An answer with the status 200.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Envelope {
    /// The member `status` is the text `success`.
    pub success: bool,
    /// The member `data`.
    pub payload: Option<Payload>,
    /// The first warning, its first line cut at [`MESSAGE_CUT_BYTES`]. `None` when the list is empty.
    pub warning: Option<String>,
}

/// The state that the seeds share: the cap of series, and the reason of the first fault.
struct Ctx {
    max_series: u64,
    reason: Cell<Option<&'static str>>,
    /// The first warning, set while the list is read.
    warning: RefCell<Option<String>>,
}

impl Ctx {
    fn bad<E: de::Error>(&self, reason: &'static str) -> E {
        if self.reason.get().is_none() {
            self.reason.set(Some(reason));
        }
        E::custom(reason)
    }
}

/// The reason when serde itself refuses the text: it is not JSON, or a member has another JSON type.
const GENERIC_REASON: &str = "The answer does not have the JSON shape of 8d.6.";

/// Reads the body of an answer with the status 200.
///
/// # Errors
/// The fixed reason of the first fault.
pub(crate) fn read_envelope(text: &str, shape: Shape, max_series: u64) -> Result<Envelope, &'static str> {
    let ctx = Ctx { max_series, reason: Cell::new(None), warning: RefCell::new(None) };
    let mut de = serde_json::Deserializer::from_str(text);
    let result = EnvelopeSeed { ctx: &ctx, shape }.deserialize(&mut de).and_then(|e| de.end().map(|()| e));
    match result {
        Ok(envelope) => Ok(envelope),
        Err(_) => Err(ctx.reason.get().unwrap_or(GENERIC_REASON)),
    }
}

/// The index of a member name in a closed list, or the length of the list for an unknown name.
struct KeySeed(&'static [&'static str]);

impl<'de> DeserializeSeed<'de> for KeySeed {
    type Value = usize;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<usize, D::Error> {
        struct V(&'static [&'static str]);
        impl Visitor<'_> for V {
            type Value = usize;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a member name")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<usize, E> {
                Ok(self.0.iter().position(|n| *n == v).unwrap_or(self.0.len()))
            }
        }
        d.deserialize_str(V(self.0))
    }
}

// ---- The envelope ----

struct EnvelopeSeed<'a> {
    ctx: &'a Ctx,
    shape: Shape,
}

impl<'de> DeserializeSeed<'de> for EnvelopeSeed<'_> {
    type Value = Envelope;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Envelope, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for EnvelopeSeed<'_> {
    type Value = Envelope;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Envelope, A::Error> {
        const KEYS: &[&str] = &["status", "data", "warnings", "infos"];
        let ctx = self.ctx;
        let (mut success, mut payload, mut seen) = (None, None, [false; 3]);
        while let Some(k) = map.next_key_seed(KeySeed(KEYS))? {
            if k < 3 && std::mem::replace(&mut seen[k], true) {
                return Err(ctx.bad("A member of the answer comes twice."));
            }
            match k {
                0 => success = Some(map.next_value_seed(StatusSeed(ctx))? == "success"),
                1 => payload = Some(map.next_value_seed(DataSeed { ctx, shape: self.shape })?),
                2 => map.next_value_seed(WarningsSeed(ctx))?,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(Envelope { success: success.unwrap_or(false), payload, warning: ctx.warning.borrow_mut().take() })
    }
}

/// A text of the member `status`, or a text of at most 64 bytes.
struct StatusSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for StatusSeed<'_> {
    type Value = String;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<String, D::Error> {
        struct V<'a>(&'a Ctx);
        impl Visitor<'_> for V<'_> {
            type Value = String;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a text")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
                if v.len() > 64 {
                    return Err(self.0.bad("The member status is not a short text."));
                }
                Ok(v.to_owned())
            }
        }
        d.deserialize_str(V(self.0))
    }
}

/// The member `warnings`: an array of texts. The seed keeps the first one.
struct WarningsSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for WarningsSeed<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for WarningsSeed<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of texts")
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut first = true;
        while let Some(item) = seq.next_element_seed(FirstLineSeed { cut: MESSAGE_CUT_BYTES, bad: self.0 })? {
            if first {
                first = false;
                *self.0.warning.borrow_mut() = Some(item);
            }
        }
        Ok(())
    }
}

/// A text: the seed keeps its first line, cut at `cut` bytes at a character boundary.
struct FirstLineSeed<'a> {
    cut: usize,
    bad: &'a Ctx,
}

impl<'de> DeserializeSeed<'de> for FirstLineSeed<'_> {
    type Value = String;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<String, D::Error> {
        struct V<'a>(usize, &'a Ctx);
        impl Visitor<'_> for V<'_> {
            type Value = String;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a text")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
                Ok(first_line_cut(v, self.0).to_owned())
            }
            fn visit_unit<E: de::Error>(self) -> Result<String, E> {
                Err(self.1.bad("A warning is not a text."))
            }
        }
        d.deserialize_str(V(self.cut, self.bad))
    }
}

/// The first line of `s`, cut at `cut` bytes at a character boundary. A CR before the LF is not part of it.
pub(crate) fn first_line_cut(s: &str, cut: usize) -> &str {
    let line = s.split('\n').next().unwrap_or("");
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.len() <= cut {
        return line;
    }
    let mut end = cut;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

// ---- The member `data` ----

struct DataSeed<'a> {
    ctx: &'a Ctx,
    shape: Shape,
}

impl<'de> DeserializeSeed<'de> for DataSeed<'_> {
    type Value = Payload;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Payload, D::Error> {
        match self.shape {
            Shape::Names => d.deserialize_seq(NamesVisitor(self.ctx)),
            Shape::Range | Shape::Instant => d.deserialize_map(self),
        }
    }
}

/// The result types of 8d.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResultType {
    Matrix,
    Vector,
    Scalar,
    Text,
}

impl<'de> Visitor<'de> for DataSeed<'_> {
    type Value = Payload;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Payload, A::Error> {
        const KEYS: &[&str] = &["resultType", "result"];
        let ctx = self.ctx;
        let (mut rt, mut payload, mut pending): (Option<ResultType>, Option<Payload>, Option<&'de RawValue>) =
            (None, None, None);
        while let Some(k) = map.next_key_seed(KeySeed(KEYS))? {
            match k {
                0 => {
                    if rt.is_some() {
                        return Err(ctx.bad("The member resultType comes twice."));
                    }
                    rt = Some(map.next_value_seed(ResultTypeSeed { ctx, shape: self.shape })?);
                }
                1 => {
                    if payload.is_some() || pending.is_some() {
                        return Err(ctx.bad("The member result comes twice."));
                    }
                    match rt {
                        Some(rt) => payload = Some(map.next_value_seed(ResultSeed { ctx, rt })?),
                        // The member `result` came first: keep its text and read it when the type is known.
                        None => pending = Some(map.next_value::<&'de RawValue>()?),
                    }
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        if let (Some(raw), Some(rt)) = (pending, rt) {
            let mut de = serde_json::Deserializer::from_str(raw.get());
            payload = Some(ResultSeed { ctx, rt }.deserialize(&mut de).map_err(|_| ctx.bad(GENERIC_REASON))?);
        }
        payload.ok_or_else(|| ctx.bad("The member data has no member result or resultType."))
    }
}

struct ResultTypeSeed<'a> {
    ctx: &'a Ctx,
    shape: Shape,
}

impl<'de> DeserializeSeed<'de> for ResultTypeSeed<'_> {
    type Value = ResultType;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<ResultType, D::Error> {
        struct V<'a>(&'a Ctx, Shape);
        impl Visitor<'_> for V<'_> {
            type Value = ResultType;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a text")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<ResultType, E> {
                match (v, self.1) {
                    ("matrix", _) => Ok(ResultType::Matrix),
                    ("vector", Shape::Instant) => Ok(ResultType::Vector),
                    ("scalar", Shape::Instant) => Ok(ResultType::Scalar),
                    ("string", Shape::Instant) => Ok(ResultType::Text),
                    (_, Shape::Range) => Err(self.0.bad("The answer of a range query is not a matrix.")),
                    _ => Err(self.0.bad("The answer has an unknown resultType.")),
                }
            }
        }
        d.deserialize_str(V(self.ctx, self.shape))
    }
}

struct ResultSeed<'a> {
    ctx: &'a Ctx,
    rt: ResultType,
}

impl<'de> DeserializeSeed<'de> for ResultSeed<'_> {
    type Value = Payload;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Payload, D::Error> {
        match self.rt {
            ResultType::Matrix | ResultType::Vector => {
                d.deserialize_seq(SeriesListVisitor { ctx: self.ctx, rt: self.rt })
            }
            ResultType::Scalar => {
                let (t, v) = PairSeed { ctx: self.ctx, text: false }.deserialize(d)?;
                match v {
                    PairValue::Number(v) => Ok(Payload::Scalar((t, v))),
                    PairValue::Text(_) => Err(self.ctx.bad("A scalar has a text.")),
                }
            }
            ResultType::Text => {
                let (t, v) = PairSeed { ctx: self.ctx, text: true }.deserialize(d)?;
                match v {
                    PairValue::Text(s) => Ok(Payload::Text(t, s)),
                    PairValue::Number(_) => Err(self.ctx.bad("A string has a number.")),
                }
            }
        }
    }
}

// ---- The names ----

struct NamesVisitor<'a>(&'a Ctx);

impl<'de> Visitor<'de> for NamesVisitor<'_> {
    type Value = Payload;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of texts")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Payload, A::Error> {
        let mut names = Vec::new();
        while let Some(n) = seq.next_element_seed(PlainTextSeed(self.0))? {
            names.push(n);
        }
        Ok(Payload::Names(names))
    }
}

/// A text, kept whole.
struct PlainTextSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for PlainTextSeed<'_> {
    type Value = String;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<String, D::Error> {
        struct V<'a>(&'a Ctx);
        impl Visitor<'_> for V<'_> {
            type Value = String;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a text")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
                Ok(v.to_owned())
            }
            fn visit_unit<E: de::Error>(self) -> Result<String, E> {
                Err(self.0.bad("A name is not a text."))
            }
        }
        d.deserialize_str(V(self.0))
    }
}

// ---- The series ----

struct SeriesListVisitor<'a> {
    ctx: &'a Ctx,
    rt: ResultType,
}

impl<'de> Visitor<'de> for SeriesListVisitor<'_> {
    type Value = Payload;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of series")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Payload, A::Error> {
        let (mut series, mut count, mut native) = (Vec::new(), 0u64, false);
        while let Some((s, hist)) = seq.next_element_seed(SeriesSeed { ctx: self.ctx, rt: self.rt })? {
            native |= hist;
            count += 1;
            if count > self.ctx.max_series {
                // The answer is above the cap: the reader drops what it holds and only counts the rest.
                series = Vec::new();
            } else {
                series.push(s);
            }
        }
        Ok(Payload::Series { series, count, native, matrix: self.rt == ResultType::Matrix })
    }
}

struct SeriesSeed<'a> {
    ctx: &'a Ctx,
    rt: ResultType,
}

impl<'de> DeserializeSeed<'de> for SeriesSeed<'_> {
    /// The series, and `true` when it holds a native histogram.
    type Value = (Series, bool);

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(Series, bool), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for SeriesSeed<'_> {
    type Value = (Series, bool);

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a series")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(Series, bool), A::Error> {
        const KEYS: &[&str] = &["metric", "values", "value", "histograms", "histogram"];
        let ctx = self.ctx;
        let (mut labels, mut samples, mut native) = (None, None, false);
        while let Some(k) = map.next_key_seed(KeySeed(KEYS))? {
            match k {
                0 => {
                    if labels.is_some() {
                        return Err(ctx.bad("A series has two members metric."));
                    }
                    labels = Some(map.next_value_seed(LabelsSeed(ctx))?);
                }
                1 | 2 => {
                    let expected = if self.rt == ResultType::Matrix { 1 } else { 2 };
                    if k != expected {
                        return Err(ctx.bad("A series has the wrong member for its result type."));
                    }
                    if samples.is_some() {
                        return Err(ctx.bad("A series has two members of samples."));
                    }
                    samples = Some(if k == 1 {
                        map.next_value_seed(SamplesSeed(ctx))?
                    } else {
                        vec![map.next_value_seed(SampleSeed(ctx))?]
                    });
                }
                3 | 4 => {
                    // A native histogram. The reader does not read its content.
                    let v = map.next_value::<Option<IgnoredAny>>()?;
                    native |= v.is_some();
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        let Some(labels) = labels else {
            return Err(ctx.bad("A series has no member metric."));
        };
        if samples.is_none() && !native {
            return Err(ctx.bad("A series has no sample."));
        }
        Ok((Series { labels, samples: samples.unwrap_or_default() }, native))
    }
}

/// The member `metric`: an object of texts. The labels come sorted by name. A name twice is a fault.
struct LabelsSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for LabelsSeed<'_> {
    type Value = Vec<(String, String)>;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for LabelsSeed<'_> {
    type Value = Vec<(String, String)>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object of texts")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut labels: Vec<(String, String)> = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let value = map.next_value_seed(PlainTextSeed(self.0))?;
            labels.push((name, value));
        }
        labels.sort_by(|a, b| a.0.cmp(&b.0));
        if labels.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(self.0.bad("A label name comes twice in one metric."));
        }
        Ok(labels)
    }
}

// ---- The samples ----

struct SamplesSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for SamplesSeed<'_> {
    type Value = Vec<Sample>;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Vec<Sample>, D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for SamplesSeed<'_> {
    type Value = Vec<Sample>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of samples")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<Sample>, A::Error> {
        let mut samples = Vec::new();
        while let Some(s) = seq.next_element_seed(SampleSeed(self.0))? {
            samples.push(s);
        }
        Ok(samples)
    }
}

/// The value of a pair: a number for a sample, a text for a `string`.
enum PairValue {
    Number(f64),
    Text(String),
}

/// A sample: the pair `(time, number)`.
struct SampleSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for SampleSeed<'_> {
    type Value = Sample;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Sample, D::Error> {
        match (PairSeed { ctx: self.0, text: false }).deserialize(d)? {
            (t, PairValue::Number(v)) => Ok((t, v)),
            (_, PairValue::Text(_)) => Err(self.0.bad("A sample has no number.")),
        }
    }
}

/// An array of two items: a time and a text. With `text`, the text is kept. Else it is a number.
struct PairSeed<'a> {
    ctx: &'a Ctx,
    text: bool,
}

impl<'de> DeserializeSeed<'de> for PairSeed<'_> {
    type Value = (i64, PairValue);

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(i64, PairValue), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for PairSeed<'_> {
    type Value = (i64, PairValue);

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of two items")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(i64, PairValue), A::Error> {
        let ctx = self.ctx;
        let Some(t) = seq.next_element_seed(TimeSeed(ctx))? else {
            return Err(ctx.bad("A sample has no time."));
        };
        let v = if self.text {
            seq.next_element_seed(PlainTextSeed(ctx))?.map(PairValue::Text)
        } else {
            seq.next_element_seed(ValueSeed(ctx))?.map(PairValue::Number)
        };
        let Some(v) = v else {
            return Err(ctx.bad("A sample has no value."));
        };
        if seq.next_element::<IgnoredAny>()?.is_some() {
            return Err(ctx.bad("A sample has more than two items."));
        }
        Ok((t, v))
    }
}

/// A sample time: a JSON number from 0 to 4294967295.999 with 3 decimals at most. The seed reads its text.
struct TimeSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for TimeSeed<'_> {
    type Value = i64;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<i64, D::Error> {
        let raw: &'de RawValue = <&'de RawValue>::deserialize(d)?;
        parse_time_ms(raw.get()).ok_or_else(|| self.0.bad("A sample time is not a number of seconds with 3 decimals."))
    }
}

/// Reads `^[0-9]+(\.[0-9]{1,3})?$` as epoch milliseconds, at most 4294967295.999 seconds.
pub(crate) fn parse_time_ms(raw: &str) -> Option<i64> {
    let raw = raw.trim_matches([' ', '\t', '\n', '\r']);
    let (int, frac) = match raw.split_once('.') {
        Some((i, f)) => (i, f),
        None => (raw, ""),
    };
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() || int.len() > 10 || !digits(int) || frac.len() > 3 || !digits(frac) {
        return None;
    }
    if raw.contains('.') && frac.is_empty() {
        return None;
    }
    let secs: i64 = int.parse().ok()?;
    let mut ms = 0i64;
    for (i, b) in frac.bytes().enumerate() {
        ms += i64::from(b - b'0') * [100, 10, 1][i];
    }
    let total = secs * 1000 + ms;
    (total <= MAX_TIME_MS).then_some(total)
}

/// A sample value: the text of a number, `NaN`, `+Inf` or `-Inf`. The seed gives a double.
struct ValueSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for ValueSeed<'_> {
    type Value = f64;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<f64, D::Error> {
        struct V<'a>(&'a Ctx);
        impl Visitor<'_> for V<'_> {
            type Value = f64;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a text")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<f64, E> {
                parse_value(v).ok_or_else(|| self.0.bad("A sample value is not a number."))
            }
            fn visit_unit<E: de::Error>(self) -> Result<f64, E> {
                Err(self.0.bad("A sample value is not a text."))
            }
        }
        d.deserialize_str(V(self.0))
    }
}

/// Reads the text of a sample value (8d.6): a decimal with an optional sign and exponent, `NaN`, `+Inf` or
/// `-Inf`. A decimal that does not fit a finite double is refused.
pub(crate) fn parse_value(s: &str) -> Option<f64> {
    match s {
        "NaN" => return Some(f64::NAN),
        "+Inf" => return Some(f64::INFINITY),
        "-Inf" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int = digits(i);
    i += int;
    let mut frac = 0;
    if b.get(i) == Some(&b'.') {
        i += 1;
        frac = digits(i);
        i += frac;
    }
    if int == 0 && frac == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let exp = digits(i);
        if exp == 0 {
            return None;
        }
        i += exp;
    }
    if i != b.len() {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The error body of a status other than 200: `{"status":"error","errorType":...,"error":...}`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ErrorBody {
    pub is_error: bool,
    pub error_type: Option<String>,
    pub message: Option<String>,
}

/// Reads an error body. It gives `None` when the text is not a JSON object. A member with another JSON type than
/// a text counts as absent.
pub(crate) fn read_error_body(text: &str) -> Option<ErrorBody> {
    struct V;
    /// A text, or `None` for another JSON type. A text is cut at once.
    struct Lenient(Option<String>);
    impl<'de> Deserialize<'de> for Lenient {
        fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct LV;
            impl<'de> Visitor<'de> for LV {
                type Value = Lenient;
                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("any value")
                }
                fn visit_str<E: de::Error>(self, v: &str) -> Result<Lenient, E> {
                    Ok(Lenient(Some(first_line_cut(v, MESSAGE_CUT_BYTES).to_owned())))
                }
                fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Lenient, A::Error> {
                    while seq.next_element::<IgnoredAny>()?.is_some() {}
                    Ok(Lenient(None))
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Lenient, A::Error> {
                    while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                    Ok(Lenient(None))
                }
                fn visit_bool<E: de::Error>(self, _: bool) -> Result<Lenient, E> {
                    Ok(Lenient(None))
                }
                fn visit_i64<E: de::Error>(self, _: i64) -> Result<Lenient, E> {
                    Ok(Lenient(None))
                }
                fn visit_u64<E: de::Error>(self, _: u64) -> Result<Lenient, E> {
                    Ok(Lenient(None))
                }
                fn visit_f64<E: de::Error>(self, _: f64) -> Result<Lenient, E> {
                    Ok(Lenient(None))
                }
                fn visit_unit<E: de::Error>(self) -> Result<Lenient, E> {
                    Ok(Lenient(None))
                }
            }
            d.deserialize_any(LV)
        }
    }
    impl<'de> Visitor<'de> for V {
        type Value = ErrorBody;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ErrorBody, A::Error> {
            const KEYS: &[&str] = &["status", "errorType", "error"];
            let mut out = ErrorBody::default();
            while let Some(k) = map.next_key_seed(KeySeed(KEYS))? {
                match k {
                    0 => out.is_error = map.next_value::<Lenient>()?.0.as_deref() == Some("error"),
                    1 => out.error_type = map.next_value::<Lenient>()?.0,
                    2 => out.message = map.next_value::<Lenient>()?.0,
                    _ => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok(out)
        }
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let body = (&mut de).deserialize_map(V).ok()?;
    de.end().ok()?;
    Some(body)
}

/// The names of the flags that the probe P2 reads (8d.11), in the order of the table.
pub(crate) const FLAG_NAMES: &[&str] = &[
    "web.enable-admin-api",
    "web.enable-lifecycle",
    "web.enable-remote-write-receiver",
    "web.enable-otlp-receiver",
    "enable-feature",
];

/// Reads the answer of `flags`: the text of each flag of [`FLAG_NAMES`], or `None` for a flag that the object does
/// not hold. Another flag is ignored.
///
/// # Errors
/// The fixed reason: the text is not `{"status":"success","data":{...}}`, a member of the top object or a named flag
/// comes twice, or a named flag is not a text.
pub(crate) fn read_flags(text: &str) -> Result<Vec<Option<String>>, &'static str> {
    struct Flags<'a>(&'a Ctx);
    impl<'de> DeserializeSeed<'de> for Flags<'_> {
        type Value = Vec<Option<String>>;
        fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_map(self)
        }
    }
    impl<'de> Visitor<'de> for Flags<'_> {
        type Value = Vec<Option<String>>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object of texts")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut out = vec![None; FLAG_NAMES.len()];
            while let Some(k) = map.next_key_seed(KeySeed(FLAG_NAMES))? {
                if k < FLAG_NAMES.len() {
                    if out[k].is_some() {
                        return Err(self.0.bad("A flag comes twice."));
                    }
                    out[k] = Some(map.next_value_seed(PlainTextSeed(self.0))?);
                } else {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            Ok(out)
        }
    }
    struct Top<'a>(&'a Ctx);
    impl<'de> DeserializeSeed<'de> for Top<'_> {
        type Value = (bool, Option<Vec<Option<String>>>);
        fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_map(self)
        }
    }
    impl<'de> Visitor<'de> for Top<'_> {
        type Value = (bool, Option<Vec<Option<String>>>);
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            const KEYS: &[&str] = &["status", "data"];
            let (mut ok, mut data, mut seen) = (false, None, [false; 2]);
            while let Some(k) = map.next_key_seed(KeySeed(KEYS))? {
                if k < 2 && std::mem::replace(&mut seen[k], true) {
                    return Err(self.0.bad("A member of the answer comes twice."));
                }
                match k {
                    0 => ok = map.next_value_seed(StatusSeed(self.0))? == "success",
                    1 => data = Some(map.next_value_seed(Flags(self.0))?),
                    _ => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok((ok, data))
        }
    }
    let ctx = Ctx { max_series: 0, reason: Cell::new(None), warning: RefCell::new(None) };
    let mut de = serde_json::Deserializer::from_str(text);
    let parsed = Top(&ctx).deserialize(&mut de).and_then(|v| de.end().map(|()| v));
    match parsed {
        Ok((true, Some(flags))) => Ok(flags),
        Ok(_) => Err("The answer has no success status or no member data."),
        Err(_) => Err(ctx.reason.get().unwrap_or(GENERIC_REASON)),
    }
}

/// Reads the answer of `buildinfo`: the text of `data.version`.
///
/// # Errors
/// The fixed reason: the text is not `{"status":"success","data":{"version":"..."}}`, or a member comes twice.
pub(crate) fn read_version(text: &str) -> Result<String, &'static str> {
    let ctx = Ctx { max_series: 0, reason: Cell::new(None), warning: RefCell::new(None) };
    struct Info<'a>(&'a Ctx);
    impl<'de> DeserializeSeed<'de> for Info<'_> {
        type Value = Option<String>;
        fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_map(self)
        }
    }
    impl<'de> Visitor<'de> for Info<'_> {
        type Value = Option<String>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut version = None;
            while let Some(k) = map.next_key_seed(KeySeed(&["version"]))? {
                if k == 0 {
                    if version.is_some() {
                        return Err(self.0.bad("A member of the answer comes twice."));
                    }
                    version = Some(map.next_value_seed(PlainTextSeed(self.0))?);
                } else {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            Ok(version)
        }
    }
    struct Top<'a>(&'a Ctx);
    impl<'de> DeserializeSeed<'de> for Top<'_> {
        type Value = (bool, Option<String>);
        fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            d.deserialize_map(self)
        }
    }
    impl<'de> Visitor<'de> for Top<'_> {
        type Value = (bool, Option<String>);
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            const KEYS: &[&str] = &["status", "data"];
            let (mut ok, mut version, mut seen) = (false, None, [false; 2]);
            while let Some(k) = map.next_key_seed(KeySeed(KEYS))? {
                if k < 2 && std::mem::replace(&mut seen[k], true) {
                    return Err(self.0.bad("A member of the answer comes twice."));
                }
                match k {
                    0 => ok = map.next_value_seed(StatusSeed(self.0))? == "success",
                    1 => version = map.next_value_seed(Info(self.0))?,
                    _ => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok((ok, version))
        }
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let parsed = Top(&ctx).deserialize(&mut de).and_then(|v| de.end().map(|()| v));
    match parsed {
        Ok((true, Some(v))) => Ok(v),
        Ok(_) => Err("The answer has no success status or no data.version."),
        Err(_) => Err(ctx.reason.get().unwrap_or(GENERIC_REASON)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_exact() {
        assert_eq!(parse_time_ms("0"), Some(0));
        assert_eq!(parse_time_ms("1794211200"), Some(1_794_211_200_000));
        assert_eq!(parse_time_ms("1794211200.125"), Some(1_794_211_200_125));
        assert_eq!(parse_time_ms("1794211200.5"), Some(1_794_211_200_500));
        assert_eq!(parse_time_ms("4294967295.999"), Some(MAX_TIME_MS));
        assert_eq!(parse_time_ms("4294967296"), None);
        assert_eq!(parse_time_ms("1794211200.1255"), None);
        assert_eq!(parse_time_ms("1794211200."), None);
        assert_eq!(parse_time_ms("-1"), None);
        assert_eq!(parse_time_ms("1e3"), None);
        assert_eq!(parse_time_ms(""), None);
        assert_eq!(parse_time_ms("99999999999"), None);
    }

    #[test]
    fn values_follow_the_grammar() {
        assert_eq!(parse_value("1"), Some(1.0));
        assert_eq!(parse_value("-0.5"), Some(-0.5));
        assert_eq!(parse_value("+2.5e3"), Some(2500.0));
        assert_eq!(parse_value("1."), Some(1.0));
        assert_eq!(parse_value(".5"), Some(0.5));
        assert!(parse_value("NaN").unwrap().is_nan());
        assert_eq!(parse_value("+Inf"), Some(f64::INFINITY));
        assert_eq!(parse_value("-Inf"), Some(f64::NEG_INFINITY));
        for bad in [
            "", "Inf", "inf", "nan", "NAN", "Infinity", "1e", "e1", ".", "+", "0x10", "1 ", " 1", "1_0", "1e999", "--1",
        ] {
            assert_eq!(parse_value(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn first_line_is_cut_at_a_character_boundary() {
        assert_eq!(first_line_cut("a\nb", 10), "a");
        assert_eq!(first_line_cut("a\r\nb", 10), "a");
        assert_eq!(first_line_cut("", 10), "");
        let s = "é".repeat(600);
        let cut = first_line_cut(&s, 1000);
        assert_eq!(cut.len(), 1000);
        assert_eq!(first_line_cut(&s, 1001).len(), 1000);
    }
}
