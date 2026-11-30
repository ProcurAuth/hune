// SPDX-License-Identifier: MIT OR Apache-2.0
//! The probe and the checks of a Redis source (8f.13, 8f.14).
//!
//! The checks R0 and R1 and the advice A1 are pure functions of the replies, so a unit test covers them with no
//! server (RD01). [`run_probe`] reads the replies through the client and runs the checks in the order R0, R1.
//! The first failure is the verdict, and the later check does not run. A failed login stops the probe before
//! R0, as an error of the client.
//!
//! | Check | Command | Rule |
//! |---|---|---|
//! | R0 | `INFO server` | `redis_mode` is `standalone` (or, with no `redis_mode`, `server_mode` is). `redis_version` is 6.2.0 or more. |
//! | R1 | `ACL GETUSER` | With `account_check = "acl"` only: the five rules of 8f.13. Each key pattern of the account is an item of `keys`. |
//! | A1 | `ACL GETUSER` | Advice: a pattern of `keys` that the account does not list with the same text. |
//!
//! The reason of a failure is a fixed text, with the name of the rule when the rule is a rule of the account
//! (`R1: +@all`). A rule of an account is not a secret. The reply of ACL GETUSER holds the hashes of the
//! passwords: the checks read the four values that they need and never keep or show any other value.
//!
//! The checks fail closed. A reply of INFO or of ACL GETUSER that Hune cannot read fails its check, and so does
//! an error reply. The prefix `NOPERM` gets a reason of its own: the account lacks the right to run the probe.
//! Only the prefixes `LOADING`, `BUSY`, `MASTERDOWN` and `TRYAGAIN` and a fault of the link give an error of the
//! probe, and thus the state `down`. A prefix of `source_misconfigured` (8f.9) gives an error that the caller
//! maps to `misconfigured`.

use std::collections::HashSet;
use std::time::Duration;

use hune_core::redis::limits::MIN_SERVER_VERSION;
use hune_core::redis::{InfoSection, KeyPattern};

use crate::config::RedisAccountCheck;
use crate::redis::command::RedisCommand;
use crate::redis::errors::{ACCESS_DENIED_PREFIX, Outcome, map_error};
use crate::redis::iface::{RedisClient, RedisError, RedisErrorClass, Reply, ReplyCaps};

/// The time that the probe has after `connect_timeout` (8f.13).
const PROBE_EXTRA: Duration = Duration::from_secs(10);

/// The most bytes of a rule or a value that a reason shows.
const SHOWN_BYTES: usize = 64;

/// Gives the deadline of the whole probe: `connect_timeout` plus 10 s (8f.13).
pub fn probe_deadline(connect_timeout: Duration) -> Duration {
    connect_timeout + PROBE_EXTRA
}

/// The closed list of rules that add a right (8f.13, rule 3). Each name is in lower case, as the servers write it.
const ALLOWED_RULES: [&str; 14] = [
    "auth",
    "info",
    "dbsize",
    "slowlog|get",
    "scan",
    "type",
    "pttl",
    "getrange",
    "hmget",
    "hscan",
    "lrange",
    "sscan",
    "zrange",
    "acl|getuser",
];

/// A mandatory check that failed. The reason is the text of the field `reason` of the log line
/// `source.misconfigured` and of the state of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeFailure {
    /// The name of the check: `R0` or `R1`.
    pub check: &'static str,
    /// The text of the state: the check, a colon, and the first rule that fails. For example `R1: +@all`.
    pub reason: String,
}

impl ProbeFailure {
    fn new(check: &'static str, what: &str) -> ProbeFailure {
        ProbeFailure { check, reason: format!("{check}: {what}") }
    }
}

/// Why a check gives no pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeError {
    /// The check failed: the state is `misconfigured`.
    Failed(ProbeFailure),
    /// The reply has a form that no server gives: `502 source_bad_response`.
    BadReply(RedisError),
}

fn bad(detail: &'static str) -> ProbeError {
    ProbeError::BadReply(RedisError::decode(detail))
}

/// Shows a text of the server in a reason: printable ASCII only, with a length limit.
fn shown(text: &[u8]) -> String {
    let mut out: String =
        text.iter().take(SHOWN_BYTES).map(|b| if (b'!'..=b'~').contains(b) { char::from(*b) } else { '?' }).collect();
    if text.len() > SHOWN_BYTES {
        out.push_str("...");
    }
    out
}

/// Reads a version `<major>.<minor>.<patch>`: three decimal numbers and nothing else.
fn parse_version(text: &[u8]) -> Option<(u32, u32, u32)> {
    let text = std::str::from_utf8(text).ok()?;
    let mut parts = text.split('.');
    let mut next = || {
        let p = parts.next()?;
        (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u32>().ok())?
    };
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// The check R0 on the reply of `INFO server` (8f.13).
///
/// # Errors
///
/// `Failed` when the mode is not `standalone` or the version is below 6.2.0 or not valid. `BadReply` when the
/// reply is not a bulk string.
pub fn check_r0(reply: &Reply) -> Result<(), ProbeError> {
    let Reply::Bulk(text) = reply else { return Err(bad("The reply of INFO is not a bulk string.")) };
    let mut redis_mode: Option<&[u8]> = None;
    let mut server_mode: Option<&[u8]> = None;
    let mut version: Option<&[u8]> = None;
    for line in text.split(|b| *b == b'\n') {
        let line = match line.split_last() {
            Some((b'\r', head)) => head,
            _ => line,
        };
        let Some(colon) = line.iter().position(|b| *b == b':') else { continue };
        let (name, value) = (&line[..colon], &line[colon + 1..]);
        let slot = match name {
            b"redis_mode" => &mut redis_mode,
            b"server_mode" => &mut server_mode,
            b"redis_version" => &mut version,
            _ => continue,
        };
        // The first line of a name counts.
        slot.get_or_insert(value);
    }
    // The field `server_mode` is for a reply with no `redis_mode` (Valkey).
    match redis_mode.or(server_mode) {
        Some(b"standalone") => {}
        Some(other) => {
            return Err(ProbeError::Failed(ProbeFailure::new(
                "R0",
                &format!("the mode of the server is {}", shown(other)),
            )));
        }
        None => return Err(ProbeError::Failed(ProbeFailure::new("R0", "the mode of the server is missing"))),
    }
    let Some(version) = version else {
        return Err(ProbeError::Failed(ProbeFailure::new("R0", "redis_version is missing")));
    };
    let Some(parsed) = parse_version(version) else {
        return Err(ProbeError::Failed(ProbeFailure::new(
            "R0",
            &format!("redis_version {} is not major.minor.patch", shown(version)),
        )));
    };
    if parsed < MIN_SERVER_VERSION {
        let (a, b, c) = MIN_SERVER_VERSION;
        return Err(ProbeError::Failed(ProbeFailure::new(
            "R0",
            &format!("redis_version {}.{}.{} is below {a}.{b}.{c}", parsed.0, parsed.1, parsed.2),
        )));
    }
    Ok(())
}

/// The reason of R0 for a reply of INFO that the check cannot read, or for an error reply.
const R0_UNREADABLE: &str = "the reply of INFO cannot be read";

/// The reason of R1 for a reply of ACL GETUSER that the check cannot read, or for an error reply.
const R1_UNREADABLE: &str = "the rules of the account cannot be read";

/// What the check R1 reads from the reply of ACL GETUSER, when the account passes: the key patterns of the
/// account, as text. The advice A1 compares them with the key `keys`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRules {
    /// The different patterns of the rules `~<pattern>` and `%R~<pattern>`, or of the items of an array of
    /// patterns, in the order of their first rule. Each one is an item of `keys`, so the list is never longer
    /// than `keys`.
    pub key_patterns: Vec<String>,
}

/// The four values that R1 reads, from the pairs of the reply. The reader drops each other value.
struct UserValues<'a> {
    flags: Option<&'a Reply>,
    commands: Option<&'a Reply>,
    keys: Option<&'a Reply>,
    selectors: Option<&'a Reply>,
}

fn user_values(items: &[Reply]) -> Result<UserValues<'_>, ProbeError> {
    if !items.len().is_multiple_of(2) {
        return Err(bad("The reply of ACL GETUSER has an odd number of items."));
    }
    let mut v = UserValues { flags: None, commands: None, keys: None, selectors: None };
    let (pairs, _) = items.as_chunks::<2>();
    for pair in pairs {
        let Some(name) = pair[0].as_bytes() else {
            return Err(bad("A name of the reply of ACL GETUSER is not a string."));
        };
        let slot = match name {
            b"flags" => &mut v.flags,
            b"commands" => &mut v.commands,
            b"keys" => &mut v.keys,
            b"selectors" => &mut v.selectors,
            // The value of any other name (`passwords`, `channels`, `databases`, `roles`) is not read.
            _ => continue,
        };
        if slot.replace(&pair[1]).is_some() {
            return Err(bad("The reply of ACL GETUSER names a field twice."));
        }
    }
    Ok(v)
}

fn failed(what: &str) -> ProbeError {
    ProbeError::Failed(ProbeFailure::new("R1", what))
}

fn texts<'a>(reply: &'a Reply, detail: &'static str) -> Result<Vec<&'a [u8]>, ProbeError> {
    let items = reply.as_array().ok_or_else(|| bad(detail))?;
    items.iter().map(|i| i.as_bytes().ok_or_else(|| bad(detail))).collect()
}

/// The check R1 on the reply of `ACL GETUSER <user>` (8f.13): the five rules, in order. `keys` is the key `keys`
/// of the block: rule 4 accepts a key pattern of the account only when it is an item of `keys`.
///
/// # Errors
///
/// `Failed` with the first rule that fails. `BadReply` when the reply has a form that no server gives.
pub fn check_r1(reply: &Reply, keys: &[KeyPattern]) -> Result<AccountRules, ProbeError> {
    // Rule 1: the user exists.
    let items = match reply {
        Reply::Null => return Err(failed("the user does not exist")),
        Reply::Array(items) => items,
        _ => return Err(bad("The reply of ACL GETUSER is not an array.")),
    };
    let v = user_values(items)?;
    let (Some(flags), Some(commands), Some(key_rule)) = (v.flags, v.commands, v.keys) else {
        return Err(bad("The reply of ACL GETUSER lacks flags, commands or keys."));
    };
    // Rule 2: the flags.
    let flags = texts(flags, "The flags of ACL GETUSER are not an array of strings.")?;
    if !flags.contains(&b"on".as_slice()) {
        return Err(failed("the user is off"));
    }
    for flag in &flags {
        if matches!(*flag, b"nopass" | b"allkeys" | b"allcommands") {
            return Err(failed(&shown(flag)));
        }
    }
    // Rule 3: the commands.
    let commands = commands_text(commands)?;
    for rule in commands.split(|b| *b == b' ').filter(|r| !r.is_empty()) {
        let allowed = match rule.split_first() {
            Some((b'-', _)) => true,
            Some((b'+', name)) => {
                let name = String::from_utf8_lossy(name).to_ascii_lowercase();
                ALLOWED_RULES.contains(&name.as_str())
            }
            _ => false,
        };
        if !allowed {
            return Err(failed(&shown(rule)));
        }
    }
    // Rule 4: the keys.
    let key_patterns = key_rules(key_rule, keys)?;
    // Rule 5: the selectors.
    match v.selectors {
        None => {}
        Some(Reply::Array(s)) if s.is_empty() => {}
        Some(Reply::Array(_)) => return Err(failed("a selector of the user")),
        Some(_) => return Err(bad("The selectors of ACL GETUSER are not an array.")),
    }
    Ok(AccountRules { key_patterns })
}

fn commands_text(reply: &Reply) -> Result<&[u8], ProbeError> {
    reply.as_bytes().ok_or_else(|| bad("The commands of ACL GETUSER are not a string."))
}

/// The key patterns of the account that rule 4 found, each one time. The set of the texts of `keys` makes each
/// look-up cost the length of the pattern, so a long reply costs its length and no more.
struct KeyRuleSet<'k> {
    block: HashSet<&'k [u8]>,
    seen: HashSet<&'k [u8]>,
    patterns: Vec<String>,
}

impl<'k> KeyRuleSet<'k> {
    fn new(keys: &'k [KeyPattern]) -> KeyRuleSet<'k> {
        KeyRuleSet {
            block: keys.iter().map(|k| k.as_str().as_bytes()).collect(),
            seen: HashSet::new(),
            patterns: Vec::new(),
        }
    }

    /// Keeps the pattern of one rule when it is an item of `keys`. Else the rule fails R1.
    fn accept(&mut self, pattern: Option<&[u8]>, rule: &[u8]) -> Result<(), ProbeError> {
        let Some(item) = pattern.and_then(|p| self.block.get(p).copied()) else {
            // `~*`, `~**`, `~?*`, a pattern outside `keys`, `allkeys`, `%W~...`, `%RW~...` and each other form.
            return Err(failed(&shown(rule)));
        };
        if self.seen.insert(item) {
            self.patterns.push(String::from_utf8_lossy(item).into_owned());
        }
        Ok(())
    }
}

/// Reads the rule of the keys: a text of rules, or an array of patterns (KeyDB). Each pattern MUST be an item of
/// `keys`, with the same text (8f.13, rule 4). The first rule that fails stops the read.
fn key_rules(rule: &Reply, keys: &[KeyPattern]) -> Result<Vec<String>, ProbeError> {
    let mut set = KeyRuleSet::new(keys);
    match rule {
        Reply::Array(items) => {
            for item in items {
                let pattern =
                    item.as_bytes().ok_or_else(|| bad("The keys of ACL GETUSER are not an array of strings."))?;
                set.accept(Some(pattern), pattern)?;
            }
        }
        other => {
            let text = other.as_bytes().ok_or_else(|| bad("The keys of ACL GETUSER are not a string."))?;
            for rule in text.split(|b| *b == b' ').filter(|r| !r.is_empty()) {
                set.accept(rule.strip_prefix(b"~").or_else(|| rule.strip_prefix(b"%R~")), rule)?;
            }
        }
    }
    Ok(set.patterns)
}

/// The advice A1 (8f.13): a pattern of the key `keys` that the account does not list with the same text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advice {
    /// The name of the check: `A1`.
    pub check: &'static str,
    /// The patterns of the key `keys` that the account does not list, in the order of the key.
    pub names: Vec<String>,
}

/// The advice A1: compares the text of each pattern of `keys` with the key rules of the account. It compares
/// texts and not sets of keys.
pub fn advice_a1(keys: &[KeyPattern], account: &AccountRules) -> Option<Advice> {
    let listed: HashSet<&str> = account.key_patterns.iter().map(String::as_str).collect();
    let names: Vec<String> =
        keys.iter().filter(|k| !listed.contains(k.as_str())).map(|k| k.as_str().to_owned()).collect();
    (!names.is_empty()).then_some(Advice { check: "A1", names })
}

/// The result of a probe that reached the server and read its replies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeReport {
    /// The mandatory check that failed: the state is `misconfigured`. `None` when each check passed.
    pub failure: Option<ProbeFailure>,
    /// The advice that failed. It never changes the state. It is empty after a failure.
    pub advice: Vec<Advice>,
}

impl ProbeReport {
    fn failed(failure: ProbeFailure) -> ProbeReport {
        ProbeReport { failure: Some(failure), advice: Vec::new() }
    }
}

/// The result of one command of the probe.
enum Step {
    /// A reply that the check reads.
    Reply(Reply),
    /// The check fails before it reads a rule.
    Failed(ProbeFailure),
}

/// Sorts the result of one command of the probe (8f.13). The check fails closed: `NOPERM`, an error reply with
/// no prefix or with a prefix of `query_error`, and a reply that Hune cannot read fail it. A fault of the link
/// and the prefixes `LOADING`, `BUSY`, `MASTERDOWN` and `TRYAGAIN` give an error, so the state becomes `down`
/// and not `up`. A prefix of `source_misconfigured` (8f.9) gives an error too: the state becomes
/// `misconfigured`, with the reason of 8f.9.
fn step(
    result: Result<Vec<Reply>, RedisError>,
    check: &'static str,
    noperm: &str,
    unreadable: &str,
) -> Result<Step, RedisError> {
    let fail = |what: &str| Ok(Step::Failed(ProbeFailure::new(check, what)));
    let mut replies = match result {
        Ok(r) => r,
        Err(e) if matches!(e.class, RedisErrorClass::Decode | RedisErrorClass::Limit) => return fail(unreadable),
        Err(e) => return Err(e),
    };
    let reply = match (replies.pop(), replies.is_empty()) {
        (Some(r), true) => r,
        _ => return fail(unreadable),
    };
    match reply {
        Reply::Error(Some(p)) if p == ACCESS_DENIED_PREFIX => fail(noperm),
        Reply::Error(prefix) => {
            let e = RedisError::from_reply_prefix(prefix);
            match map_error(&e, &ReplyCaps::control()) {
                Outcome::Unavailable | Outcome::Misconfigured { .. } => Err(e),
                _ => fail(unreadable),
            }
        }
        other => Ok(Step::Reply(other)),
    }
}

/// Runs the probe of 8f.13 on one connection of the client: `INFO server`, and then, with
/// `account_check = "acl"`, `ACL GETUSER <user>` for the configured user only. The connection goes back to the
/// pool after a good run. The probe takes no permit of the admission: the caller does not count it.
///
/// An error of the client (the login, the certificate, the link) is the `Err`: the caller maps it with
/// `map_error`. So is an error reply with the prefix `LOADING`, `BUSY`, `MASTERDOWN` or `TRYAGAIN`, or with a
/// prefix of `source_misconfigured`. Each other error reply, and a reply that Hune cannot read, is a failure of
/// the check (see [`step`]).
///
/// # Errors
///
/// A [`RedisError`] of the client, or of one of the four prefixes above.
pub async fn run_probe<C: RedisClient>(
    client: &C,
    user: &str,
    account_check: RedisAccountCheck,
    keys: &[KeyPattern],
) -> Result<ProbeReport, RedisError> {
    let mut conn = client.acquire_probe().await?;
    let report = probe_on(client, &mut conn, user, account_check, keys).await;
    if report.is_ok() {
        client.release(conn);
    }
    report
}

async fn probe_on<C: RedisClient>(
    client: &C,
    conn: &mut C::Conn,
    user: &str,
    account_check: RedisAccountCheck,
    keys: &[KeyPattern],
) -> Result<ProbeReport, RedisError> {
    let result = client.run(conn, &[RedisCommand::Info { section: InfoSection::Server }], ReplyCaps::control()).await;
    let info = match step(result, "R0", "the account cannot run INFO", R0_UNREADABLE)? {
        Step::Reply(r) => r,
        Step::Failed(f) => return Ok(ProbeReport::failed(f)),
    };
    match check_r0(&info) {
        Ok(()) => {}
        Err(ProbeError::Failed(f)) => return Ok(ProbeReport::failed(f)),
        Err(ProbeError::BadReply(_)) => return Ok(ProbeReport::failed(ProbeFailure::new("R0", R0_UNREADABLE))),
    }
    drop(info);
    if account_check == RedisAccountCheck::None {
        return Ok(ProbeReport { failure: None, advice: Vec::new() });
    }
    let result = client.run(conn, &[RedisCommand::AclGetUser { user: user.to_owned() }], ReplyCaps::control()).await;
    let reply = match step(result, "R1", "the account cannot run ACL GETUSER", R1_UNREADABLE)? {
        Step::Reply(r) => r,
        Step::Failed(f) => return Ok(ProbeReport::failed(f)),
    };
    let account = match check_r1(&reply, keys) {
        Ok(a) => a,
        Err(ProbeError::Failed(f)) => return Ok(ProbeReport::failed(f)),
        Err(ProbeError::BadReply(_)) => return Ok(ProbeReport::failed(ProbeFailure::new("R1", R1_UNREADABLE))),
    };
    // The reply holds the hashes of the passwords: drop it now.
    drop(reply);
    Ok(ProbeReport { failure: None, advice: advice_a1(keys, &account).into_iter().collect() })
}

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod tests;
