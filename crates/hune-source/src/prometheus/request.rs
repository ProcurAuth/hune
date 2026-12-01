// SPDX-License-Identifier: MIT OR Apache-2.0
//! The six requests of a Prometheus source (8d.5, 8d.15) and the builder of their HTTP form.
//!
//! This file is the only file of `crates/`, outside the tests, that holds the text `/api/v1/`. The enum
//! [`PromRequest`] is closed: no caller can give a path, a method or a body. The constant [`PROM_REQUESTS`] lists
//! the six pairs of a method and a path, and the policy check of 16.18 reads it.

use bytes::Bytes;
use http::header::{ACCEPT, AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, HOST, USER_AGENT};
use http::{HeaderName, HeaderValue, Method, Request};
use http_body_util::Full;
use hune_core::prom::seconds_text;

use crate::config::{PromAuth, PromSourceConfig};
use crate::error::SourceSetupError;
use crate::kafka::sasl::base64_encode;
use crate::request::{USER_AGENT_VALUE, host_header_text, percent_encode};

/// The kind of a request: one value for each row of the table of 8d.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromKind {
    /// `query`: an instant query and the check P1.
    Query,
    /// `query_range`: a range query and an annotation.
    QueryRange,
    /// `labels`: `label_names()`.
    Labels,
    /// `label_values`: `label_values(...)`.
    LabelValues,
    /// `buildinfo`: the check P0.
    BuildInfo,
    /// `flags`: the check P2.
    Flags,
}

/// One row of the closed table of 8d.5: the kind, the method and the path. The path of `label_values` holds
/// the marker `{label}` for the label (7.56).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromRequestDef {
    /// The kind of the request.
    pub kind: PromKind,
    /// The HTTP method.
    pub method: &'static str,
    /// The path, with no prefix of the URL of the source.
    pub path: &'static str,
}

/// The six requests that Hune can send (8d.5). No other request exists in the code.
pub const PROM_REQUESTS: [PromRequestDef; 6] = [
    PromRequestDef { kind: PromKind::Query, method: "POST", path: "/api/v1/query" },
    PromRequestDef { kind: PromKind::QueryRange, method: "POST", path: "/api/v1/query_range" },
    PromRequestDef { kind: PromKind::Labels, method: "POST", path: "/api/v1/labels" },
    PromRequestDef { kind: PromKind::LabelValues, method: "GET", path: "/api/v1/label/{label}/values" },
    PromRequestDef { kind: PromKind::BuildInfo, method: "GET", path: "/api/v1/status/buildinfo" },
    PromRequestDef { kind: PromKind::Flags, method: "GET", path: "/api/v1/status/flags" },
];

/// A time or a step as Unix seconds with 3 decimals at most and no zero at the end (7.51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeText(String);

impl TimeText {
    /// Writes epoch milliseconds, for example 1794211200125 gives `1794211200.125`.
    pub fn from_ms(ms: i64) -> TimeText {
        TimeText(seconds_text(ms))
    }

    /// Gives the text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A label name of 7.56: `^[A-Za-z_][A-Za-z0-9_]{0,1023}$`. It is a path segment as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelName(String);

impl LabelName {
    /// Checks the grammar and keeps the name. Gives `None` for another text.
    pub fn new(name: &str) -> Option<LabelName> {
        let b = name.as_bytes();
        let ok = (1..=1024).contains(&b.len())
            && (b[0].is_ascii_alphabetic() || b[0] == b'_')
            && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
        ok.then(|| LabelName(name.to_owned()))
    }

    /// Gives the name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One request that Hune can send (8d.5). The enum is closed: no other request exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromRequest {
    /// An instant query. `time` is `None` for the check P1.
    Query { query: String, time: Option<TimeText>, timeout_s: u32, limit: u32 },
    /// A range query.
    QueryRange { query: String, start: TimeText, end: TimeText, step: TimeText, timeout_s: u32, limit: u32 },
    /// `label_names()`.
    Labels { start: TimeText, end: TimeText, limit: u32 },
    /// `label_values(...)`.
    LabelValues { label: LabelName, selector: Option<String>, start: TimeText, end: TimeText, limit: u32 },
    /// The check P0.
    BuildInfo,
    /// The check P2.
    Flags,
}

/// The parts of one HTTP request, before the headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Parts {
    pub method: &'static str,
    /// The path, the prefix included, and the query of the URL for a GET.
    pub target: String,
    /// The form body of a POST.
    pub body: Option<String>,
}

fn pair(out: &mut String, name: &str, value: &str) {
    if !out.is_empty() {
        out.push('&');
    }
    out.push_str(name);
    out.push('=');
    out.push_str(&percent_encode(value));
}

impl PromRequest {
    /// Gives the kind of the request.
    pub fn kind(&self) -> PromKind {
        match self {
            PromRequest::Query { .. } => PromKind::Query,
            PromRequest::QueryRange { .. } => PromKind::QueryRange,
            PromRequest::Labels { .. } => PromKind::Labels,
            PromRequest::LabelValues { .. } => PromKind::LabelValues,
            PromRequest::BuildInfo => PromKind::BuildInfo,
            PromRequest::Flags => PromKind::Flags,
        }
    }

    fn def(&self) -> &'static PromRequestDef {
        let kind = self.kind();
        // The table holds each kind once.
        PROM_REQUESTS.iter().find(|d| d.kind == kind).unwrap_or(&PROM_REQUESTS[0])
    }

    /// The members of the request, in the order of 8d.5, each value as text.
    fn members(&self) -> String {
        let mut out = String::new();
        match self {
            PromRequest::Query { query, time, timeout_s, limit } => {
                pair(&mut out, "query", query);
                if let Some(t) = time {
                    pair(&mut out, "time", t.as_str());
                }
                pair(&mut out, "timeout", &format!("{timeout_s}s"));
                pair(&mut out, "limit", &limit.to_string());
            }
            PromRequest::QueryRange { query, start, end, step, timeout_s, limit } => {
                pair(&mut out, "query", query);
                pair(&mut out, "start", start.as_str());
                pair(&mut out, "end", end.as_str());
                pair(&mut out, "step", step.as_str());
                pair(&mut out, "timeout", &format!("{timeout_s}s"));
                pair(&mut out, "limit", &limit.to_string());
            }
            PromRequest::Labels { start, end, limit } => {
                pair(&mut out, "start", start.as_str());
                pair(&mut out, "end", end.as_str());
                pair(&mut out, "limit", &limit.to_string());
            }
            PromRequest::LabelValues { selector, start, end, limit, .. } => {
                pair(&mut out, "start", start.as_str());
                pair(&mut out, "end", end.as_str());
                pair(&mut out, "limit", &limit.to_string());
                if let Some(s) = selector {
                    pair(&mut out, "match%5B%5D", s);
                }
            }
            PromRequest::BuildInfo | PromRequest::Flags => {}
        }
        out
    }

    /// Makes the method, the target and the body. `prefix` is the path prefix of the URL (13.13).
    pub(crate) fn parts(&self, prefix: &str) -> Parts {
        let def = self.def();
        let path = match self {
            PromRequest::LabelValues { label, .. } => def.path.replace("{label}", label.as_str()),
            _ => def.path.to_owned(),
        };
        let members = self.members();
        if def.method == "POST" {
            Parts { method: def.method, target: format!("{prefix}{path}"), body: Some(members) }
        } else if members.is_empty() {
            Parts { method: def.method, target: format!("{prefix}{path}"), body: None }
        } else {
            Parts { method: def.method, target: format!("{prefix}{path}?{members}"), body: None }
        }
    }
}

/// The headers that do not change from one request to the next, and the path prefix.
#[derive(Clone)]
pub(crate) struct PromTemplate {
    host: HeaderValue,
    prefix: String,
    auth: Option<HeaderValue>,
    custom: Option<(HeaderName, HeaderValue)>,
}

impl std::fmt::Debug for PromTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromTemplate")
            .field("host", &self.host)
            .field("prefix", &self.prefix)
            .field("auth", &self.auth.is_some())
            .field("custom", &self.custom.as_ref().map(|(n, _)| n))
            .finish()
    }
}

impl PromTemplate {
    pub(crate) fn new(cfg: &PromSourceConfig) -> Result<Self, SourceSetupError> {
        let host = HeaderValue::from_str(&host_header_text(&cfg.host, cfg.port, cfg.https))
            .map_err(|_| SourceSetupError::new("url: the host cannot go in the HTTP header Host"))?;
        let auth = match &cfg.auth {
            PromAuth::None => None,
            PromAuth::Basic { user, password } => {
                let text = format!("Basic {}", base64_encode(format!("{user}:{password}").as_bytes()));
                let mut v =
                    HeaderValue::from_str(&text).map_err(|_| SourceSetupError::new("user: not an HTTP header"))?;
                v.set_sensitive(true);
                Some(v)
            }
            PromAuth::Bearer { token } => {
                let mut v = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
                    SourceSetupError::new(
                        "token: the value holds a byte that an HTTP header cannot hold (value hidden)",
                    )
                })?;
                v.set_sensitive(true);
                Some(v)
            }
        };
        let custom = match &cfg.header {
            None => None,
            Some(h) => {
                let name = HeaderName::from_bytes(h.name.as_bytes())
                    .map_err(|_| SourceSetupError::new("header_name: the value is not an HTTP header name"))?;
                let mut value = HeaderValue::from_bytes(h.value.as_bytes()).map_err(|_| {
                    SourceSetupError::new(
                        "header_value: the value holds a byte that an HTTP header cannot hold (value hidden)",
                    )
                })?;
                value.set_sensitive(true);
                Some((name, value))
            }
        };
        Ok(PromTemplate { host, prefix: cfg.path_prefix.clone(), auth, custom })
    }

    /// Builds the HTTP request of one [`PromRequest`].
    pub(crate) fn build(&self, request: &PromRequest) -> Result<Request<Full<Bytes>>, String> {
        let parts = request.parts(&self.prefix);
        let method = if parts.method == "POST" { Method::POST } else { Method::GET };
        let mut b = Request::builder()
            .method(method)
            .uri(&parts.target)
            .header(HOST, self.host.clone())
            .header(USER_AGENT, USER_AGENT_VALUE)
            .header(ACCEPT, "application/json");
        if let Some(body) = &parts.body {
            b = b.header(CONTENT_TYPE, "application/x-www-form-urlencoded").header(CONTENT_LENGTH, body.len());
        }
        if let Some(a) = &self.auth {
            b = b.header(AUTHORIZATION, a.clone());
        }
        if let Some((n, v)) = &self.custom {
            b = b.header(n.clone(), v.clone());
        }
        let body = parts.body.map_or_else(Bytes::new, Bytes::from);
        b.body(Full::new(body)).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(ms: i64) -> TimeText {
        TimeText::from_ms(ms)
    }

    #[test]
    fn the_table_holds_the_six_requests_of_8d5() {
        let list: Vec<(&str, &str)> = PROM_REQUESTS.iter().map(|d| (d.method, d.path)).collect();
        assert_eq!(
            list,
            [
                ("POST", "/api/v1/query"),
                ("POST", "/api/v1/query_range"),
                ("POST", "/api/v1/labels"),
                ("GET", "/api/v1/label/{label}/values"),
                ("GET", "/api/v1/status/buildinfo"),
                ("GET", "/api/v1/status/flags"),
            ]
        );
    }

    #[test]
    fn a_query_is_a_form_with_the_members_of_the_table() {
        let r = PromRequest::Query {
            query: "sum(rate(x{a=\"b c\"}[5m]))".into(),
            time: Some(t(1_794_211_200_125)),
            timeout_s: 60,
            limit: 101,
        };
        let p = r.parts("");
        assert_eq!(p.method, "POST");
        assert_eq!(p.target, "/api/v1/query");
        assert_eq!(
            p.body.unwrap(),
            "query=sum%28rate%28x%7Ba%3D%22b%20c%22%7D%5B5m%5D%29%29&time=1794211200.125&timeout=60s&limit=101"
        );
        // The probe P1 sends no time.
        let r = PromRequest::Query { query: "vector(1)".into(), time: None, timeout_s: 6, limit: 2 };
        assert_eq!(r.parts("").body.unwrap(), "query=vector%281%29&timeout=6s&limit=2");
    }

    #[test]
    fn a_range_query_has_start_end_and_step_in_seconds() {
        let r = PromRequest::QueryRange {
            query: "up".into(),
            start: t(1_794_211_200_000),
            end: t(1_794_232_800_000),
            step: t(20_000),
            timeout_s: 30,
            limit: 11,
        };
        let p = r.parts("/prometheus");
        assert_eq!(p.target, "/prometheus/api/v1/query_range");
        assert_eq!(p.body.unwrap(), "query=up&start=1794211200&end=1794232800&step=20&timeout=30s&limit=11");
        assert_eq!(r.kind(), PromKind::QueryRange);
    }

    #[test]
    fn labels_is_a_post_and_label_values_is_a_get() {
        let r = PromRequest::Labels { start: t(0), end: t(1500), limit: 5 };
        let p = r.parts("");
        assert_eq!((p.method, p.target.as_str()), ("POST", "/api/v1/labels"));
        assert_eq!(p.body.unwrap(), "start=0&end=1.5&limit=5");
        let r = PromRequest::LabelValues {
            label: LabelName::new("instance").unwrap(),
            selector: Some("up{job=~\"a|b\"}".into()),
            start: t(1000),
            end: t(2000),
            limit: 9,
        };
        let p = r.parts("/p");
        assert_eq!(p.method, "GET");
        assert!(p.body.is_none());
        assert_eq!(
            p.target,
            "/p/api/v1/label/instance/values?start=1&end=2&limit=9&match%5B%5D=up%7Bjob%3D~%22a%7Cb%22%7D"
        );
        let r = PromRequest::LabelValues {
            label: LabelName::new("job").unwrap(),
            selector: None,
            start: t(1000),
            end: t(2000),
            limit: 9,
        };
        assert_eq!(r.parts("").target, "/api/v1/label/job/values?start=1&end=2&limit=9");
    }

    #[test]
    fn the_probe_requests_have_no_member() {
        let p = PromRequest::BuildInfo.parts("");
        assert_eq!((p.method, p.target.as_str(), p.body), ("GET", "/api/v1/status/buildinfo", None));
        let p = PromRequest::Flags.parts("/x");
        assert_eq!((p.method, p.target.as_str(), p.body), ("GET", "/x/api/v1/status/flags", None));
    }

    #[test]
    fn a_label_name_follows_the_grammar_of_7_56() {
        assert!(LabelName::new("a").is_some());
        assert!(LabelName::new("_x9").is_some());
        assert!(LabelName::new(&"a".repeat(1024)).is_some());
        for bad in ["", "9a", "a-b", "a b", "a/b", "a%2Fb", "é", "a.b", "__name__\n"] {
            assert!(LabelName::new(bad).is_none(), "{bad:?}");
        }
        assert!(LabelName::new(&"a".repeat(1025)).is_none());
        assert_eq!(LabelName::new("job").unwrap().as_str(), "job");
    }
}
