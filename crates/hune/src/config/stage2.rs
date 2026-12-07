// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stage 2 of the checks (13.13, 13.19): the checks of the values after the key table.
//!
//! The values from `_env` and `_file` get the same checks as the values of the file. The
//! engine gives the final value of each key.

use std::collections::HashMap;

use hclconf::{Checked, ConfigError, ResolvedKey, Value};

use super::ReadMode;
use super::ca::{read_ca_file, read_client_cert_file, read_key_file};
use super::client_key::check_client_key;
use super::pubkeys::{ParsedKey, PublicKeyInfo, parse_public_key_set};
use super::url::{
    ChannelPath, ChannelScheme, HttpUrl, PUBLIC_URL_RULE, channel_url_rule, parse_channel_url, parse_http_url,
    parse_prom_url, parse_public_url, rule_text,
};
use crate::access::{PepInputs, SourceInfo};

/// What stage 2 reads and keeps for the typed configuration.
#[derive(Debug, Default)]
pub struct Stage2 {
    /// The bytes of each CA file, by the key path of the `ca_file` key. The bytes of each file of
    /// `clickhouse "<id>".client_cert_file` are here too, by the path of that key.
    pub ca: HashMap<String, Vec<u8>>,
    /// The keys of `access.identity.public_keys`.
    pub public_keys: Vec<PublicKeyInfo>,
    /// The same keys with their SPKI PEM blocks, for the PEP (11.10).
    pub key_set: Vec<ParsedKey>,
    /// Each checked URL with its path, by key path.
    pub urls: HashMap<String, (HttpUrl, String)>,
    /// The parts of `geomap.tile_url` (13.12c), parsed one time. The policy of 12.8 and the session use them.
    pub geomap_tile: Option<super::geomap::TileUrl>,
    /// Each checked `mongodb "<id>".uri`, by key path (8b.4, 13.13). A read mode that did not read the value, or did
    /// not check the block, has no entry.
    pub mongo_uris: HashMap<String, MongoUriChecked>,
}

/// A URI of a `mongodb` block after the checks of 13.13, with the bytes of its files.
#[derive(Debug, Clone)]
pub struct MongoUriChecked {
    /// The facts that the parser of the driver gave.
    pub uri: hune_source::MongoUri,
    /// The bytes of the file of `tlsCAFile`. `None` when the URI has no such option, or when the read mode reads no CA
    /// file (13.18).
    pub ca_pem: Option<Vec<u8>>,
    /// The bytes of the file of `tlsCertificateKeyFile`, with the same rule.
    pub key_pem: Option<Vec<u8>>,
}

/// The parser of the driver (8b.4). A build with no driver refuses each `mongodb` block before this check (8b.2).
#[cfg(feature = "mongo-driver")]
fn parse_mongo_uri(text: &str) -> Result<hune_source::MongoUri, String> {
    hune_source::parse_mongo_uri(text)
}

#[cfg(not(feature = "mongo-driver"))]
fn parse_mongo_uri(_text: &str) -> Result<hune_source::MongoUri, String> {
    Err("this build has no MongoDB driver".to_owned())
}

/// The check 1 of `mongodb "<id>".uri` (13.13): a value in the file holds no secret. Each read mode runs it, as the
/// engine refuses a secret in clear text in each mode (13.5).
fn mongo_uri_secret_in_file(key: &ResolvedKey) -> Option<String> {
    if key.source != hclconf::Source::File {
        return None;
    }
    hune_source::mongo_uri::secret_part(text_of(key)).map(|part| {
        format!("expected a URI with no secret in clear text; give it with `uri_file` or `uri_env`, found {part} (value hidden)")
    })
}

/// The other checks of `mongodb "<id>".uri` (13.13), in their order. The parser of the driver reads the URI, and the
/// files of `tlsCAFile` and `tlsCertificateKeyFile` are read and checked, when the read mode reads CA files (13.18).
/// Each message shows the URI with its secret parts hidden.
fn check_mongo_uri(key: &ResolvedKey, mode: ReadMode) -> Result<MongoUriChecked, String> {
    let uri = parse_mongo_uri(text_of(key))?;
    let mut checked = MongoUriChecked { uri, ca_pem: None, key_pem: None };
    if mode.reads_ca_files() {
        if let Some(path) = &checked.uri.tls_ca_file {
            let path = path.display().to_string();
            checked.ca_pem = Some(read_ca_file(&path).map_err(|m| format!("{m} (option tlsCAFile)"))?);
        }
        if let Some(path) = &checked.uri.tls_certificate_key_file {
            let path = path.display().to_string();
            checked.key_pem = Some(read_key_file(&path).map_err(|m| format!("{m} (option tlsCertificateKeyFile)"))?);
        }
    }
    Ok(checked)
}

/// The names that `access.identity.header` cannot take, in lower case (13.11).
const FORBIDDEN_HEADERS: [&str; 6] =
    ["authorization", "proxy-authorization", "cookie", "host", "content-type", "content-length"];

fn quote(text: &str) -> String {
    hclconf::value::json_string(text)
}

fn text_of(key: &ResolvedKey) -> &str {
    match &key.value {
        Value::Str(s) => s,
        _ => "",
    }
}

/// The label rule of 13.12: `^[a-z0-9][a-z0-9-]{0,39}$`.
pub fn valid_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 40
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// The rule of `postgres "<id>".search_path` (13.13): 1 to 8 names separated by `,` with no blank. A
/// name matches `^[a-z_][a-z0-9_]{0,62}$`, does not start with `pg_temp` and is not repeated.
pub fn valid_search_path(text: &str) -> bool {
    let names: Vec<&str> = text.split(',').collect();
    if text.len() > 256 || names.len() > 8 {
        return false;
    }
    let valid = |name: &&str| {
        let bytes = name.as_bytes();
        !bytes.is_empty()
            && bytes.len() <= 63
            && (bytes[0].is_ascii_lowercase() || bytes[0] == b'_')
            && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
            && !name.starts_with("pg_temp")
    };
    names.iter().all(valid) && names.iter().enumerate().all(|(i, n)| !names[..i].contains(n))
}

/// The name of the default database of a `mysql` block: `^[A-Za-z0-9_]{1,64}$` (13.12e).
pub fn valid_mysql_database(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty() && bytes.len() <= 64 && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

/// The name of a MongoDB database in `databases`: `^[A-Za-z0-9_-]{1,63}$` (13.12b).
pub fn valid_mongo_database(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

/// The name of a collection: `^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$`, and not a name that starts with
/// `system.` (13.12b).
pub fn valid_mongo_collection(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 100
        && (bytes[0].is_ascii_alphanumeric() || bytes[0] == b'_')
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        && !text.starts_with("system.")
}

/// One item of `kafka "<id>".brokers` (13.13): `host:port`. The host is a DNS name or an IPv4
/// address, or an IPv6 address in brackets. The port is a whole number from 1 to 65535 with no
/// leading zero. The result is the host, without the brackets, and the port. A text that starts with
/// `/`, or that holds `://`, `@`, `?` or a blank, has no valid form, so it gives `None`.
pub fn parse_host_port(item: &str) -> Option<(String, u16)> {
    let (host, port) = if let Some(rest) = item.strip_prefix('[') {
        let (inner, after) = rest.split_once(']')?;
        let port = after.strip_prefix(':')?;
        inner.parse::<std::net::Ipv6Addr>().ok()?;
        (inner, port)
    } else {
        let (host, port) = item.rsplit_once(':')?;
        if !(hclconf::kinds::is_dns_name(host) || host.parse::<std::net::Ipv4Addr>().is_ok()) {
            return None;
        }
        (host, port)
    };
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) || (port.len() > 1 && port.starts_with('0')) {
        return None;
    }
    match port.parse::<u16>() {
        Ok(n) if n >= 1 => Some((host.to_string(), n)),
        _ => None,
    }
}

/// The key that makes two hosts of a list equal: an IP address by its value, a name without case
/// (13.13).
fn host_identity(host: &str) -> String {
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => ip.to_string(),
        Err(_) => host.to_ascii_lowercase(),
    }
}

/// Check the items of a list of `mongodb "<id>"` (13.13): each item has the form `rule_text` and
/// no item repeats. The result is the first problem.
fn check_mongo_list(key: &ResolvedKey) -> Option<String> {
    let Value::List(items) = &key.value else { return None };
    let (valid, rule): (fn(&str) -> bool, &str) = match key.path {
        "mongodb.databases" => (valid_mongo_database, "^[A-Za-z0-9_-]{1,63}$"),
        _ => (valid_mongo_collection, "^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$ and not starting with system."),
    };
    let mut seen: Vec<String> = Vec::new();
    for item in items {
        let Value::Str(text) = item else { continue };
        if !valid(text) {
            return Some(format!("expected an item that matches {rule}, found {}", quote(text)));
        }
        let identity = text.clone();
        if seen.contains(&identity) {
            return Some(format!("expected a list with no repeated item, found {} more than once", quote(text)));
        }
        seen.push(identity);
    }
    None
}

/// The rule of a Kafka topic name in `topics`: `^[A-Za-z0-9._-]{1,249}$` (13.12d).
pub fn valid_kafka_topic(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 249
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The rule of a consumer group name in `groups`: `^[A-Za-z0-9._:-]{1,249}$` (13.12d).
pub fn valid_kafka_group(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 249
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// The rule of `kafka "<id>".client_id`: `^[A-Za-z0-9._-]{1,64}$` (13.12d).
pub fn valid_kafka_client_id(text: &str) -> bool {
    text.len() <= 64 && valid_kafka_topic(text)
}

/// Check the items of a list of `kafka "<id>"` (13.13): each item has its form and no item repeats. The items of
/// `brokers` have the form `host:port` and compare by host without case and by port. The items of `topics` and
/// `groups` compare exactly. The result is the first problem.
fn check_kafka_list(key: &ResolvedKey) -> Option<String> {
    let Value::List(items) = &key.value else { return None };
    let mut seen: Vec<String> = Vec::new();
    for item in items {
        let Value::Str(text) = item else { continue };
        let identity = match key.path {
            "kafka.brokers" => {
                let Some((host, port)) = parse_host_port(text) else {
                    return Some(format!(
                        "expected an item that matches host:port, with an IPv6 address in brackets and a port from 1 to 65535, found {}",
                        quote(text)
                    ));
                };
                format!("{}:{port}", host_identity(&host))
            }
            "kafka.topics" => {
                if !valid_kafka_topic(text) {
                    return Some(format!(
                        "expected an item that matches ^[A-Za-z0-9._-]{{1,249}}$, found {}",
                        quote(text)
                    ));
                }
                if text == "." || text == ".." {
                    return Some(format!("expected a topic that is not \".\" or \"..\", found {}", quote(text)));
                }
                if text.starts_with("__") {
                    return Some(format!("expected a topic that does not start with \"__\", found {}", quote(text)));
                }
                text.clone()
            }
            _ => {
                if !valid_kafka_group(text) {
                    return Some(format!(
                        "expected an item that matches ^[A-Za-z0-9._:-]{{1,249}}$, found {}",
                        quote(text)
                    ));
                }
                text.clone()
            }
        };
        if seen.contains(&identity) {
            return Some(format!("expected a list with no repeated item, found {} more than once", quote(text)));
        }
        seen.push(identity);
    }
    None
}

/// Check `redis "<id>".host` (13.13): a DNS name or an IP address. An IPv6 address has no brackets. A text that
/// starts with `/`, or that holds `://`, `@`, `?` or a blank, is refused. A text with `:` is refused, except an IPv6
/// address. Thus no key can name a Unix socket, a URL or a port. The result is the problem.
pub fn check_redis_host(text: &str) -> Option<String> {
    if text.parse::<std::net::Ipv6Addr>().is_ok() {
        return None;
    }
    let bad = text.starts_with('/')
        || text.contains("://")
        || text.contains(['@', '?', ':'])
        || text.chars().any(char::is_whitespace);
    bad.then(|| {
        format!(
            "expected a DNS name or an IP address that does not start with \"/\" and holds none of \"://\", \"@\", \"?\" and a blank, and a \":\" only in an IPv6 address with no brackets, found {}",
            quote(text)
        )
    })
}

/// Check `redis "<id>".user` (13.13), after the read of `_env` and `_file`: 1 to 128 bytes from `!` to `~`, and not
/// `default`. Each client that sends no login is the user `default` (8f.14). The result is the problem.
fn check_redis_user(text: &str) -> Option<String> {
    if text == "default" {
        return Some(format!("expected an ACL user other than \"default\", found {}", quote(text)));
    }
    let valid = (1..=128).contains(&text.len()) && text.bytes().all(|b| (b'!'..=b'~').contains(&b));
    (!valid).then(|| format!("expected an ACL user of 1 to 128 bytes from \"!\" to \"~\", found {}", quote(text)))
}

/// Check the items of `redis "<id>".keys` and `redis "<id>".redact` (13.13): each item is a key pattern of 7.83 and
/// no item repeats (exact, case-sensitive). The items of `keys` need a prefix of 1 byte or more. The result is the
/// first problem.
fn check_redis_patterns(key: &ResolvedKey) -> Option<String> {
    let Value::List(items) = &key.value else { return None };
    let usage = if key.path == "redis.keys" {
        hune_core::redis::PatternUse::Keys
    } else {
        hune_core::redis::PatternUse::Redact
    };
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for item in items {
        let Value::Str(text) = item else { continue };
        if let Err(error) = hune_core::redis::KeyPattern::parse(text, usage) {
            return Some(error.to_string());
        }
        if !seen.insert(text.as_str()) {
            return Some(format!("expected a list with no repeated item, found {} more than once", quote(text)));
        }
    }
    None
}

/// Check the items of `clickhouse "<id>".adhoc_columns` (13.13): each item is a plain column name
/// `^[A-Za-z_][A-Za-z0-9_]{0,63}$` and no item repeats (exact, case-sensitive). The result is the first problem.
fn check_adhoc_columns(key: &ResolvedKey) -> Option<String> {
    let Value::List(items) = &key.value else { return None };
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for item in items {
        let Value::Str(text) = item else { continue };
        if !valid_identifier(text) {
            return Some(format!(
                "expected an item that matches ^[A-Za-z_][A-Za-z0-9_]{{0,63}}$, found {}",
                quote(text)
            ));
        }
        if !seen.insert(text.as_str()) {
            return Some(format!("expected a list with no repeated item, found {} more than once", quote(text)));
        }
    }
    None
}

/// A ClickHouse identifier: `^[A-Za-z_][A-Za-z0-9_]{0,63}$` (13.12).
pub fn valid_identifier(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
        && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

/// A header name of RFC 9110: 1 to 64 token characters.
pub fn valid_header_token(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// The names that `prometheus "<id>".header_name` cannot take, in lower case (13.13): a name that Hune sets or that the
/// transport owns. Each name that starts with `proxy-` or `x-forwarded-` is refused too.
const PROM_FORBIDDEN_HEADERS: [&str; 17] = [
    "host",
    "authorization",
    "proxy-authorization",
    "content-type",
    "content-length",
    "transfer-encoding",
    "te",
    "trailer",
    "connection",
    "keep-alive",
    "upgrade",
    "expect",
    "accept",
    "accept-encoding",
    "user-agent",
    "cookie",
    "forwarded",
];

/// True when Hune sets the header, or the transport owns it, so `header_name` cannot name it (13.13). The comparison
/// ignores the case.
pub fn is_forbidden_prom_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PROM_FORBIDDEN_HEADERS.contains(&lower.as_str()) || lower.starts_with("proxy-") || lower.starts_with("x-forwarded-")
}

/// A token of RFC 6750 (13.13): `[A-Za-z0-9._~+/-]`, then 0 or more `=`. The length is a matter of the key table.
pub fn valid_bearer_token(text: &str) -> bool {
    let body = text.trim_end_matches('=');
    !body.is_empty()
        && body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'-'))
}

/// The value of `prometheus "<id>".header_value` (13.12p): visible ASCII characters and spaces, with no space at
/// either end.
pub fn valid_header_value(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|b| (0x20..=0x7e).contains(&b))
        && !text.starts_with(' ')
        && !text.ends_with(' ')
}

/// True when a header name cannot be the header of a webhook channel (29.7): a name of the list of
/// `prometheus "<id>".header_name`, except `Authorization`, and `Idempotency-Key`. The comparison ignores the case.
pub fn is_forbidden_channel_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (is_forbidden_prom_header(name) && lower != "authorization") || lower == "idempotency-key"
}

/// `channel "<name>".chat_id` (29.7): `^-?[0-9]{1,20}$` or `^@[A-Za-z0-9_]{5,32}$`.
pub fn valid_chat_id(text: &str) -> bool {
    if let Some(name) = text.strip_prefix('@') {
        return (5..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    }
    let digits = text.strip_prefix('-').unwrap_or(text);
    (1..=20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// `channel "<name>".channel_id` (29.7): `^[0-9]{1,20}$`.
pub fn valid_channel_id(text: &str) -> bool {
    (1..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

/// `channel "<name>".group` (29.5): 1 to 64 characters of `a-z`, `0-9`, `-` and `_`.
pub fn valid_portal_group(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The host of an SMTP server (29.7): a DNS name whose last label is not all digits. The result is the problem.
pub fn check_smtp_host(text: &str) -> Option<String> {
    if text.parse::<std::net::IpAddr>().is_ok() {
        return Some(format!("expected a DNS name, not an IP address, found {}", quote(text)));
    }
    let last_all_digits = text.rsplit('.').next().is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()));
    (!hclconf::kinds::is_dns_name(text) || last_all_digits).then(|| {
        format!(
            "expected a DNS name of labels of 1 to 63 characters of A-Z a-z 0-9 -, with no \"-\" at either end and a last label that is not all digits, found {}",
            quote(text)
        )
    })
}

/// The rule text of an address of `from` and `to` (29.7).
const ADDRESS_RULE: &str = "an address with one \"@\", 3 to 254 bytes of printable ASCII with no space and none of < > , ; : \" \\ ( ) [ ], a text before the \"@\" and a DNS name after it";

/// An address of `channel "<name>".from` and `to` (29.7): one `@`, 3 to 254 bytes of printable ASCII with no space and
/// none of `< > , ; : " \ ( ) [ ]`. The part after `@` is a DNS name of the rule of `smtp_host`. The part before `@` is
/// not empty.
pub fn valid_address(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else { return false };
    (3..=254).contains(&text.len())
        && text.bytes().all(|b| (0x21..=0x7e).contains(&b) && !b"<>,;:\"\\()[]".contains(&b))
        && !local.is_empty()
        && !domain.contains('@')
        && check_smtp_host(domain).is_none()
}

/// Check the items of `channel "<name>".to` (29.7): each item is an address and no item repeats (exact). The result is
/// the first problem.
fn check_addresses(key: &ResolvedKey) -> Option<String> {
    let Value::List(items) = &key.value else { return None };
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for item in items {
        let Value::Str(text) = item else { continue };
        if !valid_address(text) {
            return Some(format!("expected {ADDRESS_RULE}, found {}", quote(text)));
        }
        if !seen.insert(text.as_str()) {
            return Some(format!("expected a list with no repeated item, found {} more than once", quote(text)));
        }
    }
    None
}

/// The checks of 29.7 for a key of the block `alerting` or of a `channel` block. The result is the problem. The CA file
/// is not here: the read mode decides if stage 2 reads it.
///
/// `base_url` of the type `portal` and `url` of the type `webhook` accept `http` too (28.2 rule 3). Stage 2 keeps them
/// in `Stage2::urls` for C40 and W20 (B3: the scheme is the choice of the clear text).
fn check_alerting_key(key: &ResolvedKey, checked: &Checked, stage: &mut Stage2) -> Option<String> {
    let text = text_of(key);
    let channel_type = key.label.as_deref().and_then(|label| match &checked.get_in(label, "channel.type")?.value {
        Value::Str(t) => Some(t.as_str()),
        _ => None,
    });
    let url = |stage: &mut Stage2, path: ChannelPath, scheme: ChannelScheme| -> Option<String> {
        if let Some(parsed) = parse_channel_url(text, path, scheme) {
            if scheme == ChannelScheme::HttpsOrHttp {
                stage.urls.insert(key.display.clone(), (parsed, String::new()));
            }
            return None;
        }
        // A value of `_env` or `_file` can hold a token: show only its source (13.20).
        let rule = channel_url_rule(path, scheme);
        Some(if key.secret {
            format!("expected {rule}, found {}", hclconf::secret::HIDDEN)
        } else if key.source == hclconf::Source::File {
            format!("expected {rule}, found {}", quote(text))
        } else {
            format!("expected {rule}, found {} from {}", hclconf::secret::HIDDEN, key.source.text())
        })
    };
    match key.path {
        "alerting.public_url" => match parse_public_url(text) {
            Some(parsed) => {
                stage.urls.insert(key.display.clone(), parsed);
                None
            }
            None => Some(format!("expected {PUBLIC_URL_RULE}, found {}", quote(text))),
        },
        "channel.label" => (!(1..=60).contains(&text.chars().count())).then(|| {
            format!("expected a text of 1 to 60 characters with no control character, found {}", quote(text))
        }),
        "channel.base_url" if channel_type == Some("portal") => {
            url(stage, ChannelPath::None, ChannelScheme::HttpsOrHttp)
        }
        // The bot form of `discord` needs a path with the version of the API, and no `/` at its end: Hune adds
        // `/channels/<id>/messages` to it.
        "channel.base_url" if channel_type == Some("discord") && text.ends_with('/') => Some(format!(
            "expected {}, found {}",
            channel_url_rule(ChannelPath::Necessary, ChannelScheme::Https),
            quote(text)
        )),
        "channel.base_url" if channel_type == Some("discord") => {
            url(stage, ChannelPath::Necessary, ChannelScheme::Https)
        }
        "channel.base_url" => url(stage, ChannelPath::None, ChannelScheme::Https),
        "channel.channel_id" => (!valid_channel_id(text))
            .then(|| format!("expected a channel id that matches ^[0-9]{{1,20}}$, found {}", quote(text))),
        "channel.url" => url(stage, ChannelPath::Optional, ChannelScheme::HttpsOrHttp),
        "channel.webhook_url" => url(stage, ChannelPath::Necessary, ChannelScheme::Https),
        "channel.chat_id" => (!valid_chat_id(text)).then(|| {
            format!("expected a chat id that matches ^-?[0-9]{{1,20}}$ or ^@[A-Za-z0-9_]{{5,32}}$, found {}", quote(text))
        }),
        "channel.api_key" => {
            (!text.starts_with("api_")).then(|| "expected a key that starts with api_, found (value hidden)".to_string())
        }
        "channel.group" => (!valid_portal_group(text))
            .then(|| format!("expected a text that matches ^[a-z0-9_-]{{1,64}}$, found {}", quote(text))),
        "channel.header_name" => {
            if !valid_header_token(text) {
                Some(format!(
                    "expected a header name of 1 to 64 bytes of the token characters of RFC 9110, found {}",
                    quote(text)
                ))
            } else if is_forbidden_channel_header(text) {
                Some(format!("expected a header name that Hune does not set, found {}", quote(text)))
            } else {
                None
            }
        }
        "channel.header_value" => (!valid_header_value(text)).then(|| {
            "expected 1 to 4096 bytes of visible ASCII characters and spaces, with no space at either end, found (value hidden)"
                .to_string()
        }),
        "channel.smtp_host" => check_smtp_host(text),
        "channel.from" => {
            (!valid_address(text)).then(|| format!("expected {ADDRESS_RULE}, found {}", quote(text)))
        }
        "channel.to" => check_addresses(key),
        _ => None,
    }
}

/// The filesystem check of `alerting.state_path` (C48): the parent directory exists, and the path is not a directory.
/// The check never creates a file. It returns the reason, or `None` when the path can hold the file.
fn state_path_problem(path: &str) -> Option<String> {
    let path = std::path::Path::new(path);
    let parent = path.parent()?;
    match std::fs::metadata(parent) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Some(format!("{} is not a directory", quote(&parent.display().to_string()))),
        Err(e) => {
            return Some(format!("cannot read the directory {}: {}", quote(&parent.display().to_string()), e.kind()));
        }
    }
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Some("the path is a directory".to_owned()),
        _ => None,
    }
}

fn canonical_path(path: &str) -> bool {
    path == "/"
        || (path.starts_with('/')
            && !path.ends_with('/')
            && path[1..].split('/').all(|s| !s.is_empty() && s != "." && s != ".."))
}

/// Run the checks of stage 2 that the read mode asks for (13.18). The list holds every error,
/// in the order of the file.
///
/// A key that the mode does not check gets no check. If it is a URL that the file gives, stage 2
/// still parses it without a message, so the contradiction checks that need the scheme can run.
pub fn run(checked: &Checked, mode: ReadMode) -> Result<Stage2, Vec<ConfigError>> {
    let mut errors: Vec<ConfigError> = Vec::new();
    let mut stage = Stage2::default();
    for key in checked.keys() {
        if key.path == "mongodb.uri"
            && let Some(message) = mongo_uri_secret_in_file(key)
        {
            errors.push(ConfigError::at(key.display.clone(), message, key.line));
            continue;
        }
        if !mode.checks_key(key) {
            if key.is_read()
                && matches!(key.path, "telemetry.otlp_endpoint" | "clickhouse.url" | "access.pdp.url")
                && let Some(parsed) = parse_http_url(text_of(key), key.path == "access.pdp.url")
            {
                stage.urls.insert(key.display.clone(), parsed);
            }
            if key.is_read()
                && key.path == "prometheus.url"
                && let Ok(parsed) = parse_prom_url(text_of(key))
            {
                stage.urls.insert(key.display.clone(), parsed);
            }
            continue;
        }
        let mut problem: Option<String> = None;
        let mut fail = |message: String| problem = Some(message);
        let text = text_of(key);
        match key.path {
            "storage.volume.path" | "storage.postgres.seed_path" | "alerting.state_path" => {
                if !canonical_path(text) {
                    fail(format!(
                        "expected an absolute canonical path with no \".\", \"..\" or empty segment and no last \"/\", found {}",
                        quote(text)
                    ));
                } else if key.path == "alerting.state_path"
                    && mode.checks_paths()
                    && let Some(reason) = state_path_problem(text)
                {
                    fail(format!(
                        "expected a file path whose parent directory exists, found {} ({reason})",
                        quote(text)
                    ));
                }
            }
            "access.identity.header" => {
                if !valid_header_token(text) {
                    fail(format!(
                        "expected a header name of 1 to 64 token characters (RFC 9110), found {}",
                        quote(text)
                    ));
                } else if FORBIDDEN_HEADERS.contains(&text.to_ascii_lowercase().as_str()) {
                    fail(format!(
                        "expected a header name other than Authorization, Proxy-Authorization, Cookie, Host, Content-Type and Content-Length, found {}",
                        quote(text)
                    ));
                }
            }
            "access.identity.public_keys" => match parse_public_key_set(text) {
                Ok(keys) => {
                    stage.public_keys = keys.iter().map(|k| k.info.clone()).collect();
                    stage.key_set = keys;
                }
                Err(message) => fail(message),
            },
            "access.identity.max_age"
            | "access.identity.clock_skew"
            | "clickhouse.max_execution_time"
            | "postgres.max_execution_time"
            | "mongodb.max_execution_time"
            | "kafka.max_execution_time"
            | "prometheus.max_execution_time"
            | "mysql.max_execution_time"
            | "redis.max_execution_time" => {
                if let Value::DurationMs(ms) = key.value
                    && ms % 1000 != 0
                {
                    fail(format!(
                        "expected a whole number of seconds, found {}",
                        quote(&hclconf::value::format_duration(ms))
                    ));
                }
            }
            "telemetry.otlp_endpoint" | "clickhouse.url" | "access.pdp.url" => {
                let allow_path = key.path == "access.pdp.url";
                match parse_http_url(text, allow_path) {
                    Some(parsed) => {
                        stage.urls.insert(key.display.clone(), parsed);
                    }
                    None => fail(format!("expected {}, found {}", rule_text(allow_path), quote(text))),
                }
            }
            "prometheus.url" => match parse_prom_url(text) {
                Ok(parsed) => {
                    stage.urls.insert(key.display.clone(), parsed);
                }
                Err(message) => fail(message),
            },
            "prometheus.user" => {
                if text.contains(':') {
                    fail(format!(
                        "expected a text of 1 to 255 bytes with no control character and no \":\", found {}",
                        quote(text)
                    ));
                }
            }
            "prometheus.token" => {
                if !valid_bearer_token(text) {
                    fail(
                        "expected 1 to 4096 bytes of the characters of the token of RFC 6750 ([A-Za-z0-9._~+/-], then 0 or more \"=\"), found (value hidden)"
                            .to_string(),
                    );
                }
            }
            "prometheus.header_name" => {
                if !valid_header_token(text) {
                    fail(format!(
                        "expected a header name of 1 to 64 bytes of the token characters of RFC 9110, found {}",
                        quote(text)
                    ));
                } else if is_forbidden_prom_header(text) {
                    fail(format!("expected a header name that Hune does not set, found {}", quote(text)));
                }
            }
            "prometheus.header_value" => {
                if !valid_header_value(text) {
                    fail(
                        "expected 1 to 1024 bytes of visible ASCII characters and spaces, with no space at either end, found (value hidden)"
                            .to_string(),
                    );
                }
            }
            "clickhouse.label" | "postgres.label" | "mongodb.label" | "kafka.label" | "prometheus.label"
            | "mysql.label" | "redis.label" => {
                let chars = text.chars().count();
                if !(1..=60).contains(&chars) {
                    fail(format!(
                        "expected a text of 1 to 60 characters with no control character, found {}",
                        quote(text)
                    ));
                }
            }
            "clickhouse.database" => {
                if !valid_identifier(text) {
                    fail(format!(
                        "expected a ClickHouse identifier that matches ^[A-Za-z_][A-Za-z0-9_]{{0,63}}$, found {}",
                        quote(text)
                    ));
                }
            }
            "postgres.search_path" => {
                if !valid_search_path(text) {
                    fail(format!(
                        "expected 1 to 8 names separated by \",\" with no blank, each one matching ^[a-z_][a-z0-9_]{{0,62}}$, none starting with pg_temp and none repeated, found {}",
                        quote(text)
                    ));
                }
            }
            // A build with no driver refuses the block below, so its URI gets no check (8b.2).
            "mongodb.uri" if mode.checks_driver() && super::has_mongo_driver() => match check_mongo_uri(key, mode) {
                Ok(checked) => {
                    stage.mongo_uris.insert(key.display.clone(), checked);
                }
                Err(message) => fail(message),
            },
            "mongodb.databases" | "mongodb.collections" => {
                if let Some(message) = check_mongo_list(key) {
                    fail(message);
                }
            }
            "kafka.brokers" | "kafka.topics" | "kafka.groups" => {
                if let Some(message) = check_kafka_list(key) {
                    fail(message);
                }
            }
            "mysql.database" => {
                if !valid_mysql_database(text) {
                    fail(format!("expected a text that matches ^[A-Za-z0-9_]{{1,64}}$, found {}", quote(text)));
                }
            }
            "kafka.client_id" => {
                if !valid_kafka_client_id(text) {
                    fail(format!("expected a text that matches ^[A-Za-z0-9._-]{{1,64}}$, found {}", quote(text)));
                }
            }
            "redis.host" => {
                if let Some(message) = check_redis_host(text) {
                    fail(message);
                }
            }
            "redis.user" => {
                if let Some(message) = check_redis_user(text) {
                    fail(message);
                }
            }
            "redis.keys" | "redis.redact" => {
                if let Some(message) = check_redis_patterns(key) {
                    fail(message);
                }
            }
            "clickhouse.adhoc_columns" => {
                if let Some(message) = check_adhoc_columns(key) {
                    fail(message);
                }
            }
            "geomap.tile_url" => match super::geomap::parse_tile_url(text) {
                Ok(tile) => stage.geomap_tile = Some(tile),
                Err(reason) => {
                    fail(format!("expected {} ({reason}), found {}", super::geomap::TILE_URL_RULE, quote(text)))
                }
            },
            "geomap.attribution" => {
                if let Err(reason) = super::geomap::check_attribution(text) {
                    fail(format!("expected {} ({reason}), found {}", super::geomap::ATTRIBUTION_RULE, quote(text)));
                }
            }
            // 13.18: `check-files` reads no CA file.
            path if (path.ends_with(".ca_file") || path == "clickhouse.client_cert_file") && !mode.reads_ca_files() => {
            }
            // 29.12: a command other than `serve`, `check-config` and `print-config` does not read the CA file of the
            // channels, and does not read the CA file of the state database.
            "alerting.ca_file" | "alerting.postgres.ca_file" if mode != ReadMode::All => {}
            // The other keys of `alerting.postgres` have the checks of the same keys of `storage.postgres` (29.7): the
            // engine checks the host and the server name, and the arm of the CA files reads the CA file.
            path if (path.starts_with("alerting.")
                && path != "alerting.ca_file"
                && !path.starts_with("alerting.postgres."))
                || path.starts_with("channel.") =>
            {
                if let Some(message) = check_alerting_key(key, checked, &mut stage) {
                    fail(message);
                }
            }
            "telemetry.ca_file"
            | "alerting.ca_file"
            | "alerting.postgres.ca_file"
            | "access.pdp.ca_file"
            | "storage.postgres.ca_file"
            | "clickhouse.ca_file"
            | "postgres.ca_file"
            | "kafka.ca_file"
            | "prometheus.ca_file"
            | "mysql.ca_file"
            | "redis.ca_file" => match read_ca_file(text) {
                Ok(bytes) => {
                    stage.ca.insert(key.display.clone(), bytes);
                }
                Err(message) => fail(message),
            },
            "clickhouse.client_cert_file" => match read_client_cert_file(text) {
                Ok(bytes) => {
                    stage.ca.insert(key.display.clone(), bytes);
                }
                Err(message) => fail(message),
            },
            // The key is a secret: no message of the check holds a byte of it (13.13).
            "clickhouse.client_key" => {
                if let Err(message) = check_client_key(text) {
                    fail(message);
                }
            }
            _ => {}
        }
        if let Some(message) = problem {
            errors.push(ConfigError::at(key.display.clone(), message, key.line));
        }
    }
    // A build without the MongoDB driver refuses each `mongodb` block (8b.2). A mode that reads only
    // the labels and the kinds of the blocks needs no driver.
    if mode.checks_driver() && !super::has_mongo_driver() {
        for block in checked.blocks().iter().filter(|b| b.path == "mongodb") {
            errors.push(ConfigError::at(block.display.clone(), "this build has no MongoDB driver", block.line));
        }
    }
    // The label of a channel is a value of the file, and every mode checks it (29.12).
    let label_blocks = checked.blocks().iter().filter(|b| {
        b.path == "channel"
            || (matches!(b.path, "clickhouse" | "postgres" | "mongodb" | "kafka" | "prometheus" | "mysql" | "redis")
                && mode.checks_labels())
    });
    for block in label_blocks {
        if let Some(label) = &block.label
            && !valid_label(label)
        {
            errors.push(ConfigError::at(
                block.display.clone(),
                format!("expected a label that matches ^[a-z0-9][a-z0-9-]{{0,39}}$, found {}", quote(label)),
                block.line,
            ));
        }
    }
    if errors.is_empty() && mode == ReadMode::All {
        errors.extend(pep_errors(checked, &stage));
    }
    if errors.is_empty() {
        Ok(stage)
    } else {
        errors.sort_by_key(|e| e.line.unwrap_or(0));
        Err(hclconf::error::limit_errors(errors))
    }
}

fn text_key(checked: &Checked, path: &str) -> Option<String> {
    match &checked.get(path)?.value {
        Value::Str(s) => Some(s.clone()),
        _ => None,
    }
}

fn duration_key(checked: &Checked, path: &str) -> Option<std::time::Duration> {
    match checked.get(path)?.value {
        Value::DurationMs(ms) => Some(std::time::Duration::from_millis(ms)),
        _ => None,
    }
}

fn int_key(checked: &Checked, path: &str) -> Option<u64> {
    match checked.get(path)?.value {
        Value::Int(n) => Some(n),
        _ => None,
    }
}

/// The values that the PEP needs, read from the checked keys. It gives `None` in the mode `open`.
pub(super) fn pep_inputs(checked: &Checked, stage: &Stage2) -> Option<PepInputs> {
    if text_key(checked, "access.mode")? != "authzen" {
        return None;
    }
    let mut sources = Vec::new();
    for label in checked.labels("clickhouse") {
        let get_int = |p: &str| match checked.get_in(label, p)?.value {
            Value::Int(n) => Some(n),
            _ => None,
        };
        let seconds = match checked.get_in(label, "clickhouse.max_execution_time")?.value {
            Value::DurationMs(ms) => ms / 1000,
            _ => return None,
        };
        let id_label = match &checked.get_in(label, "clickhouse.label")?.value {
            Value::Str(s) => s.clone(),
            _ => return None,
        };
        sources.push(SourceInfo {
            kind: hune_source::SourceKind::ClickHouse,
            id: label.to_string(),
            label: id_label,
            max_rows: get_int("clickhouse.max_result_rows")?,
            max_seconds: seconds,
        });
    }
    for label in checked.labels("postgres") {
        let get_int = |p: &str| match checked.get_in(label, p)?.value {
            Value::Int(n) => Some(n),
            _ => None,
        };
        let seconds = match checked.get_in(label, "postgres.max_execution_time")?.value {
            Value::DurationMs(ms) => ms / 1000,
            _ => return None,
        };
        let id_label = match &checked.get_in(label, "postgres.label")?.value {
            Value::Str(s) => s.clone(),
            _ => return None,
        };
        sources.push(SourceInfo {
            kind: hune_source::SourceKind::Postgres,
            id: label.to_string(),
            label: id_label,
            max_rows: get_int("postgres.max_result_rows")?,
            max_seconds: seconds,
        });
    }
    for label in checked.labels("mongodb") {
        let get_int = |p: &str| match checked.get_in(label, p)?.value {
            Value::Int(n) => Some(n),
            _ => None,
        };
        let seconds = match checked.get_in(label, "mongodb.max_execution_time")?.value {
            Value::DurationMs(ms) => ms / 1000,
            _ => return None,
        };
        let id_label = match &checked.get_in(label, "mongodb.label")?.value {
            Value::Str(s) => s.clone(),
            _ => return None,
        };
        sources.push(SourceInfo {
            kind: hune_source::SourceKind::MongoDb,
            id: label.to_string(),
            label: id_label,
            max_rows: get_int("mongodb.max_result_rows")?,
            max_seconds: seconds,
        });
    }
    for label in checked.labels("kafka") {
        let get_int = |p: &str| match checked.get_in(label, p)?.value {
            Value::Int(n) => Some(n),
            _ => None,
        };
        let seconds = match checked.get_in(label, "kafka.max_execution_time")?.value {
            Value::DurationMs(ms) => ms / 1000,
            _ => return None,
        };
        let id_label = match &checked.get_in(label, "kafka.label")?.value {
            Value::Str(s) => s.clone(),
            _ => return None,
        };
        sources.push(SourceInfo {
            kind: hune_source::SourceKind::Kafka,
            id: label.to_string(),
            label: id_label,
            max_rows: get_int("kafka.max_result_rows")?,
            max_seconds: seconds,
        });
    }
    for label in checked.labels("prometheus") {
        let get_int = |p: &str| match checked.get_in(label, p)?.value {
            Value::Int(n) => Some(n),
            _ => None,
        };
        let seconds = match checked.get_in(label, "prometheus.max_execution_time")?.value {
            Value::DurationMs(ms) => ms / 1000,
            _ => return None,
        };
        let id_label = match &checked.get_in(label, "prometheus.label")?.value {
            Value::Str(s) => s.clone(),
            _ => return None,
        };
        sources.push(SourceInfo {
            kind: hune_source::SourceKind::Prometheus,
            id: label.to_string(),
            label: id_label,
            max_rows: get_int("prometheus.max_result_rows")?,
            max_seconds: seconds,
        });
    }
    for label in checked.labels("mysql") {
        let get_int = |p: &str| match checked.get_in(label, p)?.value {
            Value::Int(n) => Some(n),
            _ => None,
        };
        let seconds = match checked.get_in(label, "mysql.max_execution_time")?.value {
            Value::DurationMs(ms) => ms / 1000,
            _ => return None,
        };
        let id_label = match &checked.get_in(label, "mysql.label")?.value {
            Value::Str(s) => s.clone(),
            _ => return None,
        };
        sources.push(SourceInfo {
            kind: hune_source::SourceKind::MySql,
            id: label.to_string(),
            label: id_label,
            max_rows: get_int("mysql.max_result_rows")?,
            max_seconds: seconds,
        });
    }
    // A `redis` block is a node `source:<id>` as the other kinds are (11.36r).
    for label in checked.labels("redis") {
        let get_int = |p: &str| match checked.get_in(label, p)?.value {
            Value::Int(n) => Some(n),
            _ => None,
        };
        let seconds = match checked.get_in(label, "redis.max_execution_time")?.value {
            Value::DurationMs(ms) => ms / 1000,
            _ => return None,
        };
        let id_label = match &checked.get_in(label, "redis.label")?.value {
            Value::Str(s) => s.clone(),
            _ => return None,
        };
        sources.push(SourceInfo {
            kind: hune_source::SourceKind::Redis,
            id: label.to_string(),
            label: id_label,
            max_rows: get_int("redis.max_result_rows")?,
            max_seconds: seconds,
        });
    }
    Some(PepInputs {
        audience: text_key(checked, "access.identity.audience")?,
        header: text_key(checked, "access.identity.header")?,
        issuer: text_key(checked, "access.identity.issuer")?,
        keys: stage.key_set.clone(),
        max_age_s: duration_key(checked, "access.identity.max_age")?.as_secs(),
        clock_skew_s: duration_key(checked, "access.identity.clock_skew")?.as_secs(),
        pdp_url: text_key(checked, "access.pdp.url")?,
        pdp_token: procurauth_pep::config::Secret::new(text_key(checked, "access.pdp.token")?),
        plain_http: text_key(checked, "access.pdp.url")?.starts_with("http://"),
        timeout: duration_key(checked, "access.pdp.timeout")?,
        cache_ttl: duration_key(checked, "access.pdp.cache_ttl")?,
        max_connections: usize::try_from(int_key(checked, "access.pdp.max_connections")?).ok()?,
        history: matches!(checked.get("server.history").map(|k| &k.value), Some(Value::Bool(true))),
        export: matches!(checked.get("server.export").map(|k| &k.value), Some(Value::Bool(true))),
        writable: !matches!(checked.get("storage.read_only").map(|k| &k.value), Some(Value::Bool(true))),
        sources,
        alerting: alerting_inputs(checked),
    })
}

/// The alert part of the action document (27.2, 27.5): the `channel` blocks, and `alert.write` with a writable store
/// (a volume or PostgreSQL). `None` with `alerting.enabled = false`.
fn alerting_inputs(checked: &Checked) -> Option<crate::access::AlertingInputs> {
    if !matches!(checked.get("alerting.enabled").map(|k| &k.value), Some(Value::Bool(true))) {
        return None;
    }
    let read_only = matches!(checked.get("storage.read_only").map(|k| &k.value), Some(Value::Bool(true)));
    let channels = checked
        .labels("channel")
        .into_iter()
        .map(|name| crate::access::ChannelInfo {
            name: name.to_string(),
            label: match checked.get_in(name, "channel.label").map(|k| &k.value) {
                Some(Value::Str(s)) => s.clone(),
                _ => String::new(),
            },
        })
        .collect();
    Some(crate::access::AlertingInputs { alert_writable: !read_only, channels })
}

/// In the mode `authzen`, builds the `PepConfig` and the action document and checks them (13.13).
/// Neither call uses the network. Each error has the key of 13.11 that gives the field (13.14).
fn pep_errors(checked: &Checked, stage: &Stage2) -> Vec<ConfigError> {
    // C11 (stage 3) reports a label that two blocks share. The action document would find it first.
    let mut ids: Vec<&str> = checked.labels("clickhouse");
    ids.extend(checked.labels("postgres"));
    ids.extend(checked.labels("mongodb"));
    ids.extend(checked.labels("kafka"));
    ids.extend(checked.labels("prometheus"));
    ids.extend(checked.labels("mysql"));
    ids.extend(checked.labels("redis"));
    if (1..ids.len()).any(|i| ids[..i].contains(&ids[i])) {
        return Vec::new();
    }
    let Some(inputs) = pep_inputs(checked, stage) else { return Vec::new() };
    inputs
        .check()
        .into_iter()
        .map(|(key, message)| {
            // The key of a source error is `<kind> "<id>".label`: find the line of that key.
            let source_key = ["clickhouse", "postgres", "mongodb", "kafka", "prometheus", "mysql", "redis"]
                .iter()
                .find_map(|kind| {
                    let label = key.strip_prefix(&format!("{kind} \""))?.split_once('"')?.0;
                    checked.get_in(label, &format!("{kind}.label"))
                });
            let (display, line) = match source_key {
                Some(k) => (k.display.clone(), Some(k.line)),
                None => match checked.get(&key) {
                    Some(k) => (k.display.clone(), Some(k.line)),
                    None => (key.clone(), None),
                },
            };
            ConfigError::new(display, message, line)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_rule() {
        for ok in ["prod", "0", "a-b", "a".repeat(40).as_str()] {
            assert!(valid_label(ok), "{ok}");
        }
        for bad in ["", "Prod", "-a", "a_b", "a b", "a".repeat(41).as_str(), "é"] {
            assert!(!valid_label(bad), "{bad}");
        }
    }

    #[test]
    fn identifier_and_header_rules() {
        assert!(valid_identifier("analytics"));
        assert!(valid_identifier("_a1"));
        assert!(!valid_identifier("1a"));
        assert!(!valid_identifier("a-b"));
        assert!(!valid_identifier(&"a".repeat(65)));
        assert!(valid_header_token("X-Identity-Token"));
        assert!(!valid_header_token("X Identity"));
        assert!(!valid_header_token("X:Identity"));
        assert!(!valid_header_token(&"a".repeat(65)));
    }

    #[test]
    fn prometheus_header_and_token_rules() {
        for name in [
            "Host",
            "authorization",
            "PROXY-AUTHORIZATION",
            "Content-Type",
            "content-length",
            "Transfer-Encoding",
            "te",
            "Trailer",
            "Connection",
            "Keep-Alive",
            "Upgrade",
            "Expect",
            "Accept",
            "Accept-Encoding",
            "User-Agent",
            "Cookie",
            "Forwarded",
            "Proxy-Foo",
            "proxy-",
            "X-Forwarded-For",
            "x-forwarded-host",
        ] {
            assert!(is_forbidden_prom_header(name), "{name}");
        }
        for name in ["X-Scope-OrgID", "X-Tenant", "Accept-Language", "Tex", "X-Forwarded", "Proxy"] {
            assert!(!is_forbidden_prom_header(name), "{name}");
        }
        for ok in ["a", "Abc-123._~+/", "abc==", "a=", &"a".repeat(4096)] {
            assert!(valid_bearer_token(ok), "{ok}");
        }
        for bad in ["", "=", "==", "a=b", "a b", "a,b", "a:b", "é", "a\"b"] {
            assert!(!valid_bearer_token(bad), "{bad}");
        }
        for ok in ["a", "a b", "x:y;z", "~"] {
            assert!(valid_header_value(ok), "{ok}");
        }
        for bad in ["", " a", "a ", "a\tb", "a\nb", "é", "a\x7f"] {
            assert!(!valid_header_value(bad), "{bad:?}");
        }
    }

    #[test]
    fn canonical_paths() {
        assert!(canonical_path("/var/lib/hune"));
        assert!(canonical_path("/"));
        for bad in ["/var/", "/var//lib", "/var/./lib", "/var/../lib", "var"] {
            assert!(!canonical_path(bad), "{bad}");
        }
    }
}
