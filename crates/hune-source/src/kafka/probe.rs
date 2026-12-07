// SPDX-License-Identifier: MIT OR Apache-2.0
//! The probe and the checks of a Kafka source (8c.13, 8c.14).
//!
//! The checks K0 to K4 are pure functions of the plain answer structures of `kafka::api`, so a unit
//! test covers them with no broker (KF01). [`run_probe`] reads the structures through the client and
//! runs the checks in the order K0, K1, K2, K3, K4. The first failure is the verdict. A failed login
//! stops the probe at the first request that needs it, before K1.
//!
//! | Check | Rule |
//! |---|---|
//! | K0 | The range of each API of 8c.5 holds the version of 8c.5. |
//! | K1 | The address of each broker of the Metadata answer is on the list `brokers`. |
//! | K2 | Each listed topic that exists and that the account can describe has a known set of operations, with `READ`, `DESCRIBE` and `DESCRIBE_CONFIGS` only. |
//! | K3 | The set of the cluster holds `DESCRIBE` and `DESCRIBE_CONFIGS` only. The values 0 and -2147483648 pass. |
//! | K4 | Each listed group that the account can describe has a known set with `DESCRIBE` only. |
//!
//! The advice checks A1 and A2 run only when all mandatory checks passed, and they never change the
//! state. A fault of the probe never moves a `misconfigured` source to `down` ([`sticky`]): only a
//! probe that passes gives another state. The functions do no I/O and write no log line, except
//! [`run_probe`] and [`probe_once`], which call the client.

use std::time::Duration;

use crate::config::KafkaSourceConfig;
use crate::kafka::api::{ApiVersionsAnswer, GroupAnswer, MetadataAnswer, OPERATIONS_UNKNOWN};
use crate::kafka::erased::ErasedClient;
use crate::kafka::errors::{self, Group, code};
use crate::kafka::iface::KafkaError;
use crate::kafka::wire::ApiKey;
use crate::types::{Probe, SourceState};

/// The time that the probe has after `connect_timeout` (8c.13).
const PROBE_EXTRA: Duration = Duration::from_secs(10);

/// Gives the deadline of the whole probe: `connect_timeout` plus 10 s (8c.13).
pub fn probe_deadline(connect_timeout: Duration) -> Duration {
    connect_timeout + PROBE_EXTRA
}

/// The codes of the Kafka ACL operations (KIP-430). A set of operations is a bit field: the bit `n`
/// is set when the set holds the operation with the code `n`.
pub mod operation {
    /// `READ`.
    pub const READ: u32 = 3;
    /// `WRITE`.
    pub const WRITE: u32 = 4;
    /// `CREATE`.
    pub const CREATE: u32 = 5;
    /// `DELETE`.
    pub const DELETE: u32 = 6;
    /// `ALTER`.
    pub const ALTER: u32 = 7;
    /// `DESCRIBE`.
    pub const DESCRIBE: u32 = 8;
    /// `CLUSTER_ACTION`.
    pub const CLUSTER_ACTION: u32 = 9;
    /// `DESCRIBE_CONFIGS`.
    pub const DESCRIBE_CONFIGS: u32 = 10;
    /// `ALTER_CONFIGS`.
    pub const ALTER_CONFIGS: u32 = 11;
    /// `IDEMPOTENT_WRITE`.
    pub const IDEMPOTENT_WRITE: u32 = 12;

    /// Gives the bit of an operation code.
    pub const fn bit(code: u32) -> i32 {
        1 << code
    }

    /// Gives the name of an operation code, or `None` for a code that the table does not know.
    pub fn name(code: u32) -> Option<&'static str> {
        Some(match code {
            1 => "ANY",
            2 => "ALL",
            READ => "READ",
            WRITE => "WRITE",
            CREATE => "CREATE",
            DELETE => "DELETE",
            ALTER => "ALTER",
            DESCRIBE => "DESCRIBE",
            CLUSTER_ACTION => "CLUSTER_ACTION",
            DESCRIBE_CONFIGS => "DESCRIBE_CONFIGS",
            ALTER_CONFIGS => "ALTER_CONFIGS",
            IDEMPOTENT_WRITE => "IDEMPOTENT_WRITE",
            _ => return None,
        })
    }
}

/// The operations that a listed topic can have (K2).
pub const TOPIC_ALLOWED: i32 =
    operation::bit(operation::READ) | operation::bit(operation::DESCRIBE) | operation::bit(operation::DESCRIBE_CONFIGS);

/// The operations that the cluster can have (K3).
pub const CLUSTER_ALLOWED: i32 = operation::bit(operation::DESCRIBE) | operation::bit(operation::DESCRIBE_CONFIGS);

/// The operations that a listed group can have (K4).
pub const GROUP_ALLOWED: i32 = operation::bit(operation::DESCRIBE);

/// The longest name that a detail or a log line holds, in bytes.
const NAME_MAX_BYTES: usize = 140;

/// The most names in a detail or in an advice.
const NAMES_MAX: usize = 5;

/// One mandatory check of 8c.13.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// The versions of the requests.
    K0,
    /// The addresses of the brokers.
    K1,
    /// The rights on the listed topics.
    K2,
    /// The rights on the cluster.
    K3,
    /// The rights on the listed groups.
    K4,
}

impl Check {
    /// Gives the name of the check, as the log line `source.misconfigured` writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Check::K0 => "K0",
            Check::K1 => "K1",
            Check::K2 => "K2",
            Check::K3 => "K3",
            Check::K4 => "K4",
        }
    }
}

/// The first failed mandatory check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The check.
    pub check: Check,
    /// The check and its first names, for the field `reason` of the log line. It holds no secret.
    pub detail: String,
}

/// True for a character that a detail must not show: a control, a bidirectional control, a zero-width
/// character or a mark of the list of 7.37, rule 9.
fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{007f}'..='\u{009f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{061c}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{feff}'
        )
}

/// Cleans a name from the broker for a detail: an unsafe character becomes `?`, and the name is cut.
fn clean(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = if is_unsafe_char(c) { '?' } else { c };
        if out.len() + c.len_utf8() > NAME_MAX_BYTES {
            break;
        }
        out.push(c);
    }
    out
}

/// Sorts the names, drops the repeats, cleans them and keeps the first five.
fn first_names(names: &[String]) -> Vec<String> {
    let mut all: Vec<String> = names.iter().map(|n| clean(n)).collect();
    all.sort();
    all.dedup();
    all.truncate(NAMES_MAX);
    all
}

/// Makes the failure of a check with its names. At most five names go in the detail.
fn fail(check: Check, names: &[String]) -> Failure {
    let shown = first_names(names);
    let mut distinct: Vec<&String> = names.iter().collect();
    distinct.sort();
    distinct.dedup();
    let mut detail = format!("{}: {}", check.as_str(), shown.join(", "));
    if distinct.len() > shown.len() {
        detail.push_str(&format!(" (and {} more)", distinct.len() - shown.len()));
    }
    Failure { check, detail }
}

fn fail_text(check: Check, text: &str) -> Failure {
    Failure { check, detail: format!("{}: {text}", check.as_str()) }
}

/// Gives the names of the operations of a set that the set `accepted` does not hold, as
/// `<owner>:<NAME>`. An unknown code has the name `OP<code>`.
fn extra_operations(owner: &str, set: i32, accepted: i32) -> Vec<String> {
    let extra = set & !accepted;
    (0..31u32)
        .filter(|c| extra & operation::bit(*c) != 0)
        .map(|c| format!("{owner}:{}", operation::name(c).map_or_else(|| format!("OP{c}"), str::to_owned)))
        .collect()
}

/// K0: the range of each API of 8c.5 holds the version of 8c.5.
///
/// # Errors
///
/// The answer has an error code, or a range does not hold a version that Hune sends.
pub fn check_k0(answer: &ApiVersionsAnswer) -> Result<(), Failure> {
    if answer.error_code != 0 {
        return Err(fail_text(Check::K0, &format!("ApiVersions gave the code {}", answer.error_code)));
    }
    let mut names = Vec::new();
    for api in ApiKey::ALL {
        let version = api.version();
        match answer.apis.iter().find(|r| r.key == api.code()) {
            None => names.push(format!("{} v{version} (not offered)", api.name())),
            Some(r) if r.min > version || r.max < version => {
                names.push(format!("{} v{version} (offered {} to {})", api.name(), r.min, r.max));
            }
            Some(_) => {}
        }
    }
    if names.is_empty() { Ok(()) } else { Err(fail(Check::K0, &names)) }
}

/// K1: the address of each broker of the Metadata answer is on the list `brokers`.
///
/// # Errors
///
/// A broker address that the list does not hold.
pub fn check_k1(metadata: &MetadataAnswer) -> Result<(), Failure> {
    let unlisted = metadata.unlisted();
    if unlisted.is_empty() { Ok(()) } else { Err(fail(Check::K1, &unlisted)) }
}

/// Tells if the account can describe a topic of the answer, and the topic exists: the error code is 0.
fn topic_readable(error_code: i16) -> bool {
    error_code == 0
}

/// K2: for each listed topic that exists and that the account can describe, the set of operations is
/// known and holds `READ`, `DESCRIBE` and `DESCRIBE_CONFIGS` only.
///
/// # Errors
///
/// A topic with an unknown set, or with another operation.
pub fn check_k2(metadata: &MetadataAnswer, topics: &[String]) -> Result<(), Failure> {
    let mut names = Vec::new();
    for t in metadata.topics.iter().filter(|t| topics.contains(&t.name) && topic_readable(t.error_code)) {
        if t.authorized_operations == OPERATIONS_UNKNOWN {
            names.push(format!("{}:unknown set", t.name));
        } else {
            names.extend(extra_operations(&t.name, t.authorized_operations, TOPIC_ALLOWED));
        }
    }
    if names.is_empty() { Ok(()) } else { Err(fail(Check::K2, &names)) }
}

/// K3: the set of the cluster holds `DESCRIBE` and `DESCRIBE_CONFIGS` only. The value 0 and the value
/// -2147483648 pass: the broker shows no cluster right to an account without `Describe` on the cluster.
///
/// # Errors
///
/// The set holds another operation.
pub fn check_k3(metadata: &MetadataAnswer) -> Result<(), Failure> {
    let set = metadata.cluster_authorized_operations;
    if set == OPERATIONS_UNKNOWN || set == 0 {
        return Ok(());
    }
    let names = extra_operations("cluster", set, CLUSTER_ALLOWED);
    if names.is_empty() { Ok(()) } else { Err(fail(Check::K3, &names)) }
}

/// K4: for each listed group that the account can describe, the set is known and holds `DESCRIBE`
/// only.
///
/// # Errors
///
/// A group with an unknown set, or with another operation.
pub fn check_k4(groups: &[GroupAnswer], listed: &[String]) -> Result<(), Failure> {
    let mut names = Vec::new();
    for g in groups.iter().filter(|g| listed.contains(&g.group_id) && g.error_code == 0) {
        if g.authorized_operations == OPERATIONS_UNKNOWN {
            names.push(format!("{}:unknown set", g.group_id));
        } else {
            names.extend(extra_operations(&g.group_id, g.authorized_operations, GROUP_ALLOWED));
        }
    }
    if names.is_empty() { Ok(()) } else { Err(fail(Check::K4, &names)) }
}

/// An advice check (8c.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdviceCheck {
    /// A topic of the key `topics` does not exist.
    A1,
    /// The account cannot describe a topic or a group of the lists, or the set of a topic lacks `READ`.
    A2,
}

impl AdviceCheck {
    /// Gives the field `check` of the log line `source.advice`.
    pub fn as_str(self) -> &'static str {
        match self {
            AdviceCheck::A1 => "A1",
            AdviceCheck::A2 => "A2",
        }
    }
}

/// An advice check that fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advice {
    /// The check.
    pub check: AdviceCheck,
    /// The first names (at most five), cleaned and in order.
    pub names: Vec<String>,
}

impl Advice {
    /// Gives the field `check` of the log line `source.advice`.
    pub fn check(&self) -> &'static str {
        self.check.as_str()
    }
}

/// Computes the advice A1 and A2.
///
/// A1 lists the topics of the key that the answer lacks or that have the code 3. A2 lists the topics
/// with the code 29 and the groups with the code 30, as `topic:<name>` and `group:<name>`. It also lists
/// the topics that the account can describe and whose set does not hold `READ`.
pub fn advice(metadata: &MetadataAnswer, topics: &[String], groups: &[GroupAnswer], listed: &[String]) -> Vec<Advice> {
    let mut out = Vec::new();
    let missing: Vec<String> = topics
        .iter()
        .filter(|name| {
            metadata
                .topics
                .iter()
                .find(|t| &t.name == *name)
                .is_none_or(|t| t.error_code == code::UNKNOWN_TOPIC_OR_PARTITION)
        })
        .cloned()
        .collect();
    if !missing.is_empty() {
        out.push(Advice { check: AdviceCheck::A1, names: first_names(&missing) });
    }
    let mut denied: Vec<String> = Vec::new();
    for t in metadata.topics.iter().filter(|t| topics.contains(&t.name)) {
        let cannot_describe = t.error_code == code::TOPIC_AUTHORIZATION_FAILED;
        let cannot_read = topic_readable(t.error_code)
            && t.authorized_operations != OPERATIONS_UNKNOWN
            && t.authorized_operations & operation::bit(operation::READ) == 0;
        if cannot_describe || cannot_read {
            denied.push(format!("topic:{}", t.name));
        }
    }
    for g in groups.iter().filter(|g| listed.contains(&g.group_id)) {
        if g.error_code == code::GROUP_AUTHORIZATION_FAILED {
            denied.push(format!("group:{}", g.group_id));
        }
    }
    if !denied.is_empty() {
        out.push(Advice { check: AdviceCheck::A2, names: first_names(&denied) });
    }
    out
}

/// Gives the advice of `current` that is new or has other names than in `previous`. The caller writes
/// one `source.advice` line for each of them (8c.13): the lines come one time for each change, not at
/// each probe.
pub fn advice_changes<'a>(previous: &[Advice], current: &'a [Advice]) -> Vec<&'a Advice> {
    current.iter().filter(|a| !previous.contains(a)).collect()
}

/// What the run of the checks found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The first failed mandatory check, or `None`.
    pub failure: Option<Failure>,
    /// The failed advice checks. It is empty when a mandatory check failed.
    pub advice: Vec<Advice>,
}

/// The result of one probe run, before the state is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The checks ran to the end, or to the first failure.
    Checked(Report),
    /// The probe stopped on a fault.
    Fault {
        /// The group of the error (8c.9).
        group: Group,
        /// The Kafka code, when the error had one.
        code: Option<i16>,
    },
}

impl Outcome {
    /// Makes the outcome of an error of the client.
    pub fn from_error(error: &KafkaError) -> Outcome {
        Outcome::Fault { group: errors::classify(error), code: error.code }
    }
}

/// Keeps a `misconfigured` source in this state when a probe has a fault. Only a probe that passes
/// gives another state: a fault gives no information about the account.
pub fn sticky(previous: SourceState, state: SourceState) -> SourceState {
    if previous == SourceState::Misconfigured && state == SourceState::Down {
        SourceState::Misconfigured
    } else {
        state
    }
}

fn code_text(code: Option<i16>) -> String {
    code.map_or_else(String::new, |c| format!(" (code {c})"))
}

/// Makes the [`Probe`] of an outcome (8c.13). `previous` is the state before the probe.
///
/// The detail of a fault is a fixed text. It never holds text of the broker. A Kafka broker gives no
/// product version, so the probe has no version.
pub fn finish(previous: SourceState, outcome: &Outcome) -> Probe {
    match outcome {
        Outcome::Checked(report) => {
            let (state, detail) = match &report.failure {
                None => (SourceState::Up, None),
                Some(f) => (SourceState::Misconfigured, Some(f.detail.clone())),
            };
            Probe { state, previous, version: None, version_supported: None, detail }
        }
        Outcome::Fault { group, code } => {
            let c = code_text(*code);
            let (raw, mut detail) = match group {
                Group::Misconfigured | Group::AccessDenied => (
                    SourceState::Misconfigured,
                    format!(
                        "The login, the certificate check or a version check failed{c}. The account or the link breaks the contract of the source."
                    ),
                ),
                Group::Timeout | Group::Unavailable | Group::BadResponse | Group::Limit(_) | Group::Query { .. } => {
                    (SourceState::Down, format!("The probe did not get a good answer from the brokers{c}."))
                }
            };
            let state = sticky(previous, raw);
            if raw == SourceState::Down && state == SourceState::Misconfigured {
                detail.push_str(" The source stays misconfigured until a probe passes.");
            }
            Probe { state, previous, version: None, version_supported: None, detail: Some(detail) }
        }
    }
}

/// Runs the probe on a client (8c.13). It sends ApiVersions and runs K0. Then it sends Metadata with the
/// authorized operations and runs K1 to K3. When the block has groups, it sends DescribeGroups and runs
/// K4. It computes the advice when no mandatory check failed.
///
/// # Errors
///
/// A request of the probe failed. The caller maps the error with [`Outcome::from_error`].
pub(crate) async fn run_probe(client: &dyn ErasedClient, config: &KafkaSourceConfig) -> Result<Report, KafkaError> {
    let stop = |failure: Failure| Report { failure: Some(failure), advice: Vec::new() };
    let versions = client.api_versions().await?;
    if let Err(f) = check_k0(&versions) {
        return Ok(stop(f));
    }
    let metadata = client.metadata(&config.topics, true).await?;
    // A code of a topic other than "fine", "unknown" and "not allowed" is a fault of the broker now.
    for t in metadata.topics.iter().filter(|t| config.topics.contains(&t.name)) {
        if !matches!(t.error_code, 0 | code::UNKNOWN_TOPIC_OR_PARTITION | code::TOPIC_AUTHORIZATION_FAILED) {
            return Err(KafkaError::broker_at(t.error_code, &t.name, None));
        }
    }
    if let Err(f) =
        check_k1(&metadata).and_then(|()| check_k2(&metadata, &config.topics)).and_then(|()| check_k3(&metadata))
    {
        return Ok(stop(f));
    }
    let listed: &[String] = config.groups.as_deref().unwrap_or(&[]);
    let groups = if listed.is_empty() { Vec::new() } else { client.describe_groups(listed).await? };
    for g in groups.iter().filter(|g| listed.contains(&g.group_id)) {
        if !matches!(g.error_code, 0 | code::GROUP_AUTHORIZATION_FAILED) {
            return Err(KafkaError::broker(g.error_code));
        }
    }
    if let Err(f) = check_k4(&groups, listed) {
        return Ok(stop(f));
    }
    Ok(Report { failure: None, advice: advice(&metadata, &config.topics, &groups, listed) })
}

/// Runs one probe within its deadline (`connect_timeout` plus 10 s) and makes the [`Probe`]. Gives the
/// advice too, when the checks ran to the end with no mandatory failure.
#[cfg(test)]
pub(crate) async fn probe_once(
    client: &dyn ErasedClient,
    config: &KafkaSourceConfig,
    previous: SourceState,
) -> (Probe, Option<Vec<Advice>>) {
    probe_within(client, config, previous, probe_deadline(config.limits.connect_timeout)).await
}

/// [`probe_once`] with the deadline as an argument.
#[cfg(test)]
async fn probe_within(
    client: &dyn ErasedClient,
    config: &KafkaSourceConfig,
    previous: SourceState,
    deadline: Duration,
) -> (Probe, Option<Vec<Advice>>) {
    let run = tokio::time::timeout(deadline, run_probe(client, config)).await;
    let outcome = match run {
        Ok(Ok(report)) => Outcome::Checked(report),
        Ok(Err(error)) => Outcome::from_error(&error),
        Err(_) => Outcome::from_error(&KafkaError::new(
            crate::kafka::iface::KafkaErrorClass::Timeout,
            "The probe passed its deadline.",
        )),
    };
    let advice = match &outcome {
        Outcome::Checked(r) if r.failure.is_none() => Some(r.advice.clone()),
        _ => None,
    };
    (finish(previous, &outcome), advice)
}

/// A block of the tests of this crate, for the tests of the client.
#[cfg(test)]
pub(crate) fn tests_config() -> KafkaSourceConfig {
    tests::config(None)
}

#[cfg(test)]
mod tests {
    use super::operation as op;
    use super::*;
    use crate::config::{KafkaBroker, KafkaIsolation, KafkaSaslMechanism, KafkaTlsMode};
    use crate::kafka::api::testenc::good_ranges;
    use crate::kafka::api::{ApiRange, BrokerId, MetaBroker, MetaPartition, MetaTopic};
    use crate::kafka::fake::{FakeKafka, Reply};
    use crate::kafka::iface::KafkaErrorClass;
    use hune_core::ids::SourceId;

    pub(super) fn config(groups: Option<&[&str]>) -> KafkaSourceConfig {
        KafkaSourceConfig {
            id: SourceId::parse("events").unwrap(),
            label: "Events".to_owned(),
            brokers: vec![KafkaBroker { host: "kafka-0".to_owned(), port: 9092 }],
            tls_mode: KafkaTlsMode::Disable,
            tls_ca_pem: None,
            sasl_mechanism: KafkaSaslMechanism::None,
            user: None,
            password: None,
            client_id: "hune".to_owned(),
            topics: vec!["orders".to_owned(), "refunds".to_owned()],
            groups: groups.map(|g| g.iter().map(|s| (*s).to_owned()).collect()),
            isolation: KafkaIsolation::ReadCommitted,
            max_scan_offsets: 1000,
            max_fetch_bytes: 1 << 20,
            max_batch_bytes: 1 << 20,
            max_partitions: 8,
            limits: crate::SourceLimits {
                connect_timeout: Duration::from_secs(5),
                max_execution_time: Duration::from_secs(60),
                max_result_rows: 100,
                max_result_bytes: 1 << 20,
                max_concurrent: 4,
                queue_wait: Duration::from_secs(1),
                max_concurrent_per_subject: None,
            },
        }
    }

    fn versions_ok() -> ApiVersionsAnswer {
        ApiVersionsAnswer {
            error_code: 0,
            apis: good_ranges().into_iter().map(|(key, min, max)| ApiRange { key, min, max }).collect(),
        }
    }

    /// The set that a read-only account has on a topic: READ and DESCRIBE.
    fn read_only() -> i32 {
        op::bit(op::READ) | op::bit(op::DESCRIBE)
    }

    fn topic(name: &str, error: i16, ops: i32) -> MetaTopic {
        MetaTopic {
            error_code: error,
            name: name.to_owned(),
            partitions: vec![MetaPartition { error_code: 0, index: 0, leader: 1 }],
            authorized_operations: ops,
        }
    }

    fn metadata(topics: Vec<MetaTopic>, cluster: i32) -> MetadataAnswer {
        MetadataAnswer {
            brokers: vec![MetaBroker { node_id: 1, host: "kafka-0".to_owned(), port: 9092, listed: Some(BrokerId(0)) }],
            topics,
            cluster_authorized_operations: cluster,
        }
    }

    fn good_metadata() -> MetadataAnswer {
        metadata(vec![topic("orders", 0, read_only()), topic("refunds", 0, read_only())], 0)
    }

    fn group(id: &str, error: i16, ops: i32) -> GroupAnswer {
        GroupAnswer { error_code: error, group_id: id.to_owned(), authorized_operations: ops }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    // ---- K0 ----

    #[test]
    fn kf01_k0_wants_each_version_of_the_table_in_the_range() {
        assert!(check_k0(&versions_ok()).is_ok());
        // A range that ends below the version of Fetch (11), a missing API, and an error code.
        let mut a = versions_ok();
        for r in &mut a.apis {
            if r.key == 1 {
                r.max = 10;
            }
        }
        let f = check_k0(&a).unwrap_err();
        assert_eq!(f.check, Check::K0);
        assert_eq!(f.detail, "K0: Fetch v11 (offered 0 to 10)");
        let mut a = versions_ok();
        a.apis.retain(|r| r.key != 3 && r.key != 15);
        let f = check_k0(&a).unwrap_err();
        assert_eq!(f.detail, "K0: DescribeGroups v4 (not offered), Metadata v8 (not offered)");
        // A range that starts above the version: Apache Kafka 4 removed old versions.
        let mut a = versions_ok();
        for r in &mut a.apis {
            if r.key == 2 {
                r.min = 6;
                r.max = 8;
            }
        }
        assert_eq!(check_k0(&a).unwrap_err().detail, "K0: ListOffsets v5 (offered 6 to 8)");
        let f = check_k0(&ApiVersionsAnswer { error_code: 35, apis: vec![] }).unwrap_err();
        assert_eq!(f.detail, "K0: ApiVersions gave the code 35");
        // The edges: the version is the lowest and the highest of the range.
        let mut a = versions_ok();
        for r in &mut a.apis {
            r.min = ApiKey::from_code(r.key).unwrap().version();
            r.max = r.min;
        }
        assert!(check_k0(&a).is_ok());
    }

    // ---- K1 ----

    #[test]
    fn kf01_k1_wants_each_address_on_the_list() {
        assert!(check_k1(&good_metadata()).is_ok());
        let mut m = good_metadata();
        m.brokers.push(MetaBroker { node_id: 2, host: "localhost".to_owned(), port: 9093, listed: None });
        let f = check_k1(&m).unwrap_err();
        assert_eq!((f.check, f.detail.as_str()), (Check::K1, "K1: localhost:9093"));
        // The name of the broker is cleaned: a control character becomes `?`.
        m.brokers[1].host = "evil\nhost".to_owned();
        assert_eq!(check_k1(&m).unwrap_err().detail, "K1: evil?host:9093");
    }

    #[test]
    fn l3_02_the_name_of_a_broker_holds_no_format_character_in_a_detail() {
        // The list of 7.37, rule 9: U+007F to U+009F, U+200B to U+200F, U+061C, U+202A to U+202E, U+2066 to
        // U+2069, U+2028, U+2029 and U+FEFF. Each one becomes `?`.
        let mut bad: Vec<char> = Vec::new();
        for (from, to) in [(0x7f, 0x9f), (0x200b, 0x200f), (0x202a, 0x202e), (0x2066, 0x2069), (0x2028, 0x2029)] {
            bad.extend((from..=to).filter_map(char::from_u32));
        }
        bad.extend(['\u{061c}', '\u{feff}']);
        for c in bad {
            let mut m = good_metadata();
            m.brokers.push(MetaBroker { node_id: 2, host: format!("a{c}b"), port: 9093, listed: None });
            let detail = check_k1(&m).unwrap_err().detail;
            assert_eq!(detail, "K1: a?b:9093", "U+{:04X}", u32::from(c));
        }
        // A letter, a digit and a dash outside the list stay.
        let mut m = good_metadata();
        m.brokers.push(MetaBroker { node_id: 2, host: "kafka-0.\u{e9}x".to_owned(), port: 9093, listed: None });
        assert_eq!(check_k1(&m).unwrap_err().detail, "K1: kafka-0.\u{e9}x:9093");
    }

    // ---- K2 ----

    #[test]
    fn kf01_k2_accepts_read_describe_and_describe_configs_only() {
        let topics = names(&["orders", "refunds"]);
        assert!(check_k2(&good_metadata(), &topics).is_ok());
        let with_configs = read_only() | op::bit(op::DESCRIBE_CONFIGS);
        assert!(check_k2(&metadata(vec![topic("orders", 0, with_configs)], 0), &topics).is_ok());
        // A set of 0: it holds only allowed operations, so it passes. A2 tells that READ is missing.
        assert!(check_k2(&metadata(vec![topic("orders", 0, 0)], 0), &topics).is_ok());
        for (bad, name) in [
            (op::WRITE, "WRITE"),
            (op::CREATE, "CREATE"),
            (op::DELETE, "DELETE"),
            (op::ALTER, "ALTER"),
            (op::ALTER_CONFIGS, "ALTER_CONFIGS"),
            (op::CLUSTER_ACTION, "CLUSTER_ACTION"),
            (op::IDEMPOTENT_WRITE, "IDEMPOTENT_WRITE"),
        ] {
            let m = metadata(vec![topic("orders", 0, read_only() | op::bit(bad))], 0);
            let f = check_k2(&m, &topics).unwrap_err();
            assert_eq!(f.detail, format!("K2: orders:{name}"), "{name}");
        }
        // An account with all rights on a cluster with no authorizer: each right shows up.
        let all = (0..=12).fold(0, |s, c| s | op::bit(c));
        let f = check_k2(&metadata(vec![topic("orders", 0, all)], 0), &topics).unwrap_err();
        // The detail holds the first five names in order, and the count of the others.
        assert_eq!(
            f.detail,
            "K2: orders:ALL, orders:ALTER, orders:ALTER_CONFIGS, orders:ANY, orders:CLUSTER_ACTION (and 5 more)"
        );
        // An unknown set.
        let f = check_k2(&metadata(vec![topic("orders", 0, OPERATIONS_UNKNOWN)], 0), &topics).unwrap_err();
        assert_eq!(f.detail, "K2: orders:unknown set");
        // A bit that the table does not name.
        let f = check_k2(&metadata(vec![topic("orders", 0, read_only() | (1 << 20))], 0), &topics).unwrap_err();
        assert_eq!(f.detail, "K2: orders:OP20");
        // A topic that does not exist (3) or that the account cannot describe (29) is not checked here.
        let m = metadata(vec![topic("orders", 3, OPERATIONS_UNKNOWN), topic("refunds", 29, OPERATIONS_UNKNOWN)], 0);
        assert!(check_k2(&m, &topics).is_ok());
        // A topic that the list does not hold is not checked.
        let m = metadata(vec![topic("other", 0, op::bit(op::WRITE))], 0);
        assert!(check_k2(&m, &topics).is_ok());
    }

    // ---- K3 ----

    #[test]
    fn kf01_k3_accepts_describe_and_describe_configs_and_the_two_empty_values() {
        for ok in [0, OPERATIONS_UNKNOWN, op::bit(op::DESCRIBE), op::bit(op::DESCRIBE) | op::bit(op::DESCRIBE_CONFIGS)]
        {
            assert!(check_k3(&metadata(vec![], ok)).is_ok(), "{ok}");
        }
        for (bad, name) in [(op::CREATE, "CREATE"), (op::ALTER, "ALTER"), (op::IDEMPOTENT_WRITE, "IDEMPOTENT_WRITE")] {
            let f = check_k3(&metadata(vec![], op::bit(op::DESCRIBE) | op::bit(bad))).unwrap_err();
            assert_eq!((f.check, f.detail), (Check::K3, format!("K3: cluster:{name}")));
        }
    }

    // ---- K4 ----

    #[test]
    fn kf01_k4_accepts_describe_only_on_a_group() {
        let listed = names(&["billing", "audit"]);
        let ok = vec![group("billing", 0, op::bit(op::DESCRIBE)), group("audit", 0, op::bit(op::DESCRIBE))];
        assert!(check_k4(&ok, &listed).is_ok());
        for (bad, name) in [(op::READ, "READ"), (op::DELETE, "DELETE")] {
            let g = vec![group("billing", 0, op::bit(op::DESCRIBE) | op::bit(bad))];
            let f = check_k4(&g, &listed).unwrap_err();
            assert_eq!((f.check, f.detail), (Check::K4, format!("K4: billing:{name}")));
        }
        let f = check_k4(&[group("billing", 0, OPERATIONS_UNKNOWN)], &listed).unwrap_err();
        assert_eq!(f.detail, "K4: billing:unknown set");
        // A group that the account cannot describe (30) is not checked here: it is advice A2.
        assert!(check_k4(&[group("billing", 30, OPERATIONS_UNKNOWN)], &listed).is_ok());
        assert!(check_k4(&[], &listed).is_ok());
    }

    // ---- The advice ----

    #[test]
    fn kf01_a1_lists_the_topics_that_do_not_exist() {
        let topics = names(&["orders", "refunds"]);
        let m = metadata(vec![topic("orders", 0, read_only()), topic("refunds", 3, OPERATIONS_UNKNOWN)], 0);
        let a = advice(&m, &topics, &[], &[]);
        assert_eq!(a, [Advice { check: AdviceCheck::A1, names: names(&["refunds"]) }]);
        // A topic that the answer lacks counts as missing.
        let m = metadata(vec![topic("orders", 0, read_only())], 0);
        assert_eq!(advice(&m, &topics, &[], &[])[0].names, ["refunds"]);
        assert!(advice(&good_metadata(), &topics, &[], &[]).is_empty());
    }

    #[test]
    fn kf01_a2_lists_what_the_account_cannot_describe_or_read() {
        let topics = names(&["orders", "refunds"]);
        let m = metadata(vec![topic("orders", 29, OPERATIONS_UNKNOWN), topic("refunds", 0, op::bit(op::DESCRIBE))], 0);
        let listed = names(&["billing"]);
        let a = advice(&m, &topics, &[group("billing", 30, OPERATIONS_UNKNOWN)], &listed);
        assert_eq!(
            a,
            [Advice { check: AdviceCheck::A2, names: names(&["group:billing", "topic:orders", "topic:refunds"]) }]
        );
        assert_eq!(a[0].check(), "A2");
    }

    #[test]
    fn kf01_advice_changes_come_one_time_for_each_change() {
        let a1 = Advice { check: AdviceCheck::A1, names: names(&["x"]) };
        let a1b = Advice { check: AdviceCheck::A1, names: names(&["x", "y"]) };
        let a2 = Advice { check: AdviceCheck::A2, names: names(&["topic:t"]) };
        assert_eq!(advice_changes(&[], std::slice::from_ref(&a1)), [&a1]);
        assert!(advice_changes(std::slice::from_ref(&a1), std::slice::from_ref(&a1)).is_empty());
        assert_eq!(advice_changes(std::slice::from_ref(&a1), &[a1b.clone(), a2.clone()]), [&a1b, &a2]);
        assert!(advice_changes(&[a1], &[]).is_empty());
    }

    // ---- The verdict ----

    #[test]
    fn kf01_finish_gives_up_misconfigured_and_down() {
        let up = finish(SourceState::Unknown, &Outcome::Checked(Report { failure: None, advice: vec![] }));
        assert_eq!((up.state, up.detail, up.version), (SourceState::Up, None, None));
        let bad = Outcome::Checked(Report {
            failure: Some(Failure { check: Check::K2, detail: "K2: orders:WRITE".to_owned() }),
            advice: vec![],
        });
        let p = finish(SourceState::Up, &bad);
        assert_eq!((p.state, p.detail.as_deref()), (SourceState::Misconfigured, Some("K2: orders:WRITE")));
        assert!(p.changed());
        // A fault of the link: down. A fault of the login: misconfigured.
        let net = Outcome::from_error(&KafkaError::new(KafkaErrorClass::Network, "x"));
        assert_eq!(finish(SourceState::Up, &net).state, SourceState::Down);
        let auth = Outcome::from_error(&KafkaError::new(KafkaErrorClass::Auth, "x"));
        let p = finish(SourceState::Up, &auth);
        assert_eq!(p.state, SourceState::Misconfigured);
        assert!(!p.detail.unwrap().contains('x'));
        let cert = Outcome::from_error(&KafkaError::new(KafkaErrorClass::Certificate, "x"));
        assert_eq!(finish(SourceState::Unknown, &cert).state, SourceState::Misconfigured);
        let denied = Outcome::from_error(&KafkaError::broker(29));
        assert_eq!(finish(SourceState::Unknown, &denied).state, SourceState::Misconfigured);
        // A source that was misconfigured stays so after a fault of the link.
        let p = finish(SourceState::Misconfigured, &net);
        assert_eq!(p.state, SourceState::Misconfigured);
        assert!(p.detail.as_deref().unwrap().contains("stays misconfigured"));
        assert!(!p.changed());
        // The code goes in the fixed detail.
        let timeout = Outcome::from_error(&KafkaError::broker(6));
        assert!(finish(SourceState::Up, &timeout).detail.unwrap().contains("code 6"));
    }

    #[test]
    fn sticky_changes_only_down() {
        assert_eq!(sticky(SourceState::Misconfigured, SourceState::Down), SourceState::Misconfigured);
        assert_eq!(sticky(SourceState::Misconfigured, SourceState::Up), SourceState::Up);
        assert_eq!(sticky(SourceState::Up, SourceState::Down), SourceState::Down);
        assert_eq!(sticky(SourceState::Unknown, SourceState::Misconfigured), SourceState::Misconfigured);
    }

    #[test]
    fn the_probe_deadline_is_connect_timeout_plus_ten_seconds() {
        assert_eq!(probe_deadline(Duration::from_secs(5)), Duration::from_secs(15));
    }

    // ---- The run on the fake client ----

    fn fake_good(groups: bool) -> FakeKafka {
        let f = FakeKafka::new();
        f.push_api_versions(Reply::ok(versions_ok()));
        f.push_metadata(Reply::ok(good_metadata()));
        if groups {
            f.push_describe_groups(Reply::ok(vec![
                group("billing", 0, op::bit(op::DESCRIBE)),
                group("audit", 0, op::bit(op::DESCRIBE)),
            ]));
        }
        f
    }

    #[tokio::test]
    async fn kf01_the_probe_sends_apiversions_metadata_with_operations_and_describe_groups() {
        let cfg = config(Some(&["billing", "audit"]));
        let fake = fake_good(true);
        let (probe, advice) = probe_once(&fake, &cfg, SourceState::Unknown).await;
        assert_eq!((probe.state, probe.detail), (SourceState::Up, None));
        assert_eq!(advice, Some(vec![]));
        let seen = fake.seen();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0], crate::kafka::fake::Seen::ApiVersions);
        assert_eq!(
            seen[1],
            crate::kafka::fake::Seen::Metadata { topics: cfg.topics.clone(), authorized_operations: true }
        );
        assert_eq!(seen[2], crate::kafka::fake::Seen::DescribeGroups { groups: names(&["billing", "audit"]) });
    }

    #[tokio::test]
    async fn kf01_the_probe_sends_no_describe_groups_without_the_key() {
        let cfg = config(None);
        let fake = fake_good(false);
        let (probe, _) = probe_once(&fake, &cfg, SourceState::Unknown).await;
        assert_eq!(probe.state, SourceState::Up);
        assert_eq!(fake.seen().len(), 2);
    }

    #[tokio::test]
    async fn kf01_the_first_failure_stops_the_probe_and_the_later_checks_do_not_run() {
        let cfg = config(Some(&["billing"]));
        // K0 fails: no Metadata request.
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(ApiVersionsAnswer { error_code: 35, apis: vec![] }));
        let (probe, advice) = probe_once(&fake, &cfg, SourceState::Unknown).await;
        assert_eq!(probe.state, SourceState::Misconfigured);
        assert!(probe.detail.unwrap().starts_with("K0: "));
        assert_eq!(advice, None);
        assert_eq!(fake.seen().len(), 1);
        // K2 fails (WRITE on orders), and K1 also fails: K1 comes first.
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(versions_ok()));
        let mut m = metadata(vec![topic("orders", 0, read_only() | op::bit(op::WRITE))], 0);
        m.brokers[0].listed = None;
        fake.push_metadata(Reply::ok(m));
        let (probe, _) = probe_once(&fake, &cfg, SourceState::Up).await;
        assert!(probe.detail.unwrap().starts_with("K1: "));
        // K2 then K3: K2 first. DescribeGroups is not sent.
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(versions_ok()));
        fake.push_metadata(Reply::ok(metadata(
            vec![topic("orders", 0, read_only() | op::bit(op::WRITE))],
            op::bit(op::CREATE),
        )));
        let (probe, _) = probe_once(&fake, &cfg, SourceState::Up).await;
        assert!(probe.detail.unwrap().starts_with("K2: "));
        assert_eq!(fake.seen().len(), 2);
        // K3 alone.
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(versions_ok()));
        fake.push_metadata(Reply::ok(metadata(vec![topic("orders", 0, read_only())], op::bit(op::CREATE))));
        let (probe, _) = probe_once(&fake, &cfg, SourceState::Up).await;
        assert!(probe.detail.unwrap().starts_with("K3: "));
        // K4 alone: READ on a group.
        let fake = fake_good(false);
        fake.push_describe_groups(Reply::ok(vec![group("billing", 0, op::bit(op::DESCRIBE) | op::bit(op::READ))]));
        let (probe, _) = probe_once(&fake, &cfg, SourceState::Up).await;
        assert_eq!(probe.detail.as_deref(), Some("K4: billing:READ"));
    }

    #[tokio::test]
    async fn kf01_a_failed_login_gives_misconfigured_before_k1() {
        let cfg = config(None);
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(versions_ok()));
        fake.push_metadata(Reply::err(KafkaError::broker(58)));
        let (probe, _) = probe_once(&fake, &cfg, SourceState::Unknown).await;
        assert_eq!(probe.state, SourceState::Misconfigured);
        assert!(probe.detail.unwrap().contains("code 58"));
    }

    #[tokio::test]
    async fn kf01_advice_does_not_change_the_state() {
        let cfg = config(Some(&["billing"]));
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(versions_ok()));
        fake.push_metadata(Reply::ok(metadata(
            vec![topic("orders", 0, read_only()), topic("refunds", 3, OPERATIONS_UNKNOWN)],
            OPERATIONS_UNKNOWN,
        )));
        fake.push_describe_groups(Reply::ok(vec![group("billing", 30, OPERATIONS_UNKNOWN)]));
        let (probe, advice) = probe_once(&fake, &cfg, SourceState::Unknown).await;
        assert_eq!(probe.state, SourceState::Up);
        let advice = advice.unwrap();
        assert_eq!(advice.iter().map(Advice::check).collect::<Vec<_>>(), ["A1", "A2"]);
    }

    #[tokio::test]
    async fn kf01_an_unexpected_code_of_a_topic_or_a_group_is_a_fault_not_a_verdict() {
        let cfg = config(Some(&["billing"]));
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(versions_ok()));
        fake.push_metadata(Reply::ok(metadata(vec![topic("orders", 5, OPERATIONS_UNKNOWN)], 0)));
        let (probe, advice) = probe_once(&fake, &cfg, SourceState::Unknown).await;
        assert_eq!(probe.state, SourceState::Down);
        assert_eq!(advice, None);
        let fake = fake_good(false);
        fake.push_describe_groups(Reply::ok(vec![group("billing", 15, OPERATIONS_UNKNOWN)]));
        let (probe, _) = probe_once(&fake, &cfg, SourceState::Unknown).await;
        assert_eq!(probe.state, SourceState::Down);
    }

    #[tokio::test]
    async fn kf01_a_probe_that_passes_its_deadline_is_down() {
        let cfg = config(None);
        let fake = FakeKafka::new();
        fake.push_api_versions(Reply::ok(versions_ok()).after(Duration::from_millis(500)));
        let (probe, advice) = probe_within(&fake, &cfg, SourceState::Up, Duration::from_millis(30)).await;
        assert_eq!((probe.state, advice), (SourceState::Down, None));
        assert!(probe.detail.unwrap().contains("did not get a good answer"));
        // The same wait passes a long deadline.
        let fake = fake_good(false);
        let (probe, _) = probe_within(&fake, &cfg, SourceState::Up, Duration::from_secs(5)).await;
        assert_eq!(probe.state, SourceState::Up);
    }
}
