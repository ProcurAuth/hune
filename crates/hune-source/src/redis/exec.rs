// SPDX-License-Identifier: MIT OR Apache-2.0
//! The execution of the plan of a Redis query (8f.6, 8f.7, 8f.8).
//!
//! [`run`] takes the typed plan of the engine and a client of the interface of 8f.17. It gives one frame (7.88)
//! or one error of 8f.9. The steps follow 8f.6:
//!
//! 1. The source gives the permits of the admission before the call (8f.11).
//! 2. The plan takes a connection from the pool, or makes one. The deadline of 8f.8 starts here.
//! 3. It sends the commands of the query type (7.84 to 7.86), and the client reads each reply with the caps of
//!    8f.7.
//! 4. A walk sends the next SCAN, HSCAN or SSCAN with the cursor of the last reply. It stops at the cursor 0. A
//!    walk that needs more than `max_scan_steps` calls gives `422 query_limit` and no part of a result.
//! 5. For `get` and `scan`, it sends the commands of the key of each row in pipelines (below).
//! 6. It makes the frame with the builders of `hune_core::redis`.
//! 7. It gives the connection back to the pool when its last pipeline ended with each reply read in full: after a
//!    frame, an error reply of the server or a fault of the frame. A fault of the client (a cap, the link), a
//!    value above `max_value_bytes`, the deadline or a cancel closes it (8f.8).
//!
//! The row check of `get` (more keys than `R`) comes before step 2: such a query takes no connection.
//!
//! # The commands of the key of a row (7.85)
//!
//! TYPE goes when the frame has the column `type` or `value`, and PTTL goes when it has `ttl_ms`. The TYPE and
//! PTTL commands of 64 keys at most go in one pipeline. Then `GETRANGE <key> 0 <max_value_bytes>` goes for each
//! key of the type `string` that is not redacted, when the frame has `value`. A redacted key never gets a
//! command that reads its value. A reply of GETRANGE with more than `max_value_bytes` bytes gives
//! `422 query_limit`.
//!
//! One pipeline of GETRANGE holds `max_result_bytes / (max_value_bytes + 1)` commands, from 1 to 64. Thus the
//! replies of one pipeline hold about `max_result_bytes` at most, the memory of one reply of a query (8f.7).
//!
//! # Caps (8f.7)
//!
//! The replies of INFO, DBSIZE and SLOWLOG GET have the control caps: 4 MiB. The replies of TYPE and PTTL have
//! 128 bytes each at most. The replies of SCAN, HSCAN, SSCAN, HMGET, LRANGE, ZRANGE and GETRANGE have the caps
//! of a query: `max_result_bytes` plus 65,536 bytes for the sum of the replies of one pipeline, and
//! `max_value_bytes` for each bulk string. The plan checks the length of each value
//! again, so a client that does not apply the caps gives the same errors. A range asks `min(N, R + 1, B + 1)`
//! items, with `R` the effective `max_result_rows` and `B` = `max_result_bytes` / 64, the least bytes of a row.
//!
//! # Time (8f.8)
//!
//! The deadline is the effective `max_execution_time`, from step 2 to the frame. At the deadline the future of
//! the plan drops, and the connection closes with it. The plan gives the runtime a turn after each reply and
//! after each 4,096 items of a reply.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use bytes::Bytes;
use hune_core::frame::{Frame, FrameStats};
use hune_core::ids::SourceId;
use hune_core::redis::limits::{MAX_PIPELINE, ROW_OVERHEAD_BYTES};
use hune_core::redis::{
    BuildFault, CountPlan, CountSet, FrameCaps, GetPlan, HashPlan, HashScanBuilder, InfoPlan, Key, KeyPattern,
    KeyReplies, KeyRowsBuilder, ListBuilder, ListPlan, ListRange, RedisPlan, ScanKeys, ScanPlan, SetBuilder, SetPlan,
    SlowlogBuilder, SlowlogEntry, ZOrder, ZSetBuilder, ZSetPlan, count_frame, dbsize_frame, hash_fields_frame,
    info_frame,
};

use crate::config::RedisSourceConfig;
use crate::error::{ErrorCtx, LimitName, SourceError};
use crate::redis::command::RedisCommand;
use crate::redis::errors::{Outcome, map_error};
use crate::redis::iface::{RedisClient, RedisError, RedisErrorClass, Reply, ReplyCaps};
use crate::types::{EffectiveLimits, Uuid};

/// The count of items of a reply between two turns of the runtime (8f.8).
const ITEMS_PER_TURN: usize = 4_096;

/// The most bytes of a key name in the message of an error.
const SHOWN_KEY_BYTES: usize = 128;

/// The parameters of one query.
pub(crate) struct Run<'a> {
    /// The id of the source, for the errors.
    pub source: &'a SourceId,
    /// The plan of the expanded query.
    pub plan: &'a RedisPlan,
    /// The effective limits: `R`, `max_result_bytes` and the deadline.
    pub limits: &'a EffectiveLimits,
    /// The query id.
    pub query_id: Uuid,
    /// The settings of the block: the lists, `max_value_bytes`, `max_scan_steps` and `scan_count`.
    pub config: &'a RedisSourceConfig,
}

/// The name of the query type: the member name of the top object (7.82).
pub(crate) fn query_name(plan: &RedisPlan) -> &'static str {
    match plan {
        RedisPlan::Info(_) => "info",
        RedisPlan::DbSize => "dbsize",
        RedisPlan::Slowlog { .. } => "slowlog",
        RedisPlan::Get(_) => "get",
        RedisPlan::Scan(_) => "scan",
        RedisPlan::Count(_) => "count",
        RedisPlan::Hash(_) => "hash",
        RedisPlan::List(_) => "list",
        RedisPlan::Set(_) => "set",
        RedisPlan::ZSet(_) => "zset",
    }
}

/// The name of a key in a message: its text in printable ASCII (each other byte gives `?`), cut to 128 bytes.
fn key_name(key: &Key) -> String {
    let bytes = key.as_bytes();
    let mut out: String = bytes
        .iter()
        .take(SHOWN_KEY_BYTES)
        .map(|b| if (b' '..=b'~').contains(b) { char::from(*b) } else { '?' })
        .collect();
    if bytes.len() > SHOWN_KEY_BYTES {
        out.push_str("...");
    }
    out
}

/// The part of a message that names what a command reads: the key or the pattern. A key of a query `scan` comes
/// from the server: the message names the pattern of the query in its place (7.88).
fn target(plan: &RedisPlan, command: Option<&RedisCommand>) -> String {
    match (plan, command) {
        (
            RedisPlan::Scan(p),
            Some(RedisCommand::Type { .. } | RedisCommand::Pttl { .. } | RedisCommand::GetRange { .. }),
        ) => {
            format!(" on a key of the pattern {}", p.pattern.as_str())
        }
        (_, command) => command_target(command),
    }
}

/// The part of a message that names what a command reads, for a key or a pattern of the query.
fn command_target(command: Option<&RedisCommand>) -> String {
    match command {
        Some(RedisCommand::Scan { pattern, .. }) => format!(" with the pattern {}", pattern.as_str()),
        Some(
            RedisCommand::Type { key }
            | RedisCommand::Pttl { key }
            | RedisCommand::GetRange { key, .. }
            | RedisCommand::HmGet { key, .. }
            | RedisCommand::HScan { key, .. }
            | RedisCommand::LRange { key, .. }
            | RedisCommand::SScan { key, .. }
            | RedisCommand::ZRange { key, .. },
        ) => format!(" on the key {}", key_name(key)),
        _ => String::new(),
    }
}

/// Makes a `422 query_limit` of a Redis source.
pub(crate) fn limit_error(name: LimitName, value: u64) -> SourceError {
    SourceError::QueryLimit {
        limit: name,
        value: Some(value),
        message: format!("The query goes over the limit {} ({value}).", name.as_str()),
    }
}

/// Makes a `422 query_error` of a Redis source.
pub(crate) fn query_error(ectx: &ErrorCtx<'_>, redis_code: Option<String>, message: String) -> SourceError {
    SourceError::QueryRedisError { source: ectx.source.clone(), redis_code, query_id: ectx.query_id, message }
}

/// Maps the name of a key of 8f.7 to the member `limit` of `query_limit` (8f.9).
fn limit_name(name: &str) -> LimitName {
    match name {
        "max_value_bytes" => LimitName::MaxValueBytes,
        "max_scan_steps" => LimitName::MaxScanSteps,
        "max_result_rows" => LimitName::MaxResultRows,
        _ => LimitName::MaxResultBytes,
    }
}

/// Maps an error of the client interface to the error of 8f.9. `caps` are the caps of the call that failed.
/// `query` and `target` go into the texts of `source_access_denied` and `query_error`.
pub(crate) fn client_error(
    ectx: &ErrorCtx<'_>,
    error: &RedisError,
    caps: &ReplyCaps,
    query: &str,
    target: &str,
) -> SourceError {
    let outcome = map_error(error, caps);
    match outcome {
        Outcome::QueryTimeout => ectx.timeout(),
        Outcome::AccessDenied => SourceError::SourceAccessDenied {
            source: ectx.source.clone(),
            query_id: ectx.query_id,
            message: format!("The account of the source is not allowed to run a command of the query {query}{target}."),
        },
        Outcome::Misconfigured { reason } => ectx.misconfigured(reason),
        Outcome::Unavailable if error.class == RedisErrorClass::Server => ectx.unavailable(outcome.message()),
        Outcome::Unavailable => ectx.unavailable(error.detail),
        Outcome::BadResponse => ectx.bad_response(error.detail),
        Outcome::QueryError { redis_code } => {
            query_error(ectx, redis_code, format!("The Redis server refused a command of the query {query}{target}."))
        }
        Outcome::Limit { name, value } => limit_error(limit_name(name), value),
        Outcome::Busy => SourceError::SourceBusy { source: ectx.source.clone(), message: outcome.message().to_owned() },
    }
}

/// Reads the cursor of a reply of a walk (8f.6): the decimal digits of an integer from 0 to 2^64 - 1, with no
/// zero before another digit. The cursor goes back to the server as the same digits.
fn parse_cursor(text: &[u8]) -> Option<u64> {
    if text.is_empty() || text.len() > 20 || !text.iter().all(u8::is_ascii_digit) || (text[0] == b'0' && text.len() > 1)
    {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse::<u64>().ok()
}

/// True for a reply of TYPE of 1 to 64 bytes of `[A-Za-z0-9_-]` (7.85).
fn type_reply_ok(text: &[u8]) -> bool {
    (1..=64).contains(&text.len()) && text.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

/// The most GETRANGE commands of one pipeline: `max_result_bytes / (max_value_bytes + 1)`, from 1 to 64.
fn getrange_batch(max_result_bytes: u64, max_value_bytes: u64) -> usize {
    let n = max_result_bytes / max_value_bytes.saturating_add(1);
    usize::try_from(n).unwrap_or(MAX_PIPELINE).clamp(1, MAX_PIPELINE)
}

/// Gives the runtime a turn after each 4,096 items (8f.8). `done` is the count of items that the plan read.
async fn turn(done: usize) {
    if done.is_multiple_of(ITEMS_PER_TURN) {
        tokio::task::yield_now().await;
    }
}

/// Runs the plan of one query on the client (8f.6), within the deadline of 8f.8. The connection goes back to the
/// pool only after a frame. A drop of the future closes the connection of the query.
///
/// # Errors
///
/// The errors of 8f.9.
pub(crate) async fn run<C: RedisClient>(client: &C, run: &Run<'_>) -> Result<Frame, SourceError> {
    let ectx = ErrorCtx { source: run.source, query_id: run.query_id, limits: run.limits };
    let started = Instant::now();
    // Each key of `get` is a row: a list of more than R keys gives the row error before the connection (8f.7).
    if let RedisPlan::Get(p) = run.plan
        && p.keys.len() as u64 > run.limits.max_result_rows
    {
        return Err(ectx.rows());
    }
    let work = async {
        let mut conn = client
            .acquire()
            .await
            .map_err(|e| client_error(&ectx, &e, &ReplyCaps::control(), query_name(run.plan), ""))?;
        let mut exec = Exec { client, conn: &mut conn, run, ectx, steps: 0, started, cut: AtomicBool::new(false) };
        let result = exec.plan().await;
        let cut = exec.cut.load(Ordering::Acquire);
        // Each reply of the last pipeline came in full: the connection is clean, also after an error reply or a
        // fault of the frame (8f.8). The client refuses it again when it saw a fault.
        if !cut {
            client.release(conn);
        }
        result
    };
    match tokio::time::timeout(run.limits.max_execution_time, work).await {
        Ok(result) => result,
        Err(_) => Err(ectx.timeout()),
    }
}

/// The state of one run of a plan.
struct Exec<'r, 'c, C: RedisClient> {
    client: &'c C,
    conn: &'c mut C::Conn,
    run: &'r Run<'r>,
    ectx: ErrorCtx<'r>,
    /// The calls of SCAN, HSCAN or SSCAN of the query so far.
    steps: u32,
    started: Instant,
    /// True when a reply stopped in its middle: a fault of the client, or a value above `max_value_bytes` that
    /// the cap of a real client stops before its end. The connection then closes.
    cut: AtomicBool,
}

impl<C: RedisClient> Exec<'_, '_, C> {
    fn name(&self) -> &'static str {
        query_name(self.run.plan)
    }

    fn frame_caps(&self) -> FrameCaps {
        let l = self.run.limits;
        FrameCaps {
            max_rows: l.max_result_rows,
            max_result_bytes: l.max_result_bytes,
            rows_from_ceiling: l.rows_from_ceiling,
        }
    }

    fn data_caps(&self) -> ReplyCaps {
        ReplyCaps::data(self.run.limits.max_result_bytes, self.run.config.max_value_bytes)
    }

    fn query_id(&self) -> String {
        self.run.query_id.to_string()
    }

    fn stats(&self) -> FrameStats {
        FrameStats {
            elapsed_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            read_rows: None,
            read_bytes: None,
            result_bytes: None,
        }
    }

    fn bad(&self, message: &str) -> SourceError {
        self.ectx.bad_response(message)
    }

    fn fault(&self, f: BuildFault) -> SourceError {
        match f {
            BuildFault::RowLimit { .. } => self.ectx.rows(),
            BuildFault::ByteLimit => self.ectx.bytes(),
            BuildFault::DecodeFault { message } | BuildFault::FieldType { message } => {
                query_error(&self.ectx, None, message)
            }
            BuildFault::BadReply { message } => {
                self.bad(&format!("The Redis server sent a reply that Hune cannot accept: {message}."))
            }
        }
    }

    fn error_of(&self, e: &RedisError, caps: &ReplyCaps, command: Option<&RedisCommand>) -> SourceError {
        client_error(&self.ectx, e, caps, self.name(), &target(self.run.plan, command))
    }

    /// Sends one pipeline and gives its replies. The first error reply, in the order of the commands, is the
    /// error of the query.
    async fn send(&mut self, commands: &[RedisCommand], caps: ReplyCaps) -> Result<Vec<Reply>, SourceError> {
        let replies = match self.client.run(&mut *self.conn, commands, caps).await {
            Ok(r) => r,
            Err(e) => {
                self.cut.store(true, Ordering::Release);
                return Err(self.error_of(&e, &caps, None));
            }
        };
        if replies.len() != commands.len() {
            return Err(self.bad("The Redis client gave a wrong number of replies."));
        }
        if let Some((Reply::Error(prefix), command)) = replies.iter().zip(commands).find(|(r, _)| r.is_error()) {
            let e = RedisError::from_reply_prefix(prefix.clone());
            return Err(self.error_of(&e, &caps, Some(command)));
        }
        // A turn to the runtime after each reply (8f.8).
        tokio::task::yield_now().await;
        Ok(replies)
    }

    /// Sends one command and gives its reply.
    async fn one(&mut self, command: RedisCommand, caps: ReplyCaps) -> Result<Reply, SourceError> {
        let mut replies = self.send(std::slice::from_ref(&command), caps).await?;
        replies.pop().ok_or_else(|| self.bad("The Redis client gave no reply."))
    }

    /// The bytes of one value of a reply of a query: a bulk string of `max_value_bytes` at most (8f.7).
    fn value<'x>(&self, reply: &'x Reply, what: &str) -> Result<&'x Bytes, SourceError> {
        let Reply::Bulk(bytes) = reply else {
            return Err(self.bad(&format!("An item of the reply of {what} is not a bulk string.")));
        };
        let max = self.run.config.max_value_bytes;
        if bytes.len() as u64 > max {
            self.cut.store(true, Ordering::Release);
            return Err(limit_error(LimitName::MaxValueBytes, max));
        }
        Ok(bytes)
    }

    async fn plan(&mut self) -> Result<Frame, SourceError> {
        let plan = self.run.plan;
        match plan {
            RedisPlan::Info(p) => self.info(p).await,
            RedisPlan::DbSize => self.dbsize().await,
            RedisPlan::Slowlog { count } => self.slowlog(*count).await,
            RedisPlan::Get(p) => self.get(p).await,
            RedisPlan::Scan(p) => self.scan(p).await,
            RedisPlan::Count(p) => self.count(p).await,
            RedisPlan::Hash(p) => self.hash(p).await,
            RedisPlan::List(p) => self.list(p).await,
            RedisPlan::Set(p) => self.set(p).await,
            RedisPlan::ZSet(p) => self.zset(p).await,
        }
    }

    // ---- info, dbsize and slowlog (7.84) ----

    async fn info(&mut self, p: &InfoPlan) -> Result<Frame, SourceError> {
        let reply = self.one(RedisCommand::Info { section: p.section }, ReplyCaps::control()).await?;
        let Reply::Bulk(text) = reply else {
            return Err(self.bad("The reply of INFO is not a bulk string."));
        };
        info_frame(p, &text, self.frame_caps(), self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    async fn dbsize(&mut self) -> Result<Frame, SourceError> {
        let reply = self.one(RedisCommand::DbSize, ReplyCaps::control()).await?;
        let Reply::Integer(n) = reply else {
            return Err(self.bad("The reply of DBSIZE is not an integer."));
        };
        dbsize_frame(n, self.frame_caps(), self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    async fn slowlog(&mut self, count: u8) -> Result<Frame, SourceError> {
        let reply = self.one(RedisCommand::SlowlogGet { count }, ReplyCaps::control()).await?;
        let Reply::Array(entries) = reply else {
            return Err(self.bad("The reply of SLOWLOG GET is not an array."));
        };
        // The server gives `count` entries at most (7.84).
        if entries.len() > usize::from(count) {
            return Err(self.bad("The reply of SLOWLOG GET has more entries than the count of the query."));
        }
        let mut b = SlowlogBuilder::new(self.frame_caps());
        for (i, entry) in entries.iter().enumerate() {
            // An entry is an array of 4 items or more: an integer, an integer, an integer and an array of bulk
            // strings. The plan reads the first argument only: the other items never enter a frame (7.84).
            let form = match entry {
                Reply::Array(items) if items.len() >= 4 => match (&items[0], &items[1], &items[2], &items[3]) {
                    (Reply::Integer(id), Reply::Integer(time), Reply::Integer(us), Reply::Array(args))
                        if args.iter().all(|a| matches!(a, Reply::Bulk(_))) =>
                    {
                        Some((*id, *time, *us, args.first().and_then(Reply::as_bytes)))
                    }
                    _ => None,
                },
                _ => None,
            };
            let Some((id, time, us, first)) = form else {
                return Err(self.bad("An entry of the reply of SLOWLOG GET does not have the form of 7.84."));
            };
            let e = SlowlogEntry::from_reply(id, time, us, first).map_err(|f| self.fault(f))?;
            b.push(&e).map_err(|f| self.fault(f))?;
            turn(i + 1).await;
        }
        // The arguments, the address and the name of each client go now.
        drop(entries);
        b.finish(self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    // ---- get, scan and count (7.85) ----

    async fn get(&mut self, p: &GetPlan) -> Result<Frame, SourceError> {
        let mut b = KeyRowsBuilder::new(&p.columns, p.value, false, self.frame_caps());
        // At most 64 keys: the copy is small.
        self.key_rows(p.keys.clone(), &mut b).await?;
        b.finish(self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    async fn scan(&mut self, p: &ScanPlan) -> Result<Frame, SourceError> {
        let run = self.run;
        let mut set = ScanKeys::new(&run.config.key_lists, &p.pattern, p.limit, self.frame_caps());
        self.walk_keys(&p.pattern, p.key_type, |key| set.offer(key)).await?;
        // The rows take the keys of the set: each key goes after its row, so the memory of the set and the
        // memory of the rows never add up (8f.7).
        let keys = set.into_keys();
        let mut b = KeyRowsBuilder::for_scan(&p.columns, p.value, &p.pattern, self.frame_caps());
        self.key_rows(keys, &mut b).await?;
        b.finish(self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    async fn count(&mut self, p: &CountPlan) -> Result<Frame, SourceError> {
        let run = self.run;
        let mut set = CountSet::new(&run.config.key_lists, &p.pattern, run.limits.max_result_bytes);
        self.walk_keys(&p.pattern, p.key_type, |key| set.offer(key)).await?;
        count_frame(set.count(), self.frame_caps(), self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    /// The walk of SCAN on the key space of the database 0, for the pattern and the option `TYPE`.
    async fn walk_keys(
        &mut self,
        pattern: &KeyPattern,
        key_type: Option<hune_core::redis::KeyType>,
        mut offer: impl FnMut(Vec<u8>) -> Result<(), BuildFault> + Send,
    ) -> Result<(), SourceError> {
        let count = self.run.config.scan_count;
        let make = |cursor| RedisCommand::Scan { cursor, pattern: pattern.clone(), count, key_type };
        self.walk(make, false, |key, _| offer(key.to_vec())).await
    }

    /// Sends the commands of the key of each row, and adds the rows in the order of the keys (7.85).
    ///
    /// The function takes the keys: it drops each group of keys after its rows.
    async fn key_rows(&mut self, keys: Vec<Key>, b: &mut KeyRowsBuilder) -> Result<(), SourceError> {
        let (with_type, with_ttl) = (b.needs_type(), b.needs_ttl());
        let per_key = usize::from(with_type) + usize::from(with_ttl);
        let group_size = MAX_PIPELINE.checked_div(per_key).unwrap_or(MAX_PIPELINE);
        let reads = getrange_batch(self.run.limits.max_result_bytes, self.run.config.max_value_bytes);
        let end = self.run.config.max_value_bytes;
        let mut keys: VecDeque<Key> = VecDeque::from(keys);
        while !keys.is_empty() {
            let group: Vec<Key> = keys.drain(..group_size.min(keys.len())).collect();
            let group = group.as_slice();
            // TYPE and PTTL of each key of the group, in one pipeline.
            let mut meta: Vec<(Option<Bytes>, Option<i64>)> = vec![(None, None); group.len()];
            if per_key > 0 {
                let mut commands = Vec::with_capacity(group.len() * per_key);
                for key in group {
                    if with_type {
                        commands.push(RedisCommand::Type { key: key.clone() });
                    }
                    if with_ttl {
                        commands.push(RedisCommand::Pttl { key: key.clone() });
                    }
                }
                let mut replies = self.send(&commands, ReplyCaps::small()).await?.into_iter();
                for m in &mut meta {
                    if with_type {
                        match replies.next() {
                            Some(Reply::Simple(t) | Reply::Bulk(t)) if type_reply_ok(&t) => m.0 = Some(t),
                            _ => return Err(self.bad("A reply of TYPE is not 1 to 64 bytes of [A-Za-z0-9_-].")),
                        }
                    }
                    if with_ttl {
                        match replies.next() {
                            Some(Reply::Integer(n)) if n >= -2 => m.1 = Some(n),
                            _ => return Err(self.bad("A reply of PTTL is not -2, -1 or a number of 0 or more.")),
                        }
                    }
                }
            }
            // GETRANGE for each key of the type `string` that is not redacted. The rows come in the order of the
            // keys, after the values of their pipeline.
            let read: Vec<bool> =
                (0..group.len()).map(|x| meta[x].0.as_deref().is_some_and(|t| b.reads_value(t, &group[x]))).collect();
            let mut i = 0;
            while i < group.len() {
                let mut j = i;
                let mut commands = Vec::new();
                while j < group.len() && commands.len() < reads {
                    if read[j] {
                        commands.push(RedisCommand::GetRange { key: group[j].clone(), end });
                    }
                    j += 1;
                }
                let caps = self.data_caps();
                let values = if commands.is_empty() { Vec::new() } else { self.send(&commands, caps).await? };
                let mut values = values.iter();
                for x in i..j {
                    let value = if read[x] {
                        let reply = values.next().ok_or_else(|| self.bad("The Redis client gave no reply."))?;
                        Some(self.value(reply, "GETRANGE")?.as_ref())
                    } else {
                        None
                    };
                    let replies =
                        KeyReplies { key: &group[x], type_reply: meta[x].0.as_deref(), pttl: meta[x].1, value };
                    b.push(replies).map_err(|f| self.fault(f))?;
                }
                i = j;
            }
        }
        Ok(())
    }

    // ---- The walks (7.85, 7.86, 8f.6) ----

    /// Walks with SCAN, HSCAN or SSCAN from the cursor 0 to the cursor 0. `make` makes the command of a cursor.
    /// `pairs` is true for HSCAN: the items come in pairs of a field and a value. `offer` takes each item, or
    /// each pair.
    async fn walk<M, O>(&mut self, make: M, pairs: bool, mut offer: O) -> Result<(), SourceError>
    where
        M: Fn(u64) -> RedisCommand + Send,
        O: FnMut(Bytes, Option<Bytes>) -> Result<(), BuildFault> + Send,
    {
        let max_steps = self.run.config.max_scan_steps;
        let caps = self.data_caps();
        let what = match make(0) {
            RedisCommand::HScan { .. } => "HSCAN",
            RedisCommand::SScan { .. } => "SSCAN",
            _ => "SCAN",
        };
        let mut cursor = 0u64;
        let mut done = 0usize;
        loop {
            let reply = self.one(make(cursor), caps).await?;
            self.steps = self.steps.saturating_add(1);
            // The reply is an array of two items: the cursor, and an array of bulk strings (8f.6).
            let (next, items) = match reply {
                Reply::Array(parts) if parts.len() == 2 => {
                    let mut parts = parts.into_iter();
                    match (parts.next(), parts.next()) {
                        (Some(Reply::Bulk(c)), Some(Reply::Array(items))) => (parse_cursor(&c), items),
                        _ => (None, Vec::new()),
                    }
                }
                _ => (None, Vec::new()),
            };
            let Some(next) = next else {
                return Err(self.bad(&format!("The reply of {what} does not have the form of 8f.6.")));
            };
            if pairs && !items.len().is_multiple_of(2) {
                return Err(self.bad("The reply of HSCAN has an odd number of items."));
            }
            let mut items = items.into_iter();
            while let Some(first) = items.next() {
                let first = self.value(&first, what)?.clone();
                let second = if pairs {
                    let v = items.next().ok_or_else(|| self.bad("The reply of HSCAN has an odd number of items."))?;
                    Some(self.value(&v, what)?.clone())
                } else {
                    None
                };
                offer(first, second).map_err(|f| self.fault(f))?;
                done += 1;
                turn(done).await;
            }
            if next == 0 {
                return Ok(());
            }
            // The walk needs one more call: past the cap, it stops with no part of a result (7.85).
            if self.steps >= max_steps {
                return Err(limit_error(LimitName::MaxScanSteps, u64::from(max_steps)));
            }
            cursor = next;
        }
    }

    // ---- hash, list, set and zset (7.86) ----

    async fn hash(&mut self, p: &HashPlan) -> Result<Frame, SourceError> {
        match p {
            HashPlan::Fields { key, fields } => {
                let names = fields.iter().map(|f| Bytes::copy_from_slice(f.field.as_bytes())).collect();
                let reply = self.one(RedisCommand::HmGet { key: key.clone(), fields: names }, self.data_caps()).await?;
                let items = match reply {
                    Reply::Array(items) if items.len() == fields.len() => items,
                    _ => return Err(self.bad("The reply of HMGET is not an array of one item for each field.")),
                };
                let mut values: Vec<Option<&[u8]>> = Vec::with_capacity(items.len());
                for item in &items {
                    values.push(match item {
                        Reply::Null => None,
                        other => Some(self.value(other, "HMGET")?.as_ref()),
                    });
                }
                hash_fields_frame(key, fields, &values, self.frame_caps(), self.query_id(), self.stats())
                    .map_err(|f| self.fault(f))
            }
            HashPlan::Scan { key, limit, value } => {
                let mut b = HashScanBuilder::new(key, *limit, *value, self.frame_caps());
                let count = self.run.config.scan_count;
                let make = |cursor| RedisCommand::HScan { key: key.clone(), cursor, count };
                self.walk(make, true, |field, value| b.offer(field.to_vec(), value.unwrap_or_default().to_vec()))
                    .await?;
                b.finish(self.query_id(), self.stats()).map_err(|f| self.fault(f))
            }
        }
    }

    /// The count of items that a range asks: `min(N, R + 1, B + 1)`, with `B` = `max_result_bytes` / 64 (8f.7). A
    /// row counts 64 bytes at least, so a result of more than `B` rows breaks the byte cap.
    ///
    /// A plan with `N` = 0 is refused: the range `0 -1` would ask the whole list or set. The grammar never makes
    /// such a plan (7.86); this is a second guard.
    fn range_count(&self, n: u64) -> Result<i64, SourceError> {
        if n == 0 {
            return Err(self.ectx.bad_response("The plan asks a range of 0 items."));
        }
        let l = self.run.limits;
        let rows = l.max_result_rows.saturating_add(1);
        let bytes = (l.max_result_bytes / ROW_OVERHEAD_BYTES).saturating_add(1);
        let n = n.min(rows).min(bytes);
        Ok(i64::try_from(n).unwrap_or(i64::MAX))
    }

    async fn list(&mut self, p: &ListPlan) -> Result<Frame, SourceError> {
        let n = self.range_count(match p.range {
            ListRange::First(n) | ListRange::Last(n) => n,
        })?;
        let (start, stop) = match p.range {
            ListRange::First(_) => (0, n - 1),
            ListRange::Last(_) => (-n, -1),
        };
        let reply = self.one(RedisCommand::LRange { key: p.key.clone(), start, stop }, self.data_caps()).await?;
        let items = match reply {
            Reply::Array(items) if items.len() as u64 <= n as u64 => items,
            _ => return Err(self.bad("The reply of LRANGE is not an array of the asked items.")),
        };
        let mut b = ListBuilder::new(&p.key, p.range, p.value, items.len(), self.frame_caps());
        for (i, item) in items.iter().enumerate() {
            let bytes = self.value(item, "LRANGE")?;
            b.push(bytes).map_err(|f| self.fault(f))?;
            turn(i + 1).await;
        }
        b.finish(self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    async fn set(&mut self, p: &SetPlan) -> Result<Frame, SourceError> {
        let mut b = SetBuilder::new(&p.key, p.limit, p.value, self.frame_caps());
        let count = self.run.config.scan_count;
        let make = |cursor| RedisCommand::SScan { key: p.key.clone(), cursor, count };
        self.walk(make, false, |member, _| b.offer(member.to_vec())).await?;
        b.finish(self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }

    async fn zset(&mut self, p: &ZSetPlan) -> Result<Frame, SourceError> {
        let n = self.range_count(p.limit)?;
        let rev = p.order == ZOrder::HighestFirst;
        let reply = self.one(RedisCommand::ZRange { key: p.key.clone(), stop: n - 1, rev }, self.data_caps()).await?;
        // RESP2 gives the members and the scores in one array: member, score, member, score.
        let items = match reply {
            Reply::Array(items) if items.len().is_multiple_of(2) && (items.len() / 2) as u64 <= n as u64 => items,
            _ => return Err(self.bad("The reply of ZRANGE is not an array of the asked members and their scores.")),
        };
        let mut b = ZSetBuilder::new(&p.key, p.value, self.frame_caps());
        for (i, pair) in items.as_chunks::<2>().0.iter().enumerate() {
            let member = self.value(&pair[0], "ZRANGE")?;
            let score = self.value(&pair[1], "ZRANGE")?;
            b.push(member, score).map_err(|f| self.fault(f))?;
            turn(i + 1).await;
        }
        b.finish(self.query_id(), self.stats()).map_err(|f| self.fault(f))
    }
}

#[cfg(test)]
mod tests;
