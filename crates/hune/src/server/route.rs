// SPDX-License-Identifier: MIT OR Apache-2.0
//! The router: the table of the routes of 6.9 and the match of a path (6.1, 6.2, 6.25).
//!
//! The router has no dependency. It maps a method and a path, relative to the root `/` (6.1),
//! to one of three results. The first is a route. The second is `405` with the list of methods.
//! The third is the region of a path that no route names (`404`).

use http::Method;

/// The identity of a route. The dispatcher of the handlers matches on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RouteId {
    Session,
    FoldersList,
    FolderCreate,
    FolderRename,
    FolderDelete,
    DashboardsList,
    DashboardCreate,
    DashboardGet,
    DashboardSave,
    DashboardDelete,
    History,
    HistoryVersion,
    Restore,
    Move,
    PanelQuery,
    VariableOptions,
    AnnotationQuery,
    SourcesList,
    SourcePreview,
    WellKnownActions,
    WellKnownResources,
    PageList,
    PageDashboard,
    /// `GET /alerts`: the shell of the alerts page (30a.2).
    PageAlerts,
    Static,
    // The routes of the alert module (30.3). They exist only with `alerting.enabled = true`.
    AlertsList,
    AlertCreate,
    AlertValidate,
    AlertDryRun,
    /// `POST /api/alerts/run-query` (30.12a): runs the one query of a draft and shows the raw result.
    AlertRunQuery,
    AlertGet,
    AlertSave,
    AlertDelete,
    AlertHistory,
    AlertVersion,
    AlertRestore,
    AlertMove,
    AlertControl,
    AlertValues,
    AlertRuns,
    FolderValues,
    IncidentsList,
    IncidentGet,
    SilencesList,
    SilenceCreate,
    SilenceCancel,
    ChannelsList,
    ChannelSends,
    ChannelTest,
    /// `GET /api/channels/{name}/targets` (30.17): the places where a bot can send.
    ChannelTargets,
    /// `GET /api/channels/{name}/targets/find` (30.17): one Telegram chat by `@name` or id.
    ChannelTargetsFind,
}

impl RouteId {
    /// True for a route of 30.3: a route of the alert module.
    pub fn is_alert(self) -> bool {
        matches!(
            self,
            RouteId::AlertsList
                | RouteId::AlertCreate
                | RouteId::AlertValidate
                | RouteId::AlertDryRun
                | RouteId::AlertRunQuery
                | RouteId::AlertGet
                | RouteId::AlertSave
                | RouteId::AlertDelete
                | RouteId::AlertHistory
                | RouteId::AlertVersion
                | RouteId::AlertRestore
                | RouteId::AlertMove
                | RouteId::AlertControl
                | RouteId::AlertValues
                | RouteId::AlertRuns
                | RouteId::FolderValues
                | RouteId::IncidentsList
                | RouteId::IncidentGet
                | RouteId::SilencesList
                | RouteId::SilenceCreate
                | RouteId::SilenceCancel
                | RouteId::ChannelsList
                | RouteId::ChannelSends
                | RouteId::ChannelTest
                | RouteId::ChannelTargets
                | RouteId::ChannelTargetsFind
        )
    }
}

/// The second segment of each path of 30.3 below `api/`. With `alerting.enabled = false`, each method on a path whose
/// first two segments are `api` and one of these words answers `404 alerting_disabled` (30.1 rule 1, 30.20 rule 1).
pub const ALERT_PATH_WORDS: [&str; 5] = ["alerts", "alert-values", "incidents", "silences", "channels"];

/// True when a relative path is a path of 30.3 or a path below one: `api/alerts`, `api/alerts/x/y` and so on.
pub fn is_alert_path(rel: &str) -> bool {
    let mut parts = rel.split('/');
    parts.next() == Some("api") && parts.next().is_some_and(|w| ALERT_PATH_WORDS.contains(&w))
}

/// The kind of body that a route takes. It gives the size limit (6.27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyClass {
    /// No body.
    None,
    /// A panel query, an options query or an annotation query: 256 KiB.
    Query,
    /// A preview: 512 KiB.
    Preview,
    /// A create or a save of a document: `server.max_request_bytes`.
    Doc,
    /// A restore, a move or a folder route: 16 KiB.
    Small,
}

/// The region of a path (6.9, 6.25). It tells what a path that no route names gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    /// A path under `api/`: JSON `404`.
    Api,
    /// A path under `static/`: JSON `404`.
    Static,
    /// A path under `.well-known/`: JSON `404`.
    WellKnown,
    /// Another path: the shell with the status `404`.
    Page,
}

impl Region {
    /// Gives the region of a relative path.
    pub fn of(rel: &str) -> Region {
        let first = rel.split('/').next().unwrap_or("");
        match first {
            "api" => Region::Api,
            "static" => Region::Static,
            ".well-known" => Region::WellKnown,
            _ => Region::Page,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seg {
    Lit(&'static str),
    Param(&'static str),
    /// The rest of the path, with `/` inside (the static files).
    Rest(&'static str),
}

use Seg::{Lit, Param, Rest};

/// The methods of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Get,
    Post,
    Put,
    Delete,
}

impl Verb {
    fn matches(self, m: &Method) -> bool {
        match self {
            Verb::Get => *m == Method::GET || *m == Method::HEAD,
            Verb::Post => *m == Method::POST,
            Verb::Put => *m == Method::PUT,
            Verb::Delete => *m == Method::DELETE,
        }
    }
}

/// One line of the route table.
#[derive(Debug)]
pub struct RouteSpec {
    /// The identity.
    pub id: RouteId,
    /// The method. A `GET` route also answers `HEAD` (6.2).
    pub verb: Verb,
    /// The label for the log and the metrics (14.7, 14.8): the method and the template.
    pub label: &'static str,
    pattern: &'static [Seg],
    /// Tells if the route changes the store (6.9).
    pub write: bool,
    /// The body class.
    pub body: BodyClass,
    /// The query parameters that the route accepts. `None`: the route checks no parameter.
    pub query: Option<&'static [&'static str]>,
    /// Tells if the route needs `If-Match` (6.3).
    pub needs_if_match: bool,
    /// Tells if the route needs `Idempotency-Key` (6.3).
    pub needs_idempotency: bool,
}

const NO_PARAMS: &[&str] = &[];

// The table reads best with one argument for each column.
#[allow(clippy::too_many_arguments)]
const fn spec(
    id: RouteId,
    verb: Verb,
    label: &'static str,
    pattern: &'static [Seg],
    write: bool,
    body: BodyClass,
    query: Option<&'static [&'static str]>,
    needs_if_match: bool,
    needs_idempotency: bool,
) -> RouteSpec {
    RouteSpec { id, verb, label, pattern, write, body, query, needs_if_match, needs_idempotency }
}

use BodyClass as B;
use RouteId as R;
use Verb::{Delete, Get, Post, Put};

/// The route table of 6.9. Each line is one method on one path template.
pub static ROUTES: &[RouteSpec] = &[
    spec(
        R::Session,
        Get,
        "GET /api/session",
        &[Lit("api"), Lit("session")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::FoldersList,
        Get,
        "GET /api/folders",
        &[Lit("api"), Lit("folders")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::FolderCreate,
        Post,
        "POST /api/folders",
        &[Lit("api"), Lit("folders")],
        true,
        B::Small,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::FolderRename,
        Put,
        "PUT /api/folders/{id}",
        &[Lit("api"), Lit("folders"), Param("id")],
        true,
        B::Small,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::FolderDelete,
        Delete,
        "DELETE /api/folders/{id}",
        &[Lit("api"), Lit("folders"), Param("id")],
        true,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::DashboardsList,
        Get,
        "GET /api/dashboards",
        &[Lit("api"), Lit("dashboards")],
        false,
        B::None,
        Some(&["folder", "q", "tag", "limit", "after"]),
        false,
        false,
    ),
    spec(
        R::DashboardCreate,
        Post,
        "POST /api/dashboards",
        &[Lit("api"), Lit("dashboards")],
        true,
        B::Doc,
        Some(&["validate_only"]),
        false,
        true,
    ),
    spec(
        R::DashboardGet,
        Get,
        "GET /api/dashboards/{uid}",
        &[Lit("api"), Lit("dashboards"), Param("uid")],
        false,
        B::None,
        Some(&["download"]),
        false,
        false,
    ),
    spec(
        R::DashboardSave,
        Put,
        "PUT /api/dashboards/{uid}",
        &[Lit("api"), Lit("dashboards"), Param("uid")],
        true,
        B::Doc,
        Some(&["validate_only"]),
        true,
        true,
    ),
    spec(
        R::DashboardDelete,
        Delete,
        "DELETE /api/dashboards/{uid}",
        &[Lit("api"), Lit("dashboards"), Param("uid")],
        true,
        B::None,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::History,
        Get,
        "GET /api/dashboards/{uid}/history",
        &[Lit("api"), Lit("dashboards"), Param("uid"), Lit("history")],
        false,
        B::None,
        Some(&["limit", "after"]),
        false,
        false,
    ),
    spec(
        R::HistoryVersion,
        Get,
        "GET /api/dashboards/{uid}/history/{n}",
        &[Lit("api"), Lit("dashboards"), Param("uid"), Lit("history"), Param("n")],
        false,
        B::None,
        Some(&["download"]),
        false,
        false,
    ),
    spec(
        R::Restore,
        Post,
        "POST /api/dashboards/{uid}/restore",
        &[Lit("api"), Lit("dashboards"), Param("uid"), Lit("restore")],
        true,
        B::Small,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::Move,
        Post,
        "POST /api/dashboards/{uid}/move",
        &[Lit("api"), Lit("dashboards"), Param("uid"), Lit("move")],
        true,
        B::Small,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::PanelQuery,
        Post,
        "POST /api/dashboards/{uid}/panels/{id}/query",
        &[Lit("api"), Lit("dashboards"), Param("uid"), Lit("panels"), Param("id"), Lit("query")],
        false,
        B::Query,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::VariableOptions,
        Post,
        "POST /api/dashboards/{uid}/variables/{name}/options",
        &[Lit("api"), Lit("dashboards"), Param("uid"), Lit("variables"), Param("name"), Lit("options")],
        false,
        B::Query,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::AnnotationQuery,
        Post,
        "POST /api/dashboards/{uid}/annotations/{index}/query",
        &[Lit("api"), Lit("dashboards"), Param("uid"), Lit("annotations"), Param("index"), Lit("query")],
        false,
        B::Query,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::SourcesList,
        Get,
        "GET /api/sources",
        &[Lit("api"), Lit("sources")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::SourcePreview,
        Post,
        "POST /api/sources/{id}/preview",
        &[Lit("api"), Lit("sources"), Param("id"), Lit("preview")],
        true,
        B::Preview,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::WellKnownActions,
        Get,
        "GET /.well-known/procurauth/actions",
        &[Lit(".well-known"), Lit("procurauth"), Lit("actions")],
        false,
        B::None,
        None,
        false,
        false,
    ),
    spec(
        R::WellKnownResources,
        Get,
        "GET /.well-known/procurauth/resources",
        &[Lit(".well-known"), Lit("procurauth"), Lit("resources")],
        false,
        B::None,
        None,
        false,
        false,
    ),
    // The routes of the alert module (30.3). The router matches `POST /api/alerts/validate`, `POST /api/alerts/dry-run`
    // and `POST /api/alerts/run-query` before the paths with `{uid}`, and no route takes `POST /api/alerts/{uid}`.
    spec(
        R::AlertsList,
        Get,
        "GET /api/alerts",
        &[Lit("api"), Lit("alerts")],
        false,
        B::None,
        Some(&["folder", "state", "channel", "q", "limit", "after"]),
        false,
        false,
    ),
    spec(
        R::AlertCreate,
        Post,
        "POST /api/alerts",
        &[Lit("api"), Lit("alerts")],
        true,
        B::Doc,
        Some(NO_PARAMS),
        false,
        true,
    ),
    spec(
        R::AlertValidate,
        Post,
        "POST /api/alerts/validate",
        &[Lit("api"), Lit("alerts"), Lit("validate")],
        true,
        B::Doc,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::AlertDryRun,
        Post,
        "POST /api/alerts/dry-run",
        &[Lit("api"), Lit("alerts"), Lit("dry-run")],
        true,
        B::Doc,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::AlertRunQuery,
        Post,
        "POST /api/alerts/run-query",
        &[Lit("api"), Lit("alerts"), Lit("run-query")],
        true,
        B::Doc,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::AlertGet,
        Get,
        "GET /api/alerts/{uid}",
        &[Lit("api"), Lit("alerts"), Param("uid")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::AlertSave,
        Put,
        "PUT /api/alerts/{uid}",
        &[Lit("api"), Lit("alerts"), Param("uid")],
        true,
        B::Doc,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::AlertDelete,
        Delete,
        "DELETE /api/alerts/{uid}",
        &[Lit("api"), Lit("alerts"), Param("uid")],
        true,
        B::None,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::AlertHistory,
        Get,
        "GET /api/alerts/{uid}/history",
        &[Lit("api"), Lit("alerts"), Param("uid"), Lit("history")],
        false,
        B::None,
        Some(&["limit", "after"]),
        false,
        false,
    ),
    spec(
        R::AlertVersion,
        Get,
        "GET /api/alerts/{uid}/history/{n}",
        &[Lit("api"), Lit("alerts"), Param("uid"), Lit("history"), Param("n")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::AlertRestore,
        Post,
        "POST /api/alerts/{uid}/restore",
        &[Lit("api"), Lit("alerts"), Param("uid"), Lit("restore")],
        true,
        B::Small,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::AlertMove,
        Post,
        "POST /api/alerts/{uid}/move",
        &[Lit("api"), Lit("alerts"), Param("uid"), Lit("move")],
        true,
        B::Small,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::AlertControl,
        Post,
        "POST /api/alerts/{uid}/control",
        &[Lit("api"), Lit("alerts"), Param("uid"), Lit("control")],
        true,
        B::Small,
        Some(NO_PARAMS),
        true,
        true,
    ),
    spec(
        R::AlertValues,
        Get,
        "GET /api/alerts/{uid}/values",
        &[Lit("api"), Lit("alerts"), Param("uid"), Lit("values")],
        false,
        B::None,
        Some(&["from_ms", "to_ms", "max_points", "max_series"]),
        false,
        false,
    ),
    spec(
        R::AlertRuns,
        Get,
        "GET /api/alerts/{uid}/runs",
        &[Lit("api"), Lit("alerts"), Param("uid"), Lit("runs")],
        false,
        B::None,
        Some(&["from_ms", "to_ms", "max_points"]),
        false,
        false,
    ),
    spec(
        R::FolderValues,
        Get,
        "GET /api/alert-values",
        &[Lit("api"), Lit("alert-values")],
        false,
        B::None,
        Some(&["folder", "from_ms", "to_ms", "max_points"]),
        false,
        false,
    ),
    spec(
        R::IncidentsList,
        Get,
        "GET /api/incidents",
        &[Lit("api"), Lit("incidents")],
        false,
        B::None,
        Some(&["uid", "folder", "kind", "open", "order", "from_ms", "to_ms", "limit", "after"]),
        false,
        false,
    ),
    spec(
        R::IncidentGet,
        Get,
        "GET /api/incidents/{id}",
        &[Lit("api"), Lit("incidents"), Param("id")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::SilencesList,
        Get,
        "GET /api/silences",
        &[Lit("api"), Lit("silences")],
        false,
        B::None,
        Some(&["uid", "folder", "state", "limit", "after"]),
        false,
        false,
    ),
    spec(
        R::SilenceCreate,
        Post,
        "POST /api/silences",
        &[Lit("api"), Lit("silences")],
        true,
        B::Small,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::SilenceCancel,
        Delete,
        "DELETE /api/silences/{id}",
        &[Lit("api"), Lit("silences"), Param("id")],
        true,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::ChannelsList,
        Get,
        "GET /api/channels",
        &[Lit("api"), Lit("channels")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::ChannelSends,
        Get,
        "GET /api/channels/{name}/sends",
        &[Lit("api"), Lit("channels"), Param("name"), Lit("sends")],
        false,
        B::None,
        Some(&["limit", "result"]),
        false,
        false,
    ),
    spec(
        R::ChannelTest,
        Post,
        "POST /api/channels/{name}/test",
        &[Lit("api"), Lit("channels"), Param("name"), Lit("test")],
        true,
        B::Small,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::ChannelTargets,
        Get,
        "GET /api/channels/{name}/targets",
        &[Lit("api"), Lit("channels"), Param("name"), Lit("targets")],
        false,
        B::None,
        Some(NO_PARAMS),
        false,
        false,
    ),
    spec(
        R::ChannelTargetsFind,
        Get,
        "GET /api/channels/{name}/targets/find",
        &[Lit("api"), Lit("channels"), Param("name"), Lit("targets"), Lit("find")],
        false,
        B::None,
        Some(&["q"]),
        false,
        false,
    ),
    spec(R::PageList, Get, "GET /", &[], false, B::None, None, false, false),
    spec(R::PageAlerts, Get, "GET /alerts", &[Lit("alerts")], false, B::None, None, false, false),
    spec(R::PageDashboard, Get, "GET /d/*", &[Lit("d"), Param("uid")], false, B::None, None, false, false),
    spec(
        R::PageDashboard,
        Get,
        "GET /d/*",
        &[Lit("d"), Param("uid"), Param("slug")],
        false,
        B::None,
        None,
        false,
        false,
    ),
    spec(
        R::Static,
        Get,
        "GET /static/*",
        &[Lit("static"), Param("build"), Rest("path")],
        false,
        B::None,
        None,
        false,
        false,
    ),
];

/// The values of the path parameters of a matched route.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Params(Vec<(&'static str, String)>);

impl Params {
    /// Gives the value of a parameter. The value is the raw text of the path: no percent decoding.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| *k == name).map(|(_, v)| v.as_str())
    }
}

/// The result of the match of a request.
#[derive(Debug)]
pub enum Matched {
    /// A route.
    Route(&'static RouteSpec, Params),
    /// The path exists but not with this method (`405`). The value is the header `Allow`.
    MethodNotAllowed(String),
    /// No route names this path (`404`).
    NotFound(Region),
}

fn match_pattern(pattern: &[Seg], segments: &[&str]) -> Option<Params> {
    let mut params = Vec::new();
    let mut i = 0;
    for seg in pattern {
        match seg {
            Lit(text) => {
                if segments.get(i) != Some(text) {
                    return None;
                }
                i += 1;
            }
            Param(name) => {
                let value = segments.get(i).filter(|v| !v.is_empty())?;
                params.push((*name, (*value).to_owned()));
                i += 1;
            }
            Rest(name) => {
                if segments.get(i).is_none_or(|v| v.is_empty()) {
                    return None;
                }
                params.push((*name, segments[i..].join("/")));
                i = segments.len();
            }
        }
    }
    (i == segments.len()).then_some(Params(params))
}

fn split(rel: &str) -> Vec<&str> {
    if rel.is_empty() { Vec::new() } else { rel.split('/').collect() }
}

/// The header `Allow` for the verbs of a path, in a fixed order. A `GET` also lists `HEAD`.
fn allow_header(verbs: &[Verb]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for (verb, names) in
        [(Get, &["GET", "HEAD"][..]), (Post, &["POST"][..]), (Put, &["PUT"][..]), (Delete, &["DELETE"][..])]
    {
        if verbs.contains(&verb) {
            out.extend_from_slice(names);
        }
    }
    out.join(", ")
}

/// Matches a method and a path relative to the base path (6.1).
///
/// `OPTIONS` always gives `405` (6.2): the header `Allow` lists the methods of the path, or
/// `GET, HEAD` when no route names the path.
pub fn route(method: &Method, rel: &str) -> Matched {
    let segments = split(rel);
    let mut allowed: Vec<Verb> = Vec::new();
    let mut found: Option<(&'static RouteSpec, Params)> = None;
    for spec in ROUTES {
        if let Some(params) = match_pattern(spec.pattern, &segments) {
            if !allowed.contains(&spec.verb) {
                allowed.push(spec.verb);
            }
            if found.is_none() && spec.verb.matches(method) {
                found = Some((spec, params));
            }
        }
    }
    if *method == Method::OPTIONS {
        let allow = if allowed.is_empty() { "GET, HEAD".to_owned() } else { allow_header(&allowed) };
        return Matched::MethodNotAllowed(allow);
    }
    match found {
        Some((spec, params)) => Matched::Route(spec, params),
        None if !allowed.is_empty() => Matched::MethodNotAllowed(allow_header(&allowed)),
        None => Matched::NotFound(Region::of(rel)),
    }
}

/// The path of a request relative to the root `/`: the text after the first `/`. Gives `None` when the path does
/// not start with `/` (6.1). Hune has no path prefix: the proxy removes it before the request arrives.
pub fn relative(path: &str) -> Option<&str> {
    path.strip_prefix('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_of(method: &Method, rel: &str) -> Option<(RouteId, Params)> {
        match route(method, rel) {
            Matched::Route(s, p) => Some((s.id, p)),
            _ => None,
        }
    }

    #[test]
    fn route_table_has_the_routes_of_6_9() {
        let apis = ROUTES.iter().filter(|r| r.label.contains("/api/") || r.label.contains(".well-known")).count();
        // 21 routes of 6.9 and the 26 routes of 30.3, and the pages and the static files.
        assert_eq!(apis, 47);
        assert_eq!(ROUTES.len(), 52);
        for r in ROUTES {
            assert!(r.label.starts_with(match r.verb {
                Get => "GET ",
                Post => "POST ",
                Put => "PUT ",
                Delete => "DELETE ",
            }));
        }
    }

    #[test]
    fn write_routes_are_the_ones_of_6_9() {
        let writes: Vec<&str> = ROUTES.iter().filter(|r| r.write && !r.id.is_alert()).map(|r| r.label).collect();
        assert_eq!(
            writes,
            [
                "POST /api/folders",
                "PUT /api/folders/{id}",
                "DELETE /api/folders/{id}",
                "POST /api/dashboards",
                "PUT /api/dashboards/{uid}",
                "DELETE /api/dashboards/{uid}",
                "POST /api/dashboards/{uid}/restore",
                "POST /api/dashboards/{uid}/move",
                "POST /api/sources/{id}/preview",
            ]
        );
    }

    #[test]
    fn write_routes_of_30_3_are_each_post_put_and_delete() {
        let writes: Vec<&str> = ROUTES.iter().filter(|r| r.id.is_alert() && r.write).map(|r| r.label).collect();
        assert_eq!(
            writes,
            [
                "POST /api/alerts",
                "POST /api/alerts/validate",
                "POST /api/alerts/dry-run",
                "POST /api/alerts/run-query",
                "PUT /api/alerts/{uid}",
                "DELETE /api/alerts/{uid}",
                "POST /api/alerts/{uid}/restore",
                "POST /api/alerts/{uid}/move",
                "POST /api/alerts/{uid}/control",
                "POST /api/silences",
                "DELETE /api/silences/{id}",
                "POST /api/channels/{name}/test",
            ]
        );
        for r in ROUTES.iter().filter(|r| r.id.is_alert()) {
            assert_eq!(r.write, r.verb != Get, "{}", r.label);
        }
    }

    #[test]
    fn the_route_words_come_before_the_paths_with_a_uid() {
        assert_eq!(id_of(&Method::POST, "api/alerts/validate").unwrap().0, RouteId::AlertValidate);
        assert_eq!(id_of(&Method::POST, "api/alerts/dry-run").unwrap().0, RouteId::AlertDryRun);
        assert_eq!(id_of(&Method::POST, "api/alerts/run-query").unwrap().0, RouteId::AlertRunQuery);
        let (id, p) = id_of(&Method::GET, "api/alerts/run-query").unwrap();
        assert_eq!((id, p.get("uid")), (RouteId::AlertGet, Some("run-query")));
        assert_eq!(id_of(&Method::PUT, "api/alerts/run-query").unwrap().0, RouteId::AlertSave);
        // A volume alert with the uid `validate` stays readable: no route of a uid takes `POST` (30.3).
        let (id, p) = id_of(&Method::GET, "api/alerts/validate").unwrap();
        assert_eq!((id, p.get("uid")), (RouteId::AlertGet, Some("validate")));
        assert_eq!(id_of(&Method::PUT, "api/alerts/dry-run").unwrap().0, RouteId::AlertSave);
        let Matched::MethodNotAllowed(a) = route(&Method::POST, "api/alerts/disk-free") else { panic!() };
        assert_eq!(a, "GET, HEAD, PUT, DELETE");
        assert_eq!(id_of(&Method::GET, "alerts").unwrap().0, RouteId::PageAlerts);
    }

    #[test]
    fn the_paths_of_30_3_and_below() {
        for rel in [
            "api/alerts",
            "api/alerts/x/y/z",
            "api/alert-values",
            "api/incidents/1",
            "api/silences",
            "api/channels/a/test",
        ] {
            assert!(is_alert_path(rel), "{rel}");
        }
        for rel in ["alerts", "api/dashboards", "api/alertsx", "api", "", "api/sources"] {
            assert!(!is_alert_path(rel), "{rel}");
        }
        // Each route of the module is on a path of 30.3, and no other route is.
        for r in ROUTES {
            let sample: Vec<&str> = r
                .pattern
                .iter()
                .map(|s| match s {
                    Lit(t) => *t,
                    Param(_) | Rest(_) => "x",
                })
                .collect();
            assert_eq!(is_alert_path(&sample.join("/")), r.id.is_alert(), "{}", r.label);
        }
    }

    #[test]
    fn patterns_and_params() {
        let (id, p) = id_of(&Method::GET, "api/dashboards/nodes/history/12").unwrap();
        assert_eq!(id, RouteId::HistoryVersion);
        assert_eq!(p.get("uid"), Some("nodes"));
        assert_eq!(p.get("n"), Some("12"));
        let (id, p) = id_of(&Method::POST, "api/dashboards/u/panels/4/query").unwrap();
        assert_eq!(id, RouteId::PanelQuery);
        assert_eq!((p.get("uid"), p.get("id")), (Some("u"), Some("4")));
        let (id, p) = id_of(&Method::POST, "api/dashboards/u/variables/env/options").unwrap();
        assert_eq!(id, RouteId::VariableOptions);
        assert_eq!(p.get("name"), Some("env"));
        let (id, p) = id_of(&Method::POST, "api/dashboards/u/annotations/3/query").unwrap();
        assert_eq!(id, RouteId::AnnotationQuery);
        assert_eq!((p.get("uid"), p.get("index")), (Some("u"), Some("3")));
        assert_eq!(id_of(&Method::GET, "").unwrap().0, RouteId::PageList);
        assert_eq!(id_of(&Method::GET, "d/abc").unwrap().0, RouteId::PageDashboard);
        let (id, p) = id_of(&Method::GET, "d/abc/my-slug").unwrap();
        assert_eq!((id, p.get("slug")), (RouteId::PageDashboard, Some("my-slug")));
        let (id, p) = id_of(&Method::GET, "static/0123456789abcdef/js/vendor/x.js").unwrap();
        assert_eq!(
            (id, p.get("build"), p.get("path")),
            (RouteId::Static, Some("0123456789abcdef"), Some("js/vendor/x.js"))
        );
    }

    #[test]
    fn head_follows_get() {
        assert_eq!(id_of(&Method::HEAD, "api/session").unwrap().0, RouteId::Session);
        assert_eq!(id_of(&Method::HEAD, "").unwrap().0, RouteId::PageList);
        assert!(matches!(route(&Method::HEAD, "api/sources/x/preview"), Matched::MethodNotAllowed(_)));
    }

    #[test]
    fn method_not_allowed_lists_allow() {
        let Matched::MethodNotAllowed(a) = route(&Method::DELETE, "api/session") else { panic!() };
        assert_eq!(a, "GET, HEAD");
        let Matched::MethodNotAllowed(a) = route(&Method::PATCH, "api/folders") else { panic!() };
        assert_eq!(a, "GET, HEAD, POST");
        let Matched::MethodNotAllowed(a) = route(&Method::POST, "api/dashboards/u") else { panic!() };
        assert_eq!(a, "GET, HEAD, PUT, DELETE");
    }

    #[test]
    fn preview_post_is_a_route_and_get_is_405() {
        assert_eq!(id_of(&Method::POST, "api/sources/s/preview").unwrap().0, RouteId::SourcePreview);
        let Matched::MethodNotAllowed(a) = route(&Method::GET, "api/sources/s/preview") else { panic!() };
        assert_eq!(a, "POST");
    }

    #[test]
    fn options_is_always_405() {
        for rel in ["api/session", "", "d/x", "api/unknown", "static/a/b", "nope", "api/dashboards/u"] {
            let Matched::MethodNotAllowed(a) = route(&Method::OPTIONS, rel) else { panic!("{rel}") };
            assert!(!a.is_empty());
        }
        let Matched::MethodNotAllowed(a) = route(&Method::OPTIONS, "api/dashboards") else { panic!() };
        assert_eq!(a, "GET, HEAD, POST");
    }

    #[test]
    fn unknown_paths_by_region() {
        let region = |rel: &str| match route(&Method::GET, rel) {
            Matched::NotFound(r) => r,
            other => panic!("{rel}: {other:?}"),
        };
        assert_eq!(region("api/nothing"), Region::Api);
        assert_eq!(region("api/dashboards/"), Region::Api);
        assert_eq!(region("api"), Region::Api);
        assert_eq!(region("static"), Region::Static);
        assert_eq!(region("static/abc"), Region::Static);
        assert_eq!(region(".well-known/other"), Region::WellKnown);
        assert_eq!(region("whatever"), Region::Page);
        assert_eq!(region("d/a/b/c"), Region::Page);
        assert_eq!(region("favicon.ico"), Region::Page);
        assert_eq!(region("apix"), Region::Page);
    }

    #[test]
    fn routing_starts_at_the_root() {
        assert_eq!(relative("/api/session"), Some("api/session"));
        assert_eq!(relative("/"), Some(""));
        assert_eq!(relative("/d/nodes/node-disk"), Some("d/nodes/node-disk"));
        // A path that does not start with `/` has no route (6.1).
        assert_eq!(relative(""), None);
        assert_eq!(relative("*"), None);
        assert_eq!(relative("api/session"), None);
        // A prefix that the proxy did not remove is a path like another: no route names it, so it is a page path.
        let hune = relative("/hune/api/session").unwrap();
        assert_eq!(hune, "hune/api/session");
        assert!(matches!(route(&Method::GET, hune), Matched::NotFound(Region::Page)));
        assert!(matches!(route(&Method::GET, relative("/hune/").unwrap()), Matched::NotFound(Region::Page)));
        assert!(matches!(route(&Method::GET, relative("/api/session").unwrap()), Matched::Route(..)));
    }

    #[test]
    fn if_match_and_idempotency_flags() {
        let by = |id: RouteId| ROUTES.iter().find(|r| r.id == id).unwrap();
        assert!(by(RouteId::DashboardSave).needs_if_match && by(RouteId::DashboardSave).needs_idempotency);
        assert!(by(RouteId::DashboardDelete).needs_if_match);
        assert!(!by(RouteId::DashboardCreate).needs_if_match && by(RouteId::DashboardCreate).needs_idempotency);
        assert!(by(RouteId::Restore).needs_if_match && by(RouteId::Move).needs_idempotency);
        assert!(!by(RouteId::FolderCreate).needs_idempotency);
    }
}
