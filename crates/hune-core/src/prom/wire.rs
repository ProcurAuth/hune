// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reader of the JSON answer of a Prometheus server (8d.6). Pure: no I/O.
//!
//! The reader uses `serde` seeds and visitors, so no `serde_json::Value` exists for a series. A sample time
//! is read from its exact JSON text, and a sample value is a double at once: a sample takes 16 bytes.
//! The reader keeps at most `max_series` series. An answer with more series is counted, and the reader drops
//! the series that it holds, so the memory stays bounded. Each fault has a fixed English reason that holds no
//! byte of the answer.
//!
//! The reader also stops at once at row number `R + 1` (a sample of a series, or a name), at label name number 257,
//! and when the bytes that it keeps pass `max_result_bytes`. A meter counts these bytes before each allocation: the
//! text of each kept string, and the capacity of each list. A list grows to twice its capacity, under the meter.
//! Thus the body and the decoded answer stay under `2 x max_result_bytes` (8d.6).

use serde::Deserialize;
use serde::Deserializer as _;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt;

/// The greatest `warning` text or `error` text that the reader keeps: the first line, cut at this length.
pub(crate) const MESSAGE_CUT_BYTES: usize = 1000;

/// The greatest time of a sample, in milliseconds: 4294967295.999 seconds (8d.6).
const MAX_TIME_MS: i64 = 4_294_967_295_999;

/// One sample: the time in epoch milliseconds and the value.
pub(crate) type Sample = (i64, f64);

/// The greatest number of distinct label names in the series of one answer (8d.6). The same number as
/// `MAX_FRAME_COLUMNS` of the MongoDB frames (7.16c).
pub(crate) const MAX_LABEL_NAMES: usize = 256;

/// The bytes that the meter counts for one name of the table of label names: the `String`, the index and a share
/// of the node of the map. The text of the name counts in addition.
const NAME_ENTRY_BYTES: usize = 64;

/// One series: its labels and its samples. A label is the index of its name in the list `columns` of the
/// payload, and its value. The labels come sorted by index, thus by name, with no duplicate.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Series {
    pub labels: Vec<(u16, String)>,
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
    /// A `matrix` or a `vector`. `columns` holds the label names of the series in byte order, each once: the
    /// index of a label of a series is a place in this list. `count` is the number of series of the answer.
    /// `series` is empty when `count` is above `max_series`. `native` is true when one series holds a native
    /// histogram. `matrix` is true for a `matrix`.
    Series { series: Vec<Series>, columns: Vec<String>, count: u64, native: bool, matrix: bool },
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

/// The caps that the reader checks while it reads (8d.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReadCaps {
    /// The key `max_series`.
    pub max_series: u64,
    /// `R`: the rows. A sample of a series is a row, and a name of `labels` or `label_values` is a row.
    pub max_rows: u64,
    /// The bytes that the reader keeps, at most: the key `max_result_bytes`.
    pub max_bytes: u64,
}

impl ReadCaps {
    /// The caps of a reader that keeps a few short texts: the answers of `buildinfo` and `flags`.
    const TEXTS: ReadCaps = ReadCaps { max_series: 0, max_rows: 0, max_bytes: u64::MAX };
}

/// Why the reader stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadFault {
    /// The answer breaks 8d.6. The fixed reason holds no byte of the answer.
    Shape(&'static str),
    /// Row number `R + 1`: a sample of a series, or a name.
    Rows,
    /// The bytes that the reader keeps pass `max_bytes`.
    Bytes,
    /// Label name number [`MAX_LABEL_NAMES`] + 1 in the series of the answer.
    LabelNames,
}

impl ReadFault {
    /// The fixed English reason of the fault.
    pub(crate) fn reason(self) -> &'static str {
        match self {
            ReadFault::Shape(r) => r,
            ReadFault::Rows => "The answer has more rows than the cap.",
            ReadFault::Bytes => "The decoded answer is larger than the cap of bytes.",
            ReadFault::LabelNames => "The answer holds more than 256 label names.",
        }
    }
}

/// The state that the seeds share: the caps, the first fault, the meter of the kept bytes, the count of the rows
/// and the table of the label names.
struct Ctx {
    caps: ReadCaps,
    fault: Cell<Option<ReadFault>>,
    /// The first warning, set while the list is read.
    warning: RefCell<Option<String>>,
    /// The bytes that the reader keeps: the meter.
    kept: Cell<u64>,
    /// The rows that the reader read.
    rows: Cell<u64>,
    /// The label names of the series, each once, with the index of each one in the order of arrival.
    names: RefCell<BTreeMap<String, u16>>,
}

impl Ctx {
    fn new(caps: ReadCaps) -> Ctx {
        Ctx {
            caps,
            fault: Cell::new(None),
            warning: RefCell::new(None),
            kept: Cell::new(0),
            rows: Cell::new(0),
            names: RefCell::new(BTreeMap::new()),
        }
    }

    /// Records the first fault and gives the error that stops serde.
    fn stop<E: de::Error>(&self, fault: ReadFault) -> E {
        if self.fault.get().is_none() {
            self.fault.set(Some(fault));
        }
        E::custom(fault.reason())
    }

    fn bad<E: de::Error>(&self, reason: &'static str) -> E {
        self.stop(ReadFault::Shape(reason))
    }

    /// Counts `bytes` more on the meter, before the reader allocates them. A count above `max_bytes` stops the
    /// reader before the allocation, so the meter never passes the cap.
    fn charge<E: de::Error>(&self, bytes: usize) -> Result<(), E> {
        let kept = self.kept.get().saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
        if kept > self.caps.max_bytes {
            return Err(self.stop(ReadFault::Bytes));
        }
        self.kept.set(kept);
        Ok(())
    }

    /// Pushes `item`. A full list grows to twice its capacity, 4 items at least, and the meter counts the new
    /// capacity first.
    fn push<T, E: de::Error>(&self, list: &mut Vec<T>, item: T) -> Result<(), E> {
        if list.len() == list.capacity() {
            let more = list.capacity().max(4);
            self.charge(more.saturating_mul(size_of::<T>()))?;
            list.reserve_exact(more);
        }
        list.push(item);
        Ok(())
    }

    /// A copy of `text`, counted on the meter.
    fn text<E: de::Error>(&self, text: &str) -> Result<String, E> {
        self.charge(text.len())?;
        Ok(text.to_owned())
    }

    /// Counts one row. Row number `R + 1` stops the reader.
    fn row<E: de::Error>(&self) -> Result<(), E> {
        let rows = self.rows.get() + 1;
        self.rows.set(rows);
        if rows > self.caps.max_rows {
            return Err(self.stop(ReadFault::Rows));
        }
        Ok(())
    }

    /// The index of a label name in the table. A new name gets the next index. Name number
    /// [`MAX_LABEL_NAMES`] + 1 stops the reader.
    fn label_name<E: de::Error>(&self, name: &str) -> Result<u16, E> {
        let mut names = self.names.borrow_mut();
        if let Some(&i) = names.get(name) {
            return Ok(i);
        }
        if names.len() >= MAX_LABEL_NAMES {
            return Err(self.stop(ReadFault::LabelNames));
        }
        self.charge(name.len().saturating_add(NAME_ENTRY_BYTES))?;
        let i = u16::try_from(names.len()).map_err(|_| self.stop(ReadFault::LabelNames))?;
        names.insert(name.to_owned(), i);
        Ok(i)
    }
}

/// The reason when serde itself refuses the text: it is not JSON, or a member has another JSON type.
const GENERIC_REASON: &str = "The answer does not have the JSON shape of 8d.6.";

/// Reads the body of an answer with the status 200.
///
/// # Errors
/// The first fault: the fixed reason of a fault of the shape, or the cap that stops the reader.
pub(crate) fn read_envelope(text: &str, shape: Shape, caps: ReadCaps) -> Result<Envelope, ReadFault> {
    read_with(&Ctx::new(caps), text, shape)
}

fn read_with(ctx: &Ctx, text: &str, shape: Shape) -> Result<Envelope, ReadFault> {
    // serde_json copies a string with an escape into a scratch buffer, which keeps its capacity until the end of the
    // parse. A string with no escape needs no copy. Two parsers can be alive (the member `result` before
    // `resultType`), and a buffer can have twice the length of the string, so the meter counts four times the
    // longest string with an escape before the parse (8d.6).
    if ctx.charge::<serde::de::value::Error>(longest_escaped_string(text).saturating_mul(4)).is_err() {
        return Err(ctx.fault.get().unwrap_or(ReadFault::Bytes));
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let result = EnvelopeSeed { ctx, shape }.deserialize(&mut de).and_then(|e| de.end().map(|()| e));
    match result {
        Ok(envelope) => Ok(envelope),
        Err(_) => Err(ctx.fault.get().unwrap_or(ReadFault::Shape(GENERIC_REASON))),
    }
}

/// The length in bytes of the longest JSON string of `text` that holds a backslash, counted between its quote marks.
/// The scan reads each byte one time. A text that is not JSON gives a length that the parse then refuses anyway.
pub(crate) fn longest_escaped_string(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut i, mut longest) = (0, 0);
    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut escaped = false;
        i = start;
        while i < bytes.len() && bytes[i] != b'"' {
            if bytes[i] == b'\\' {
                escaped = true;
                i += 1;
            }
            i += 1;
        }
        if escaped {
            longest = longest.max(i.min(bytes.len()) - start);
        }
        i += 1;
    }
    longest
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
                self.0.charge(item.len())?;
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
        while let Some(n) = seq.next_element_seed(NameSeed(self.0))? {
            self.0.push(&mut names, n)?;
        }
        Ok(Payload::Names(names))
    }
}

/// A name of `labels` or `label_values`: one row. Row number `R + 1` stops the reader before the text is read.
struct NameSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for NameSeed<'_> {
    type Value = String;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<String, D::Error> {
        self.0.row()?;
        PlainTextSeed(self.0).deserialize(d)
    }
}

/// A text, kept whole and counted on the meter.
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
                self.0.text(v)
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
        let ctx = self.ctx;
        let (mut series, mut count, mut native) = (Vec::new(), 0u64, false);
        while let Some((s, hist)) = seq.next_element_seed(SeriesSeed { ctx, rt: self.rt })? {
            native |= hist;
            count += 1;
            if count > ctx.caps.max_series {
                // The answer is above the cap: the reader drops what it holds and only counts the rest. The meter
                // keeps its count, so it stays above the bytes that the reader holds.
                series = Vec::new();
            } else {
                ctx.push(&mut series, s)?;
            }
        }
        let columns = label_columns(ctx, &mut series)?;
        Ok(Payload::Series { series, columns, count, native, matrix: self.rt == ResultType::Matrix })
    }
}

/// Takes the table of the label names: the names in byte order. The index of each label of `series` becomes the
/// place of its name in this order, and the labels of each series are sorted by it.
fn label_columns<E: de::Error>(ctx: &Ctx, series: &mut [Series]) -> Result<Vec<String>, E> {
    let names = std::mem::take(&mut *ctx.names.borrow_mut());
    ctx.charge(names.len().saturating_mul(size_of::<String>() + size_of::<u16>()))?;
    let mut place = vec![0u16; names.len()];
    let mut columns = Vec::with_capacity(names.len());
    for (name, i) in names {
        place[usize::from(i)] = u16::try_from(columns.len()).map_err(|_| ctx.stop(ReadFault::LabelNames))?;
        columns.push(name);
    }
    for s in series {
        for label in &mut s.labels {
            label.0 = place[usize::from(label.0)];
        }
        s.labels.sort_unstable_by_key(|l| l.0);
    }
    Ok(columns)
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
                        let one = map.next_value_seed(SampleSeed(ctx))?;
                        // A list of one sample, with a capacity of one.
                        ctx.charge(size_of::<Sample>())?;
                        vec![one]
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

/// The member `metric`: an object of texts. Each label is the index of its name in the table of the names, and
/// its value. A name twice is a fault, found when the name comes the second time.
struct LabelsSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for LabelsSeed<'_> {
    type Value = Vec<(u16, String)>;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for LabelsSeed<'_> {
    type Value = Vec<(u16, String)>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object of texts")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let ctx = self.0;
        let mut labels: Vec<(u16, String)> = Vec::new();
        // One bit for each index of the table: the names of this metric.
        let mut seen = [0u64; MAX_LABEL_NAMES / 64];
        while let Some(i) = map.next_key_seed(LabelNameSeed(ctx))? {
            let (word, bit) = (usize::from(i / 64), i % 64);
            if seen[word] & (1 << bit) != 0 {
                return Err(ctx.bad("A label name comes twice in one metric."));
            }
            seen[word] |= 1 << bit;
            let value = map.next_value_seed(PlainTextSeed(ctx))?;
            ctx.push(&mut labels, (i, value))?;
        }
        Ok(labels)
    }
}

/// A label name: its index in the table of the names of the answer. A known name allocates nothing.
struct LabelNameSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for LabelNameSeed<'_> {
    type Value = u16;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<u16, D::Error> {
        struct V<'a>(&'a Ctx);
        impl Visitor<'_> for V<'_> {
            type Value = u16;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a label name")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<u16, E> {
                self.0.label_name(v)
            }
        }
        d.deserialize_str(V(self.0))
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
            self.0.push(&mut samples, s)?;
        }
        Ok(samples)
    }
}

/// The value of a pair: a number for a sample, a text for a `string`.
enum PairValue {
    Number(f64),
    Text(String),
}

/// A sample of a series: the pair `(time, number)`, and one row. Row number `R + 1` stops the reader before the
/// pair is read.
struct SampleSeed<'a>(&'a Ctx);

impl<'de> DeserializeSeed<'de> for SampleSeed<'_> {
    type Value = Sample;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Sample, D::Error> {
        self.0.row()?;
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
    let ctx = Ctx::new(ReadCaps::TEXTS);
    let mut de = serde_json::Deserializer::from_str(text);
    let parsed = Top(&ctx).deserialize(&mut de).and_then(|v| de.end().map(|()| v));
    match parsed {
        Ok((true, Some(flags))) => Ok(flags),
        Ok(_) => Err("The answer has no success status or no member data."),
        Err(_) => Err(ctx.fault.get().map_or(GENERIC_REASON, ReadFault::reason)),
    }
}

/// Reads the answer of `buildinfo`: the text of `data.version`.
///
/// # Errors
/// The fixed reason: the text is not `{"status":"success","data":{"version":"..."}}`, or a member comes twice.
pub(crate) fn read_version(text: &str) -> Result<String, &'static str> {
    let ctx = Ctx::new(ReadCaps::TEXTS);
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
        Err(_) => Err(ctx.fault.get().map_or(GENERIC_REASON, ReadFault::reason)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes that a payload holds on the heap, from the capacities of its lists and texts.
    fn heap_of(p: &Payload) -> u64 {
        let text = |t: &String| t.capacity() as u64;
        let list = |n: usize, size: usize| (n * size) as u64;
        match p {
            Payload::Series { series, columns, .. } => {
                let each: u64 = series
                    .iter()
                    .map(|x| {
                        list(x.labels.capacity(), size_of::<(u16, String)>())
                            + x.labels.iter().map(|(_, v)| text(v)).sum::<u64>()
                            + list(x.samples.capacity(), size_of::<Sample>())
                    })
                    .sum();
                list(series.capacity(), size_of::<Series>())
                    + each
                    + list(columns.capacity(), size_of::<String>())
                    + columns.iter().map(text).sum::<u64>()
            }
            Payload::Names(n) => list(n.capacity(), size_of::<String>()) + n.iter().map(text).sum::<u64>(),
            Payload::Text(_, t) => text(t),
            Payload::Scalar(_) => 0,
        }
    }

    /// Reads `text` and gives the result and the meter at the end.
    fn read_counted(text: &str, shape: Shape, caps: ReadCaps) -> (Result<Envelope, ReadFault>, u64) {
        let ctx = Ctx::new(caps);
        let result = read_with(&ctx, text, shape);
        (result, ctx.kept.get())
    }

    /// `head`, then `item` `n` times with `,` between, then `tail`.
    fn repeat(head: &str, item: &str, n: usize, tail: &str) -> String {
        let mut s = String::from(head);
        for i in 0..n {
            if i > 0 {
                s.push(',');
            }
            s.push_str(item);
        }
        s.push_str(tail);
        s
    }

    const MATRIX: &str = r#"{"status":"success","data":{"resultType":"matrix","result":["#;

    #[test]
    fn the_meter_counts_at_least_the_heap_of_the_payload() {
        let caps = ReadCaps { max_series: 1000, max_rows: u64::MAX, max_bytes: u64::MAX };
        let series: Vec<String> = (0..37)
            .map(|i| {
                let labels: Vec<String> =
                    (0..i % 7).map(|k| format!(r#""l{}":"{}""#, (i + k) % 11, "v".repeat(i))).collect();
                let samples: Vec<String> = (0..i * 3).map(|t| format!(r#"[{t},"{i}.5"]"#)).collect();
                format!(r#"{{"metric":{{{}}},"values":[{}]}}"#, labels.join(","), samples.join(","))
            })
            .collect();
        let vector: Vec<String> =
            (0..21).map(|i| format!(r#"{{"metric":{{"a":"{i}","b{i}":"x"}},"value":[1,"2"]}}"#)).collect();
        let bodies = [
            (Shape::Range, format!("{MATRIX}{}]}}}}", series.join(","))),
            (
                Shape::Instant,
                format!(r#"{{"status":"success","data":{{"resultType":"vector","result":[{}]}}}}"#, vector.join(",")),
            ),
            (Shape::Names, repeat(r#"{"status":"success","data":["#, r#""a name""#, 1000, "]}")),
            (
                Shape::Instant,
                r#"{"status":"success","data":{"resultType":"string","result":[1,"some text"]}}"#.to_owned(),
            ),
            (Shape::Instant, r#"{"status":"success","data":{"resultType":"scalar","result":[1,"2"]}}"#.to_owned()),
        ];
        for (shape, body) in &bodies {
            let (result, kept) = read_counted(body, *shape, caps);
            let envelope = result.unwrap_or_else(|f| panic!("{f:?}"));
            let heap = heap_of(envelope.payload.as_ref().unwrap());
            assert!(kept >= heap, "the meter {kept} is below the heap {heap}");
        }
    }

    #[test]
    fn the_hostile_answers_of_the_review_stay_under_the_cap() {
        // Three answers of 1 MiB at most that made the decoder keep 2 to 11 times the body. The meter stops each
        // one, and it never passes the cap: the body and the decoded answer stay under 2 x max_result_bytes.
        let max = 1u64 << 20;
        let caps = ReadCaps { max_series: 2000, max_rows: u64::MAX, max_bytes: max };
        let fill = |head: &str, item: &str, tail: &str| {
            let n = (max as usize - head.len() - tail.len()) / (item.len() + 1);
            repeat(head, item, n, tail)
        };
        let names = fill(r#"{"status":"success","data":["#, r#""""#, "]}");
        let labels = fill(&format!(r#"{MATRIX}{{"values":[],"metric":{{"#), r#""a":"""#, "}}]}}");
        let samples = fill(&format!(r#"{MATRIX}{{"metric":{{}},"values":["#), r#"[0,"0"]"#, "]}]}}");
        for (shape, body, fault) in [
            (Shape::Names, &names, ReadFault::Bytes),
            (Shape::Range, &labels, ReadFault::Shape("A label name comes twice in one metric.")),
            (Shape::Range, &samples, ReadFault::Bytes),
        ] {
            assert!(body.len() as u64 <= max);
            let (result, kept) = read_counted(body, shape, caps);
            assert_eq!(result.unwrap_err(), fault);
            assert!(kept <= max, "the meter {kept} passes the cap");
            assert!(body.len() as u64 + kept <= 2 * max);
        }
        // 300,000 distinct label names in one metric: name 257 stops the reader, with a few kB kept.
        let items: Vec<String> = (0..300_000).map(|i| format!(r#""n{i}":"""#)).collect();
        let body = format!(r#"{MATRIX}{{"values":[],"metric":{{{}}}}}]}}}}"#, items.join(","));
        let (result, kept) = read_counted(&body, Shape::Range, ReadCaps { max_bytes: u64::MAX, ..caps });
        assert_eq!(result.unwrap_err(), ReadFault::LabelNames);
        assert!(kept < 64 * 1024, "{kept}");
    }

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
