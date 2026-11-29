// SPDX-License-Identifier: MIT OR Apache-2.0
//! The typed plan of an expanded Kafka query (7.40 to 7.43, 7.46 step 7). The source of `hune-source`
//! runs it with the steps of 8c.6. Each name of a plan is on the lists of the source (7.44), and each
//! value is checked: a plan holds no placeholder and no macro.

/// The expanded query T1 as a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct KafkaPlan {
    /// The query type and its members.
    pub body: PlanBody,
    /// The compact JSON text of T1 (7.46, step 7): the inspect text of 6.20 and the input of the
    /// SHA-256 of the log line `query.run` (8c.12).
    pub t1_json: String,
}

/// The three query types of 7.40.
#[derive(Debug, Clone, PartialEq)]
pub enum PlanBody {
    /// 7.41.
    Messages(MessagesPlan),
    /// 7.43.
    Offsets(OffsetsPlan),
    /// 7.43.
    Lag(LagPlan),
}

/// A query `messages` (7.41).
#[derive(Debug, Clone, PartialEq)]
pub struct MessagesPlan {
    /// The topic, on the list `topics`.
    pub topic: String,
    /// The partitions of the member `partitions`, in the order of the text; `None` for each partition.
    pub partitions: Option<Vec<i32>>,
    /// The start of the range.
    pub from: FromSpec,
    /// The stop of the range.
    pub until: UntilSpec,
    /// The most rows of the result: 1 to 1,000,000,000.
    pub limit: u64,
    /// The order of the rows.
    pub order: Order,
    /// The filter, or `None` for each record of the range.
    pub filter: Option<Filter>,
    /// The decode of the key.
    pub key: KeyMode,
    /// The decode of the value.
    pub value: ValueMode,
    /// The base columns, in the order of the frame.
    pub columns: Vec<BaseColumn>,
    /// The field columns, after the base columns. Empty unless `value` is `Json`.
    pub fields: Vec<FieldSpec>,
}

/// The forms of `from` (7.41). A time is in epoch milliseconds; a macro is already a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FromSpec {
    /// `"earliest"`.
    Earliest,
    /// `{"offset": N}`.
    Offset(i64),
    /// `{"time": T}`. The records with a time below `T` are dropped too.
    Time(i64),
    /// `{"last": N}`.
    Last(i64),
}

/// The forms of `until` (7.41).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UntilSpec {
    /// `"end"`.
    End,
    /// `{"offset": N}`.
    Offset(i64),
    /// `{"time": T}`. The records with a time above `T` are dropped too.
    Time(i64),
}

/// The member `order` (7.41).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// `"oldest_first"`, the default.
    OldestFirst,
    /// `"newest_first"`.
    NewestFirst,
}

/// The member `key` (7.16f).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyMode {
    /// `"text"`, the default.
    Text,
    /// `"base64"`.
    Base64,
}

/// The member `value` (7.16f).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueMode {
    /// `"text"`.
    Text,
    /// `"json"`.
    Json,
    /// `"base64"`.
    Base64,
}

/// A base column of a query `messages` (7.41).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseColumn {
    /// `time`.
    Time,
    /// `partition`.
    Partition,
    /// `offset`.
    Offset,
    /// `value`.
    Value,
    /// `key`.
    Key,
    /// `headers`.
    Headers,
}

/// A field object of `fields` (7.41).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSpec {
    /// The column name.
    pub name: String,
    /// The pointer into the value.
    pub pointer: Pointer,
    /// The type of the column.
    pub ty: FieldType,
}

/// The field types of 7.41.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    /// `text`.
    Text,
    /// `number`.
    Number,
    /// `bool`.
    Bool,
    /// `time_ms`.
    TimeMs,
    /// `time_s`.
    TimeS,
    /// `json`.
    Json,
}

/// A JSON pointer of RFC 6901 (7.42), as its decoded steps (`~1` is `/`, `~0` is `~`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointer {
    /// The text of the query, for the messages.
    pub text: String,
    /// The decoded steps: 1 to 16.
    pub steps: Vec<String>,
}

/// A filter of 7.42.
#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    /// `and`: each filter holds.
    And(Vec<Filter>),
    /// `or`: one filter or more holds.
    Or(Vec<Filter>),
    /// `not`.
    Not(Box<Filter>),
    /// `key`: a match on the bytes of the key.
    Key(BytesMatch),
    /// `value`: a match on the bytes of the value.
    Value(BytesMatch),
    /// `header`: a match on the bytes of a header with this name.
    Header {
        /// The member `name`, as UTF-8 bytes.
        name: Vec<u8>,
        /// The match.
        matcher: BytesMatch,
    },
    /// `field`: a match on the JSON value at the pointer.
    Field {
        /// The member `path`.
        pointer: Pointer,
        /// The match.
        matcher: JsonMatch,
    },
}

/// A match on bytes (7.42). The operands are the UTF-8 bytes of the texts of T1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BytesMatch {
    /// `eq`.
    Eq(Vec<u8>),
    /// `ne`.
    Ne(Vec<u8>),
    /// `in`: 0 to `MAX_IN_ITEMS` items (0 after the expansion of an empty list).
    In(Vec<Vec<u8>>),
    /// `prefix`.
    Prefix(Vec<u8>),
    /// `contains`.
    Contains(Vec<u8>),
    /// `exists`.
    Exists(bool),
}

/// A JSON operand of `eq`, `ne` and `in` (7.42).
#[derive(Debug, Clone, PartialEq)]
pub enum JsonScalar {
    /// `null`.
    Null,
    /// A boolean.
    Bool(bool),
    /// A number, compared as a double.
    Number(f64),
    /// A string.
    String(String),
}

/// A match on JSON (7.42).
#[derive(Debug, Clone, PartialEq)]
pub enum JsonMatch {
    /// `eq`.
    Eq(JsonScalar),
    /// `ne`.
    Ne(JsonScalar),
    /// `in`.
    In(Vec<JsonScalar>),
    /// `prefix`.
    Prefix(String),
    /// `contains`.
    Contains(String),
    /// `exists`.
    Exists(bool),
    /// `gt`.
    Gt(f64),
    /// `gte`.
    Gte(f64),
    /// `lt`.
    Lt(f64),
    /// `lte`.
    Lte(f64),
}

/// A query `offsets` (7.43).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffsetsPlan {
    /// The topic, on the list `topics`.
    pub topic: String,
    /// The partitions, or `None` for each partition.
    pub partitions: Option<Vec<i32>>,
}

/// A query `lag` (7.43).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LagPlan {
    /// The groups, on the list `groups`, in the order of the text.
    pub groups: Vec<String>,
    /// The topics, on the list `topics`, in the order of the text.
    pub topics: Vec<String>,
    /// The member `by`.
    pub by: LagBy,
}

/// The member `by` of a query `lag` (7.43).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LagBy {
    /// `"partition"`, the default.
    Partition,
    /// `"topic"`.
    Topic,
    /// `"group"`.
    Group,
}
