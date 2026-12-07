// SPDX-License-Identifier: MIT OR Apache-2.0
//! The contradiction checks C2, C5 to C8, C10 to C15, C19 to C22, C24 to C36, C39 to C47 and C49 (stage 3 of 13.19) and
//! the warnings W1 to W21 (13.15, 29.9).
//!
//! C5 is the one rule of the links whose TLS follows the scheme of a URL: `telemetry.otlp_endpoint`, `access.pdp.url`,
//! `clickhouse "<id>".url` and `prometheus "<id>".url` (A2, B3). The engine finds C1, C3, C4, C9, C23, C37 and C38 as
//! mode errors in stage 1. C4 is the one rule of the links whose TLS follows a key `tls_mode` (`ca_file` and
//! `server_name` exist only with `verify-full`). C9 is the one rule of the key `max_concurrent_per_subject`: the key
//! exists only in the mode `authzen`. The key table gives the read-only rules of the key `storage.read_only`
//! (`server.history`, `history_keep` and `server.query_inspect` need `storage.read_only = false`). Stage 2 gives C48.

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

/// A `channel` block of the type `portal` or `webhook` (28.2 rules 2 and 11): its label, the name of its URL key and the
/// URL that stage 2 parsed. The scheme of the URL is the choice of a link with no TLS (B3). A block of another type
/// gives `None`.
struct PlainChannel<'a> {
    label: &'a str,
    url_key: &'static str,
    url: Option<&'a HttpUrl>,
}

fn plain_channel<'a>(c: &'a Checked, stage: &'a Stage2, label: &'a str) -> Option<PlainChannel<'a>> {
    let url_key = match text_in(c, label, "channel.type")? {
        "portal" => "base_url",
        "webhook" => "url",
        _ => return None,
    };
    let display = format!("channel {}.{url_key}", quote(label));
    Some(PlainChannel { label, url_key, url: stage.urls.get(&display).map(|(u, _)| u) })
}

/// True for a channel with TLS (28.2 rule 2): a channel of the type `telegram`, `discord` or `email`, or of the type
/// `portal` or `webhook` with an `https` URL.
fn channel_has_tls(c: &Checked, stage: &Stage2, label: &str) -> bool {
    plain_channel(c, stage, label).is_none_or(|p| p.url.is_none_or(|url| url.https))
}

/// True when `host` is an IP address: a TLS link then needs `server_name`, because the key is a DNS name (C49).
fn is_ip_host(host: &str) -> bool {
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    bare.parse::<IpAddr>().is_ok()
}

/// C49: a link with TLS, `server_name` absent and an IP address as host. The name that the certificate must hold is a
/// DNS name, so the host cannot give it.
fn server_name_rule(
    link: &str,
    host: &str,
    server_name_key: &str,
    has_server_name: bool,
    line: Option<u32>,
) -> Option<ConfigError> {
    (is_ip_host(host) && !has_server_name).then(|| {
        ConfigError::new(
            server_name_key,
            format!(
                "missing attribute; expected a DNS name that the certificate holds, because the host of `{link}` ({}) is an IP address",
                quote(host)
            ),
            line,
        )
    })
}

/// C5 for one link whose TLS follows the scheme of its URL: an `https` URL needs `ca_file`, and an `http` URL forbids
/// `ca_file` and `server_name`. With `https`, an IP address as host needs `server_name` (C49). The keys that the link
/// has not (`server_name` of `telemetry` and `access.pdp`) are `None`.
fn url_tls_rule(
    url_key: &str,
    url: &HttpUrl,
    ca: (&str, Option<&hclconf::ResolvedKey>),
    server_name: Option<(&str, Option<&hclconf::ResolvedKey>)>,
    errors: &mut Vec<ConfigError>,
) {
    let keys = format!("{url_key}, {}", ca.0);
    match (url.https, ca.1) {
        (true, None) => errors.push(contradiction(
            &keys,
            format!("`{url_key}` ({}) has the scheme https and needs `{}`", quote(&url.text), ca.0),
        )),
        (false, Some(ca_key)) => errors.push(contradiction(
            &keys,
            format!(
                "`{url_key}` ({}) has the scheme http and forbids `{}` ({})",
                quote(&url.text),
                ca.0,
                ca_key.value.print()
            ),
        )),
        _ => {}
    }
    let Some((name_key, name_value)) = server_name else { return };
    if url.https {
        errors.extend(server_name_rule(url_key, &url.host, name_key, name_value.is_some(), None));
    } else if let Some(name_value) = name_value {
        errors.push(contradiction(
            &format!("{url_key}, {name_key}"),
            format!(
                "`{url_key}` ({}) has the scheme http and forbids `{name_key}` ({})",
                quote(&url.text),
                name_value.value.print()
            ),
        ));
    }
}

/// The form of a host that C12 compares. The check never resolves a name (13.13: no network), so it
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

    // C5: the links whose TLS follows the scheme of their URL (A2, B3): the PDP, each `clickhouse` block and each
    // `prometheus` block. A mode other than `authzen` has no `access.pdp.url`.
    if let Some((url, _)) = stage.urls.get("access.pdp.url") {
        url_tls_rule("access.pdp.url", url, ("access.pdp.ca_file", c.get("access.pdp.ca_file")), None, &mut errors);
    }
    for label in c.labels("clickhouse") {
        let name = |key: &str| format!("clickhouse {}.{key}", quote(label));
        if let Some((url, _)) = stage.urls.get(&name("url")) {
            url_tls_rule(
                &name("url"),
                url,
                (&name("ca_file"), c.get_in(label, "clickhouse.ca_file")),
                Some((&name("server_name"), c.get_in(label, "clickhouse.server_name"))),
                &mut errors,
            );
        }
    }

    // C24 and C25: the login of a clickhouse block with a client certificate.
    for label in c.labels("clickhouse") {
        client_certificate_rules(c, stage, label, &mut errors);
    }

    // C5: telemetry.otlp_endpoint and telemetry.ca_file.
    if let Some((url, _)) = stage.urls.get("telemetry.otlp_endpoint") {
        url_tls_rule(
            "telemetry.otlp_endpoint",
            url,
            ("telemetry.ca_file", c.get("telemetry.ca_file")),
            None,
            &mut errors,
        );
    }

    // C6: server.listen and server.ops_listen.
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

    // C2: the one store.
    store_rules(c, &mut errors);
    // C19: the owner block of the PostgreSQL store. C49: the name of the certificate.
    postgres_owner_rules(c, "storage.postgres", &mut errors);
    postgres_name_rule(c, "storage.postgres", &mut errors);

    // C14 and C15: the repeat limits of the dashboard. A key that is absent has its default (13.7).
    let repeat = |key: &str, default: usize| match c.get(key).map(|k| &k.value) {
        Some(Value::Int(n)) => *n,
        _ => default as u64,
    };
    let per_dashboard = repeat("server.repeat_max_per_dashboard", MAX_REPEAT_PER_DASHBOARD);
    // C14 compares the key per panel, and C15 the key per section.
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

    // C7 and C8: the limits of each source.
    let memory = match c.get("server.max_result_memory_bytes").map(|k| &k.value) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    for kind in SOURCE_KINDS {
        for label in c.labels(kind) {
            if kind == "mongodb" {
                mongodb_uri_rule(c, stage, label, &mut errors);
            }
            source_limit_rules(c, kind, label, memory, &mut errors);
            match kind {
                "postgres" => postgres_role_rule(c, label, &mut errors),
                "redis" => redis_value_rule(c, label, &mut errors),
                _ => {}
            }
        }
    }
    alerting_rules(c, stage, &mut errors);
    errors
}

/// A rule of two keys of the block `alerting` (C32 to C35): the first key, the second key, the relation of the message,
/// the end of the message, and the comparison that the two values must not pass.
type PairRule = (&'static str, &'static str, &'static str, &'static str, fn(u64, u64) -> bool);

/// C32 to C36 and C39 to C44: the block `alerting`, its block `postgres` and the `channel` blocks
/// (29.8). Each check uses the values of the file only. With `alerting.enabled = false` the engine already refused each
/// other key, the block `alerting.postgres` and each `channel` block (C37).
fn alerting_rules(c: &Checked, stage: &Stage2, errors: &mut Vec<ConfigError>) {
    if boolean(c, "alerting.enabled") != Some(true) {
        return;
    }
    state_rules(c, errors);
    let duration = |path: &str| match c.get(path).map(|k| &k.value) {
        Some(Value::DurationMs(ms)) => Some(*ms),
        _ => None,
    };
    let integer = |path: &str| match c.get(path).map(|k| &k.value) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    let shown = |path: &str| c.get(path).map(|k| k.value.print()).unwrap_or_default();
    // C32 to C35: two durations of the block. C36 compares two integers.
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
    // C39: a channel of the type `portal` has exactly one of `group` and `user`.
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
    // C43: a channel of the type `discord` has the key `webhook_url`, or the bot form: `base_url` and `bot_token`, and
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
    // C40: the CA file of the channels exists when the file has a channel with TLS (28.2 rule 2), and only then.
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
            "not permitted: each block `channel` has an `http` URL, so no link needs it",
            key.line,
        )),
        _ => {}
    }
    // C41: a file names one Hune database (26.1a). The block `alerting.postgres` is not permitted when the file has the
    // block `storage.postgres`: the state of the alerts is in the database of the store.
    if c.has_block("storage.postgres")
        && let Some(block) = c.blocks().iter().find(|b| b.label.is_none() && b.path == "alerting.postgres")
    {
        errors.push(ConfigError::at(
            "alerting.postgres",
            "not permitted: the state of the alerts is in the database of `storage.postgres`; a file names one Hune database",
            block.line,
        ));
    }
    // C42: the owner block of the state database, as C19. C49: the name of the certificate.
    postgres_owner_rules(c, "alerting.postgres", errors);
    postgres_name_rule(c, "alerting.postgres", errors);
}

/// C44 to C47: the place of the SQLite file of the state (26.1b). C44: `alerting.state_path` and the block
/// `alerting.postgres` are exclusive. C45: with the block `storage.postgres` the state is in the store database, so
/// the key is not permitted. C46: a read-only volume needs a place for the state: the key or the block
/// `alerting.postgres`, because the volume may be a read-only mount. C47: with `storage.read_only = true`, the file is
/// not inside the volume. C48, the path check of the key, is in stage 2.
fn state_rules(c: &Checked, errors: &mut Vec<ConfigError>) {
    let state_path = text(c, "alerting.state_path");
    let state_block = c.blocks().iter().any(|b| b.label.is_none() && b.path == "alerting.postgres");
    let volume = text(c, "storage.volume.path");
    let read_only = boolean(c, "storage.read_only") == Some(true);
    if let Some(path) = state_path {
        if state_block {
            errors.push(contradiction(
                "alerting.state_path, alerting.postgres",
                format!(
                    "`alerting.state_path` ({}) and the block `alerting.postgres`: the state of the alerts is in one place; remove one of them",
                    quote(path)
                ),
            ));
        }
        if c.has_block("storage.postgres") {
            errors.push(contradiction(
                "alerting.state_path, storage.postgres",
                format!(
                    "`alerting.state_path` ({}) is not permitted with the block `storage.postgres`: the state of the alerts is in the database of the store",
                    quote(path)
                ),
            ));
        }
        if let (true, Some(volume)) = (read_only, volume)
            && path_holds(volume, path)
        {
            errors.push(contradiction(
                "alerting.state_path, storage.volume.path",
                format!(
                    "`alerting.state_path` ({}) is inside `storage.volume.path` ({}) and `storage.read_only` is true: the volume can be a read-only mount; give a path outside the volume",
                    quote(path),
                    quote(volume)
                ),
            ));
        }
    }
    if read_only && volume.is_some() && state_path.is_none() && !state_block {
        errors.push(contradiction(
            "alerting.state_path, alerting.postgres",
            "expected `alerting.state_path` or the block `alerting.postgres`: the volume is read-only, so Hune cannot keep the state of the alerts in it"
                .to_string(),
        ));
    }
}

/// C24 and C25 for one `clickhouse` block with `auth = "client_certificate"`. C25 needs the value of the key and the
/// bytes of the certificate file: a read mode that does not read them skips it (13.14).
fn client_certificate_rules(c: &Checked, stage: &Stage2, label: &str, errors: &mut Vec<ConfigError>) {
    if text_in(c, label, "clickhouse.auth") != Some("client_certificate") {
        return;
    }
    let name = |key: &str| format!("clickhouse {}.{key}", quote(label));
    // C24: the certificate goes in the TLS handshake, so the URL has the scheme `https`.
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
    // C25: the key is the key of the first certificate. Stage 2 reports a key or a file that is not valid.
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

/// The kinds of source block, in the order of the key table (C10, C11).
const SOURCE_KINDS: [&str; 7] = ["clickhouse", "postgres", "mongodb", "kafka", "prometheus", "mysql", "redis"];

/// C10, C11, C13, C20 to C22 and C27 to C30: the count of source blocks, the shared label space, the
/// name of the certificate of a `postgres` block (C49) and the rules of a `mongodb`, `kafka`, `prometheus` and `mysql`
/// block. C5 covers the `https` URL of a `prometheus` block.
fn source_structure(c: &Checked, stage: &Stage2, errors: &mut Vec<ConfigError>) {
    // C10: 1 to 64 source blocks of the seven kinds.
    let total: usize = SOURCE_KINDS.iter().map(|kind| c.labels(kind).len()).sum();
    if !(1..=64).contains(&total) {
        errors.push(contradiction(
            "clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis",
            format!(
                "expected 1 to 64 blocks `clickhouse \"<label>\"`, `postgres \"<label>\"`, `mongodb \"<label>\"`, `kafka \"<label>\"`, `prometheus \"<label>\"`, `mysql \"<label>\"` or `redis \"<label>\"` in all, found {total}"
            ),
        ));
    }
    // C11: a label is unique across the seven kinds. The first block in the file owns the label.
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
    // C4 and C49: the keys `ca_file` and `server_name` exist only with `verify-full` (a mode error of the engine). An IP
    // address as host needs `server_name`.
    for block in c.blocks().iter().filter(|b| b.path == "postgres") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("postgres {}.{key}", quote(label));
        if text_in(c, label, "postgres.tls_mode") == Some("verify-full")
            && let Some(host) = text_in(c, label, "postgres.host")
        {
            errors.extend(server_name_rule(
                &name("host"),
                host,
                &name("server_name"),
                c.get_in(label, "postgres.server_name").is_some(),
                Some(block.line),
            ));
        }
    }
    mongodb_structure(c, errors);
    kafka_structure(c, errors);
    prometheus_structure(c, stage, errors);
    mysql_structure(c, errors);
}

/// C13 for each `mongodb` block, in file order. The URI is the only key of the connection, so the block has no
/// keys of a mode (8b.4).
fn mongodb_structure(c: &Checked, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "mongodb") {
        let Some(label) = block.label.as_deref() else { continue };
        // C13: `databases` holds none of `admin`, `local` and `config`.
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

/// The values of `sasl_mechanism` that need a user and a password (C20), as the text of a mode error.
const KAFKA_SASL_LOGIN: &str = "\"plain\", \"scram-sha-256\" or \"scram-sha-512\"";

/// C20, C21 and C22 for each `kafka` block, in file order.
fn kafka_structure(c: &Checked, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "kafka") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("kafka {}.{key}", quote(label));
        let Some(mechanism) = text_in(c, label, "kafka.sasl_mechanism") else { continue };
        let mechanism_key = name("sasl_mechanism");
        // C20: `user` and `password` exist exactly when the mechanism is not `none`.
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
        // C21: PLAIN sends the password as it is, so it needs TLS.
        if mechanism == "plain" && text_in(c, label, "kafka.tls_mode") == Some("disable") {
            errors.push(contradiction(
                &format!("{}, {}", mechanism_key, name("tls_mode")),
                format!(
                    "`{mechanism_key}` (\"plain\") sends the password in clear text, and `{}` is \"disable\"; give tls_mode = \"verify-full\" or a SCRAM mechanism",
                    name("tls_mode")
                ),
            ));
        }
        // C22: one batch fits in the bytes of one query.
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

/// C5 and C27 to C29 for each `prometheus` block, in file order.
fn prometheus_structure(c: &Checked, stage: &Stage2, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "prometheus") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("prometheus {}.{key}", quote(label));
        let url = stage.urls.get(&name("url")).map(|(url, _)| url);
        // C5 (A2): an `https` URL needs `ca_file`, and an `http` URL forbids `ca_file` and `server_name`.
        if let Some(url) = url {
            url_tls_rule(
                &name("url"),
                url,
                (&name("ca_file"), c.get_in(label, "prometheus.ca_file")),
                Some((&name("server_name"), c.get_in(label, "prometheus.server_name"))),
                errors,
            );
        }
        // C27: `user` and `password` exist exactly with `basic`, and `token` exactly with `bearer`.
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
            // C28: `basic` and `bearer` send a secret in each request, so they need an `https` URL.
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
        // C28: the value of the custom header is a secret of each request, so it needs an `https` URL too.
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
        // C29: the header name and the header value exist together or not at all.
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

/// C30 for each `mysql` block, in file order.
fn mysql_structure(c: &Checked, errors: &mut Vec<ConfigError>) {
    for block in c.blocks().iter().filter(|b| b.path == "mysql") {
        let Some(label) = block.label.as_deref() else { continue };
        let name = |key: &str| format!("mysql {}.{key}", quote(label));
        let mode = text_in(c, label, "mysql.tls_mode");
        // C30: the full login of `caching_sha2_password` sends the password as it is, so it needs TLS.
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

/// True when the path `outer` holds the path `inner`: the paths are equal or `inner` starts with `outer` and `/`.
fn path_holds(outer: &str, inner: &str) -> bool {
    inner == outer || inner.strip_prefix(outer).is_some_and(|rest| rest.starts_with('/'))
}

/// C2: the file has exactly one of the blocks `storage.volume` and `storage.postgres` (13.10).
fn store_rules(c: &Checked, errors: &mut Vec<ConfigError>) {
    let (volume, postgres) = (c.has_block("storage.volume"), c.has_block("storage.postgres"));
    let found = match (volume, postgres) {
        (true, false) | (false, true) => return,
        (false, false) => "none",
        (true, true) => "both",
    };
    errors.push(contradiction(
        "storage.volume, storage.postgres",
        format!("expected exactly one of the blocks `storage.volume` and `storage.postgres`, found {found}"),
    ));
}

/// The owner block of a Hune database: C19 for `storage.postgres` and C42 for `alerting.postgres` (29.8). The rule
/// uses the values of the file only. The owner role can be the role of `serve`.
fn postgres_owner_rules(c: &Checked, block: &str, errors: &mut Vec<ConfigError>) {
    let key = |name: &str| format!("{block}.{name}");
    // C19 and C42: the wait for the schema lock is one statement of the owner session.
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

/// C49 for the block `storage.postgres` or `alerting.postgres`: with `tls_mode = "verify-full"` and an IP address as
/// host, the key `server_name` is necessary. The engine allows the block only when the file has it.
fn postgres_name_rule(c: &Checked, block: &str, errors: &mut Vec<ConfigError>) {
    let key = |name: &str| format!("{block}.{name}");
    if text(c, &key("tls_mode")) == Some("verify-full")
        && let Some(host) = text(c, &key("host"))
    {
        let line = c.blocks().iter().find(|b| b.path == block).map(|b| b.line);
        errors.extend(server_name_rule(
            &key("host"),
            host,
            &key("server_name"),
            c.get(&key("server_name")).is_some(),
            line,
        ));
    }
}

/// C7 and C8 for one block of any kind of source: the memory budget holds twice the bytes of a result, and the value
/// for each subject is at most `max_concurrent`. The keys of the message carry the kind and the label of the block.
fn source_limit_rules(c: &Checked, kind: &str, label: &str, memory: Option<u64>, errors: &mut Vec<ConfigError>) {
    let name = |key: &str| format!("{kind} {}.{key}", quote(label));
    let int = |key: &str| int_in(c, label, &format!("{kind}.{key}"));
    if let (Some(memory), Some(bytes)) = (memory, int("max_result_bytes"))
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
    if let (Some(per), Some(all)) = (int("max_concurrent_per_subject"), int("max_concurrent"))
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

/// C26 for one `mongodb` block: the timeouts of the URI have the value of `connect_timeout` (8b.4). The rule reads the
/// URI that stage 2 checked: a read mode that did not read the URI skips it.
fn mongodb_uri_rule(c: &Checked, stage: &Stage2, label: &str, errors: &mut Vec<ConfigError>) {
    let name = |key: &str| format!("mongodb {}.{key}", quote(label));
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
}

/// C31 for one `redis` block: one value fits in the bytes of one result.
fn redis_value_rule(c: &Checked, label: &str, errors: &mut Vec<ConfigError>) {
    let name = |key: &str| format!("redis {}.{key}", quote(label));
    if let (Some(value), Some(result)) =
        (int_in(c, label, "redis.max_value_bytes"), int_in(c, label, "redis.max_result_bytes"))
        && value > result
    {
        errors.push(contradiction(
            &format!("{}, {}", name("max_value_bytes"), name("max_result_bytes")),
            format!("`{}` ({value}) is more than `{}` ({result})", name("max_value_bytes"), name("max_result_bytes")),
        ));
    }
}

/// C12 for one `postgres` block: a source needs its own role. A read mode that does not read a user value skips it.
fn postgres_role_rule(c: &Checked, label: &str, errors: &mut Vec<ConfigError>) {
    let name = |key: &str| format!("postgres {}.{key}", quote(label));
    if c.has_block("storage.postgres")
        && let (Some(host), Some(port), Some(user)) =
            (text_in(c, label, "postgres.host"), int_in(c, label, "postgres.port"), text_in(c, label, "postgres.user"))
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

fn warning(key: &str, message: String) -> Warning {
    Warning { key: key.to_string(), message }
}

/// W4 for the blocks of one kind that has a URL (`clickhouse`, `prometheus`): the URL has the scheme `http` and a
/// host that is not a loopback address. One warning for each such block, in file order.
fn url_without_tls_warnings(c: &Checked, stage: &Stage2, kind: &str, out: &mut Vec<Warning>) {
    for label in c.labels(kind) {
        let key = format!("{kind} {}.url", quote(label));
        if let Some((url, _)) = stage.urls.get(&key)
            && !url.https
            && !is_loopback_host(&url.host)
        {
            out.push(warning(&key, format!("{key} has no TLS to a host that is not a loopback address.")));
        }
    }
}

/// W8 for the blocks of one kind that has `tls_mode` (`postgres`, `kafka`, `mysql`, `redis`): the mode
/// is `disable`, and `remote` finds a host that is not a loopback address. `ending` closes the sentence. One warning for
/// each such block, in file order.
fn tls_disabled_warnings(c: &Checked, kind: &str, remote: impl Fn(&str) -> bool, ending: &str, out: &mut Vec<Warning>) {
    for label in c.labels(kind) {
        if text_in(c, label, &format!("{kind}.tls_mode")) == Some("disable") && remote(label) {
            let key = format!("{kind} {}.tls_mode", quote(label));
            out.push(warning(&key, format!("{key} is disable for a host that is not a loopback address{ending}")));
        }
    }
}

/// Make the warnings of 13.15, in the order W1 to W11 and, for W4, W8, W9 and W11, in file order.
pub fn warnings(c: &Checked, stage: &Stage2) -> Vec<Warning> {
    let mut out = Vec::new();
    let authzen = text(c, "access.mode") == Some("authzen");
    if text(c, "access.mode") == Some("open") {
        out.push(warning(
            "access.mode",
            "access.mode is open: Hune checks no identity and asks no PDP. A proxy that authenticates the users must guard each route of server.listen.".to_string(),
        ));
    }
    // W16 comes after W1 (29.9). The stores choose the message: with `storage.read_only = true`, no route saves an alert.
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
    // W3: the PDP URL has the scheme http (B3). The scheme is the choice of a link with no TLS, and the warning stays.
    if let Some((url, _)) = stage.urls.get("access.pdp.url")
        && !url.https
    {
        out.push(warning(
            "access.pdp.url",
            "access.pdp.url has the scheme http: the PDP token and the questions go without TLS.".to_string(),
        ));
    }
    url_without_tls_warnings(c, stage, "clickhouse", &mut out);
    // W21: a `clickhouse` block with `auth = "user_only"` and a host that is not a loopback address. W21 comes after W4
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
    if text(c, "storage.postgres.tls_mode") == Some("disable")
        && let Some(host) = text(c, "storage.postgres.host")
        && !is_loopback_host(host)
    {
        out.push(warning(
            "storage.postgres.tls_mode",
            "storage.postgres.tls_mode is disable for a host that is not a loopback address.".to_string(),
        ));
    }
    // The owner connection can have its own host (B6). Its password goes without TLS to a host that is not a loopback
    // address.
    if text(c, "storage.postgres.tls_mode") == Some("disable")
        && let Some(host) = text(c, "storage.postgres.owner.host")
        && !is_loopback_host(host)
    {
        out.push(warning(
            "storage.postgres.owner.host",
            "storage.postgres.tls_mode is disable for storage.postgres.owner.host, which is not a loopback address."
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
    // W8: a `postgres` block without TLS to a host that is not a loopback address.
    tls_disabled_warnings(
        c,
        "postgres",
        |label| text_in(c, label, "postgres.host").is_some_and(|h| !is_loopback_host(h)),
        ".",
        &mut out,
    );
    // W9: the URI of a `mongodb` block has no TLS, and a host that is not a loopback address or a Unix socket. One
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
    // W10: the block `geomap` (13.12c). Each viewer contacts the tile host.
    if let Some(tile) = &stage.geomap_tile {
        out.push(warning("geomap.tile_url", super::geomap::w10_message(tile)));
    }
    // W8 and W11: a `kafka` block without TLS, or without a login, and with a broker whose host is not a loopback
    // address. One such broker is enough. A host name is compared without case.
    let remote_broker = |label: &str| match c.get_in(label, "kafka.brokers").map(|k| &k.value) {
        Some(Value::List(items)) => items.iter().any(|item| match item {
            Value::Str(text) => parse_host_port(text).is_some_and(|(h, _)| !is_loopback_host(&h.to_ascii_lowercase())),
            _ => false,
        }),
        _ => false,
    };
    tls_disabled_warnings(c, "kafka", remote_broker, ".", &mut out);
    for label in c.labels("kafka") {
        if text_in(c, label, "kafka.sasl_mechanism") == Some("none") && remote_broker(label) {
            let key = format!("kafka {}.sasl_mechanism", quote(label));
            out.push(warning(
                &key,
                format!("{key} is none for a host that is not a loopback address: the broker sees no user."),
            ));
        }
    }
    // W4, W12 and W13: a `prometheus` block without TLS, without a flags check, or without a credential. W4 and W13
    // apply to a host that is not a loopback address. Each warning has its own pass, in the order of 13.15.
    let remote_url = |label: &str| {
        stage
            .urls
            .get(&format!("prometheus {}.url", quote(label)))
            .map(|(url, _)| (url.https, !is_loopback_host(&url.host)))
    };
    url_without_tls_warnings(c, stage, "prometheus", &mut out);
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
    // W8: a `mysql` block without TLS to a host that is not a loopback address. A host name is compared without case.
    tls_disabled_warnings(
        c,
        "mysql",
        |label| text_in(c, label, "mysql.host").is_some_and(|h| !is_loopback_host(&h.to_ascii_lowercase())),
        ".",
        &mut out,
    );
    // W14: the URI of a `mongodb` block turns off the check of the certificate and of the host name (8b.4). The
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
    // W15 and W8: a `redis` block that skips the check of the account, or that has no TLS to a host that is not a
    // loopback address. A host name is compared without case.
    for label in c.labels("redis") {
        if text_in(c, label, "redis.account_check") == Some("none") {
            let key = format!("redis {}.account_check", quote(label));
            out.push(warning(&key, format!("{key} is none: the probe does not check that the account only reads.")));
        }
    }
    tls_disabled_warnings(
        c,
        "redis",
        |label| text_in(c, label, "redis.host").is_some_and(|h| !is_loopback_host(&h.to_ascii_lowercase())),
        ": the password and the values cross the network in clear text.",
        &mut out,
    );
    if alerting_on {
        alerting_warnings(c, stage, &mut out);
    }
    out
}

/// W17 to W20 (29.9), in the order of the table. W16 comes after W1.
fn alerting_warnings(c: &Checked, stage: &Stage2, out: &mut Vec<Warning>) {
    let integer = |path: &str| match c.get(path).map(|k| &k.value) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    // W17: the cells of the runs can take more than the memory budget of the results.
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
    // W18: the link of each message opens the page in clear text.
    if let Some((url, _)) = stage.urls.get("alerting.public_url")
        && !url.https
        && !is_loopback_host(&url.host)
    {
        out.push(warning(
            "alerting.public_url",
            "alerting.public_url has no TLS to a host that is not a loopback address: the link of each message opens the page in clear text.".to_string(),
        ));
    }
    // W19: no channel, so no message.
    if c.labels("channel").is_empty() {
        out.push(warning(
            "alerting.enabled",
            "alerting.enabled is true and the file has no channel block: Hune records the incidents and sends no message."
                .to_string(),
        ));
    }
    // W5 and W6: the state database without TLS, with the same rules as for `storage.postgres`. The owner connection
    // has its own host, and its password goes without TLS to a host that is not a loopback address.
    if text(c, "alerting.postgres.tls_mode") == Some("disable") {
        if text(c, "alerting.postgres.host").is_some_and(|host| !is_loopback_host(host)) {
            out.push(warning(
                "alerting.postgres.tls_mode",
                "alerting.postgres.tls_mode is disable for a host that is not a loopback address.".to_string(),
            ));
        }
        if text(c, "alerting.postgres.owner.host").is_some_and(|host| !is_loopback_host(host)) {
            out.push(warning(
                "alerting.postgres.owner.host",
                "alerting.postgres.tls_mode is disable for alerting.postgres.owner.host, which is not a loopback address."
                    .to_string(),
            ));
        }
    }
    // W20: a channel with an `http` URL to a host that is not a loopback address (28.2 rule 11, T193, B3). One line for
    // each such channel, in the order of the file.
    for label in c.labels("channel") {
        if let Some(PlainChannel { url_key, url: Some(url), .. }) = plain_channel(c, stage, label)
            && !url.https
            && !is_loopback_host(&url.host)
        {
            let key = format!("channel {}.{url_key}", quote(label));
            out.push(warning(
                &key,
                format!(
                    "{key} has the scheme http for a host that is not a loopback address: the credential of the channel and each message cross the network in clear text."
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
