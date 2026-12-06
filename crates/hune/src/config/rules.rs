// SPDX-License-Identifier: MIT OR Apache-2.0
//! The contradiction checks C2, C5 to C12, C14 to C18, C20, C21, C23, C24, C27 to C29, C30 to C41, C43 to C45, C47
//! to C49, C60 to C66, C70 to C72, C74, C80 to C84, C90 to C95 and C99 to C104 (stage 3 of 13.19) and the warnings W1
//! to W16, W18, W19 and W30 to W37 (13.15, 29.9).
//!
//! The engine finds C1, C3, C4, C6, C13, C19, C25, C42, C46, C66, C73, C83, C97 and C98 as mode errors in stage 1.

use std::net::{IpAddr, SocketAddr};

use hclconf::{Checked, ConfigError, Value};
use hune_core::limits::{MAX_REPEAT_PER_DASHBOARD, MAX_REPEAT_PER_PANEL, MAX_REPEAT_PER_SECTION};

use super::Warning;
use super::client_key::{KeyMismatch, check_client_key, key_matches_certificate};
use super::keys::SCHEMA;
use super::stage2::{Stage2, parse_host_port};
use super::url::{HttpUrl, is_loopback_host};

fn text<'a>(c: &'a Checked, path: &str) -> Option<&'a str> {
    match &c.get(path)?.value {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

fn boolean(c: &Checked, path: &str) -> Option<bool> {
    match c.get(path)?.value {
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

fn int_in(c: &Checked, label: &str, path: &str) -> Option<u64> {
    match c.get_in(label, path)?.value {
        Value::Int(n) => Some(n),
        _ => None,
    }
}

fn text_in<'a>(c: &'a Checked, label: &str, path: &str) -> Option<&'a str> {
    match &c.get_in(label, path)?.value {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

fn boolean_in(c: &Checked, label: &str, path: &str) -> Option<bool> {
    match c.get_in(label, path)?.value {
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

/// A `channel` block of the type `portal` or `webhook` (28.2 rules 2 and 11): its label, the name of its URL key, the
/// URL that stage 2 parsed and the value of `plain_http`. A block of another type gives `None`.
struct PlainChannel<'a> {
    label: &'a str,
    url_key: &'static str,
    url: Option<&'a HttpUrl>,
    plain_http: Option<bool>,
}

fn plain_channel<'a>(c: &'a Checked, stage: &'a Stage2, label: &'a str) -> Option<PlainChannel<'a>> {
    let url_key = match text_in(c, label, "channel.type")? {
        "portal" => "base_url",
        "webhook" => "url",
        _ => return None,
    };
    let display = format!("channel {}.{url_key}", quote(label));
    Some(PlainChannel {
        label,
        url_key,
        url: stage.urls.get(&display).map(|(u, _)| u),
        plain_http: boolean_in(c, label, "channel.plain_http"),
    })
}

/// True for a channel with TLS (28.2 rule 2): a channel of the type `telegram`, `discord` or `email`, or of the type
/// `portal` or `webhook` with `plain_http = false`.
fn channel_has_tls(c: &Checked, stage: &Stage2, label: &str) -> bool {
    plain_channel(c, stage, label).is_none_or(|p| p.plain_http != Some(true))
}

/// The form of a host that C20 compares. The check never resolves a name (13.13: no network), so it
/// folds only the spellings that name one server for sure: a letter case, one trailing dot, the brackets of
/// an IPv6 address, an IPv4 address in the IPv6 form (`::ffff:127.0.0.1`), and the loopback names. Each
/// loopback address (`127.0.0.0/8`, `::1`) and the name `localhost` give the same key.
fn host_key(host: &str) -> String {
    let lower = host.to_ascii_lowercase();
    let bare = lower.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(&lower);
    let bare = bare.strip_suffix('.').unwrap_or(bare);
    if bare == "localhost" {
        return "loopback".to_owned();
    }
    match bare.parse::<IpAddr>() {
        Ok(ip) => {
            let ip = ip.to_canonical();
            if ip.is_loopback() { "loopback".to_owned() } else { ip.to_string() }
        }
        Err(_) => bare.to_owned(),
    }
}

/// True when two hosts name the same server: equal names without case and without a trailing dot, equal
/// IP addresses, or two loopback spellings (see [`host_key`]).
fn same_host(a: &str, b: &str) -> bool {
    host_key(a) == host_key(b)
}

fn quote(text: &str) -> String {
    hclconf::value::json_string(text)
}

fn contradiction(keys: &str, message: String) -> ConfigError {
    ConfigError::new(keys, message, None)
}

/// True when two hosts overlap: they are equal, or one is a wildcard of the same family.
fn hosts_overlap(a: &SocketAddr, b: &SocketAddr) -> bool {
    if a.is_ipv4() != b.is_ipv4() {
        return false;
    }
    a.ip() == b.ip() || a.ip().is_unspecified() || b.ip().is_unspecified()
}

/// Run the contradiction checks. They run only when stages 1 and 2 have no error.
pub fn contradictions(c: &Checked, stage: &Stage2) -> Vec<ConfigError> {
    let mut errors = Vec::new();
    source_structure(c, stage, &mut errors);

    // C5: access.pdp.plain_http and the scheme of access.pdp.url.
    if let (Some(plain), Some((url, _))) = (boolean(c, "access.pdp.plain_http"), stage.urls.get("access.pdp.url")) {
        let scheme = if url.https { "https" } else { "http" };
        if !plain && !url.https {
            errors.push(contradiction(
                "access.pdp.plain_http, access.pdp.url",
                format!(
                    "`access.pdp.plain_http` (false) needs the scheme https, but `access.pdp.url` has the scheme {}",
                    quote(scheme)
                ),
            ));
        } else if plain && url.https {
            errors.push(contradiction(
                "access.pdp.plain_http, access.pdp.url",
                format!(
                    "`access.pdp.plain_http` (true) needs the scheme http, but `access.pdp.url` has the scheme {}",
                    quote(scheme)
                ),
            ));
        }
    }

    // C7: the url of a clickhouse block and its block tls.
    for label in c.labels("clickhouse") {
        let url_key = format!("clickhouse {}.url", quote(label));
        let tls_key = format!("clickhouse {}.tls", quote(label));
        let Some((url, _)) = stage.urls.get(&url_key) else { continue };
        let has_tls = c.block_in(label, "clickhouse.tls").is_some();
        let keys = format!("{url_key}, {tls_key}");
        if url.https && !has_tls {
            errors.push(contradiction(&keys, format!("`{url_key}` ({}) needs the block tls", quote(&url.text))));
        } else if !url.https && has_tls {
            errors.push(contradiction(
                &keys,
                format!("`{url_key}` ({}) has the scheme http and forbids the block tls", quote(&url.text)),
            ));
        }
    }

    // C47 and C48: the login of a clickhouse block with a client certificate.
    for label in c.labels("clickhouse") {
        client_certificate_rules(c, stage, label, &mut errors);
    }

    // C8: telemetry.otlp_endpoint and telemetry.ca_file.
    if let Some((url, _)) = stage.urls.get("telemetry.otlp_endpoint") {
        let ca = c.get("telemetry.ca_file");
        if url.https && ca.is_none() {
            errors.push(contradiction(
                "telemetry.otlp_endpoint, telemetry.ca_file",
                format!(
                    "`telemetry.otlp_endpoint` ({}) has the scheme https and needs `telemetry.ca_file`",
                    quote(&url.text)
                ),
            ));
        } else if let (false, Some(ca)) = (url.https, ca) {
            errors.push(contradiction(
                "telemetry.otlp_endpoint, telemetry.ca_file",
                format!(
                    "`telemetry.otlp_endpoint` ({}) has the scheme http and forbids `telemetry.ca_file` ({})",
                    quote(&url.text),
                    ca.value.print()
                ),
            ));
        }
    }

    // C9: server.listen and server.ops_listen.
    if let (Some(listen), Some(ops)) = (text(c, "server.listen"), text(c, "server.ops_listen"))
        && let (Ok(a), Ok(b)) = (listen.parse::<SocketAddr>(), ops.parse::<SocketAddr>())
        && a.port() == b.port()
        && hosts_overlap(&a, &b)
    {
        errors.push(contradiction(
            "server.listen, server.ops_listen",
            format!(
                "`server.listen` ({}) and `server.ops_listen` ({}) use the same port on overlapping hosts",
                quote(listen),
                quote(ops)
            ),
        ));
    }

    // C2, C10 and C30 to C36: the stores.
    store_rules(c, &mut errors);
    // C38: the owner block of the PostgreSQL store.
    postgres_owner_rules(c, "storage.postgres", &mut errors);

    // C28 and C29: the repeat limits of the dashboard. A key that is absent has its default (13.7).
    let repeat = |key: &str, default: usize| match c.get(key).map(|k| &k.value) {
        Some(Value::Int(n)) => *n,
        _ => default as u64,
    };
    let per_dashboard = repeat("server.repeat_max_per_dashboard", MAX_REPEAT_PER_DASHBOARD);
    // C28 compares the key per panel, and C29 the key per section.
    for (key, default) in [
        ("server.repeat_max_per_panel", MAX_REPEAT_PER_PANEL),
        ("server.repeat_max_per_section", MAX_REPEAT_PER_SECTION),
    ] {
        let per = repeat(key, default);
        if per > per_dashboard {
            errors.push(contradiction(
                &format!("{key}, server.repeat_max_per_dashboard"),
                format!(
                    "`{key}` ({per}) is more than `server.repeat_max_per_dashboard` ({per_dashboard}): a repeat of one panel or one section cannot have more copies than the dashboard"
                ),
            ));
        }
    }

    // C11 and C12: the limits of each source.
    let memory = match c.get("server.max_result_memory_bytes").map(|k| &k.value) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    for label in c.labels("clickhouse") {
        let name = |key: &str| format!("clickhouse {}.{key}", quote(label));
        if let (Some(memory), Some(bytes)) = (memory, int_in(c, label, "clickhouse.max_result_bytes"))
            && memory < bytes.saturating_mul(2)
        {
            errors.push(contradiction(
                &format!("server.max_result_memory_bytes, {}", name("max_result_bytes")),
                format!(
                    "`server.max_result_memory_bytes` ({memory}) is less than 2 x `{}` ({bytes})",
                    name("max_result_bytes")
                ),
            ));
        }
        if let (Some(per), Some(all)) =
            (int_in(c, label, "clickhouse.max_concurrent_per_subject"), int_in(c, label, "clickhouse.max_concurrent"))
            && per > all
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_concurrent_per_subject"), name("max_concurrent")),
                format!(
                    "`{}` ({per}) is more than `{}` ({all})",
                    name("max_concurrent_per_subject"),
                    name("max_concurrent")
                ),
            ));
        }
    }
    postgres_limits(c, memory, &mut errors);
    mongodb_limits(c, stage, memory, &mut errors);
    kafka_limits(c, memory, &mut errors);
    prometheus_limits(c, memory, &mut errors);
    mysql_limits(c, memory, &mut errors);
    redis_limits(c, memory, &mut errors);
    alerting_rules(c, stage, &mut errors);
    errors
}

/// A rule of two keys of the block `alerting` (C91 to C94): the first key, the second key, the relation of the message,
/// the end of the message, and the comparison that the two values must not pass.
type PairRule = (&'static str, &'static str, &'static str, &'static str, fn(u64, u64) -> bool);

/// C90 to C95 and C99 to C104: the block `alerting`, its block `postgres` and the `channel` blocks (29.8). Each check
/// except C102 uses the values of the file only. With `alerting.enabled = false` the engine already refused each other
/// key, the block `alerting.postgres` and each `channel` block (C97).
fn alerting_rules(c: &Checked, stage: &Stage2, errors: &mut Vec<ConfigError>) {
    if boolean(c, "alerting.enabled") != Some(true) {
        return;
    }
    alerting_store(c, errors);
    let duration = |path: &str| match c.get(path).map(|k| &k.value) {
        Some(Value::DurationMs(ms)) => Some(*ms),
        _ => None,
    };
    let integer = |path: &str| match c.get(path).map(|k| &k.value) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    let shown = |path: &str| c.get(path).map(|k| k.value.print()).unwrap_or_default();
    // C91 to C94: two durations of the block. C95 compares two integers.
    let pairs: [PairRule; 4] = [
        (
            "alerting.min_interval",
            "alerting.max_evaluation_time",
            "is less than",
            "a run must end before the next run of the fastest alert",
            |a, b| a < b,
        ),
        (
            "alerting.group_window",
            "alerting.repeat_interval",
            "is not less than",
            "a repeat message must come after the window of its row",
            |a, b| a >= b,
        ),
        (
            "alerting.transition_retention",
            "alerting.incident_retention",
            "is more than",
            "a transition has no meaning without its incident",
            |a, b| a > b,
        ),
        (
            "alerting.quick_silence",
            "alerting.max_silence",
            "is more than",
            "the Silence button of a card would make a silence that the route refuses",
            |a, b| a > b,
        ),
    ];
    for (first, second, relation, reason, contradicts) in pairs {
        if let (Some(a), Some(b)) = (duration(first), duration(second))
            && contradicts(a, b)
        {
            errors.push(contradiction(
                &format!("{first}, {second}"),
                format!("`{first}` ({}) {relation} `{second}` ({}): {reason}", shown(first), shown(second)),
            ));
        }
    }
    if let (Some(series), Some(cells)) = (integer("alerting.max_series"), integer("alerting.max_cells"))
        && series > cells
    {
        errors.push(contradiction(
            "alerting.max_series, alerting.max_cells",
            format!(
                "`alerting.max_series` ({series}) is more than `alerting.max_cells` ({cells}): a series holds one cell at least"
            ),
        ));
    }
    // C99: a channel of the type `portal` has exactly one of `group` and `user`.
    for block in c.blocks().iter().filter(|b| b.path == "channel") {
        let Some(label) = block.label.as_deref() else { continue };
        if text_in(c, label, "channel.type") != Some("portal") {
            continue;
        }
        let name = |key: &str| format!("channel {}.{key}", quote(label));
        match (c.get_in(label, "channel.group"), c.get_in(label, "channel.user")) {
            (Some(group), Some(user)) => errors.push(contradiction(
                &format!("{}, {}", name("group"), name("user")),
                format!(
                    "`{}` ({}) and `{}` ({}): give exactly one of group and user",
                    name("group"),
                    group.value.print(),
                    name("user"),
                    user.value.print()
                ),
            )),
            (None, None) => errors.push(ConfigError::at(
                block.display.clone(),
                "missing attribute; give exactly one of `group` and `user`",
                block.line,
            )),
            _ => {}
        }
    }
    // C105: a channel of the type `discord` has the key `webhook_url`, or the bot form: `base_url` and `bot_token`, and
    // `channel_id` when the file fixes the channel.
    for block in c.blocks().iter().filter(|b| b.path == "channel") {
        let Some(label) = block.label.as_deref() else { continue };
        if text_in(c, label, "channel.type") != Some("discord") {
            continue;
        }
        let name = |key: &str| format!("channel {}.{key}", quote(label));
        let has = |key: &str| c.get_in(label, &format!("channel.{key}")).is_some();
        let given: Vec<&str> = ["base_url", "bot_token", "channel_id"].into_iter().filter(|key| has(key)).collect();
        if has("webhook_url") {
            if !given.is_empty() {
                let mut keys = vec![name("webhook_url")];
                keys.extend(given.iter().map(|key| name(key)));
                errors.push(contradiction(
                    &keys.join(", "),
                    format!(
                        "`{}` and the bot keys {}: give `webhook_url`, or the bot keys `base_url` and `bot_token`, not both",
                        name("webhook_url"),
                        given.iter().map(|key| format!("`{}`", name(key))).collect::<Vec<_>>().join(", ")
                    ),
                ));
            }
        } else if given.is_empty() {
            errors.push(ConfigError::at(
                block.display.clone(),
                "missing attribute; give `webhook_url`, or `base_url` and `bot_token`",
                block.line,
            ));
        } else {
            let missing: Vec<String> =
                ["base_url", "bot_token"].into_iter().filter(|key| !has(key)).map(|key| format!("`{key}`")).collect();
            if !missing.is_empty() {
                errors.push(ConfigError::at(
                    block.display.clone(),
                    format!(
                        "missing attribute {}; the bot form of the type discord needs `base_url` and `bot_token`",
                        missing.join(", ")
                    ),
                    block.line,
                ));
            }
        }
    }
    // C100: the CA file of the channels exists when the file has a channel with TLS (28.2 rule 2), and only then.
    let labels = c.labels("channel");
    let with_tls = labels.iter().filter(|label| channel_has_tls(c, stage, label)).count();
    match c.get("alerting.ca_file") {
        None if with_tls > 0 => {
            let line = c.blocks().iter().find(|b| b.path == "alerting").map(|b| b.line);
            let noun = if with_tls == 1 { "block" } else { "blocks" };
            errors.push(ConfigError::new(
                "alerting.ca_file",
                format!(
                    "missing attribute; expected an absolute path of a PEM file, because the file has {with_tls} {noun} `channel` with TLS"
                ),
                line,
            ));
        }
        Some(key) if labels.is_empty() => errors.push(ConfigError::at(
            "alerting.ca_file",
            "not permitted: the file has no block `channel`, so no link needs it",
            key.line,
        )),
        Some(key) if with_tls == 0 => errors.push(ConfigError::at(
            "alerting.ca_file",
            "not permitted: each block `channel` has `plain_http = true`, so no link needs it",
            key.line,
        )),
        _ => {}
    }
    // C101: a file names one Hune database (26.1a). The block `alerting.postgres` exists when the file has no block
    // `storage.postgres`, and only then.
    let state_block = c.blocks().iter().find(|b| b.label.is_none() && b.path == "alerting.postgres");
    match (c.has_block("storage.postgres"), state_block) {
        (false, None) => {
            let line = c.blocks().iter().find(|b| b.path == "alerting").map(|b| b.line);
            errors.push(ConfigError::new(
                "alerting.postgres",
                "missing block; expected the state database of the alerts, because the file has no block `storage.postgres`",
                line,
            ));
        }
        (true, Some(block)) => errors.push(ConfigError::at(
            "alerting.postgres",
            "not permitted: the state of the alerts is in the database of `storage.postgres`; a file names one Hune database",
            block.line,
        )),
        _ => {}
    }
    // C103: the owner block of the state database, as C38.
    postgres_owner_rules(c, "alerting.postgres", errors);
    // C104: `plain_http` of a `portal` or `webhook` channel and the scheme of its URL, as C5.
    for label in &labels {
        let Some(PlainChannel { label, url_key, url: Some(url), plain_http: Some(plain) }) =
            plain_channel(c, stage, label)
        else {
            continue;
        };
        let plain_key = format!("channel {}.plain_http", quote(label));
        let url_name = format!("channel {}.{url_key}", quote(label));
        let scheme = if url.https { "https" } else { "http" };
        let needs = match (plain, url.https) {
            (false, false) => "https",
            (true, true) => "http",
            _ => continue,
        };
        errors.push(contradiction(
            &format!("{plain_key}, {url_name}"),
            format!(
                "`{plain_key}` ({plain}) needs the scheme {needs}, but `{url_name}` has the scheme {}",
                quote(scheme)
            ),
        ));
    }
}

/// C90: `alerting.enabled = true` refuses a volume as the primary store, because a volume never writes an alert
/// (22.11). The PostgreSQL primary store and `storage.read_only = true` are valid. The check runs after C10 found
/// exactly one primary store, or `storage.read_only = true` and no primary store.
fn alerting_store(c: &Checked, errors: &mut Vec<ConfigError>) {
    let stores = store_views(c);
    let primaries: Vec<&StoreView<'_>> = stores.iter().filter(|s| s.primary).collect();
    let read_only = matches!(c.get("storage.read_only").map(|k| &k.value), Some(Value::Bool(true)));
    if let ([volume], false) = (primaries.as_slice(), read_only)
        && volume.path.is_some()
    {
        errors.push(contradiction(
            &format!("alerting.enabled, {}.primary", volume.shown),
            format!(
                "`alerting.enabled` (true) needs the PostgreSQL store as the primary store, or `storage.read_only = true`, but the primary store is `{}`; a volume never writes an alert",
                volume.shown
            ),
        ));
    }
}

/// C47 and C48 for one `clickhouse` block with `auth = "client_certificate"`. C48 needs the value of the key and the
/// bytes of the certificate file: a read mode that does not read them skips it (13.14).
fn client_certificate_rules(c: &Checked, stage: &Stage2, label: &str, errors: &mut Vec<ConfigError>) {
    if text_in(c, label, "clickhouse.auth") != Some("client_certificate") {
        return;
    }
    let name = |key: &str| format!("clickhouse {}.{key}", quote(label));
    // C47: the certificate goes in the TLS handshake, so the URL has the scheme `https`.
    if let Some((url, _)) = stage.urls.get(&name("url"))
        && !url.https
    {
        errors.push(contradiction(
            &format!("{}, {}", name("auth"), name("url")),
            format!(
                "`{}` (\"client_certificate\") sends the certificate in the TLS handshake, and `{}` has the scheme \"http\"; give an https URL",
                name("auth"),
                name("url")
            ),
        ));
    }
    // C48: the key is the key of the first certificate. Stage 2 reports a key or a file that is not valid.
    let (Some(cert), Some(key)) =
        (c.get_in(label, "clickhouse.client_cert_file"), c.get_in(label, "clickhouse.client_key"))
    else {
        return;
    };
    let (Some(pem), Value::Str(text)) = (stage.ca.get(&cert.display), &key.value) else { return };
    let Ok(signing_key) = check_client_key(text) else { return };
    if let Err(why) = key_matches_certificate(pem, signing_key) {
        let mut message = format!(
            "the key of `{}` (value hidden) is not the key of the first certificate of `{}` ({})",
            name("client_key"),
            name("client_cert_file"),
            cert.value.print()
        );
        if let KeyMismatch::NoCompare(reason) = why {
            message.push_str(&format!(": {reason}"));
        }
        errors.push(contradiction(&format!("{}, {}", name("client_key"), name("client_cert_file")), message));
    }
}

/// The kinds of source block, in the order of the key table (C14, C15).
const SOURCE_KINDS: [&str; 7] = ["clickhouse", "postgres", "mongodb", "kafka", "prometheus", "mysql", "redis"];

/// C14, C15, C16, C27, C39, C43, C44, C45, C60 to C63, C70, C74 and C80: the count of source blocks, the shared label
/// space, the block `tls` of a `postgres` block and the rules of a `mongodb`, `kafka`, `prometheus`, `mysql` and `redis`
/// block.
fn source_structure(c: &Checked, stage: &Stage2, errors: &mut Vec<ConfigError>) {
    // C14: 1 to 64 source blocks of the seven kinds.
    let total: usize = SOURCE_KINDS.iter().map(|kind| c.labels(kind).len()).sum();
    if !(1..=64).contains(&total) {
        errors.push(contradiction(
            "clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis",
            format!(
                "expected 1 to 64 blocks `clickhouse \"<label>\"`, `postgres \"<label>\"`, `mongodb \"<label>\"`, `kafka \"<label>\"`, `prometheus \"<label>\"`, `mysql \"<label>\"` or `redis \"<label>\"` in all, found {total}"
            ),
        ));
    }
    // C15: a label is unique across the seven kinds. The first block in the file owns the label.
    let mut blocks: Vec<_> =
        c.blocks().iter().filter(|b| SOURCE_KINDS.contains(&b.path) && b.label.is_some()).collect();
    blocks.sort_by_key(|b| b.line);
    for (i, block) in blocks.iter().enumerate() {
        if let Some(first) = blocks[..i].iter().find(|f| f.label == block.label) {
            errors.push(ConfigError::at(
                block.display.clone(),
                format!(
                    "duplicate label; the first block with this label is `{}` at line {}",
                    first.display, first.line
                ),
                block.line,
            ));
        }
    }
    // C16: the block tls exists only with `verify-full`.
    for block in c.blocks().iter().filter(|b| b.path == "postgres") {
        let Some(label) = block.label.as_deref() else { continue };
        let Some(mode) = text_in(c, label, "postgres.sslmode") else { continue };
        let mode_key = format!("postgres {}.sslmode", quote(label));
        let tls_key = format!("postgres {}.tls", quote(label));
        match (mode, c.block_in(label, "postgres.tls")) {
            ("verify-full", None) => errors.push(ConfigError::at(
                tls_key,
                format!("missing block; expected when `{mode_key}` is \"verify-full\""),
                block.line,
            )),
            ("disable", Some(tls)) => errors.push(ConfigError::at(
                tls_key,
                format!(
                    "not permitted when `{mode_key}` is \"disable\"; the key is only for `{mode_key}` = \"verify-full\""
                ),
                tls.line,
            )),
            _ => {}
        }
    }
    mongodb_structure(c, errors);
    kafka_structure(c, errors);
    prometheus_structure(c, stage, errors);
    mysql_structure(c, errors);
    redis_structure(c, errors);
}

/// C27 for each `mongodb` block, in file order. The URI is the only key of the connection, so the block has no
/// keys of a mode (8b.4).
fn mongodb_structure(c: &Checked, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "mongodb") {
        let Some(label) = block.label.as_deref() else { continue };
        // C27: `databases` holds none of `admin`, `local` and `config`.
        if let Some(key) = c.get_in(label, "mongodb.databases")
            && let Value::List(items) = &key.value
        {
            for item in items {
                if let Value::Str(db) = item
                    && matches!(db.as_str(), "admin" | "local" | "config")
                {
                    errors.push(ConfigError::at(
                        key.display.clone(),
                        format!("expected a name that is not \"admin\", \"local\" or \"config\", found {}", quote(db)),
                        key.line,
                    ));
                }
            }
        }
    }
}

/// C23, C24 and C49: the limits of each `mongodb` block. C49 reads the URI that stage 2 checked: a read mode that did
/// not read the URI skips it.
fn mongodb_limits(c: &Checked, stage: &Stage2, memory: Option<u64>, errors: &mut Vec<ConfigError>) {
    for label in c.labels("mongodb") {
        let name = |key: &str| format!("mongodb {}.{key}", quote(label));
        // C49: the timeouts of the URI have the value of `connect_timeout` (8b.4).
        if let (Some(checked), Some(Value::DurationMs(ms))) =
            (stage.mongo_uris.get(&name("uri")), c.get_in(label, "mongodb.connect_timeout").map(|k| &k.value))
        {
            let options = [
                ("connectTimeoutMS", checked.uri.connect_timeout),
                ("serverSelectionTimeoutMS", checked.uri.server_selection_timeout),
            ];
            for (option, value) in options {
                if let Some(value) = value
                    && value.as_millis() != u128::from(*ms)
                {
                    errors.push(contradiction(
                        &format!("{}, {}", name("uri"), name("connect_timeout")),
                        format!(
                            "the option `{option}` of `{}` ({}) differs from `{}` ({}); give the same time or remove the option",
                            name("uri"),
                            value.as_millis(),
                            name("connect_timeout"),
                            quote(&hclconf::value::format_duration(*ms))
                        ),
                    ));
                }
            }
        }
        if let (Some(memory), Some(bytes)) = (memory, int_in(c, label, "mongodb.max_result_bytes"))
            && memory < bytes.saturating_mul(2)
        {
            errors.push(contradiction(
                &format!("server.max_result_memory_bytes, {}", name("max_result_bytes")),
                format!(
                    "`server.max_result_memory_bytes` ({memory}) is less than 2 x `{}` ({bytes})",
                    name("max_result_bytes")
                ),
            ));
        }
        if let (Some(per), Some(all)) =
            (int_in(c, label, "mongodb.max_concurrent_per_subject"), int_in(c, label, "mongodb.max_concurrent"))
            && per > all
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_concurrent_per_subject"), name("max_concurrent")),
                format!(
                    "`{}` ({per}) is more than `{}` ({all})",
                    name("max_concurrent_per_subject"),
                    name("max_concurrent")
                ),
            ));
        }
    }
}

/// The values of `sasl_mechanism` that need a user and a password (C43), as the text of a mode error.
const KAFKA_SASL_LOGIN: &str = "\"plain\", \"scram-sha-256\" or \"scram-sha-512\"";

/// C39, C43, C44 and C45 for each `kafka` block, in file order.
fn kafka_structure(c: &Checked, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "kafka") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("kafka {}.{key}", quote(label));
        // C39: the block tls exists only with `verify-full`.
        if let Some(mode) = text_in(c, label, "kafka.tls_mode") {
            let mode_key = name("tls_mode");
            let tls_key = name("tls");
            match (mode, c.block_in(label, "kafka.tls")) {
                ("verify-full", None) => errors.push(ConfigError::at(
                    tls_key,
                    format!("missing block; expected when `{mode_key}` is \"verify-full\""),
                    block.line,
                )),
                ("disable", Some(tls)) => errors.push(ConfigError::at(
                    tls_key,
                    format!(
                        "not permitted when `{mode_key}` is \"disable\"; the key is only for `{mode_key}` = \"verify-full\""
                    ),
                    tls.line,
                )),
                _ => {}
            }
        }
        let Some(mechanism) = text_in(c, label, "kafka.sasl_mechanism") else { continue };
        let mechanism_key = name("sasl_mechanism");
        // C43: `user` and `password` exist exactly when the mechanism is not `none`.
        for path in ["kafka.user", "kafka.password"] {
            let attr = path.strip_prefix("kafka.").unwrap_or(path);
            let present = c.get_in(label, path);
            match (mechanism, present) {
                ("none", Some(key)) => errors.push(ConfigError::at(
                    key.display.clone(),
                    format!(
                        "not permitted when `{mechanism_key}` is \"none\"; the key is only for `{mechanism_key}` = {KAFKA_SASL_LOGIN}"
                    ),
                    key.line,
                )),
                ("none", None) => {}
                (_, Some(_)) => {}
                (_, None) => {
                    let message = match path {
                        "kafka.password" => format!("missing secret; give `{attr}_env` or `{attr}_file`"),
                        _ => {
                            let expected = SCHEMA.key(path).map(|k| k.kind.expected()).unwrap_or_default();
                            format!("missing attribute; give `{attr}`, `{attr}_env` or `{attr}_file` ({expected})")
                        }
                    };
                    errors.push(ConfigError::at(name(attr), message, block.line));
                }
            }
        }
        // C44: PLAIN sends the password as it is, so it needs TLS.
        if mechanism == "plain" && text_in(c, label, "kafka.tls_mode") == Some("disable") {
            errors.push(contradiction(
                &format!("{}, {}", mechanism_key, name("tls_mode")),
                format!(
                    "`{mechanism_key}` (\"plain\") sends the password in clear text, and `{}` is \"disable\"; give tls_mode = \"verify-full\" or a SCRAM mechanism",
                    name("tls_mode")
                ),
            ));
        }
        // C45: one batch fits in the bytes of one query.
        if let (Some(batch), Some(fetch)) =
            (int_in(c, label, "kafka.max_batch_bytes"), int_in(c, label, "kafka.max_fetch_bytes"))
            && batch > fetch
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_batch_bytes"), name("max_fetch_bytes")),
                format!("`{}` ({batch}) is more than `{}` ({fetch})", name("max_batch_bytes"), name("max_fetch_bytes")),
            ));
        }
    }
}

/// C40 and C41: the limits of each `kafka` block.
fn kafka_limits(c: &Checked, memory: Option<u64>, errors: &mut Vec<ConfigError>) {
    for label in c.labels("kafka") {
        let name = |key: &str| format!("kafka {}.{key}", quote(label));
        if let (Some(memory), Some(bytes)) = (memory, int_in(c, label, "kafka.max_result_bytes"))
            && memory < bytes.saturating_mul(2)
        {
            errors.push(contradiction(
                &format!("server.max_result_memory_bytes, {}", name("max_result_bytes")),
                format!(
                    "`server.max_result_memory_bytes` ({memory}) is less than 2 x `{}` ({bytes})",
                    name("max_result_bytes")
                ),
            ));
        }
        if let (Some(per), Some(all)) =
            (int_in(c, label, "kafka.max_concurrent_per_subject"), int_in(c, label, "kafka.max_concurrent"))
            && per > all
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_concurrent_per_subject"), name("max_concurrent")),
                format!(
                    "`{}` ({per}) is more than `{}` ({all})",
                    name("max_concurrent_per_subject"),
                    name("max_concurrent")
                ),
            ));
        }
    }
}

/// C60 to C63 for each `prometheus` block, in file order.
fn prometheus_structure(c: &Checked, stage: &Stage2, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "prometheus") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("prometheus {}.{key}", quote(label));
        let url = stage.urls.get(&name("url")).map(|(url, _)| url);
        // C60: an `https` URL needs the block tls, and an `http` URL forbids it.
        if let Some(url) = url {
            let url_key = name("url");
            let has_tls = c.block_in(label, "prometheus.tls").is_some();
            let keys = format!("{url_key}, {}", name("tls"));
            if url.https && !has_tls {
                errors.push(contradiction(&keys, format!("`{url_key}` ({}) needs the block tls", quote(&url.text))));
            } else if !url.https && has_tls {
                errors.push(contradiction(
                    &keys,
                    format!("`{url_key}` ({}) has the scheme http and forbids the block tls", quote(&url.text)),
                ));
            }
        }
        // C61: `user` and `password` exist exactly with `basic`, and `token` exactly with `bearer`.
        let auth = text_in(c, label, "prometheus.auth");
        if let Some(auth) = auth {
            let auth_key = name("auth");
            for (path, needs, only) in [
                ("prometheus.user", "basic", "basic"),
                ("prometheus.password", "basic", "basic"),
                ("prometheus.token", "bearer", "bearer"),
            ] {
                let attr = path.strip_prefix("prometheus.").unwrap_or(path);
                match (auth == needs, c.get_in(label, path)) {
                    (false, Some(key)) => errors.push(ConfigError::at(
                        key.display.clone(),
                        format!(
                            "not permitted when `{auth_key}` is {}; the key is only for `{auth_key}` = {}",
                            quote(auth),
                            quote(only)
                        ),
                        key.line,
                    )),
                    (true, None) => {
                        let message = if path == "prometheus.user" {
                            let expected = SCHEMA.key(path).map(|k| k.kind.expected()).unwrap_or_default();
                            format!("missing attribute; give `{attr}`, `{attr}_env` or `{attr}_file` ({expected})")
                        } else {
                            format!("missing secret; give `{attr}_env` or `{attr}_file`")
                        };
                        errors.push(ConfigError::at(name(attr), message, block.line));
                    }
                    _ => {}
                }
            }
            // C62: `basic` and `bearer` send a secret in each request, so they need an `https` URL.
            if auth != "none"
                && let Some(url) = url
                && !url.https
            {
                errors.push(contradiction(
                    &format!("{auth_key}, {}", name("url")),
                    format!(
                        "`{auth_key}` ({}) sends a secret in each request, and `{}` has the scheme \"http\"; give an https URL or auth = \"none\"",
                        quote(auth),
                        name("url")
                    ),
                ));
            }
        }
        // C62: the value of the custom header is a secret of each request, so it needs an `https` URL too.
        let has_value = c.get_in(label, "prometheus.header_value");
        if has_value.is_some()
            && let Some(url) = url
            && !url.https
        {
            errors.push(contradiction(
                &format!("{}, {}", name("header_value"), name("url")),
                format!(
                    "`{}` is a secret of each request, and `{}` has the scheme \"http\"; give an https URL or remove the header",
                    name("header_value"),
                    name("url")
                ),
            ));
        }
        // C63: the header name and the header value exist together or not at all.
        let has_name = c.get_in(label, "prometheus.header_name");
        match (has_name, has_value) {
            (Some(_), None) => errors.push(ConfigError::at(
                name("header_value"),
                "missing secret; give `header_value_env` or `header_value_file`",
                block.line,
            )),
            (None, Some(_)) => errors.push(ConfigError::at(
                name("header_name"),
                "missing attribute; expected a header name of 1 to 64 bytes",
                block.line,
            )),
            _ => {}
        }
    }
}

/// C64 and C65: the limits of each `prometheus` block.
fn prometheus_limits(c: &Checked, memory: Option<u64>, errors: &mut Vec<ConfigError>) {
    for label in c.labels("prometheus") {
        let name = |key: &str| format!("prometheus {}.{key}", quote(label));
        if let (Some(memory), Some(bytes)) = (memory, int_in(c, label, "prometheus.max_result_bytes"))
            && memory < bytes.saturating_mul(2)
        {
            errors.push(contradiction(
                &format!("server.max_result_memory_bytes, {}", name("max_result_bytes")),
                format!(
                    "`server.max_result_memory_bytes` ({memory}) is less than 2 x `{}` ({bytes})",
                    name("max_result_bytes")
                ),
            ));
        }
        if let (Some(per), Some(all)) =
            (int_in(c, label, "prometheus.max_concurrent_per_subject"), int_in(c, label, "prometheus.max_concurrent"))
            && per > all
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_concurrent_per_subject"), name("max_concurrent")),
                format!(
                    "`{}` ({per}) is more than `{}` ({all})",
                    name("max_concurrent_per_subject"),
                    name("max_concurrent")
                ),
            ));
        }
    }
}

/// C70 and C74 for each `mysql` block, in file order.
fn mysql_structure(c: &Checked, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "mysql") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("mysql {}.{key}", quote(label));
        let mode = text_in(c, label, "mysql.tls_mode");
        // C70: the block tls exists only with `verify-full`.
        if let Some(mode) = mode {
            let mode_key = name("tls_mode");
            let tls_key = name("tls");
            match (mode, c.block_in(label, "mysql.tls")) {
                ("verify-full", None) => errors.push(ConfigError::at(
                    tls_key,
                    format!("missing block; expected when `{mode_key}` is \"verify-full\""),
                    block.line,
                )),
                ("disable", Some(tls)) => errors.push(ConfigError::at(
                    tls_key,
                    format!(
                        "not permitted when `{mode_key}` is \"disable\"; the key is only for `{mode_key}` = \"verify-full\""
                    ),
                    tls.line,
                )),
                _ => {}
            }
        }
        // C74: the full login of `caching_sha2_password` sends the password as it is, so it needs TLS.
        if text_in(c, label, "mysql.auth_plugin") == Some("caching_sha2_password") && mode == Some("disable") {
            let plugin_key = name("auth_plugin");
            errors.push(contradiction(
                &format!("{plugin_key}, {}", name("tls_mode")),
                format!(
                    "`{plugin_key}` (\"caching_sha2_password\") sends the password in clear text on its full login, and `{}` is \"disable\"; give tls_mode = \"verify-full\" or the plugin \"mysql_native_password\"",
                    name("tls_mode")
                ),
            ));
        }
    }
}

/// C71 and C72: the limits of each `mysql` block.
fn mysql_limits(c: &Checked, memory: Option<u64>, errors: &mut Vec<ConfigError>) {
    for label in c.labels("mysql") {
        let name = |key: &str| format!("mysql {}.{key}", quote(label));
        if let (Some(memory), Some(bytes)) = (memory, int_in(c, label, "mysql.max_result_bytes"))
            && memory < bytes.saturating_mul(2)
        {
            errors.push(contradiction(
                &format!("server.max_result_memory_bytes, {}", name("max_result_bytes")),
                format!(
                    "`server.max_result_memory_bytes` ({memory}) is less than 2 x `{}` ({bytes})",
                    name("max_result_bytes")
                ),
            ));
        }
        if let (Some(per), Some(all)) =
            (int_in(c, label, "mysql.max_concurrent_per_subject"), int_in(c, label, "mysql.max_concurrent"))
            && per > all
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_concurrent_per_subject"), name("max_concurrent")),
                format!(
                    "`{}` ({per}) is more than `{}` ({all})",
                    name("max_concurrent_per_subject"),
                    name("max_concurrent")
                ),
            ));
        }
    }
}

/// C80 for each `redis` block, in file order: the block `tls` exists only with `verify-full`.
fn redis_structure(c: &Checked, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "redis") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("redis {}.{key}", quote(label));
        let Some(mode) = text_in(c, label, "redis.tls_mode") else { continue };
        let mode_key = name("tls_mode");
        let tls_key = name("tls");
        match (mode, c.block_in(label, "redis.tls")) {
            ("verify-full", None) => errors.push(ConfigError::at(
                tls_key,
                format!("missing block; expected when `{mode_key}` is \"verify-full\""),
                block.line,
            )),
            ("disable", Some(tls)) => errors.push(ConfigError::at(
                tls_key,
                format!(
                    "not permitted when `{mode_key}` is \"disable\"; the key is only for `{mode_key}` = \"verify-full\""
                ),
                tls.line,
            )),
            _ => {}
        }
    }
}

/// C81, C82 and C84: the limits of each `redis` block. C83 is a mode error of the engine.
fn redis_limits(c: &Checked, memory: Option<u64>, errors: &mut Vec<ConfigError>) {
    for label in c.labels("redis") {
        let name = |key: &str| format!("redis {}.{key}", quote(label));
        if let (Some(memory), Some(bytes)) = (memory, int_in(c, label, "redis.max_result_bytes"))
            && memory < bytes.saturating_mul(2)
        {
            errors.push(contradiction(
                &format!("server.max_result_memory_bytes, {}", name("max_result_bytes")),
                format!(
                    "`server.max_result_memory_bytes` ({memory}) is less than 2 x `{}` ({bytes})",
                    name("max_result_bytes")
                ),
            ));
        }
        if let (Some(per), Some(all)) =
            (int_in(c, label, "redis.max_concurrent_per_subject"), int_in(c, label, "redis.max_concurrent"))
            && per > all
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_concurrent_per_subject"), name("max_concurrent")),
                format!(
                    "`{}` ({per}) is more than `{}` ({all})",
                    name("max_concurrent_per_subject"),
                    name("max_concurrent")
                ),
            ));
        }
        // C84: one value fits in the bytes of one result.
        if let (Some(value), Some(result)) =
            (int_in(c, label, "redis.max_value_bytes"), int_in(c, label, "redis.max_result_bytes"))
            && value > result
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_value_bytes"), name("max_result_bytes")),
                format!(
                    "`{}` ({value}) is more than `{}` ({result})",
                    name("max_value_bytes"),
                    name("max_result_bytes")
                ),
            ));
        }
    }
}

/// One store of the block `storage`, for the checks C2, C10 and C30 to C34.
struct StoreView<'a> {
    /// The path of the block in the form of `print-config`: `storage.volume "lab"` or `storage.postgres`.
    shown: String,
    /// The id of the store: the label of the volume, or `postgres`.
    id: &'a str,
    primary: bool,
    title: Option<&'a str>,
    history_keep: Option<&'a Value>,
    path: Option<&'a str>,
}

fn store_views(c: &Checked) -> Vec<StoreView<'_>> {
    let mut stores = Vec::new();
    for label in c.labels("storage.volume") {
        stores.push(StoreView {
            shown: format!("storage.volume {}", quote(label)),
            id: label,
            primary: matches!(c.get_in(label, "storage.volume.primary").map(|k| &k.value), Some(Value::Bool(true))),
            title: text_in(c, label, "storage.volume.title"),
            history_keep: c.get_in(label, "storage.volume.history_keep").map(|k| &k.value),
            path: text_in(c, label, "storage.volume.path"),
        });
    }
    if c.has_block("storage.postgres") {
        stores.push(StoreView {
            shown: "storage.postgres".to_string(),
            id: "postgres",
            primary: matches!(c.get("storage.postgres.primary").map(|k| &k.value), Some(Value::Bool(true))),
            title: text(c, "storage.postgres.title"),
            history_keep: c.get("storage.postgres.history_keep").map(|k| &k.value),
            path: None,
        });
    }
    stores
}

/// True when the path `outer` holds the path `inner`: the paths are equal or `inner` starts with `outer` and `/`.
fn path_holds(outer: &str, inner: &str) -> bool {
    inner == outer || inner.strip_prefix(outer).is_some_and(|rest| rest.starts_with('/'))
}

/// C2, C10, C30 to C36: at least one store, exactly one primary store or `storage.read_only`, the keys that follow the primary,
/// the paths and the titles of the stores (13.10).
fn store_rules(c: &Checked, errors: &mut Vec<ConfigError>) {
    let stores = store_views(c);
    // C2: at least one store.
    if stores.is_empty() {
        errors.push(contradiction(
            "storage.volume, storage.postgres",
            "the file has no store; give at least one block `storage.volume \"<id>\"` or the block `storage.postgres`"
                .to_string(),
        ));
        return;
    }
    // C10: exactly one primary store, or `storage.read_only = true` and no primary store. With none, the error
    // lists the store blocks. With several, each later primary store is an error that names the first one.
    let primaries: Vec<&StoreView<'_>> = stores.iter().filter(|s| s.primary).collect();
    let read_only = match c.get("storage.read_only").map(|k| &k.value) {
        Some(Value::Bool(true)) => true,
        Some(other) => {
            errors.push(contradiction(
                "storage.read_only",
                format!(
                    "`storage.read_only` ({}) is not valid: give `true`, or remove the key and give `primary = true` to one store",
                    other.print()
                ),
            ));
            false
        }
        None => false,
    };
    if read_only && let Some(first) = primaries.first() {
        errors.push(contradiction(
            &format!("storage.read_only, {}.primary", first.shown),
            format!(
                "`storage.read_only` (true) and `{}.primary` (true): a file with `storage.read_only = true` has no primary store",
                first.shown
            ),
        ));
    }
    let server_true = |key: &str| matches!(c.get(key).map(|k| &k.value), Some(Value::Bool(true)));
    if read_only && server_true("server.history") {
        errors.push(contradiction(
            "storage.read_only, server.history",
            "`server.history` (true) and `storage.read_only` (true): only the primary store has history; give `server.history = false`"
                .to_string(),
        ));
    }
    if read_only && server_true("server.query_inspect") {
        errors.push(contradiction(
            "storage.read_only, server.query_inspect",
            "`server.query_inspect` (true) and `storage.read_only` (true): the SQL needs `source.query`, and Hune does not publish it when no store is the primary store; remove the key or give `false`"
                .to_string(),
        ));
    }
    let history_on = server_true("server.history");
    if primaries.is_empty() && c.get("storage.read_only").is_none() {
        let shown: Vec<String> = stores.iter().map(|s| format!("`{}`", s.shown)).collect();
        let list = match shown.as_slice() {
            [one] => one.clone(),
            [first @ .., last] => format!("one of {} and {last}", first.join(", ")),
            [] => String::new(),
        };
        let list = if stores.len() == 1 { list } else { format!("exactly {list}") };
        errors.push(contradiction(
            "storage",
            format!(
                "the file has no primary store; give `primary = true` to {list}, or give `storage.read_only = true`"
            ),
        ));
    }
    for later in primaries.iter().skip(1) {
        let first = &primaries[0];
        errors.push(contradiction(
            &format!("{}.primary, {}.primary", first.shown, later.shown),
            format!(
                "`{}.primary` (true) and `{}.primary` (true): exactly one store has `primary = true`",
                first.shown, later.shown
            ),
        ));
    }
    for s in &stores {
        // C30: a read-only store needs a title, and the primary store has none.
        match (s.primary, s.title) {
            (true, Some(title)) => errors.push(contradiction(
                &format!("{}.title, {}.primary", s.shown, s.shown),
                format!(
                    "`{}.title` ({}) is not permitted on the primary store; the primary store shows at the root of the page",
                    s.shown,
                    quote(title)
                ),
            )),
            (false, None) => errors.push(contradiction(
                &format!("{}.title, {}.primary", s.shown, s.shown),
                format!(
                    "`{}.title` is necessary: the store is read-only and the title is the name of its root folder",
                    s.shown
                ),
            )),
            _ => {}
        }
        // C31: only the primary store has history, and only when `server.history` is true.
        match (s.primary, s.history_keep) {
            (true, None) if history_on => errors.push(contradiction(
                &format!("{}.history_keep, {}.primary", s.shown, s.shown),
                format!(
                    "`{}.history_keep` is necessary: the store is the primary store and `server.history` is true",
                    s.shown
                ),
            )),
            (true, Some(value)) if !history_on => errors.push(contradiction(
                &format!("{}.history_keep, server.history", s.shown),
                format!(
                    "`{}.history_keep` ({}) is not permitted: `server.history` is false, so the store keeps no earlier version",
                    s.shown,
                    value.print()
                ),
            )),
            (false, Some(value)) => errors.push(contradiction(
                &format!("{}.history_keep, {}.primary", s.shown, s.shown),
                format!(
                    "`{}.history_keep` ({}) is not permitted: only the primary store has history",
                    s.shown,
                    value.print()
                ),
            )),
            _ => {}
        }
    }
    // C32: the paths of the volumes are different, and no path holds another one.
    for (i, a) in stores.iter().enumerate() {
        for b in &stores[i + 1..] {
            let (Some(pa), Some(pb)) = (a.path, b.path) else { continue };
            let what = if pa == pb {
                "is the same path"
            } else if path_holds(pa, pb) {
                "is inside the first path"
            } else if path_holds(pb, pa) {
                "holds the first path"
            } else {
                continue;
            };
            errors.push(contradiction(
                &format!("{}.path, {}.path", a.shown, b.shown),
                format!("`{}.path` ({}) and `{}.path` ({}): the second {what}", a.shown, quote(pa), b.shown, quote(pb)),
            ));
        }
    }
    // C33: the id `postgres` is the id of the PostgreSQL store.
    for s in stores.iter().filter(|s| s.path.is_some() && s.id == super::POSTGRES_STORE_ID) {
        errors.push(contradiction(
            &s.shown,
            format!("the label {} is the id of the PostgreSQL store; give another label", quote(s.id)),
        ));
    }
    // C34: the titles of the read-only stores are different: each is the name of one root folder.
    let titled: Vec<(&StoreView<'_>, &str)> =
        stores.iter().filter(|s| !s.primary).filter_map(|s| s.title.map(|t| (s, t))).collect();
    for (i, (a, ta)) in titled.iter().enumerate() {
        for (b, tb) in &titled[i + 1..] {
            if ta == tb {
                errors.push(contradiction(
                    &format!("{}.title, {}.title", a.shown, b.shown),
                    format!(
                        "`{}.title` ({}) and `{}.title` ({}) name the same root folder",
                        a.shown,
                        quote(ta),
                        b.shown,
                        quote(tb)
                    ),
                ));
            }
        }
    }
}

/// The owner block of a Hune database: C38 for `storage.postgres` and C103 for `alerting.postgres` (29.8). The rule
/// uses the values of the file only. C37 and C102 are unused: the owner role can be the role of `serve`.
fn postgres_owner_rules(c: &Checked, block: &str, errors: &mut Vec<ConfigError>) {
    let key = |name: &str| format!("{block}.{name}");
    // C38 and C103: the wait for the schema lock is one statement of the owner session.
    let (statement_key, lock_key) = (key("owner.statement_timeout"), key("schema_lock_timeout"));
    if let (Some(Value::DurationMs(statement)), Some(Value::DurationMs(lock))) =
        (c.get(&statement_key).map(|k| &k.value), c.get(&lock_key).map(|k| &k.value))
        && statement <= lock
    {
        let shown = |key: &str| c.get(key).map(|k| k.value.print()).unwrap_or_default();
        errors.push(contradiction(
            &format!("{statement_key}, {lock_key}"),
            format!(
                "`{statement_key}` ({}) is not more than `{lock_key}` ({}): the wait for the schema lock is one statement, so a shorter statement timeout cuts the wait; give an owner statement timeout that is more than the lock timeout",
                shown(&statement_key),
                shown(&lock_key)
            ),
        ));
    }
}

/// C17, C18 and C20: the limits of each `postgres` block and its role.
fn postgres_limits(c: &Checked, memory: Option<u64>, errors: &mut Vec<ConfigError>) {
    let store_postgres = c.has_block("storage.postgres");
    for label in c.labels("postgres") {
        let name = |key: &str| format!("postgres {}.{key}", quote(label));
        if let (Some(memory), Some(bytes)) = (memory, int_in(c, label, "postgres.max_result_bytes"))
            && memory < bytes.saturating_mul(2)
        {
            errors.push(contradiction(
                &format!("server.max_result_memory_bytes, {}", name("max_result_bytes")),
                format!(
                    "`server.max_result_memory_bytes` ({memory}) is less than 2 x `{}` ({bytes})",
                    name("max_result_bytes")
                ),
            ));
        }
        if let (Some(per), Some(all)) =
            (int_in(c, label, "postgres.max_concurrent_per_subject"), int_in(c, label, "postgres.max_concurrent"))
            && per > all
        {
            errors.push(contradiction(
                &format!("{}, {}", name("max_concurrent_per_subject"), name("max_concurrent")),
                format!(
                    "`{}` ({per}) is more than `{}` ({all})",
                    name("max_concurrent_per_subject"),
                    name("max_concurrent")
                ),
            ));
        }
        // C20: a source needs its own role. A read mode that does not read a user value skips it.
        if store_postgres
            && let (Some(host), Some(port), Some(user)) = (
                text_in(c, label, "postgres.host"),
                int_in(c, label, "postgres.port"),
                text_in(c, label, "postgres.user"),
            )
            && let (Some(s_host), Some(s_port), Some(s_user)) = (
                text(c, "storage.postgres.host"),
                match c.get("storage.postgres.port").map(|k| &k.value) {
                    Some(Value::Int(n)) => Some(*n),
                    _ => None,
                },
                text(c, "storage.postgres.user"),
            )
            && port == s_port
            && same_host(host, s_host)
            && user == s_user
        {
            errors.push(contradiction(
                &format!("{}, storage.postgres.user", name("user")),
                format!(
                    "`{}` ({}) equals `storage.postgres.user` on the same host and port; a source needs its own read-only role",
                    name("user"),
                    quote(user)
                ),
            ));
        }
    }
}

fn warning(key: &str, message: String) -> Warning {
    Warning { key: key.to_string(), message }
}

/// Make the warnings of 13.15, in the order W1 to W11 and, for W4, W7, W8, W10 and W11, in file order.
pub fn warnings(c: &Checked, stage: &Stage2) -> Vec<Warning> {
    let mut out = Vec::new();
    let authzen = text(c, "access.mode") == Some("authzen");
    if text(c, "access.mode") == Some("open") {
        out.push(warning(
            "access.mode",
            "access.mode is open: Hune checks no identity and asks no PDP. A proxy that authenticates the users must guard each route of server.listen.".to_string(),
        ));
    }
    // W30 comes after W1 (29.9). The stores choose the message: with `storage.read_only = true`, no route saves an alert.
    let alerting_on = boolean(c, "alerting.enabled") == Some(true);
    if alerting_on && text(c, "access.mode") == Some("open") {
        let message = if boolean(c, "storage.read_only") == Some(true) {
            "alerting.enabled is true and access.mode is open: each request that reaches server.listen can read each alert, silence it and send a test through each channel."
        } else {
            "alerting.enabled is true and access.mode is open: each request that reaches server.listen can save an alert. The alert runs its queries on each source with the account of Hune, and sends messages through each channel."
        };
        out.push(warning("alerting.enabled", message.to_string()));
    }
    if authzen {
        let wildcard = text(c, "server.listen")
            .and_then(|t| t.parse::<SocketAddr>().ok())
            .is_some_and(|a| a.ip().is_unspecified());
        if wildcard {
            out.push(warning(
                "server.listen",
                "server.listen has a wildcard host: make sure that only the edge reaches this port (ProcurAuth 9.4)."
                    .to_string(),
            ));
        }
    }
    if boolean(c, "access.pdp.plain_http") == Some(true) {
        out.push(warning(
            "access.pdp.plain_http",
            "access.pdp.plain_http is true: the PDP token and the questions go without TLS.".to_string(),
        ));
    }
    for label in c.labels("clickhouse") {
        let key = format!("clickhouse {}.url", quote(label));
        if let Some((url, _)) = stage.urls.get(&key)
            && !url.https
            && !is_loopback_host(&url.host)
        {
            out.push(warning(&key, format!("{key} has no TLS to a host that is not a loopback address.")));
        }
    }
    // W37: a `clickhouse` block with `auth = "user_only"` and a host that is not a loopback address. W37 comes after W4
    // in the log: the network of the ClickHouse user is the only guard of the login.
    for label in c.labels("clickhouse") {
        if text_in(c, label, "clickhouse.auth") == Some("user_only")
            && stage
                .urls
                .get(&format!("clickhouse {}.url", quote(label)))
                .is_some_and(|(url, _)| !is_loopback_host(&url.host))
        {
            let key = format!("clickhouse {}.auth", quote(label));
            out.push(warning(
                &key,
                format!("{key} is user_only for a host that is not a loopback address: the server sees a user and no secret."),
            ));
        }
    }
    if text(c, "storage.postgres.sslmode") == Some("disable")
        && let Some(host) = text(c, "storage.postgres.host")
        && !is_loopback_host(host)
    {
        out.push(warning(
            "storage.postgres.sslmode",
            "storage.postgres.sslmode is disable for a host that is not a loopback address.".to_string(),
        ));
    }
    // The owner connection has its own host. Its password goes without TLS to a host that is not a loopback address.
    if text(c, "storage.postgres.sslmode") == Some("disable")
        && let Some(host) = text(c, "storage.postgres.owner.host")
        && !is_loopback_host(host)
    {
        out.push(warning(
            "storage.postgres.owner.host",
            "storage.postgres.sslmode is disable for storage.postgres.owner.host, which is not a loopback address."
                .to_string(),
        ));
    }
    if let Some((url, _)) = stage.urls.get("telemetry.otlp_endpoint")
        && !url.https
        && !is_loopback_host(&url.host)
    {
        out.push(warning(
            "telemetry.otlp_endpoint",
            "telemetry.otlp_endpoint has no TLS to a host that is not a loopback address.".to_string(),
        ));
    }
    // W7: a `postgres` block without TLS to a host that is not a loopback address.
    for label in c.labels("postgres") {
        let key = format!("postgres {}.sslmode", quote(label));
        if text_in(c, label, "postgres.sslmode") == Some("disable")
            && let Some(host) = text_in(c, label, "postgres.host")
            && !is_loopback_host(host)
        {
            out.push(warning(&key, format!("{key} is disable for a host that is not a loopback address.")));
        }
    }
    // W8: the URI of a `mongodb` block has no TLS, and a host that is not a loopback address or a Unix socket. One
    // such host is enough. A host name is compared without case. A read mode that did not read the URI skips it.
    for label in c.labels("mongodb") {
        let key = format!("mongodb {}.uri", quote(label));
        let Some(checked) = stage.mongo_uris.get(&key) else { continue };
        let remote =
            checked.uri.hosts.iter().any(|h| !h.is_socket() && !is_loopback_host(&h.host.to_ascii_lowercase()));
        if !checked.uri.tls && remote {
            out.push(warning(&key, format!("{key} has no TLS for a host that is not a loopback address.")));
        }
    }
    // W9: the block `geomap` (13.12c). Each viewer contacts the tile host.
    if let Some(tile) = &stage.geomap_tile {
        out.push(warning("geomap.tile_url", super::geomap::w9_message(tile)));
    }
    // W10 and W11: a `kafka` block without TLS, or without a login, and with a broker whose host is not a loopback
    // address. One such broker is enough. A host name is compared without case.
    let remote_broker = |label: &str| match c.get_in(label, "kafka.brokers").map(|k| &k.value) {
        Some(Value::List(items)) => items.iter().any(|item| match item {
            Value::Str(text) => parse_host_port(text).is_some_and(|(h, _)| !is_loopback_host(&h.to_ascii_lowercase())),
            _ => false,
        }),
        _ => false,
    };
    for label in c.labels("kafka") {
        if text_in(c, label, "kafka.tls_mode") == Some("disable") && remote_broker(label) {
            let key = format!("kafka {}.tls_mode", quote(label));
            out.push(warning(&key, format!("{key} is disable for a host that is not a loopback address.")));
        }
    }
    for label in c.labels("kafka") {
        if text_in(c, label, "kafka.sasl_mechanism") == Some("none") && remote_broker(label) {
            let key = format!("kafka {}.sasl_mechanism", quote(label));
            out.push(warning(
                &key,
                format!("{key} is none for a host that is not a loopback address: the broker sees no user."),
            ));
        }
    }
    // W12 to W14: a `prometheus` block without TLS, without a flags check, or without a credential. W12 and W14
    // apply to a host that is not a loopback address. Each warning has its own pass, in the order of 13.15.
    let remote_url = |label: &str| {
        stage
            .urls
            .get(&format!("prometheus {}.url", quote(label)))
            .map(|(url, _)| (url.https, !is_loopback_host(&url.host)))
    };
    for label in c.labels("prometheus") {
        if let Some((false, true)) = remote_url(label) {
            let key = format!("prometheus {}.url", quote(label));
            out.push(warning(&key, format!("{key} has no TLS to a host that is not a loopback address.")));
        }
    }
    for label in c.labels("prometheus") {
        if text_in(c, label, "prometheus.flags_check") == Some("none") {
            let key = format!("prometheus {}.flags_check", quote(label));
            out.push(warning(
                &key,
                format!(
                    "{key} is none: the probe does not check the write routes of the server; the network must guard them (8d.12)."
                ),
            ));
        }
    }
    for label in c.labels("prometheus") {
        if text_in(c, label, "prometheus.auth") == Some("none") && remote_url(label).is_some_and(|(_, remote)| remote) {
            let key = format!("prometheus {}.auth", quote(label));
            out.push(warning(
                &key,
                format!("{key} is none for a host that is not a loopback address: the server sees no credential."),
            ));
        }
    }
    // W15: a `mysql` block without TLS to a host that is not a loopback address. A host name is compared without case.
    for label in c.labels("mysql") {
        let key = format!("mysql {}.tls_mode", quote(label));
        if text_in(c, label, "mysql.tls_mode") == Some("disable")
            && let Some(host) = text_in(c, label, "mysql.host")
            && !is_loopback_host(&host.to_ascii_lowercase())
        {
            out.push(warning(&key, format!("{key} is disable for a host that is not a loopback address.")));
        }
    }
    // W16: the URI of a `mongodb` block turns off the check of the certificate and of the host name (8b.4). The
    // message names the option of the URI.
    for label in c.labels("mongodb") {
        let key = format!("mongodb {}.uri", quote(label));
        if let Some(option) = stage.mongo_uris.get(&key).and_then(|checked| checked.uri.tls_insecure) {
            out.push(warning(
                &key,
                format!(
                    "{key} has {option}=true: Hune does not check the certificate and the host name of the server, so a person in the middle can read and change the link."
                ),
            ));
        }
    }
    // W18 and W19: a `redis` block that skips the check of the account, or that has no TLS to a host that is not a
    // loopback address. A host name is compared without case.
    for label in c.labels("redis") {
        if text_in(c, label, "redis.account_check") == Some("none") {
            let key = format!("redis {}.account_check", quote(label));
            out.push(warning(&key, format!("{key} is none: the probe does not check that the account only reads.")));
        }
    }
    for label in c.labels("redis") {
        if text_in(c, label, "redis.tls_mode") == Some("disable")
            && text_in(c, label, "redis.host").is_some_and(|h| !is_loopback_host(&h.to_ascii_lowercase()))
        {
            let key = format!("redis {}.tls_mode", quote(label));
            out.push(warning(
                &key,
                format!(
                    "{key} is disable for a host that is not a loopback address: the password and the values cross the network in clear text."
                ),
            ));
        }
    }
    if alerting_on {
        alerting_warnings(c, stage, &mut out);
    }
    out
}

/// W31 to W36 (29.9), in the order of the table. W30 comes after W1.
fn alerting_warnings(c: &Checked, stage: &Stage2, out: &mut Vec<Warning>) {
    let integer = |path: &str| match c.get(path).map(|k| &k.value) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    // W31: the cells of the runs can take more than the memory budget of the results.
    if let (Some(runs), Some(cells), Some(memory)) = (
        integer("alerting.max_concurrent_evaluations"),
        integer("alerting.max_cells"),
        integer("server.max_result_memory_bytes"),
    ) {
        let bytes = runs.saturating_mul(cells).saturating_mul(16);
        if bytes > memory {
            out.push(warning(
                "alerting.max_cells",
                format!(
                    "alerting.max_cells: the cells of alerting.max_concurrent_evaluations runs can take {bytes} bytes, more than server.max_result_memory_bytes ({memory}). Make sure that the pod has this memory."
                ),
            ));
        }
    }
    // W32: the link of each message opens the page in clear text.
    if let Some((url, _)) = stage.urls.get("alerting.public_url")
        && !url.https
        && !is_loopback_host(&url.host)
    {
        out.push(warning(
            "alerting.public_url",
            "alerting.public_url has no TLS to a host that is not a loopback address: the link of each message opens the page in clear text.".to_string(),
        ));
    }
    // W33: no channel, so no message.
    if c.labels("channel").is_empty() {
        out.push(warning(
            "alerting.enabled",
            "alerting.enabled is true and the file has no channel block: Hune records the incidents and sends no message."
                .to_string(),
        ));
    }
    // W34 and W35: the state database without TLS, as W5 and W5a for `storage.postgres`. The owner connection has its
    // own host, and its password goes without TLS to a host that is not a loopback address.
    if text(c, "alerting.postgres.sslmode") == Some("disable") {
        if text(c, "alerting.postgres.host").is_some_and(|host| !is_loopback_host(host)) {
            out.push(warning(
                "alerting.postgres.sslmode",
                "alerting.postgres.sslmode is disable for a host that is not a loopback address.".to_string(),
            ));
        }
        if text(c, "alerting.postgres.owner.host").is_some_and(|host| !is_loopback_host(host)) {
            out.push(warning(
                "alerting.postgres.owner.host",
                "alerting.postgres.sslmode is disable for alerting.postgres.owner.host, which is not a loopback address."
                    .to_string(),
            ));
        }
    }
    // W36: a channel in plain HTTP to a host that is not a loopback address (28.2 rule 11, T193). One line for each
    // such channel, in the order of the file.
    for label in c.labels("channel") {
        if let Some(PlainChannel { plain_http: Some(true), url: Some(url), .. }) = plain_channel(c, stage, label)
            && !is_loopback_host(&url.host)
        {
            let key = format!("channel {}.plain_http", quote(label));
            out.push(warning(
                &key,
                format!(
                    "{key} is true for a host that is not a loopback address: the credential of the channel and each message cross the network in clear text."
                ),
            ));
        }
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;

    #[test]
    fn same_host_folds_the_spellings_of_one_server() {
        // Finding L3. Stage 2 refuses a trailing dot and a bracket in `host`, but the check folds them anyway.
        for (a, b) in [
            ("localhost", "127.0.0.1"),
            ("LocalHost.", "localhost"),
            ("localhost", "::1"),
            ("127.0.0.1", "::ffff:127.0.0.1"),
            ("[::1]", "::1"),
            ("[::ffff:127.0.0.1]", "127.0.0.1"),
            ("127.1.2.3", "localhost"),
            ("db.internal.", "DB.Internal"),
            ("10.0.0.7", "::ffff:10.0.0.7"),
            ("0:0:0:0:0:0:0:1", "::1"),
        ] {
            assert!(same_host(a, b), "{a} and {b}");
            assert!(same_host(b, a), "{b} and {a}");
        }
        for (a, b) in [
            ("localhost", "10.0.0.7"),
            ("localhost.example", "localhost"),
            ("db.internal", "db.internal.example"),
            ("::1", "::2"),
            ("10.0.0.7", "10.0.0.8"),
            ("", "localhost"),
        ] {
            assert!(!same_host(a, b), "{a} and {b}");
        }
    }
}
