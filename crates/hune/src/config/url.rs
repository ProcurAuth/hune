// SPDX-License-Identifier: MIT OR Apache-2.0
//! Check the URLs of the configuration by hand (13.13). The rules are narrow: a scheme, a
//! host, an optional port and, for one key, a path.

use std::net::{Ipv4Addr, Ipv6Addr};

use hclconf::kinds::is_dns_name;

/// An `http` or `https` URL that passed the checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpUrl {
    /// True for the scheme `https`.
    pub https: bool,
    /// The host, in lower case. An IPv6 address has no brackets.
    pub host: String,
    /// The port: the one in the text, or 80 or 443.
    pub port: u16,
    /// The URL as the file gives it.
    pub text: String,
}

/// The rule text, for the error `expected <rule>, found <value>`.
pub fn rule_text(allow_path: bool) -> &'static str {
    if allow_path {
        "an absolute URL in canonical form with the scheme http or https, a host, an optional port and an optional path, and with no user info, query or fragment"
    } else {
        "an absolute URL in canonical form with the scheme http or https, a host and an optional port, and with no path, query, fragment or user info"
    }
}

/// Parse an absolute `http` or `https` URL in canonical form: lower case scheme and host, a
/// port from 1 to 65535 with no leading zero, no user info, no query, no fragment. A path
/// is valid only with `allow_path`. Give the URL and its path (empty when there is none).
pub fn parse_http_url(text: &str, allow_path: bool) -> Option<(HttpUrl, String)> {
    if !text.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return None;
    }
    let (https, rest) = if let Some(rest) = text.strip_prefix("https://") {
        (true, rest)
    } else {
        (false, text.strip_prefix("http://")?)
    };
    if rest.contains(['?', '#', '@', '\\']) {
        return None;
    }
    let (authority, path) = match rest.find('/') {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    if !path.is_empty() && !allow_path {
        return None;
    }
    if path.contains("//") || (!path.is_empty() && !path.bytes().all(path_byte)) {
        return None;
    }
    let bracketed = authority.starts_with('[');
    let (host, port_text): (String, Option<&str>) = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']')?;
        let host = &inner[..close];
        let after = &inner[close + 1..];
        let addr: Ipv6Addr = host.parse().ok()?;
        if addr.to_string() != host {
            return None;
        }
        let port_text = if after.is_empty() { None } else { Some(after.strip_prefix(':')?) };
        (host.to_string(), port_text)
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() {
        return None;
    }
    if !bracketed {
        let is_ipv4 = host.parse::<Ipv4Addr>().is_ok();
        let all_digits = host.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        let lower_dns = is_dns_name(&host) && host == host.to_ascii_lowercase();
        if !(is_ipv4 || (lower_dns && !all_digits)) {
            return None;
        }
    }
    let port = match port_text {
        None => {
            if https {
                443
            } else {
                80
            }
        }
        Some(p) => {
            if p.is_empty() || p.starts_with('0') || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse::<u16>().ok()?
        }
    };
    Some((HttpUrl { https, host, port, text: text.to_string() }, path.to_string()))
}

/// The rule text of `prometheus "<id>".url`, for the error `expected <rule>, found <value>` (13.13).
pub const PROM_URL_RULE: &str = "an absolute URL in canonical form with the scheme http or https, a host, an optional port and an optional path prefix, and with no query, fragment or user info";

/// The rule text of the path prefix of `prometheus "<id>".url` (13.13).
pub const PROM_PREFIX_RULE: &str = "a path prefix of 1 to 8 segments of [A-Za-z0-9._~-]";

/// True for a path prefix of 13.13: 1 to 8 segments, each `/` and 1 to 64 bytes of `[A-Za-z0-9._~-]`, not `.` or
/// `..`, and no `/` at the end.
pub fn valid_path_prefix(prefix: &str) -> bool {
    let Some(inner) = prefix.strip_prefix('/') else { return false };
    let mut count = 0usize;
    for segment in inner.split('/') {
        count += 1;
        let valid = (1..=64).contains(&segment.len())
            && segment != "."
            && segment != ".."
            && segment.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-'));
        if !valid {
            return false;
        }
    }
    count <= 8
}

/// Parse the URL of a `prometheus` block (13.13): the URL of an `http` or `https` server with an optional path
/// prefix. The result is the URL and its prefix (empty, or `/a/b` with no `/` at the end). The error is the
/// message of 13.14, with the form `expected <rule>, found <value>`.
pub fn parse_prom_url(text: &str) -> Result<(HttpUrl, String), String> {
    let quote = hclconf::value::json_string;
    let general = || format!("expected {PROM_URL_RULE}, found {}", quote(text));
    if !text.bytes().all(|b| (0x21..=0x7e).contains(&b)) || text.contains(['?', '#', '@', '\\']) {
        return Err(general());
    }
    let after_scheme = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).ok_or_else(general)?;
    let (base, prefix) = match after_scheme.find('/') {
        Some(i) => (&text[..text.len() - after_scheme.len() + i], &after_scheme[i..]),
        None => (text, ""),
    };
    let (url, _) = parse_http_url(base, false).ok_or_else(general)?;
    if !prefix.is_empty() && !valid_path_prefix(prefix) {
        return Err(format!("expected {PROM_PREFIX_RULE}, found {}", quote(prefix)));
    }
    Ok((HttpUrl { text: text.to_string(), ..url }, prefix.to_string()))
}

/// The rule text of `alerting.public_url`, for the error of 29.7.
pub const PUBLIC_URL_RULE: &str =
    "an absolute URL with the scheme https or http, a host, an optional port and a path with no \"/\" at its end";

/// Parse `alerting.public_url` (29.7): an `http` or `https` URL in canonical form, with a path of 0 to 8 segments of
/// the rule of `valid_path_prefix` and no `/` at its end. The result is the URL and its path (empty, or `/a/b`).
pub fn parse_public_url(text: &str) -> Option<(HttpUrl, String)> {
    if !text.bytes().all(|b| (0x21..=0x7e).contains(&b)) || text.contains(['?', '#', '@', '\\']) {
        return None;
    }
    let after_scheme = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://"))?;
    let (base, path) = match after_scheme.find('/') {
        Some(i) => (&text[..text.len() - after_scheme.len() + i], &after_scheme[i..]),
        None => (text, ""),
    };
    let (url, _) = parse_http_url(base, false)?;
    if !path.is_empty() && !valid_path_prefix(path) {
        return None;
    }
    Some((HttpUrl { text: text.to_string(), ..url }, path.to_string()))
}

/// What a URL of a `channel` block can have after its host and its port (29.5, 29.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelPath {
    /// No path: `base_url`.
    None,
    /// An optional path: `url` of the type `webhook`.
    Optional,
    /// A path: `webhook_url` of the type `discord`.
    Necessary,
}

/// The schemes that a URL of a `channel` block accepts (29.7, 28.2 rule 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelScheme {
    /// `https` only: the types `telegram` and `discord`.
    Https,
    /// `https` or `http`: `base_url` of the type `portal` and `url` of the type `webhook`. The scheme `http` is the
    /// explicit choice of a link with no TLS, and W20 warns about a host that is not a loopback address.
    HttpsOrHttp,
}

/// The rule text of a URL of a `channel` block, for the error `expected <rule>, found <value>`.
pub fn channel_url_rule(path: ChannelPath, scheme: ChannelScheme) -> &'static str {
    match (path, scheme) {
        (ChannelPath::None, ChannelScheme::Https) => {
            "an absolute URL in canonical form with the scheme https, a host and an optional port, and with no path, query, fragment or user info"
        }
        (ChannelPath::None, ChannelScheme::HttpsOrHttp) => {
            "an absolute URL in canonical form with the scheme https or http, a host and an optional port, and with no path, query, fragment or user info"
        }
        (ChannelPath::Optional, ChannelScheme::Https) => {
            "an absolute URL in canonical form with the scheme https, a host, an optional port and an optional path, and with no query, fragment or user info"
        }
        (ChannelPath::Optional, ChannelScheme::HttpsOrHttp) => {
            "an absolute URL in canonical form with the scheme https or http, a host, an optional port and an optional path, and with no query, fragment or user info"
        }
        (ChannelPath::Necessary, ChannelScheme::Https) => {
            "an absolute URL in canonical form with the scheme https, a host, an optional port and a path, and with no query, fragment or user info"
        }
        (ChannelPath::Necessary, ChannelScheme::HttpsOrHttp) => {
            "an absolute URL in canonical form with the scheme https or http, a host, an optional port and a path, and with no query, fragment or user info"
        }
    }
}

/// Parse a URL of a `channel` block (29.7): the schemes that `scheme` permits, a host, an optional port, and the path
/// that `path` permits.
pub fn parse_channel_url(text: &str, path: ChannelPath, scheme: ChannelScheme) -> Option<HttpUrl> {
    let (url, found) = parse_http_url(text, path != ChannelPath::None)?;
    let has_path = !found.is_empty() && found != "/";
    let path_ok = match path {
        ChannelPath::None => found.is_empty(),
        ChannelPath::Optional => true,
        ChannelPath::Necessary => has_path,
    };
    let scheme_ok = url.https || scheme == ChannelScheme::HttpsOrHttp;
    (scheme_ok && path_ok).then_some(url)
}

fn path_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/%".contains(&b)
}

/// True for a loopback host: `localhost`, an address of `127.0.0.0/8`, or `::1` (13.15).
///
/// The name `localhost` counts by its text. A start check makes no DNS lookup, so it cannot see the address that the
/// resolver of the pod gives for the name (13.15 tells the operator to make sure of it).
pub fn is_loopback_host(host: &str) -> bool {
    if host == "localhost" {
        return true;
    }
    if let Ok(v4) = host.parse::<Ipv4Addr>() {
        return v4.is_loopback();
    }
    host.parse::<Ipv6Addr>().is_ok_and(|v6| v6.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(t: &str, p: bool) -> HttpUrl {
        parse_http_url(t, p).unwrap_or_else(|| panic!("{t}")).0
    }

    #[test]
    fn accepts_the_forms_of_the_key_table() {
        let u = ok("https://clickhouse:8443", false);
        assert_eq!((u.https, u.host.as_str(), u.port), (true, "clickhouse", 8443));
        let u = ok("http://otel-collector:4318", false);
        assert_eq!((u.https, u.port), (false, 4318));
        assert_eq!(ok("https://a.example", false).port, 443);
        assert_eq!(ok("http://a.example", false).port, 80);
        assert_eq!(ok("http://127.0.0.1:8123", false).host, "127.0.0.1");
        let u = ok("http://[::1]:8123", false);
        assert_eq!((u.host.as_str(), u.port), ("::1", 8123));
        assert_eq!(ok("http://[::1]", false).port, 80);
    }

    #[test]
    fn path_only_where_permitted() {
        let (u, path) = parse_http_url("https://pdp.example:4182/v1/base", true).unwrap();
        assert_eq!((u.port, path.as_str()), (4182, "/v1/base"));
        assert_eq!(parse_http_url("https://pdp.example", true).unwrap().1, "");
        assert!(parse_http_url("https://pdp.example/v1", false).is_none());
        assert!(parse_http_url("https://pdp.example/", false).is_none());
        assert!(parse_http_url("https://pdp.example/a//b", true).is_none());
    }

    #[test]
    fn refuses_everything_else() {
        for bad in [
            "ftp://a",
            "a.example",
            "//a.example",
            "HTTP://a.example",
            "https://A.example",
            "https://user@a.example",
            "https://user:pw@a.example",
            "https://a.example?q=1",
            "https://a.example#f",
            "https://a.example:",
            "https://a.example:0",
            "https://a.example:08080",
            "https://a.example:65536",
            "https://a.example:80a",
            "https://:80",
            "https://",
            "https://a b",
            "https://a_b.example",
            "https://1.2.3",
            "https://a:1:2",
            "http://[::1",
            "http://[0:0:0:0:0:0:0:1]",
            "http://[::1]x",
            "http://[::1]:",
            "https://a.example\\x",
        ] {
            assert!(parse_http_url(bad, true).is_none(), "{bad}");
        }
    }

    #[test]
    fn prometheus_url_with_a_path_prefix() {
        let (u, prefix) = parse_prom_url("https://mimir:8080/prometheus").unwrap();
        assert_eq!((u.https, u.host.as_str(), u.port, prefix.as_str()), (true, "mimir", 8080, "/prometheus"));
        assert_eq!(u.text, "https://mimir:8080/prometheus");
        assert_eq!(parse_prom_url("http://127.0.0.1:9090").unwrap().1, "");
        assert_eq!(parse_prom_url("https://a.example/a/b.c/_d~e-f").unwrap().1, "/a/b.c/_d~e-f");
        assert!(parse_prom_url(&format!("https://a.example{}", "/s".repeat(8))).is_ok());
        assert_eq!(
            parse_prom_url("https://a.example/a//b").unwrap_err(),
            "expected a path prefix of 1 to 8 segments of [A-Za-z0-9._~-], found \"/a//b\""
        );
        for bad in ["/", "/a/", "/./a", "/a/..", "/a b", "/a%20b", "/é"] {
            let text = format!("https://a.example{bad}");
            assert!(parse_prom_url(&text).is_err(), "{text}");
        }
        assert!(parse_prom_url(&format!("https://a.example{}", "/s".repeat(9))).is_err());
        assert!(parse_prom_url(&format!("https://a.example/{}", "a".repeat(65))).is_err());
        assert!(parse_prom_url(&format!("https://a.example/{}", "a".repeat(64))).is_ok());
        for bad in [
            "ftp://a.example",
            "https://user@a.example",
            "https://a.example/a?x=1",
            "https://a.example/a#f",
            "https://a.example?x",
            "https://A.example/a",
            "https://a.example:0/a",
            "https://a.example\\a",
        ] {
            let message = parse_prom_url(bad).unwrap_err();
            assert!(message.starts_with("expected an absolute URL in canonical form"), "{bad}: {message}");
        }
    }

    #[test]
    fn public_url_with_an_optional_path() {
        let (u, path) = parse_public_url("https://hune.example.org").unwrap();
        assert_eq!((u.https, u.host.as_str(), u.port, path.as_str()), (true, "hune.example.org", 443, ""));
        let (u, path) = parse_public_url("http://127.0.0.1:8080/a/dashboards").unwrap();
        assert_eq!((u.https, u.port, path.as_str()), (false, 8080, "/a/dashboards"));
        assert!(parse_public_url(&format!("https://a.example{}", "/s".repeat(8))).is_some());
        for bad in [
            "https://hune.example.org/",
            "https://a.example/a/",
            "https://a.example//a",
            "https://a.example/./a",
            "https://a.example/..",
            "https://a.example/a%20b",
            "https://a.example?x=1",
            "https://a.example#f",
            "https://user@a.example",
            "HTTPS://a.example",
            "https://A.example",
            "ftp://a.example",
            "a.example",
            "https://a.example:0",
        ] {
            assert!(parse_public_url(bad).is_none(), "{bad}");
        }
        assert!(parse_public_url(&format!("https://a.example{}", "/s".repeat(9))).is_none());
        assert!(parse_public_url(&format!("https://a.example/{}", "a".repeat(65))).is_none());
    }

    #[test]
    fn channel_urls_need_https_and_the_path_of_their_key() {
        use ChannelScheme::{Https, HttpsOrHttp};
        assert!(parse_channel_url("https://api.telegram.org", ChannelPath::None, Https).is_some());
        assert!(parse_channel_url("https://10.0.0.1:8443", ChannelPath::None, Https).is_some());
        for bad in ["http://api.telegram.org", "https://api.telegram.org/", "https://api.telegram.org/bot"] {
            assert!(parse_channel_url(bad, ChannelPath::None, Https).is_none(), "{bad}");
        }
        assert!(parse_channel_url("https://hooks.example.org", ChannelPath::Optional, Https).is_some());
        assert!(parse_channel_url("https://hooks.example.org/v1/alerts", ChannelPath::Optional, Https).is_some());
        assert!(parse_channel_url("http://hooks.example.org/v1", ChannelPath::Optional, Https).is_none());
        assert!(parse_channel_url("https://hooks.example.org/v1?x=1", ChannelPath::Optional, Https).is_none());
        assert!(parse_channel_url("https://discord.com/api/webhooks/1/t", ChannelPath::Necessary, Https).is_some());
        for bad in ["https://discord.com", "https://discord.com/", "https://u@discord.com/a", "https://discord.com/a#f"]
        {
            assert!(parse_channel_url(bad, ChannelPath::Necessary, Https).is_none(), "{bad}");
        }
        // 28.2 rule 3: `base_url` of `portal` and `url` of `webhook` also accept `http` (B3: the scheme is the choice).
        let plain = parse_channel_url("http://portal.example.svc.cluster.local:4181", ChannelPath::None, HttpsOrHttp);
        assert_eq!(plain.map(|u| (u.https, u.port)), Some((false, 4181)));
        assert!(parse_channel_url("https://portal.example.org", ChannelPath::None, HttpsOrHttp).is_some());
        assert!(parse_channel_url("http://hooks.example.org/v1", ChannelPath::Optional, HttpsOrHttp).is_some());
        for bad in ["ftp://portal.example.org", "http://portal.example.org/", "http://u@portal.example.org"] {
            assert!(parse_channel_url(bad, ChannelPath::None, HttpsOrHttp).is_none(), "{bad}");
        }
        assert!(parse_channel_url("http://hooks.example.org/v1?x=1", ChannelPath::Optional, HttpsOrHttp).is_none());
    }

    #[test]
    fn loopback_hosts() {
        for h in ["localhost", "127.0.0.1", "127.1.2.3", "::1"] {
            assert!(is_loopback_host(h), "{h}");
        }
        for h in ["clickhouse", "10.0.0.1", "::2", "localhost.example"] {
            assert!(!is_loopback_host(h), "{h}");
        }
    }
}
