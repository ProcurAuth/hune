// SPDX-License-Identifier: MIT OR Apache-2.0
//! The shared parts of the unit tests of the plans and of the source: a block, plans of the engine, limits, and a
//! model of a server behind the fake client.
//!
//! [`Model`] holds keys of each type in memory. Its handler answers the commands of 8f.5 as a server does, with
//! the walks in pages of a fixed size and the keys of a page in the reverse order. Thus a test sees the sort and
//! the merge of the walk sets.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hune_core::frame::Frame;
use hune_core::ids::SourceId;
use hune_core::redis::{KeyLists, KeyPattern, PatternUse, RedisExpandRequest, RedisPlan, prepare};
use hune_core::sql::{RequestValues, resolve_values};
use serde_json::Value;

use crate::config::{RedisAccountCheck, RedisSourceConfig, RedisTlsMode};
use crate::redis::command::RedisCommand;
use crate::redis::fake::FakeRedis;
use crate::redis::iface::{Reply, ReplyCaps};
use crate::redis::probe::fixtures::{REDIS_HUNE_RO, REDIS_INFO_SERVER};
use crate::redis::resp::decode_chunked;
use crate::types::{EffectiveLimits, LogComment, QueryCtx, QueryKind, QueueWait, SubjectId, Uuid};

/// A random hex text, for a test password.
pub(crate) fn random_text() -> String {
    let mut b = [0u8; 12];
    getrandom::fill(&mut b).unwrap();
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The lists of the tests: `keys` = `app:*`, `cache:*`, `hb:a`, and `redact` = `app:secret:*`.
pub(crate) fn lists() -> KeyLists {
    KeyLists::new(
        ["app:*", "cache:*", "hb:a"].iter().map(|p| KeyPattern::parse(p, PatternUse::Keys).unwrap()).collect(),
        vec![KeyPattern::parse("app:secret:*", PatternUse::Redact).unwrap()],
    )
}

/// A block with small caps.
pub(crate) fn config() -> RedisSourceConfig {
    RedisSourceConfig {
        id: SourceId::parse("cache").unwrap(),
        label: "Cache".to_owned(),
        host: "127.0.0.1".to_owned(),
        port: 6379,
        tls_mode: RedisTlsMode::Disable,
        tls_ca_pem: None,
        user: "hune_ro".to_owned(),
        password: random_text(),
        account_check: RedisAccountCheck::Acl,
        key_lists: lists(),
        max_value_bytes: 1_024,
        max_scan_steps: 100,
        scan_count: 10,
        limits: crate::SourceLimits {
            connect_timeout: Duration::from_secs(5),
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 1_000,
            max_result_bytes: 1 << 20,
            max_concurrent: 4,
            queue_wait: Duration::from_secs(5),
            max_concurrent_per_subject: None,
        },
    }
}

/// The plan of a query text, through the engine of `hune-core`, with the lists of the tests.
pub(crate) fn plan(text: &str) -> RedisPlan {
    prepared(text).0
}

/// The plan and the T1 text of a query text.
pub(crate) fn prepared(text: &str) -> (RedisPlan, String) {
    let values = resolve_values(&[], &RequestValues::new()).unwrap();
    let p =
        prepare(&[text], &RedisExpandRequest { values: &values }, &lists()).unwrap_or_else(|e| panic!("{text}: {e}"));
    (p.plan, p.t1_json)
}

/// Limits with `R` rows, a byte cap and a deadline of 30 s.
pub(crate) fn limits(rows: u64, bytes: u64) -> EffectiveLimits {
    EffectiveLimits {
        max_execution_time: Duration::from_secs(30),
        max_result_rows: rows,
        max_result_bytes: bytes,
        max_query_size: 0,
        rows_from_ceiling: false,
        time_from_ceiling: false,
    }
}

/// The context of a panel query in mode `open`.
pub(crate) fn ctx() -> QueryCtx {
    QueryCtx {
        kind: QueryKind::Panel,
        query_id: Uuid::now_v7(),
        log_comment: LogComment::probe(),
        subject: SubjectId::open(),
        traceparent: None,
        queue_wait: QueueWait::new(),
        keep_memory: None,
    }
}

/// The member `values` of the JSON of a frame: one array for each column.
pub(crate) fn values(f: &Frame) -> Value {
    let v: Value = serde_json::from_str(&f.to_json()).unwrap();
    v["values"].clone()
}

/// The names of the columns of a frame.
pub(crate) fn names(f: &Frame) -> Vec<String> {
    f.columns.iter().map(|c| c.name.clone()).collect()
}

/// Decodes the bytes of one reply of a real server.
pub(crate) fn wire_reply(bytes: &[u8]) -> Reply {
    let run = decode_chunked(bytes, usize::MAX, &ReplyCaps::control());
    assert!(run.error.is_none(), "{:?}", run.error);
    run.replies.into_iter().next().unwrap()
}

/// One value of the model.
#[derive(Debug, Clone)]
pub(crate) enum Val {
    Str(Vec<u8>),
    Hash(Vec<(Vec<u8>, Vec<u8>)>),
    List(Vec<Vec<u8>>),
    Set(Vec<Vec<u8>>),
    /// The members with their scores, in the order of the server: by score, then by member.
    ZSet(Vec<(Vec<u8>, Vec<u8>)>),
}

impl Val {
    fn type_name(&self) -> &'static str {
        match self {
            Val::Str(_) => "string",
            Val::Hash(_) => "hash",
            Val::List(_) => "list",
            Val::Set(_) => "set",
            Val::ZSet(_) => "zset",
        }
    }
}

/// A model of a server: keys with a value and a PTTL, and a size of the pages of a walk.
#[derive(Debug, Clone)]
pub(crate) struct Model {
    pub keys: BTreeMap<Vec<u8>, (Val, i64)>,
    pub page: usize,
}

impl Model {
    pub(crate) fn new() -> Model {
        Model { keys: BTreeMap::new(), page: 3 }
    }

    pub(crate) fn put(&mut self, key: &str, val: Val, pttl: i64) -> &mut Model {
        self.keys.insert(key.as_bytes().to_vec(), (val, pttl));
        self
    }

    /// A fake client that answers with this model. The probe gets the replies of Redis 8.12 for `hune_ro`.
    pub(crate) fn fake(self) -> FakeRedis {
        let fake = FakeRedis::new();
        let model = Arc::new(Mutex::new(self));
        fake.set_handler(move |commands| {
            let m = model.lock().unwrap_or_else(PoisonError::into_inner);
            Ok(commands.iter().map(|c| m.answer(c)).collect())
        });
        fake
    }

    /// One page of a walk on `items` from `cursor`, with the items of the page in the reverse order.
    fn page_of<T: Clone>(&self, items: &[T], cursor: u64) -> (u64, Vec<T>) {
        let start = usize::try_from(cursor).unwrap_or(usize::MAX).min(items.len());
        let end = (start + self.page).min(items.len());
        let next = if end >= items.len() { 0 } else { end as u64 };
        (next, items[start..end].iter().rev().cloned().collect())
    }

    fn walk_reply(next: u64, items: Vec<Vec<u8>>) -> Reply {
        Reply::Array(vec![
            Reply::bulk(next.to_string().as_bytes()),
            Reply::Array(items.iter().map(|i| Reply::bulk(i)).collect()),
        ])
    }

    /// The reply of one command.
    pub(crate) fn answer(&self, c: &RedisCommand) -> Reply {
        let wrong = || Reply::error("WRONGTYPE");
        match c {
            RedisCommand::Info { .. } => wire_reply(REDIS_INFO_SERVER),
            RedisCommand::AclGetUser { .. } => wire_reply(REDIS_HUNE_RO),
            RedisCommand::DbSize => Reply::Integer(self.keys.len() as i64),
            RedisCommand::Type { key } => {
                Reply::simple(self.keys.get(key.as_bytes()).map_or("none", |(v, _)| v.type_name()))
            }
            RedisCommand::Pttl { key } => Reply::Integer(self.keys.get(key.as_bytes()).map_or(-2, |(_, t)| *t)),
            RedisCommand::GetRange { key, end } => match self.keys.get(key.as_bytes()) {
                None => Reply::bulk(b""),
                Some((Val::Str(s), _)) => {
                    let n = usize::try_from(*end).unwrap_or(usize::MAX).saturating_add(1).min(s.len());
                    Reply::bulk(&s[..n])
                }
                Some(_) => wrong(),
            },
            RedisCommand::Scan { cursor, pattern, key_type, .. } => {
                let all: Vec<Vec<u8>> = self
                    .keys
                    .iter()
                    .filter(|(k, (v, _))| pattern.matches(k) && key_type.is_none_or(|t| t.as_str() == v.type_name()))
                    .map(|(k, _)| k.clone())
                    .collect();
                let (next, items) = self.page_of(&all, *cursor);
                Model::walk_reply(next, items)
            }
            RedisCommand::HmGet { key, fields } => match self.keys.get(key.as_bytes()) {
                None => Reply::Array(fields.iter().map(|_| Reply::Null).collect()),
                Some((Val::Hash(h), _)) => Reply::Array(
                    fields
                        .iter()
                        .map(|f| h.iter().find(|(k, _)| k == f).map_or(Reply::Null, |(_, v)| Reply::bulk(v)))
                        .collect(),
                ),
                Some(_) => wrong(),
            },
            RedisCommand::HScan { key, cursor, .. } => match self.keys.get(key.as_bytes()) {
                None => Model::walk_reply(0, vec![]),
                Some((Val::Hash(h), _)) => {
                    let (next, pairs) = self.page_of(h, *cursor);
                    Model::walk_reply(next, pairs.into_iter().flat_map(|(k, v)| [k, v]).collect())
                }
                Some(_) => wrong(),
            },
            RedisCommand::SScan { key, cursor, .. } => match self.keys.get(key.as_bytes()) {
                None => Model::walk_reply(0, vec![]),
                Some((Val::Set(s), _)) => {
                    let (next, items) = self.page_of(s, *cursor);
                    Model::walk_reply(next, items)
                }
                Some(_) => wrong(),
            },
            RedisCommand::LRange { key, start, stop } => match self.keys.get(key.as_bytes()) {
                None => Reply::Array(vec![]),
                Some((Val::List(l), _)) => {
                    let len = l.len() as i64;
                    let s = if *start < 0 { (len + start).max(0) } else { *start };
                    let e = if *stop < 0 { len + stop } else { (*stop).min(len - 1) };
                    if s > e || s >= len {
                        return Reply::Array(vec![]);
                    }
                    Reply::Array(l[s as usize..=e as usize].iter().map(|i| Reply::bulk(i)).collect())
                }
                Some(_) => wrong(),
            },
            RedisCommand::ZRange { key, stop, rev } => match self.keys.get(key.as_bytes()) {
                None => Reply::Array(vec![]),
                Some((Val::ZSet(z), _)) => {
                    let mut items = z.clone();
                    if *rev {
                        items.reverse();
                    }
                    let n = usize::try_from(*stop + 1).unwrap_or(0).min(items.len());
                    Reply::Array(items[..n].iter().flat_map(|(m, s)| [Reply::bulk(m), Reply::bulk(s)]).collect())
                }
                Some(_) => wrong(),
            },
            RedisCommand::SlowlogGet { .. } | RedisCommand::Auth { .. } => Reply::Error(Some("ERR".to_owned())),
        }
    }
}
