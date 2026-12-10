// SPDX-License-Identifier: MIT OR Apache-2.0
//! The plans of a Kafka query (8c.6): `messages`, `offsets` and `lag`.
//!
//! [`run`] takes the plan of the engine and the client, and gives one frame. The steps follow 8c.6:
//!
//! 1. Metadata for the topics of the query. The function checks each address of the answer against the
//!    key `brokers` (8c.4). It also checks each partition of the member `partitions`, the count of
//!    partitions against `max_partitions` (8c.7) and the leader of each partition. A partition with no
//!    leader gives `503 source_unavailable`.
//! 2. ListOffsets, one request for each time and each broker. The times are -2 (start), -1 (end), and the
//!    times of `from` and `until` (`T` and `T + 1`). The end is the high watermark or the last stable
//!    offset, by the isolation level. The answer -1 for a time means no record at or after the time: the
//!    offset is the end.
//! 3. The range of each partition is `[max(from, start), min(until, end))`. The scan bound is checked
//!    before the first Fetch.
//! 4. Fetch requests until each partition reaches its stop. Each answer MUST move the next offset of a
//!    partition forward, or end its range. The records go to the frame builder of `hune-core`.
//!
//! # Time and cancellation (8c.8)
//!
//! The deadline is the effective `max_execution_time`. It starts at step 1 and ends with the frame. At
//! the deadline the future of the plan drops, and each connection of the query closes with it. The
//! drop of the future of [`run`] by the caller does the same: a connection that carried a request that
//! the plan did not finish never goes back to the pool. A request never gets a second send after Hune
//! wrote it (8c.5).
//!
//! # Caps and memory (8c.7)
//!
//! The client gives the record bytes of an answer. The plan decodes them one batch at a time. It gives the
//! records of a batch to the frame builder before it decodes the next batch. So the decoded records of
//! at most one batch exist, and one decompressed batch of `max_batch_bytes` at most.
//!
//! `max_fetch_bytes` counts the size of each Fetch answer and of each decompressed batch. A Fetch asks
//! `min(max_batch_bytes, the rest of max_fetch_bytes)` for `max_bytes` and `partition_max_bytes`. The
//! rows and the bytes of the result are the caps of the frame builder.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use hune_core::frame::{Frame, FrameStats};
use hune_core::ids::SourceId;
use hune_core::kafka::{
    FrameCaps, FromSpec, KafkaPlan, LagCommit, LagEnd, LagGroup, LagInput, LagPlan, LagTopic, MessagesFrameBuilder,
    MessagesPlan, OffsetsPlan, PartitionOffsets, PlanBody, UntilSpec, lag_frame, offsets_frame,
};
use tokio::time::timeout;

use crate::admission::Permits;
use crate::config::KafkaSourceConfig;
use crate::error::{ErrorCtx, LimitName, SourceError};
use crate::kafka::api::{CommittedPartition, MetaPartition, OffsetPartition};
use crate::kafka::batch::{DecodeParams, PartitionDecoder};
use crate::kafka::erased::ErasedClient;
use crate::kafka::errors::{self, LimitValues, code};
use crate::kafka::iface::{
    BrokerId, FetchCaps, FetchPartition, FetchRequest, FetchedPartition, KafkaError, KafkaErrorClass,
    ListOffsetsPartition, ListOffsetsRequest, MetadataAnswer, PartitionData,
};
use crate::kafka::wire::fetch_answer_cap;
use crate::types::{EffectiveLimits, Uuid};

/// The parameters of one query.
pub(crate) struct Run<'a> {
    /// The id of the source, for the errors.
    pub source: &'a SourceId,
    /// The plan of the expanded query.
    pub plan: &'a KafkaPlan,
    /// The effective limits.
    pub limits: &'a EffectiveLimits,
    /// The query id.
    pub query_id: Uuid,
    /// The settings of the block: the lists, the isolation and the caps.
    pub config: &'a KafkaSourceConfig,
    /// The time from the start of step 1 to the deadline.
    pub deadline: Duration,
    /// A counter that takes the largest count of decoded record bytes of one batch (8c.7). The tests read it.
    pub peak_record_bytes: Option<&'a std::sync::atomic::AtomicUsize>,
}

/// Gives the deadline of a query: the effective `max_execution_time` (8c.8).
pub(crate) fn client_deadline(limits: &EffectiveLimits) -> Duration {
    limits.max_execution_time
}

/// One partition that a query reads: its topic, its leader and its range.
#[derive(Debug, Clone)]
struct Part {
    topic: String,
    partition: i32,
    broker: BrokerId,
    /// The next offset to fetch.
    next: i64,
    /// The stop of the range: no record at this offset or above.
    stop: i64,
}

/// What the steps need to map an error.
struct Ctx<'a> {
    run: &'a Run<'a>,
    ectx: ErrorCtx<'a>,
    client: &'a dyn ErasedClient,
}

impl Ctx<'_> {
    fn fail(&self, e: &KafkaError) -> SourceError {
        errors::map_error(
            &self.ectx,
            e,
            LimitValues {
                max_fetch_bytes: self.run.config.max_fetch_bytes,
                max_batch_bytes: self.run.config.max_batch_bytes,
            },
        )
    }

    /// Keeps the largest count of decoded record bytes of one batch in the counter of the run.
    fn note_peak(&self, bytes: usize) {
        if let Some(peak) = self.run.peak_record_bytes {
            peak.fetch_max(bytes, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn bad(&self, message: &'static str) -> SourceError {
        self.ectx.bad_response(message)
    }

    /// Step 1: Metadata for the topics. Gives the broker and the partitions of each topic, after the checks.
    /// `wanted` is the member `partitions` of a query on one topic.
    async fn layout(
        &self,
        topics: &[String],
        wanted: Option<&[i32]>,
    ) -> Result<Vec<(String, i32, BrokerId)>, SourceError> {
        let md: MetadataAnswer = self.client.metadata(topics, false).await.map_err(|e| self.fail(&e))?;
        // Each address of the answer MUST be on the list `brokers` (8c.4).
        if md.has_unlisted() {
            return Err(self.fail(&KafkaError::new(
                KafkaErrorClass::Address,
                "A broker address of an answer is not in the key brokers.",
            )));
        }
        // The partitions are picked as references into the answer: no name is copied before the count
        // of partitions has passed `max_partitions` (8c.7).
        let mut chosen: Vec<(&String, &MetaPartition)> = Vec::new();
        for name in topics {
            let Some(topic) = md.topics.iter().find(|t| &t.name == name) else {
                return Err(self.fail(&KafkaError::broker_at(code::UNKNOWN_TOPIC_OR_PARTITION, name, None)));
            };
            if topic.error_code != 0 {
                return Err(self.fail(&KafkaError::broker_at(topic.error_code, name, None)));
            }
            match wanted {
                Some(list) => {
                    // The member `partitions` holds 1,024 numbers at most. A set of the partitions of the
                    // answer makes each look-up cost one step, so the answer is read once.
                    let index: HashMap<i32, &MetaPartition> = topic.partitions.iter().map(|x| (x.index, x)).collect();
                    for p in list {
                        let Some(found) = index.get(p) else {
                            return Err(self.fail(&KafkaError::broker_at(
                                code::UNKNOWN_TOPIC_OR_PARTITION,
                                name,
                                Some(*p),
                            )));
                        };
                        chosen.push((name, found));
                    }
                }
                None => {
                    // Count first: a hostile answer can hold 174,000 partitions of one topic.
                    let count = chosen.len() as u64 + topic.partitions.len() as u64;
                    if count > u64::from(self.run.config.max_partitions) {
                        return Err(errors::limit_error(LimitName::MaxPartitions, count));
                    }
                    chosen.extend(topic.partitions.iter().map(|p| (name, p)));
                }
            }
        }
        // The count of partitions, before the first ListOffsets (8c.7).
        if chosen.len() as u64 > u64::from(self.run.config.max_partitions) {
            return Err(errors::limit_error(LimitName::MaxPartitions, chosen.len() as u64));
        }
        let mut out = Vec::with_capacity(chosen.len());
        for (topic, found) in chosen {
            let (partition, leader, error_code) = (found.index, found.leader, found.error_code);
            // A partition with a code gives its error. A partition with no leader gives `503 source_unavailable`.
            if error_code != 0 {
                return Err(self.fail(&KafkaError::broker_at(error_code, topic, Some(partition))));
            }
            if leader < 0 {
                return Err(self.fail(&KafkaError::broker_at(code::LEADER_NOT_AVAILABLE, topic, Some(partition))));
            }
            let broker = md.broker_of(leader).ok_or_else(|| {
                self.fail(&KafkaError::new(
                    KafkaErrorClass::Address,
                    "The leader of a partition is not in the key brokers.",
                ))
            })?;
            out.push((topic.clone(), partition, broker));
        }
        Ok(out)
    }

    /// Step 2: one ListOffsets for each broker with one time for all the partitions. Gives the offset of
    /// each partition, in the order of `parts`. The answer -1 stays -1: the caller reads it.
    async fn offsets_at(&self, parts: &[(String, i32, BrokerId)], timestamp: i64) -> Result<Vec<i64>, SourceError> {
        let mut out = vec![0i64; parts.len()];
        let mut brokers: Vec<BrokerId> = Vec::new();
        for (_, _, b) in parts {
            if !brokers.contains(b) {
                brokers.push(*b);
            }
        }
        for broker in brokers {
            let idx: Vec<usize> = (0..parts.len()).filter(|i| parts[*i].2 == broker).collect();
            let request = ListOffsetsRequest {
                partitions: idx
                    .iter()
                    .map(|i| ListOffsetsPartition { topic: parts[*i].0.clone(), partition: parts[*i].1, timestamp })
                    .collect(),
            };
            let answer = self.client.list_offsets(broker, request).await.map_err(|e| self.fail(&e))?;
            // One pass over the answer, whatever its size: a table of the asked partitions of each topic gives
            // the place of a row. The real client refuses a row that Hune did not ask for when it decodes the
            // answer. A row that is not asked and reaches this point is ignored: it holds no name that a
            // message can show.
            let mut places: HashMap<&str, HashMap<i32, usize>> = HashMap::new();
            for (place, i) in idx.iter().enumerate() {
                places.entry(parts[*i].0.as_str()).or_default().insert(parts[*i].1, place);
            }
            let mut rows: Vec<Option<&OffsetPartition>> = vec![None; idx.len()];
            for (name, list) in &answer.topics {
                let Some(by_partition) = places.get(name.as_str()) else { continue };
                for r in list {
                    if let Some(place) = by_partition.get(&r.partition)
                        && rows[*place].replace(r).is_some()
                    {
                        return Err(self.bad("A ListOffsets answer repeats a partition."));
                    }
                }
            }
            for (place, i) in idx.into_iter().enumerate() {
                let (topic, partition, _) = &parts[i];
                let row = rows[place].ok_or_else(|| self.bad("A ListOffsets answer has no entry for a partition."))?;
                if row.error_code != 0 {
                    return Err(self.fail(&KafkaError::broker_at(row.error_code, topic, Some(*partition))));
                }
                out[i] = row.offset;
            }
        }
        Ok(out)
    }

    fn stats(&self, started: std::time::Instant) -> FrameStats {
        FrameStats {
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            ..FrameStats::default()
        }
    }

    fn caps(&self) -> FrameCaps {
        FrameCaps { max_rows: self.run.limits.max_result_rows, max_result_bytes: self.run.limits.max_result_bytes }
    }

    fn fault(&self, f: hune_core::kafka::BuildFault) -> SourceError {
        use hune_core::kafka::BuildFault;
        match f {
            BuildFault::Rows { .. } => self.ectx.rows(),
            BuildFault::ResultBytes => self.ectx.bytes(),
            BuildFault::Decode { message } => errors::query_error(&self.ectx, None, message),
            BuildFault::BadResponse { message } => self.ectx.bad_response(message),
        }
    }
}

/// Reads the answer of an offset for a time: -1 means "no record at or after the time", so the offset is
/// the end offset (8c.6, step 3).
fn time_offset(answer: i64, end: i64) -> i64 {
    if answer < 0 { end } else { answer }
}

/// The start and the stop of the range of one partition (7.41).
fn range_of(from: FromSpec, until: UntilSpec, start: i64, end: i64, from_time: i64, until_time: i64) -> (i64, i64) {
    let from_value = match from {
        FromSpec::Earliest => start,
        FromSpec::Offset(n) => n,
        FromSpec::Time(_) => time_offset(from_time, end),
        FromSpec::Last(n) => end.saturating_sub(n),
    };
    let until_value = match until {
        UntilSpec::End => end,
        UntilSpec::Offset(n) => n,
        UntilSpec::Time(_) => time_offset(until_time, end),
    };
    (from_value.max(start), until_value.min(end))
}

async fn messages(ctx: &Ctx<'_>, plan: &MessagesPlan, started: std::time::Instant) -> Result<Frame, SourceError> {
    let config = ctx.run.config;
    let layout = ctx.layout(std::slice::from_ref(&plan.topic), plan.partitions.as_deref()).await?;
    let starts = ctx.offsets_at(&layout, -2).await?;
    let ends = ctx.offsets_at(&layout, -1).await?;
    let from_times = match plan.from {
        FromSpec::Time(t) => ctx.offsets_at(&layout, t).await?,
        _ => vec![0; layout.len()],
    };
    let until_times = match plan.until {
        UntilSpec::Time(t) => ctx.offsets_at(&layout, t.saturating_add(1)).await?,
        _ => vec![0; layout.len()],
    };
    let mut parts: Vec<Part> = Vec::with_capacity(layout.len());
    let mut scan: u64 = 0;
    for (i, (topic, partition, broker)) in layout.iter().enumerate() {
        let (start, stop) = range_of(plan.from, plan.until, starts[i], ends[i], from_times[i], until_times[i]);
        scan = scan.saturating_add(u64::try_from(stop.saturating_sub(start).max(0)).unwrap_or(0));
        parts.push(Part { topic: topic.clone(), partition: *partition, broker: *broker, next: start, stop });
    }
    // The scan bound, before the first Fetch (7.41, 8c.7).
    if scan > config.max_scan_offsets {
        return Err(errors::limit_error(LimitName::MaxScanOffsets, scan));
    }
    let mut builder = MessagesFrameBuilder::new(plan, ctx.caps());
    fetch_all(ctx, &mut parts, &mut builder).await?;
    builder.finish(ctx.run.query_id.to_string(), ctx.stats(started)).map_err(|f| ctx.fault(f))
}

/// Step 4: Fetch requests until each partition reaches its stop.
async fn fetch_all(ctx: &Ctx<'_>, parts: &mut [Part], builder: &mut MessagesFrameBuilder) -> Result<(), SourceError> {
    let config = ctx.run.config;
    let batch_cap = usize::try_from(config.max_batch_bytes).unwrap_or(usize::MAX);
    let mut consumed: u64 = 0;
    while parts.iter().any(|p| p.next < p.stop) {
        let mut brokers: Vec<BrokerId> = Vec::new();
        for p in parts.iter().filter(|p| p.next < p.stop) {
            if !brokers.contains(&p.broker) {
                brokers.push(p.broker);
            }
        }
        for broker in brokers {
            let idx: Vec<usize> =
                (0..parts.len()).filter(|i| parts[*i].broker == broker && parts[*i].next < parts[*i].stop).collect();
            if idx.is_empty() {
                continue;
            }
            // The bytes of the query: the answers and the decompressed batches (8c.7).
            if consumed >= config.max_fetch_bytes {
                return Err(errors::limit_error(LimitName::MaxFetchBytes, config.max_fetch_bytes));
            }
            let left = config.max_fetch_bytes - consumed;
            let max_bytes = i32::try_from(config.max_batch_bytes.min(left)).unwrap_or(i32::MAX);
            let request = FetchRequest {
                max_bytes,
                partitions: idx
                    .iter()
                    .map(|i| FetchPartition {
                        topic: parts[*i].topic.clone(),
                        partition: parts[*i].partition,
                        fetch_offset: parts[*i].next,
                        max_bytes,
                    })
                    .collect(),
            };
            let caps = FetchCaps { max_answer_bytes: fetch_answer_cap(batch_cap) };
            let answer = ctx.client.fetch(broker, request, caps).await.map_err(|e| ctx.fail(&e))?;
            consumed = consumed.saturating_add(answer.answer_bytes);
            if consumed > config.max_fetch_bytes {
                return Err(errors::limit_error(LimitName::MaxFetchBytes, config.max_fetch_bytes));
            }
            // The room for the decompressed batches of the answer: the rest of `max_fetch_bytes`.
            let mut budget = config.max_fetch_bytes - consumed;
            // One pass over the answer: a table gives the entry of each partition in one step.
            let entries: HashMap<(&str, i32), &FetchedPartition> =
                answer.partitions.iter().map(|f| ((f.topic.as_str(), f.partition), f)).collect();
            for i in &idx {
                let part = &mut parts[*i];
                let Some(got) = entries.get(&(part.topic.as_str(), part.partition)) else {
                    return Err(ctx.bad("A Fetch answer has no entry for a partition."));
                };
                if got.error_code != 0 {
                    return Err(ctx.fail(&KafkaError::broker_at(got.error_code, &part.topic, Some(part.partition))));
                }
                let next = match &got.data {
                    PartitionData::Records { records, next_offset } => {
                        for record in records {
                            // A record at or above the stop is outside the range: the range never grows.
                            if record.offset >= part.stop {
                                continue;
                            }
                            builder.push(&part.topic, record.clone()).map_err(|f| ctx.fault(f))?;
                        }
                        *next_offset
                    }
                    PartitionData::Raw(raw) => {
                        // The decoder gives the records of ONE batch. They go to the builder before the next
                        // batch is decoded, so the decoded records of at most one batch exist (8c.7).
                        let params = DecodeParams {
                            partition: part.partition,
                            fetch_offset: raw.fetch_offset,
                            isolation: raw.isolation,
                            aborted: &raw.aborted,
                            max_batch_bytes: batch_cap,
                        };
                        let mut decoder = PartitionDecoder::new(&raw.bytes, params);
                        let walked = decode_batches(ctx, &mut decoder, &mut budget, part, builder).await;
                        ctx.note_peak(decoder.peak_record_bytes());
                        walked?;
                        decoder.next_offset()
                    }
                };
                match next {
                    // No batch below the stop ends the range of the partition.
                    None => part.next = part.stop,
                    Some(next) if next <= part.next => {
                        return Err(ctx.bad("A Fetch answer did not move the next offset forward."));
                    }
                    Some(next) => part.next = next,
                }
            }
            // The decompressed batches count in the bytes of the query.
            consumed = config.max_fetch_bytes - budget;
        }
    }
    Ok(())
}

/// How many records the plan reads between two yields to the runtime inside one batch.
const YIELD_EVERY_RECORDS: u32 = 4096;

/// Reads the batches of a partition one at a time, and gives each record to the builder before it reads the
/// next one. So the decoded structures of one record exist at a time (8c.7).
///
/// The function gives the runtime a chance after each batch, and after each 4,096 records inside a batch.
/// So the deadline of 8c.8 and the close of the client act while a large answer is still in work: the work
/// between two yields is bounded by one batch of `max_batch_bytes`.
async fn decode_batches(
    ctx: &Ctx<'_>,
    decoder: &mut PartitionDecoder<'_>,
    budget: &mut u64,
    part: &Part,
    builder: &mut MessagesFrameBuilder,
) -> Result<(), SourceError> {
    while let Some(mut batch) = decoder.next_batch(budget).map_err(|e| ctx.fail(&errors::batch_error(e)))? {
        let mut since_yield = 0u32;
        while let Some(record) = batch.next_record().map_err(|e| ctx.fail(&errors::batch_error(e)))? {
            // A record at or above the stop is outside the range: the range never grows.
            if record.offset >= part.stop {
                continue;
            }
            builder.push(&part.topic, record).map_err(|f| ctx.fault(f))?;
            since_yield += 1;
            if since_yield >= YIELD_EVERY_RECORDS {
                since_yield = 0;
                tokio::task::yield_now().await;
            }
        }
        tokio::task::yield_now().await;
    }
    Ok(())
}

async fn offsets(ctx: &Ctx<'_>, plan: &OffsetsPlan, started: std::time::Instant) -> Result<Frame, SourceError> {
    let layout = ctx.layout(std::slice::from_ref(&plan.topic), plan.partitions.as_deref()).await?;
    let starts = ctx.offsets_at(&layout, -2).await?;
    let ends = ctx.offsets_at(&layout, -1).await?;
    let rows: Vec<PartitionOffsets> = layout
        .iter()
        .enumerate()
        .map(|(i, (_, partition, _))| PartitionOffsets { partition: *partition, start: starts[i], end: ends[i] })
        .collect();
    offsets_frame(&rows, ctx.caps(), ctx.run.query_id.to_string(), ctx.stats(started)).map_err(|f| ctx.fault(f))
}

/// Reads the OffsetFetch answer for the pairs that Hune asked for. It walks the asked pairs, finds each one
/// in the answer, and gives the asked topic name to each commit. An entry that Hune did not ask for, and a
/// pair that comes twice, give `502 source_bad_response`: no name of the answer reaches a commit or a message.
fn commits_of(
    ctx: &Ctx<'_>,
    asked: &[(String, Vec<i32>)],
    answer: &[(String, Vec<CommittedPartition>)],
) -> Result<Vec<LagCommit>, SourceError> {
    let asked_pairs: usize = asked.iter().map(|(_, partitions)| partitions.len()).sum();
    let rows: usize = answer.iter().map(|(_, list)| list.len()).sum();
    // A count above the asked count is refused before the answer is read.
    if rows > asked_pairs {
        return Err(ctx.bad("An OffsetFetch answer has an entry that Hune did not ask for."));
    }
    let mut index: HashMap<(&str, i32), &CommittedPartition> = HashMap::with_capacity(rows);
    for (name, list) in answer {
        for r in list {
            if index.insert((name.as_str(), r.partition), r).is_some() {
                return Err(ctx.bad("An OffsetFetch answer repeats a partition."));
            }
        }
    }
    let found = asked
        .iter()
        .flat_map(|(topic, partitions)| partitions.iter().map(move |p| (topic.as_str(), *p)))
        .filter(|pair| index.contains_key(pair))
        .count();
    if found != rows {
        return Err(ctx.bad("An OffsetFetch answer has an entry that Hune did not ask for."));
    }
    let mut commits = Vec::with_capacity(rows);
    for (topic, partitions) in asked {
        for p in partitions {
            let Some(r) = index.get(&(topic.as_str(), *p)) else { continue };
            if r.error_code != 0 {
                return Err(ctx.fail(&KafkaError::broker_at(r.error_code, topic, Some(r.partition))));
            }
            commits.push(LagCommit {
                topic: topic.clone(),
                partition: r.partition,
                offset: (r.committed_offset >= 0).then_some(r.committed_offset),
            });
        }
    }
    Ok(commits)
}

async fn lag(ctx: &Ctx<'_>, plan: &LagPlan, started: std::time::Instant) -> Result<Frame, SourceError> {
    let layout = ctx.layout(&plan.topics, None).await?;
    let ends = ctx.offsets_at(&layout, -1).await?;
    let mut input = LagInput::default();
    for topic in &plan.topics {
        let rows: Vec<LagEnd> = layout
            .iter()
            .enumerate()
            .filter(|(_, (t, _, _))| t == topic)
            .map(|(i, (_, partition, _))| LagEnd { partition: *partition, end: ends[i] })
            .collect();
        input.topics.push(LagTopic { topic: topic.clone(), ends: rows });
    }
    let asked: Vec<(String, Vec<i32>)> =
        input.topics.iter().map(|t| (t.topic.clone(), t.ends.iter().map(|e| e.partition).collect())).collect();
    for group in &plan.groups {
        let coordinator = ctx.client.find_coordinator(group).await.map_err(|e| ctx.fail(&e))?;
        let answer = ctx.client.offset_fetch(coordinator, group, &asked).await.map_err(|e| ctx.fail(&e))?;
        let commits = commits_of(ctx, &asked, &answer.topics)?;
        input.groups.push(LagGroup { group: group.clone(), commits });
    }
    lag_frame(plan, &input, ctx.caps(), ctx.run.query_id.to_string(), ctx.stats(started)).map_err(|f| ctx.fault(f))
}

/// Runs one query within its deadline and gives one frame.
///
/// The future is safe to drop. A drop closes each connection of a request that did not end, and gives the
/// permits back. The deadline gives `query_timeout`, or `ceiling_exceeded` when the time limit came from a
/// ceiling (8c.9).
pub(crate) async fn run(client: Arc<dyn ErasedClient>, permits: Permits, run: &Run<'_>) -> Result<Frame, SourceError> {
    let _permits = permits;
    let ectx = ErrorCtx { source: run.source, query_id: run.query_id, limits: run.limits };
    let ctx = Ctx { run, ectx, client: &*client };
    let started = std::time::Instant::now();
    let work = async {
        match &run.plan.body {
            PlanBody::Messages(p) => messages(&ctx, p, started).await,
            PlanBody::Offsets(p) => offsets(&ctx, p, started).await,
            PlanBody::Lag(p) => lag(&ctx, p, started).await,
        }
    };
    match timeout(run.deadline, work).await {
        Ok(r) => r,
        Err(_) => Err(ctx.ectx.timeout()),
    }
}

#[cfg(test)]
mod tests {
    use hune_core::kafka::{KafkaExpandRequest, KafkaRecord, prepare};
    use hune_core::sql::{RequestValues, check_time_range, resolve_values};

    use super::*;
    use crate::kafka::api::{
        CommittedPartition, MetaBroker, MetaPartition, MetaTopic, OPERATIONS_UNKNOWN, OffsetFetchAnswer,
        OffsetPartition,
    };
    use crate::kafka::fake::{FakeKafka, Reply, Seen};
    use crate::kafka::iface::{FetchAnswer, FetchedPartition, KafkaLimit, ListOffsetsAnswer};

    const FROM_MS: i64 = 1_794_211_200_000;
    const TO_MS: i64 = 1_794_232_800_000;

    fn topics() -> Vec<String> {
        vec!["orders".to_owned(), "refunds".to_owned()]
    }

    fn groups() -> Vec<String> {
        vec!["billing".to_owned(), "audit".to_owned()]
    }

    /// The plan of a text, through the engine of `hune-core`.
    fn plan(text: &str) -> KafkaPlan {
        let values = resolve_values(&[], &RequestValues::new()).unwrap();
        let range = check_time_range(FROM_MS, TO_MS).unwrap();
        let (t, g) = (topics(), groups());
        prepare(&[text], &KafkaExpandRequest { values: &values, range, topics: &t, groups: Some(&g) })
            .unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    /// A plan of a query `messages`. The members of `members` replace or add to the members of the base query.
    fn messages_plan(members: &str) -> KafkaPlan {
        let mut q: serde_json::Value =
            serde_json::from_str(r#"{"topic":"orders","from":"earliest","until":"end","limit":100,"value":"text"}"#)
                .unwrap();
        if !members.is_empty() {
            let extra: serde_json::Value = serde_json::from_str(&format!("{{{members}}}")).unwrap();
            for (k, v) in extra.as_object().unwrap() {
                q[k] = v.clone();
            }
        }
        plan(&serde_json::json!({ "messages": q }).to_string())
    }

    fn limits() -> EffectiveLimits {
        EffectiveLimits {
            max_execution_time: Duration::from_secs(30),
            max_result_rows: 100,
            max_result_bytes: 1 << 20,
            max_query_size: 0,
            rows_from_ceiling: false,
            time_from_ceiling: false,
        }
    }

    fn config() -> KafkaSourceConfig {
        let mut c = crate::kafka::probe::tests_config();
        c.topics = topics();
        c.groups = Some(groups());
        c.max_scan_offsets = 10_000;
        c.max_fetch_bytes = 1 << 20;
        c.max_batch_bytes = 1 << 18;
        c.max_partitions = 8;
        c.limits.max_result_bytes = 1 << 20;
        c
    }

    fn partition(index: i32, leader: i32) -> MetaPartition {
        MetaPartition { error_code: 0, index, leader }
    }

    fn metadata(topic: &str, parts: Vec<MetaPartition>) -> crate::kafka::api::MetadataAnswer {
        crate::kafka::api::MetadataAnswer {
            brokers: vec![MetaBroker { node_id: 1, host: "kafka-0".to_owned(), port: 9092, listed: Some(BrokerId(0)) }],
            topics: vec![MetaTopic {
                error_code: 0,
                name: topic.to_owned(),
                partitions: parts,
                authorized_operations: 0,
            }],
            cluster_authorized_operations: 0,
        }
    }

    fn two_partitions() -> crate::kafka::api::MetadataAnswer {
        metadata("orders", vec![partition(0, 1), partition(1, 1)])
    }

    fn offsets_answer(rows: &[(i32, i64)]) -> ListOffsetsAnswer {
        ListOffsetsAnswer {
            topics: vec![(
                "orders".to_owned(),
                rows.iter()
                    .map(|(p, o)| OffsetPartition { partition: *p, error_code: 0, timestamp: -1, offset: *o })
                    .collect(),
            )],
        }
    }

    fn record(partition: i32, offset: i64, value: &str) -> KafkaRecord {
        KafkaRecord {
            partition,
            offset,
            timestamp_ms: Some(1_700_000_000_000 + offset),
            key: None,
            value: Some(value.as_bytes().to_vec()),
            headers: vec![],
        }
    }

    fn fetched(partition: i32, records: Vec<KafkaRecord>, next: Option<i64>) -> FetchedPartition {
        FetchedPartition::with_records("orders", partition, records, next)
    }

    fn fetch_answer(parts: Vec<FetchedPartition>) -> FetchAnswer {
        FetchAnswer { partitions: parts, answer_bytes: 100 }
    }

    async fn run_plan(fake: &FakeKafka, config: &KafkaSourceConfig, plan: &KafkaPlan) -> Result<Frame, SourceError> {
        run_with(fake, config, plan, limits(), Duration::from_secs(30)).await
    }

    async fn run_with(
        fake: &FakeKafka,
        config: &KafkaSourceConfig,
        plan: &KafkaPlan,
        limits: EffectiveLimits,
        deadline: Duration,
    ) -> Result<Frame, SourceError> {
        let admission = crate::admission::Admission::new(
            4,
            None,
            Duration::from_secs(1),
            crate::budget::ResultMemoryBudget::new(1 << 30),
            1 << 20,
        );
        let permits = admission.acquire("-", admission.deadline()).await.unwrap();
        let source = SourceId::parse("events").unwrap();
        let run = Run {
            source: &source,
            plan,
            limits: &limits,
            query_id: Uuid::now_v7(),
            config,
            deadline,
            peak_record_bytes: None,
        };
        super::run(Arc::new(fake.clone()), permits, &run).await
    }

    fn json_of(frame: &Frame) -> String {
        let mut out = String::new();
        frame.write_json(&mut out);
        out
    }

    fn seen_list_offsets(fake: &FakeKafka) -> Vec<i64> {
        fake.seen()
            .into_iter()
            .filter_map(|s| match s {
                Seen::ListOffsets { request, .. } => Some(request.partitions[0].timestamp),
                _ => None,
            })
            .collect()
    }

    fn seen_fetches(fake: &FakeKafka) -> Vec<(FetchRequest, FetchCaps)> {
        fake.seen()
            .into_iter()
            .filter_map(|s| match s {
                Seen::Fetch { request, caps, .. } => Some((request, caps)),
                _ => None,
            })
            .collect()
    }

    /// A fake with two partitions: records 0 to 3 on partition 0, and 0 to 1 on partition 1.
    fn scripted() -> FakeKafka {
        let f = FakeKafka::new();
        f.push_metadata(Reply::ok(two_partitions()));
        f.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0), (1, 0)])));
        f.push_list_offsets(Reply::ok(offsets_answer(&[(0, 4), (1, 2)])));
        f.push_fetch(Reply::ok(fetch_answer(vec![
            fetched(0, (0..4).map(|o| record(0, o, &format!("a{o}"))).collect(), Some(4)),
            fetched(1, (0..2).map(|o| record(1, o, &format!("b{o}"))).collect(), Some(2)),
        ])));
        f
    }

    #[tokio::test]
    async fn the_messages_plan_runs_the_steps_of_8c6_and_makes_the_frame() {
        let fake = scripted();
        let frame =
            run_plan(&fake, &config(), &messages_plan(r#""columns":["partition","offset","value"]"#)).await.unwrap();
        assert_eq!(frame.rows, 6);
        let json = json_of(&frame);
        for text in ["a0", "a3", "b0", "b1"] {
            assert!(json.contains(text), "{text} in {json}");
        }
        // The order of the calls: Metadata, ListOffsets -2 and -1, one Fetch for the leader.
        let seen = fake.seen();
        assert!(
            matches!(&seen[0], Seen::Metadata { topics, authorized_operations: false } if topics == &["orders".to_owned()])
        );
        assert_eq!(seen_list_offsets(&fake), [-2, -1]);
        let fetches = seen_fetches(&fake);
        assert_eq!(fetches.len(), 1);
        let (req, caps) = &fetches[0];
        assert_eq!(req.partitions.len(), 2);
        assert_eq!((req.partitions[0].partition, req.partitions[0].fetch_offset), (0, 0));
        // `max_bytes` is min(max_batch_bytes, the rest of max_fetch_bytes).
        assert_eq!(req.max_bytes, 1 << 18);
        assert_eq!(req.partitions[1].max_bytes, 1 << 18);
        assert_eq!(caps.max_answer_bytes, 2 * (1 << 18) + 65_536);
    }

    #[tokio::test]
    async fn v_04_timing_a_query_of_4096_partitions_finds_the_answer_of_each_one_in_linear_time() {
        // One topic of 200 bytes: each comparison of two names costs 200 bytes.
        let topic = "t".repeat(200);
        let n = 4_096;
        let values = resolve_values(&[], &RequestValues::new()).unwrap();
        let range = check_time_range(FROM_MS, TO_MS).unwrap();
        let topics = vec![topic.clone()];
        let text = format!(
            r#"{{"messages":{{"topic":"{topic}","from":"earliest","until":"end","limit":100,"value":"text"}}}}"#
        );
        let plan =
            prepare(&[text.as_str()], &KafkaExpandRequest { values: &values, range, topics: &topics, groups: None })
                .unwrap();
        let mut config = config();
        config.topics = topics;
        config.max_partitions = n;
        config.max_scan_offsets = 100_000;
        let rows = |end: i64| -> Vec<OffsetPartition> {
            (0..n as i32).map(|p| OffsetPartition { partition: p, error_code: 0, timestamp: -1, offset: end }).collect()
        };
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata(&topic, (0..n as i32).map(|p| partition(p, 1)).collect())));
        fake.push_list_offsets(Reply::ok(ListOffsetsAnswer { topics: vec![(topic.clone(), rows(0))] }));
        fake.push_list_offsets(Reply::ok(ListOffsetsAnswer { topics: vec![(topic.clone(), rows(1))] }));
        fake.push_fetch(Reply::ok(fetch_answer(
            (0..n as i32)
                .map(|p| FetchedPartition::with_records(&topic, p, vec![record(p, 0, "x")], Some(1)))
                .collect(),
        )));
        let mut limits = limits();
        limits.max_result_rows = 10_000;
        let started = std::time::Instant::now();
        let frame = run_with(&fake, &config, &plan, limits, Duration::from_secs(60)).await;
        let spent = started.elapsed();
        assert_eq!(frame.unwrap().rows, 100);
        assert!(spent < Duration::from_millis(400), "the query took {spent:?}");
    }

    #[tokio::test]
    async fn the_forms_of_from_and_until_give_the_ranges_of_7_41() {
        // last 3: start = end - 3. until offset 3: stop = min(3, end).
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 10)])));
        fake.push_fetch(Reply::ok(fetch_answer(vec![fetched(
            0,
            (5..8).map(|o| record(0, o, "x")).collect(),
            Some(8),
        )])));
        let p = messages_plan(r#""from":{"last":5},"until":{"offset":8}"#);
        let frame = run_plan(&fake, &config(), &p).await.unwrap();
        assert_eq!(frame.rows, 3);
        let (req, _) = &seen_fetches(&fake)[0];
        assert_eq!(req.partitions[0].fetch_offset, 5);
        // A range with start at or above stop gives no record and no Fetch.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 10)])));
        let p = messages_plan(r#""from":{"offset":10}"#);
        assert_eq!(run_plan(&fake, &config(), &p).await.unwrap().rows, 0);
        assert!(seen_fetches(&fake).is_empty());
    }

    #[tokio::test]
    async fn a_time_asks_list_offsets_for_t_and_t_plus_1_and_the_answer_minus_1_is_the_end() {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)]))); // -2
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 10)]))); // -1
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 4)]))); // from time
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, -1)]))); // until time: no record at or after: the end
        fake.push_fetch(Reply::ok(fetch_answer(vec![fetched(
            0,
            (4..10).map(|o| record(0, o, "x")).collect(),
            Some(10),
        )])));
        let p = messages_plan(&format!(r#""from":{{"time":{FROM_MS}}},"until":{{"time":{TO_MS}}}"#));
        let frame = run_plan(&fake, &config(), &p).await.unwrap();
        assert_eq!(seen_list_offsets(&fake), [-2, -1, FROM_MS, TO_MS + 1]);
        assert_eq!(frame.rows, 0, "the records are before the time of the range, so the builder drops them");
        let (req, _) = &seen_fetches(&fake)[0];
        assert_eq!(req.partitions[0].fetch_offset, 4);
    }

    #[tokio::test]
    async fn the_scan_bound_is_checked_before_the_first_fetch() {
        let mut c = config();
        c.max_scan_offsets = 5;
        let fake = scripted();
        let e = run_plan(&fake, &c, &messages_plan("")).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_scan_offsets"), Some(6)));
        assert!(seen_fetches(&fake).is_empty());
        // The sum is the bound: 6 passes.
        c.max_scan_offsets = 6;
        assert!(run_plan(&scripted(), &c, &messages_plan("")).await.is_ok());
    }

    #[tokio::test]
    async fn the_partition_cap_is_checked_before_the_first_list_offsets() {
        let mut c = config();
        c.max_partitions = 1;
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(two_partitions()));
        let e = run_plan(&fake, &c, &messages_plan("")).await.unwrap_err();
        assert_eq!((e.limit_name(), e.limit_value()), (Some("max_partitions"), Some(2)));
        assert!(seen_list_offsets(&fake).is_empty());
        // The member `partitions` narrows the count.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(two_partitions()));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(1, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(1, 0)])));
        assert_eq!(run_plan(&fake, &c, &messages_plan(r#""partitions":[1]"#)).await.unwrap().rows, 0);
    }

    #[tokio::test]
    async fn a_partition_that_the_topic_lacks_and_a_topic_that_does_not_exist_are_query_errors() {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(two_partitions()));
        let e = run_plan(&fake, &config(), &messages_plan(r#""partitions":[0,7]"#)).await.unwrap_err();
        assert_eq!((e.code(), e.kafka_code()), ("query_error", Some(Some(3))));
        let fake = FakeKafka::new();
        let mut md = two_partitions();
        md.topics[0].error_code = 3;
        fake.push_metadata(Reply::ok(md));
        let e = run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err();
        assert_eq!((e.code(), e.kafka_code()), ("query_error", Some(Some(3))));
        // The answer lacks the topic.
        let fake = FakeKafka::new();
        let mut md = two_partitions();
        md.topics.clear();
        fake.push_metadata(Reply::ok(md));
        assert_eq!(run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err().kafka_code(), Some(Some(3)));
        // A topic that the account cannot describe.
        let fake = FakeKafka::new();
        let mut md = two_partitions();
        md.topics[0].error_code = 29;
        md.topics[0].authorized_operations = OPERATIONS_UNKNOWN;
        fake.push_metadata(Reply::ok(md));
        assert_eq!(run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err().code(), "source_access_denied");
    }

    #[tokio::test]
    async fn kf12_a_partition_with_no_leader_gives_source_unavailable_and_the_others_work() {
        let md = || metadata("orders", vec![partition(0, 1), partition(1, -1)]);
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(md()));
        let e = run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err();
        assert_eq!((e.code(), e.http_status(), e.retryable()), ("source_unavailable", 503, true));
        assert!(seen_list_offsets(&fake).is_empty());
        // The query `offsets` of the other partitions works.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(md()));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 3)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 9)])));
        let p = plan(r#"{"offsets":{"topic":"orders","partitions":[0]}}"#);
        let frame = run_plan(&fake, &config(), &p).await.unwrap();
        let json = json_of(&frame);
        assert!(json.contains(r#""3""#) && json.contains(r#""9""#) && json.contains(r#""6""#), "{json}");
        // Each partition asked: the leader -1 gives the error.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(md()));
        let p = plan(r#"{"offsets":{"topic":"orders"}}"#);
        assert_eq!(run_plan(&fake, &config(), &p).await.unwrap_err().code(), "source_unavailable");
    }

    #[tokio::test]
    async fn a_broker_address_that_the_list_lacks_is_misconfigured_and_nothing_goes_on() {
        let fake = FakeKafka::new();
        let mut md = two_partitions();
        md.brokers[0].listed = None;
        fake.push_metadata(Reply::ok(md));
        let e = run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err();
        assert_eq!(e.code(), "source_misconfigured");
        assert!(seen_list_offsets(&fake).is_empty());
    }

    #[tokio::test]
    async fn each_fetch_answer_moves_the_next_offset_forward_or_ends_the_range() {
        // No batch for a partition below its stop: the range ends.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 50)])));
        fake.push_fetch(Reply::ok(fetch_answer(vec![fetched(0, vec![], None)])));
        assert_eq!(run_plan(&fake, &config(), &messages_plan("")).await.unwrap().rows, 0);
        assert_eq!(seen_fetches(&fake).len(), 1);
        // An answer that does not move forward is a bad response.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 50)])));
        fake.default_fetch(Reply::ok(fetch_answer(vec![fetched(0, vec![record(0, 0, "x")], Some(0))])));
        let e = run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err();
        assert_eq!(e.code(), "source_bad_response");
        assert_eq!(seen_fetches(&fake).len(), 1);
        // Several Fetch requests until the stop: each starts at the next offset of the last answer.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 6)])));
        fake.push_fetch(Reply::ok(fetch_answer(vec![fetched(
            0,
            (0..3).map(|o| record(0, o, "x")).collect(),
            Some(3),
        )])));
        fake.push_fetch(Reply::ok(fetch_answer(vec![fetched(
            0,
            (3..9).map(|o| record(0, o, "y")).collect(),
            Some(9),
        )])));
        let frame = run_plan(&fake, &config(), &messages_plan("")).await.unwrap();
        // The records at or above the stop (6) are dropped.
        assert_eq!(frame.rows, 6);
        let offsets: Vec<i64> = seen_fetches(&fake).iter().map(|(r, _)| r.partitions[0].fetch_offset).collect();
        assert_eq!(offsets, [0, 3]);
    }

    #[tokio::test]
    async fn a_partition_code_of_a_fetch_is_mapped_and_code_1_says_that_the_offsets_moved() {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 5)])));
        let mut part = fetched(0, vec![], None);
        part.error_code = 1;
        fake.push_fetch(Reply::ok(fetch_answer(vec![part])));
        let e = run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err();
        assert_eq!((e.code(), e.kafka_code()), ("query_error", Some(Some(1))));
        assert_eq!(e.message(), "The offsets of the range moved; run the query again.");
        // A moved leader (6) gives `source_unavailable` at once: no second send.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 5)])));
        let mut part = fetched(0, vec![], None);
        part.error_code = 6;
        fake.default_fetch(Reply::ok(fetch_answer(vec![part])));
        let e = run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err();
        assert_eq!(e.code(), "source_unavailable");
        assert_eq!(seen_fetches(&fake).len(), 1);
    }

    #[tokio::test]
    async fn the_bytes_of_the_fetches_have_a_cap_and_the_request_asks_the_rest() {
        let mut c = config();
        c.max_fetch_bytes = 1000;
        c.max_batch_bytes = 600;
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 10)])));
        let mut a = fetch_answer(vec![fetched(0, vec![record(0, 0, "x")], Some(1))]);
        a.answer_bytes = 600;
        fake.push_fetch(Reply::ok(a));
        let mut b = fetch_answer(vec![fetched(0, vec![record(0, 1, "x")], Some(2))]);
        b.answer_bytes = 300;
        fake.push_fetch(Reply::ok(b));
        let mut last = fetch_answer(vec![fetched(0, vec![], Some(10))]);
        last.answer_bytes = 200;
        fake.push_fetch(Reply::ok(last));
        let e = run_plan(&fake, &c, &messages_plan("")).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_fetch_bytes"), Some(1000)));
        let fetches = seen_fetches(&fake);
        // The first Fetch asks min(600, 1000); the second asks min(600, 1000 - 600) = 400.
        assert_eq!(fetches[0].0.max_bytes, 600);
        assert_eq!(fetches[1].0.max_bytes, 400);
        assert_eq!(fetches.len(), 3);
    }

    /// Runs a plan and gives the largest count of decoded record bytes of one batch.
    async fn run_peak(
        fake: &FakeKafka,
        config: &KafkaSourceConfig,
        plan: &KafkaPlan,
    ) -> (Result<Frame, SourceError>, usize) {
        let admission = crate::admission::Admission::new(
            4,
            None,
            Duration::from_secs(1),
            crate::budget::ResultMemoryBudget::new(1 << 30),
            1 << 20,
        );
        let permits = admission.acquire("-", admission.deadline()).await.unwrap();
        let source = SourceId::parse("events").unwrap();
        let peak = std::sync::atomic::AtomicUsize::new(0);
        let limits = limits();
        let run = Run {
            source: &source,
            plan,
            limits: &limits,
            query_id: Uuid::now_v7(),
            config,
            deadline: Duration::from_secs(30),
            peak_record_bytes: Some(&peak),
        };
        let result = super::run(Arc::new(fake.clone()), permits, &run).await;
        (result, peak.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// A fake whose Fetch answer holds the batches of `data` as bytes, for one partition with 3 offsets.
    fn raw_fake(data: Vec<u8>) -> FakeKafka {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 3)])));
        let raw = crate::kafka::iface::RawRecords {
            bytes: bytes::Bytes::from(data),
            aborted: vec![],
            isolation: crate::config::KafkaIsolation::ReadCommitted,
            fetch_offset: 0,
        };
        fake.push_fetch(Reply::ok(fetch_answer(vec![FetchedPartition {
            topic: "orders".to_owned(),
            partition: 0,
            error_code: 0,
            high_watermark: 3,
            last_stable_offset: 3,
            log_start_offset: 0,
            data: PartitionData::Raw(raw),
        }])));
        fake
    }

    #[tokio::test]
    async fn the_plan_decodes_one_batch_at_a_time_and_the_peak_stays_below_max_batch_bytes() {
        use crate::kafka::batch::testbatch::{batch, encode, rec};
        // Three batches of one record of 1,500 bytes. The cap of a batch is 2,000 bytes: each batch is
        // within the cap, and the sum of 4,500 bytes is above 2 x the cap of 2,000 bytes.
        let value = "v".repeat(1500);
        let mut data = Vec::new();
        for i in 0..3 {
            data.extend(encode(&batch(i, vec![rec(0, None, Some(&value))])));
        }
        let mut c = config();
        c.max_batch_bytes = 2000;
        let (result, peak) = run_peak(&raw_fake(data), &c, &messages_plan("")).await;
        assert_eq!(result.unwrap().rows, 3);
        // The peak counts the structures of one record: its struct and its bytes (8c.7).
        assert!((1500 + std::mem::size_of::<KafkaRecord>()..=2000).contains(&peak), "{peak}");
    }

    #[tokio::test]
    async fn l2_05_timing_the_deadline_acts_while_a_large_fetch_answer_is_in_work() {
        use crate::kafka::batch::testbatch::{batch, encode, rec};
        // One Fetch answer of 200 batches of 1,000 records: it takes seconds of work in a debug build.
        let mut data = Vec::new();
        for b in 0..200i64 {
            let records = (0..1_000).map(|i| rec(i, Some("k"), Some("a value of some bytes"))).collect();
            data.extend(encode(&batch(b * 1_000, records)));
        }
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 200_000)])));
        let raw = crate::kafka::iface::RawRecords {
            bytes: bytes::Bytes::from(data),
            aborted: vec![],
            isolation: crate::config::KafkaIsolation::ReadCommitted,
            fetch_offset: 0,
        };
        fake.push_fetch(Reply::ok(fetch_answer(vec![FetchedPartition {
            topic: "orders".to_owned(),
            partition: 0,
            error_code: 0,
            high_watermark: 200_000,
            last_stable_offset: 200_000,
            log_start_offset: 0,
            data: PartitionData::Raw(raw),
        }])));
        let mut c = config();
        c.max_scan_offsets = 1_000_000;
        c.max_batch_bytes = 1 << 20;
        c.max_fetch_bytes = 1 << 28;
        // The work takes more than 3 s here. With a deadline of 100 ms, the run must end near the deadline.
        let started = std::time::Instant::now();
        let e = run_with(&fake, &c, &messages_plan(""), limits(), Duration::from_millis(100)).await.unwrap_err();
        assert_eq!(e.code(), "query_timeout", "{}", e.message());
        assert!(started.elapsed() < Duration::from_millis(1_500), "{:?}", started.elapsed());
    }

    /// Three gzip batches. Each one decompresses to 3,009 bytes of records (one value of 3,000 bytes).
    #[cfg(feature = "kafka-codecs")]
    #[tokio::test]
    async fn kf14_compressed_batches_above_two_times_the_cap_pass_and_the_peak_stays_below_the_cap() {
        use crate::kafka::batch::testbatch::{batch, encode, rec};
        const GZIP: &str =
            "1f8b08000000000002ffedc1311100200c04b0c7d07baaffa50a386c3024b94d72b60300007c2f0f11a58d54c10b0000";
        let payload: Vec<u8> =
            (0..GZIP.len()).step_by(2).map(|i| u8::from_str_radix(&GZIP[i..i + 2], 16).unwrap()).collect();
        let mut data = Vec::new();
        for i in 0..3 {
            let mut b = batch(i, vec![rec(0, None, Some("x"))]);
            b.attributes = 1;
            b.raw_payload = Some(payload.clone());
            data.extend(encode(&b));
        }
        let mut c = config();
        c.max_batch_bytes = 4096;
        // 3 x 3,009 = 9,027 bytes decompressed, above 2 x 4,096 = 8,192.
        let (result, peak) = run_peak(&raw_fake(data.clone()), &c, &messages_plan("")).await;
        assert_eq!(result.unwrap().rows, 3);
        // The peak counts the struct of the record and its bytes (8c.7).
        assert!((3000 + std::mem::size_of::<KafkaRecord>()..=4096).contains(&peak), "{peak}");
        // The decompressed batches count in `max_fetch_bytes`: a cap of 9,000 bytes minus the answer stops it.
        c.max_fetch_bytes = 9000;
        let (result, _) = run_peak(&raw_fake(data), &c, &messages_plan("")).await;
        let e = result.unwrap_err();
        assert_eq!((e.limit_name(), e.limit_value()), (Some("max_fetch_bytes"), Some(9000)));
    }

    #[tokio::test]
    async fn a_batch_above_max_batch_bytes_gives_the_limit_from_the_decoder() {
        use crate::kafka::batch::testbatch::{batch, encode, rec};
        let big = "v".repeat(3000);
        let mut c = config();
        c.max_batch_bytes = 2000;
        let (result, _) =
            run_peak(&raw_fake(encode(&batch(0, vec![rec(0, None, Some(&big))]))), &c, &messages_plan("")).await;
        let e = result.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_batch_bytes"), Some(2000)));
        // A batch that breaks the format is `source_bad_response`.
        let mut bad = batch(0, vec![rec(0, None, Some("v"))]);
        bad.bad_crc = true;
        let (result, _) = run_peak(&raw_fake(encode(&bad)), &config(), &messages_plan("")).await;
        assert_eq!(result.unwrap_err().code(), "source_bad_response");
        // A compressed batch in a build with no decompressors is a `query_error` that names the codec.
        #[cfg(not(feature = "kafka-codecs"))]
        {
            let mut z = batch(0, vec![rec(0, None, Some("v"))]);
            z.attributes = 1;
            z.raw_payload = Some(vec![1, 2, 3]);
            let (result, _) = run_peak(&raw_fake(encode(&z)), &config(), &messages_plan("")).await;
            let e = result.unwrap_err();
            assert_eq!((e.code(), e.kafka_code()), ("query_error", Some(None)));
            assert!(e.message().contains("gzip"), "{}", e.message());
        }
    }

    #[tokio::test]
    async fn a_client_limit_of_a_batch_maps_to_max_batch_bytes() {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 10)])));
        fake.push_fetch(Reply::err(KafkaError::limit(KafkaLimit::MaxBatchBytes)));
        let e = run_plan(&fake, &config(), &messages_plan("")).await.unwrap_err();
        assert_eq!((e.limit_name(), e.limit_value()), (Some("max_batch_bytes"), Some(1 << 18)));
    }

    #[tokio::test]
    async fn the_rows_have_the_exact_cap_r() {
        // R is 3. Three rows pass, four give `query_limit`, and a ceiling gives `ceiling_exceeded`.
        let rows = |n: i64| {
            let f = FakeKafka::new();
            f.push_metadata(Reply::ok(metadata("orders", vec![partition(0, 1)])));
            f.push_list_offsets(Reply::ok(offsets_answer(&[(0, 0)])));
            f.push_list_offsets(Reply::ok(offsets_answer(&[(0, n)])));
            f.push_fetch(Reply::ok(fetch_answer(vec![fetched(
                0,
                (0..n).map(|o| record(0, o, "x")).collect(),
                Some(n),
            )])));
            f
        };
        let mut l = limits();
        l.max_result_rows = 3;
        let ok = run_with(&rows(3), &config(), &messages_plan(""), l, Duration::from_secs(5)).await.unwrap();
        assert_eq!(ok.rows, 3);
        let e = run_with(&rows(4), &config(), &messages_plan(""), l, Duration::from_secs(5)).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_rows"), Some(3)));
        l.rows_from_ceiling = true;
        let e = run_with(&rows(4), &config(), &messages_plan(""), l, Duration::from_secs(5)).await.unwrap_err();
        assert_eq!((e.code(), e.ceiling()), ("ceiling_exceeded", Some("max_rows")));
        // The limit of the query is a question: 2 rows of 4 give 2 rows.
        let p = messages_plan(r#""limit":2"#);
        assert_eq!(run_with(&rows(4), &config(), &p, l, Duration::from_secs(5)).await.unwrap().rows, 2);
    }

    #[tokio::test]
    async fn the_result_bytes_have_a_cap() {
        let mut l = limits();
        l.max_result_bytes = 10;
        let e = run_with(&scripted(), &config(), &messages_plan(""), l, Duration::from_secs(5)).await.unwrap_err();
        assert_eq!((e.code(), e.limit_name(), e.limit_value()), ("query_limit", Some("max_result_bytes"), Some(10)));
    }

    #[tokio::test]
    async fn a_value_that_is_not_json_in_the_mode_json_is_a_query_error_with_no_code() {
        let p = messages_plan(r#""value":"json""#);
        let e = run_plan(&scripted(), &config(), &p).await.unwrap_err();
        assert_eq!((e.code(), e.kafka_code()), ("query_error", Some(None)));
        assert!(!e.message().contains("a0"), "{}", e.message());
    }

    #[tokio::test]
    async fn the_deadline_gives_query_timeout_or_the_ceiling_and_drops_the_calls() {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(two_partitions()).after(Duration::from_secs(10)));
        let started = std::time::Instant::now();
        let e = run_with(&fake, &config(), &messages_plan(""), limits(), Duration::from_millis(120)).await.unwrap_err();
        assert_eq!((e.code(), e.http_status()), ("query_timeout", 504));
        assert!(started.elapsed() < Duration::from_secs(3));
        let mut l = limits();
        l.time_from_ceiling = true;
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(two_partitions()).after(Duration::from_secs(10)));
        let e = run_with(&fake, &config(), &messages_plan(""), l, Duration::from_millis(120)).await.unwrap_err();
        assert_eq!((e.code(), e.ceiling()), ("ceiling_exceeded", Some("max_duration")));
        assert_eq!(client_deadline(&l), Duration::from_secs(30));
    }

    #[tokio::test]
    async fn the_query_offsets_gives_the_start_the_end_and_the_count() {
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(two_partitions()));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 5), (1, 0)])));
        fake.push_list_offsets(Reply::ok(offsets_answer(&[(0, 15), (1, 7)])));
        let frame = run_plan(&fake, &config(), &plan(r#"{"offsets":{"topic":"orders"}}"#)).await.unwrap();
        assert_eq!(frame.rows, 2);
        let json = json_of(&frame);
        for cell in [r#""5""#, r#""15""#, r#""10""#, r#""7""#] {
            assert!(json.contains(cell), "{cell} in {json}");
        }
        assert_eq!(seen_list_offsets(&fake), [-2, -1]);
        assert!(seen_fetches(&fake).is_empty());
    }

    fn lag_fake() -> FakeKafka {
        let fake = FakeKafka::new();
        let mut md = two_partitions();
        md.topics.push(MetaTopic {
            error_code: 0,
            name: "refunds".to_owned(),
            partitions: vec![partition(0, 1)],
            authorized_operations: 0,
        });
        fake.push_metadata(Reply::ok(md));
        fake.push_list_offsets(Reply::ok(ListOffsetsAnswer {
            topics: vec![
                (
                    "orders".to_owned(),
                    vec![
                        OffsetPartition { partition: 0, error_code: 0, timestamp: -1, offset: 100 },
                        OffsetPartition { partition: 1, error_code: 0, timestamp: -1, offset: 50 },
                    ],
                ),
                (
                    "refunds".to_owned(),
                    vec![OffsetPartition { partition: 0, error_code: 0, timestamp: -1, offset: 10 }],
                ),
            ],
        }));
        fake.default_find_coordinator(Reply::ok(BrokerId(0)));
        fake
    }

    #[tokio::test]
    async fn the_query_lag_asks_the_coordinator_of_each_group_for_the_listed_topics_only() {
        let fake = lag_fake();
        fake.push_offset_fetch(Reply::ok(OffsetFetchAnswer {
            topics: vec![(
                "orders".to_owned(),
                vec![
                    CommittedPartition { partition: 0, committed_offset: 90, error_code: 0 },
                    CommittedPartition { partition: 1, committed_offset: -1, error_code: 0 },
                ],
            )],
            error_code: 0,
        }));
        fake.push_offset_fetch(Reply::ok(OffsetFetchAnswer::default()));
        let p = plan(r#"{"lag":{"groups":["billing","audit"],"topics":["orders","refunds"],"by":"group"}}"#);
        let frame = run_plan(&fake, &config(), &p).await.unwrap();
        // One row for each group. The first group has the lag 10 on one partition and one uncommitted.
        assert_eq!(frame.rows, 2);
        let json = json_of(&frame);
        assert!(json.contains(r#""10""#), "{json}");
        let seen = fake.seen();
        assert!(
            matches!(&seen[0], Seen::Metadata { topics, .. } if topics == &["orders".to_owned(), "refunds".to_owned()])
        );
        assert_eq!(seen_list_offsets(&fake), [-1]);
        type Asked = Vec<(String, Vec<i32>)>;
        let asks: Vec<(String, String, Asked)> = seen
            .iter()
            .filter_map(|s| match s {
                Seen::OffsetFetch { group, topics, broker } => {
                    Some((group.clone(), format!("{broker:?}"), topics.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(asks.len(), 2);
        assert_eq!(asks[0].0, "billing");
        assert_eq!(asks[0].2, vec![("orders".to_owned(), vec![0, 1]), ("refunds".to_owned(), vec![0])]);
        assert_eq!(asks[1].0, "audit");
        assert_eq!(seen.iter().filter(|s| matches!(s, Seen::FindCoordinator { .. })).count(), 2);
    }

    #[tokio::test]
    async fn the_query_lag_maps_the_errors_of_the_group() {
        let fake = lag_fake();
        fake.push_offset_fetch(Reply::err(KafkaError::broker(30)));
        let p = plan(r#"{"lag":{"groups":["billing"],"topics":["orders","refunds"]}}"#);
        assert_eq!(run_plan(&fake, &config(), &p).await.unwrap_err().code(), "source_access_denied");
        let fake = lag_fake();
        fake.push_offset_fetch(Reply::err(KafkaError::broker(14)));
        assert_eq!(run_plan(&fake, &config(), &p).await.unwrap_err().code(), "source_unavailable");
        // The partitions of the topics count for `max_partitions`.
        let mut c = config();
        c.max_partitions = 2;
        let fake = lag_fake();
        let e = run_plan(&fake, &c, &p).await.unwrap_err();
        assert_eq!((e.limit_name(), e.limit_value()), (Some("max_partitions"), Some(3)));
        assert!(seen_list_offsets(&fake).is_empty());
    }

    /// A topic name of 32,767 bytes, the largest that a Kafka string holds.
    fn huge_topic() -> String {
        "t".repeat(32_767)
    }

    #[tokio::test]
    async fn l2_02_the_lag_gives_a_bad_response_for_a_topic_that_it_did_not_ask() {
        // A topic of 32,767 bytes with 2,000 rows: the old code cloned the name for each row.
        let fake = lag_fake();
        let rows: Vec<CommittedPartition> =
            (0..2_000).map(|p| CommittedPartition { partition: p, committed_offset: 1, error_code: 0 }).collect();
        fake.push_offset_fetch(Reply::ok(OffsetFetchAnswer { topics: vec![(huge_topic(), rows)], error_code: 0 }));
        let p = plan(r#"{"lag":{"groups":["billing"],"topics":["orders","refunds"]}}"#);
        let e = run_plan(&fake, &config(), &p).await.unwrap_err();
        assert_eq!(e.code(), "source_bad_response");
        assert!(e.message().len() < 500, "the name of the answer is not in the message");
    }

    #[tokio::test]
    async fn l3_01_the_name_of_an_unasked_topic_never_reaches_the_error() {
        let p = plan(r#"{"lag":{"groups":["billing"],"topics":["orders","refunds"]}}"#);
        // An extra topic with the error 29, and a partition that was not asked on an asked topic.
        for topics in [
            vec![("x https://evil.example".to_owned(), vec![(0, 29)])],
            vec![("orders".to_owned(), vec![(0, 0), (9, 29)])],
            vec![("orders".to_owned(), vec![(0, 29)]), ("x https://evil.example".to_owned(), vec![(0, 29)])],
        ] {
            let fake = lag_fake();
            let topics = topics
                .into_iter()
                .map(|(t, rows)| {
                    let rows = rows
                        .into_iter()
                        .map(|(p, e)| CommittedPartition { partition: p, committed_offset: 1, error_code: e })
                        .collect();
                    (t, rows)
                })
                .collect();
            fake.push_offset_fetch(Reply::ok(OffsetFetchAnswer { topics, error_code: 0 }));
            let e = run_plan(&fake, &config(), &p).await.unwrap_err();
            assert_eq!(e.code(), "source_bad_response", "{}", e.message());
            assert!(!e.message().contains("evil.example"), "{}", e.message());
        }
        // A code on an asked partition names the asked topic.
        let fake = lag_fake();
        fake.push_offset_fetch(Reply::ok(OffsetFetchAnswer {
            topics: vec![(
                "orders".to_owned(),
                vec![CommittedPartition { partition: 1, committed_offset: -1, error_code: 29 }],
            )],
            error_code: 0,
        }));
        let e = run_plan(&fake, &config(), &p).await.unwrap_err();
        assert_eq!(e.code(), "source_access_denied");
        assert!(e.message().contains("\"orders\""), "{}", e.message());
    }

    #[tokio::test]
    async fn l2_07_timing_a_list_offsets_answer_of_160000_rows_is_read_in_linear_time() {
        // 4,096 asked partitions come last in an answer of 160,000 rows: the old code scanned the answer for
        // each of them.
        let fake = FakeKafka::new();
        let parts: Vec<MetaPartition> = (0..4_096).map(|i| partition(i, 1)).collect();
        fake.push_metadata(Reply::ok(metadata("orders", parts)));
        let mut rows: Vec<(i32, i64)> = (100_000..256_000).map(|p| (p, 1)).collect();
        rows.extend((0..4_096).rev().map(|p| (p, 5)));
        fake.default_list_offsets(Reply::ok(offsets_answer(&rows)));
        let mut c = config();
        c.max_partitions = 4_096;
        let mut wide = limits();
        wide.max_result_rows = 10_000;
        let started = std::time::Instant::now();
        let frame = run_with(&fake, &c, &plan(r#"{"offsets":{"topic":"orders"}}"#), wide, Duration::from_secs(30))
            .await
            .unwrap();
        // The rows that were not asked are ignored: the frame has the asked partitions.
        assert_eq!(frame.rows, 4_096);
        assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
        // A row of another topic gives no entry for the asked partitions: `502`, and no name in the message.
        let fake = FakeKafka::new();
        fake.push_metadata(Reply::ok(two_partitions()));
        fake.push_list_offsets(Reply::ok(ListOffsetsAnswer {
            topics: vec![(
                "x https://evil.example".to_owned(),
                vec![
                    OffsetPartition { partition: 0, error_code: 29, timestamp: -1, offset: 0 },
                    OffsetPartition { partition: 1, error_code: 29, timestamp: -1, offset: 0 },
                ],
            )],
        }));
        let e = run_plan(&fake, &config(), &plan(r#"{"offsets":{"topic":"orders"}}"#)).await.unwrap_err();
        assert_eq!(e.code(), "source_bad_response");
        assert!(!e.message().contains("evil.example"));
    }

    #[tokio::test]
    async fn l2_07_timing_the_member_partitions_is_checked_against_a_set_of_the_metadata_partitions() {
        // 174,000 partitions in the answer and a member `partitions` of 1,024 numbers that come last in the
        // answer: linear, not 1,024 scans of the answer.
        let fake = FakeKafka::new();
        let parts: Vec<MetaPartition> = (0..174_000).map(|i| partition(i, 1)).collect();
        fake.push_metadata(Reply::ok(metadata("orders", parts)));
        let mut c = config();
        c.max_partitions = 4_096;
        let list: Vec<String> = (0..1_024).map(|i| (173_999 - i).to_string()).collect();
        let p = plan(&format!(r#"{{"offsets":{{"topic":"orders","partitions":[{}]}}}}"#, list.join(",")));
        // The ListOffsets answer has no scripted reply: the run stops there, after the layout.
        let started = std::time::Instant::now();
        let _ = run_plan(&fake, &c, &p).await;
        assert!(started.elapsed() < Duration::from_millis(300), "{:?}", started.elapsed());
    }

    #[tokio::test]
    async fn l2_08_timing_the_partition_limit_is_checked_before_the_partitions_are_built() {
        // 174,000 partitions and `max_partitions` 1: `query_limit`, with no row built for a partition.
        let fake = FakeKafka::new();
        let parts: Vec<MetaPartition> = (0..174_000).map(|i| partition(i, 1)).collect();
        fake.push_metadata(Reply::ok(metadata(&huge_topic(), parts)));
        let mut c = config();
        c.max_partitions = 1;
        c.topics = vec![huge_topic()];
        let mut q = plan(r#"{"offsets":{"topic":"orders"}}"#);
        if let PlanBody::Offsets(o) = &mut q.body {
            o.topic = huge_topic();
        }
        let started = std::time::Instant::now();
        let e = run_plan(&fake, &c, &q).await.unwrap_err();
        assert_eq!((e.limit_name(), e.limit_value()), (Some("max_partitions"), Some(174_000)));
        // The old code copied the name of 32,767 bytes for each partition: 5.7 GB and seconds of work.
        assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
        assert!(seen_list_offsets(&fake).is_empty());
    }

    #[test]
    fn the_range_of_a_partition_follows_7_41() {
        let r = |f, u, s, e, ft, ut| range_of(f, u, s, e, ft, ut);
        // earliest and end: the whole partition.
        assert_eq!(r(FromSpec::Earliest, UntilSpec::End, 5, 20, 0, 0), (5, 20));
        // An offset below the start is raised to the start. An offset above the end is cut to the end.
        assert_eq!(r(FromSpec::Offset(1), UntilSpec::Offset(99), 5, 20, 0, 0), (5, 20));
        assert_eq!(r(FromSpec::Offset(8), UntilSpec::Offset(12), 5, 20, 0, 0), (8, 12));
        // last N: end - N, at least the start.
        assert_eq!(r(FromSpec::Last(3), UntilSpec::End, 5, 20, 0, 0), (17, 20));
        assert_eq!(r(FromSpec::Last(100), UntilSpec::End, 5, 20, 0, 0), (5, 20));
        // A time: the answer of the broker, or the end for -1.
        assert_eq!(r(FromSpec::Time(1), UntilSpec::Time(2), 5, 20, 9, 15), (9, 15));
        assert_eq!(r(FromSpec::Time(1), UntilSpec::Time(2), 5, 20, -1, -1), (20, 20));
        // An empty range has start at or above stop.
        let (a, b) = r(FromSpec::Offset(30), UntilSpec::End, 5, 20, 0, 0);
        assert!(a >= b);
    }
}
