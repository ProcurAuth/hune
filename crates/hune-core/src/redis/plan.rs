// SPDX-License-Identifier: MIT OR Apache-2.0
//! The typed plan of an expanded Redis query (7.82 to 7.86, 8f.6): the input of the source.
//!
//! The plan holds no text of a command. Each key is a [`Key`] that the check of 7.83 made, and each other
//! argument is a closed value. The client of `hune-source` maps the plan to the commands of 8f.5.

use super::pattern::{Key, KeyPattern};

/// One expanded query: the plan of one query type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedisPlan {
    /// `info` (7.84): `INFO <section>`.
    Info(InfoPlan),
    /// `dbsize` (7.84): `DBSIZE`.
    DbSize,
    /// `slowlog` (7.84): `SLOWLOG GET <count>`, count 1 to 128.
    Slowlog { count: u8 },
    /// `get` (7.85): TYPE, PTTL and GETRANGE for listed keys.
    Get(GetPlan),
    /// `scan` (7.85): a walk of SCAN, then the commands of `get`.
    Scan(ScanPlan),
    /// `count` (7.85): a walk of SCAN that counts the different keys.
    Count(CountPlan),
    /// `hash` (7.86): HMGET or a walk of HSCAN.
    Hash(HashPlan),
    /// `list` (7.86): LRANGE.
    List(ListPlan),
    /// `set` (7.86): a walk of SSCAN.
    Set(SetPlan),
    /// `zset` (7.86): ZRANGE with WITHSCORES.
    ZSet(ZSetPlan),
}

/// The closed list of sections of `info` (7.84).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InfoSection {
    Server,
    Clients,
    Memory,
    Persistence,
    Stats,
    Replication,
    Cpu,
    Commandstats,
    Errorstats,
    Keyspace,
}

impl InfoSection {
    /// Each section, in the order of 7.84.
    pub const ALL: [InfoSection; 10] = [
        InfoSection::Server,
        InfoSection::Clients,
        InfoSection::Memory,
        InfoSection::Persistence,
        InfoSection::Stats,
        InfoSection::Replication,
        InfoSection::Cpu,
        InfoSection::Commandstats,
        InfoSection::Errorstats,
        InfoSection::Keyspace,
    ];

    /// The name of the section: the argument of INFO and the text of the query.
    pub fn as_str(self) -> &'static str {
        match self {
            InfoSection::Server => "server",
            InfoSection::Clients => "clients",
            InfoSection::Memory => "memory",
            InfoSection::Persistence => "persistence",
            InfoSection::Stats => "stats",
            InfoSection::Replication => "replication",
            InfoSection::Cpu => "cpu",
            InfoSection::Commandstats => "commandstats",
            InfoSection::Errorstats => "errorstats",
            InfoSection::Keyspace => "keyspace",
        }
    }

    /// Reads a section name of a query.
    pub fn parse(text: &str) -> Option<InfoSection> {
        InfoSection::ALL.into_iter().find(|s| s.as_str() == text)
    }
}

/// The plan of `info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoPlan {
    pub section: InfoSection,
    /// `None`: one row for each field. `Some`: one row, one column for each field object.
    pub fields: Option<Vec<InfoField>>,
}

/// One field object of `info` (7.84).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoField {
    /// The field name: `^[A-Za-z0-9_.|-]{1,128}$`. It is also the column name.
    pub field: String,
    pub field_type: InfoFieldType,
}

/// The field types of `info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoFieldType {
    Number,
    Text,
    TimeS,
}

/// A column of `get` and `scan` (7.85).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyColumn {
    Key,
    Type,
    TtlMs,
    Value,
    Redacted,
}

impl KeyColumn {
    /// The column name of the frame and of the query.
    pub fn as_str(self) -> &'static str {
        match self {
            KeyColumn::Key => "key",
            KeyColumn::Type => "type",
            KeyColumn::TtlMs => "ttl_ms",
            KeyColumn::Value => "value",
            KeyColumn::Redacted => "redacted",
        }
    }
}

/// The decode of a value (7.88).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueMode {
    /// Valid UTF-8, else `422 query_error`.
    Text,
    /// Any bytes, as standard base64 with padding.
    Base64,
}

/// The types of the option `TYPE` of SCAN (7.85).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyType {
    String,
    List,
    Set,
    ZSet,
    Hash,
    Stream,
}

impl KeyType {
    /// The name of the type: the argument of `TYPE` and the text of the query.
    pub fn as_str(self) -> &'static str {
        match self {
            KeyType::String => "string",
            KeyType::List => "list",
            KeyType::Set => "set",
            KeyType::ZSet => "zset",
            KeyType::Hash => "hash",
            KeyType::Stream => "stream",
        }
    }
}

/// The plan of `get`. Each key matches `keys`; a redacted key has `Key::is_redacted`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetPlan {
    pub keys: Vec<Key>,
    pub columns: Vec<KeyColumn>,
    /// `Some` exactly when `columns` holds `Value`.
    pub value: Option<ValueMode>,
}

/// The plan of `scan`. The pattern is an item of `keys` that ends with `*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanPlan {
    pub pattern: KeyPattern,
    pub key_type: Option<KeyType>,
    pub limit: u64,
    pub columns: Vec<KeyColumn>,
    pub value: Option<ValueMode>,
}

/// The plan of `count`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountPlan {
    pub pattern: KeyPattern,
    pub key_type: Option<KeyType>,
}

/// The plan of `hash`. The key matches no pattern of `redact`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HashPlan {
    /// HMGET: one row, one column for each field.
    Fields { key: Key, fields: Vec<HashField> },
    /// A walk of HSCAN: the first `limit` fields in byte order.
    Scan { key: Key, limit: u64, value: ValueMode },
}

/// One field object of `hash` (7.86).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashField {
    /// 1 to 256 bytes with no control character. It is also the column name.
    pub field: String,
    pub field_type: HashFieldType,
}

/// The field types of `hash` with `fields`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashFieldType {
    Text,
    Base64,
    Number,
    TimeMs,
    TimeS,
}

/// The range of `list`: the first or the last `N` items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListRange {
    First(u64),
    Last(u64),
}

/// The plan of `list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPlan {
    pub key: Key,
    pub range: ListRange,
    pub value: ValueMode,
}

/// The plan of `set`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetPlan {
    pub key: Key,
    pub limit: u64,
    pub value: ValueMode,
}

/// The order of `zset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZOrder {
    LowestFirst,
    HighestFirst,
}

/// The plan of `zset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZSetPlan {
    pub key: Key,
    pub order: ZOrder,
    pub limit: u64,
    pub value: ValueMode,
}
