// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the type `service_graph` (15.6, 4.33k) from the plugin Novatec Service Dependency Graph.
//!
//! The plugin reads rows that name a service and one origin, target or external system. Hune reads one edge list, so
//! the type row is `changed` and the author writes a query with one row for each edge. The outgoing columns of the
//! plugin give the edge columns. The plugin ignores `fieldConfig`, so the importer builds `fields` from the rows of
//! 15.6 only: the thresholds of the two health colours and the link of the drill-down.

use serde_json::{Value, json};

use super::{Ctx, Fallback, Node, OptWalk, Out};
use crate::colour::colour;
use crate::fields::check_link;
use crate::item::is_trivial;
use crate::options::ImportOptions;
use crate::util::has_control;

/// The members that the importer moves to the field configuration.
pub(crate) struct Mapped {
    /// The member `options`.
    pub options: Out,
    /// The thresholds of the two health colours, when the panel has a colour field.
    pub thresholds: Option<Out>,
    /// The link of the drill-down, when the panel has one.
    pub link: Option<Out>,
}

/// The default of the plugin for a text member of `dataMapping` or `style`: the name or the colour.
const DEFAULT_HEALTHY: &str = "rgb(87, 148, 242)";
const DEFAULT_DANGER: &str = "rgb(196, 22, 42)";
const DEFAULT_NO_DATA: &str = "rgb(123, 123, 138)";

/// A member of `dataMapping` that has no equal in Hune: its default name is metadata. Another name is `unsupported`.
const NO_EQUAL: [(&str, &str); 6] = [
    ("sourceColumn", "origin_service"),
    ("extOrigin", "external_origin"),
    ("extTarget", "external_target"),
    ("type", "type"),
    ("namespaceColumn", "namespace"),
    ("baselineRtUpper", "threshold"),
];

/// A member of `dataMapping` that the card of Hune shows with every other field: its default name is metadata.
const SHOWN_IN_CARD: [(&str, &str); 4] = [
    ("errorRateColumn", "error-rate"),
    ("requestRateColumn", "request-rate"),
    ("responseTimeColumn", "response-time"),
    ("responseTimeOutgoingColumn", "response-time-out"),
];

/// A name of a field: 1 to 1024 bytes. The empty text means "no column" in the plugin.
fn name_of(ctx: &mut Ctx, node: Option<&Node>, default: &str) -> Option<String> {
    let Some(n) = node else { return Some(default.to_owned()) };
    match n.str() {
        Some("") => None,
        Some(t) if t.len() <= 1024 && !has_control(t) => Some(t.to_owned()),
        _ => {
            ctx.unsupported(
                &n.ptr,
                Some(n.v),
                "the column name must be a text of 1 to 1024 bytes with no control character",
                Fallback::other("no field name (null)"),
            );
            None
        }
    }
}

fn out_name(name: &Option<String>) -> Out {
    Out::opt_s(name.as_deref())
}

/// A flag with the default of the plugin.
fn flag(ctx: &mut Ctx, node: Option<&Node>, default: bool) -> bool {
    let Some(n) = node else { return default };
    match n.v.as_bool() {
        Some(b) => b,
        None => {
            ctx.unsupported(
                &n.ptr,
                Some(n.v),
                "the value must be true or false",
                Fallback::other("the plugin default"),
            );
            default
        }
    }
}

/// A member that Hune cannot give. It is metadata when the value is the default of the plugin or "off".
fn no_equal(ctx: &mut Ctx, node: Option<&Node>, default: Option<&Value>, reason: &str) {
    let Some(n) = node else { return };
    if default.is_some_and(|d| d == n.v) || is_trivial(n.v) && default.is_none() {
        ctx.meta();
    } else {
        ctx.unsupported(&n.ptr, Some(n.v), reason, Fallback::MemberRemoved);
    }
}

/// A member that the plugin shows and Hune shows in the card: metadata at the default, else listed.
fn listed(ctx: &mut Ctx, node: Option<&Node>, default: &Value, reason: &str) {
    let Some(n) = node else { return };
    if n.v == default {
        ctx.meta();
    } else {
        ctx.dropped(&n.ptr, Some(n.v), reason);
    }
}

/// The default lists of icons of the plugin.
fn default_icons() -> Value {
    json!([{"pattern": "java", "filename": "java"}, {"pattern": "spok|star trek", "filename": "star_trek"}])
}

fn default_external_icons() -> Value {
    json!([
        {"pattern": "web", "filename": "web"}, {"pattern": "jms", "filename": "message"},
        {"pattern": "jdbc", "filename": "database"}, {"pattern": "http", "filename": "http"}
    ])
}

/// The options of a new panel of the plugin: the value of each member that the plugin takes when the member is absent.
fn plugin_defaults() -> Value {
    let mut mapping = serde_json::Map::new();
    let named = [
        ("aggregationType", "service"),
        ("targetColumn", "target_service"),
        ("errorRateOutgoingColumn", "error-rate-out"),
        ("requestRateOutgoingColumn", "request-rate-out"),
    ];
    for (key, default) in named.iter().chain(NO_EQUAL.iter()).chain(SHOWN_IN_CARD.iter()) {
        mapping.insert((*key).to_owned(), json!(default));
    }
    mapping.insert("namespaceDelimiter".to_owned(), json!("."));
    mapping.insert("showDummyData".to_owned(), json!(false));
    json!({
        "dataMapping": mapping,
        "drillDownLink": "",
        "externalIcons": default_external_icons(),
        "filterEmptyConnections": true,
        "icons": default_icons(),
        "showBaselines": false,
        "showConnectionStats": true,
        "showDebugInformation": false,
        "style": {"dangerColor": DEFAULT_DANGER, "healthyColor": DEFAULT_HEALTHY, "noDataColor": DEFAULT_NO_DATA},
        "sumTimings": true,
        "timeFormat": "m"
    })
}

/// Gives the options with the plugin default for each absent member, or `None` when the value is not an object. The
/// two objects `dataMapping` and `style` take the default of each absent member. A default member gives the item that
/// the same member gives when the plugin writes it (15.6).
fn with_defaults(options: Option<&Node>) -> Option<Value> {
    let given = options.map(|n| n.v).filter(|v| !v.is_null());
    if given.is_some_and(|v| !v.is_object()) {
        return None;
    }
    let Value::Object(defaults) = plugin_defaults() else { return None };
    let mut merged = given.and_then(Value::as_object).cloned().unwrap_or_default();
    for (key, default) in defaults {
        match merged.get_mut(&key) {
            Some(Value::Object(have)) if matches!(key.as_str(), "dataMapping" | "style") => {
                if let Value::Object(inner) = default {
                    for (k, v) in inner {
                        have.entry(k).or_insert(v);
                    }
                }
            }
            Some(Value::Null) | None => {
                merged.insert(key, default);
            }
            Some(_) => {}
        }
    }
    Some(Value::Object(merged))
}

/// Maps the `options` of a panel of the plugin to the `options` of a `service_graph` (15.6). `at` is the pointer of
/// `options` in the input, for the members that the input leaves out.
pub(crate) fn service_graph_options(ctx: &mut Ctx, opts: &ImportOptions, options: Option<Node>, at: &str) -> Mapped {
    let merged = with_defaults(options.as_ref());
    let base = options.as_ref().map_or_else(|| at.to_owned(), |n| n.ptr.clone());
    let options = match &merged {
        Some(v) => Some(Node::root(v, &base)),
        None => options,
    };
    let mut w = OptWalk::new(ctx, options, "options");
    let mapping = w.take("dataMapping");
    let style = w.take("style");
    let sum_timings = w.take("sumTimings");
    let stats = w.take("showConnectionStats");
    let filter_empty = w.take("filterEmptyConnections");
    let debug = w.take("showDebugInformation");
    let baselines = w.take("showBaselines");
    let time_format = w.take("timeFormat");
    let icons = w.take("icons");
    let external_icons = w.take("externalIcons");
    let drill = w.take("drillDownLink");
    if w.take("animate").is_some() {
        ctx.meta();
    }
    w.finish(ctx);

    let mut m = OptWalk::new(ctx, mapping, "dataMapping");
    let aggregation = m.take("aggregationType");
    let target_col = m.take("targetColumn");
    let error_out = m.take("errorRateOutgoingColumn");
    let rate_out = m.take("requestRateOutgoingColumn");
    let others: Vec<(&str, &str, Option<Node>)> = NO_EQUAL.iter().map(|(k, d)| (*k, *d, m.take(k))).collect();
    let in_card: Vec<(&str, &str, Option<Node>)> = SHOWN_IN_CARD.iter().map(|(k, d)| (*k, *d, m.take(k))).collect();
    let delimiter = m.take("namespaceDelimiter");
    // The editor of the plugin writes this member with a capital S, and the plugin never reads it.
    let delimiter_bug = m.take("nameSpaceDelimiter");
    let dummy = m.take("showDummyData");
    m.finish(ctx);

    // The two names of the edge: they map as they are.
    let source = name_of(ctx, aggregation.as_ref(), "service");
    let mut target = name_of(ctx, target_col.as_ref(), "target_service");
    if aggregation.is_some() {
        ctx.ok();
    }
    if target_col.is_some() {
        ctx.ok();
    }
    if source.is_some()
        && source == target
        && let Some(n) = target_col.as_ref().or(aggregation.as_ref())
    {
        ctx.unsupported(
            &n.ptr,
            Some(n.v),
            "the source field and the target field must have two names (4.33k, rule 2)",
            Fallback::other("the field named target (null)"),
        );
        target = None;
    }

    // The colour field: the outgoing error column. The two health colours become two thresholds.
    let color = name_of(ctx, error_out.as_ref(), "error-rate-out");
    let healthy = style_colour(ctx, &style, "healthyColor", DEFAULT_HEALTHY);
    let danger = style_colour(ctx, &style, "dangerColor", DEFAULT_DANGER);
    let thresholds = match (&color, healthy, danger) {
        (Some(_), Some(h), Some(d)) => Some(Out::obj([
            ("mode", Out::s("absolute")),
            (
                "steps",
                Out::Arr(vec![
                    Out::obj([("value", Out::Null), ("color", Out::Str(h))]),
                    Out::obj([("value", Out::Int(1)), ("color", Out::Str(d))]),
                ]),
            ),
        ])),
        _ => None,
    };
    if let Some(n) = error_out.as_ref() {
        match &color {
            Some(_) => ctx.changed(
                &n.ptr,
                Some(n.v),
                "the plugin shows the share of errors in a ring; Hune colours by the count: the thresholds are the two health colours and one error gives the danger colour",
            ),
            None => ctx.meta(),
        }
    }

    // The label field: the outgoing request column, with the statistics of the connections.
    let stats_on = flag(ctx, stats.as_ref(), true);
    let rate_name = name_of(ctx, rate_out.as_ref(), "request-rate-out");
    let label = if stats_on { rate_name.clone() } else { None };
    if let Some(n) = stats.as_ref() {
        if stats_on && label.is_some() {
            ctx.changed(
                &n.ptr,
                Some(n.v),
                "the plugin shows three numbers on an edge; Hune shows the display text of one field (the outgoing request column)",
            );
        } else {
            ctx.meta();
        }
    }
    if let Some(n) = rate_out.as_ref() {
        if stats_on && label.is_some() {
            ctx.ok();
        } else if n.str().is_some_and(|t| t.len() <= 1024 && !has_control(t)) {
            listed(ctx, Some(n), &Value::String("request-rate-out".to_owned()), "ignored: no label on the edges");
        }
    }

    for (key, default, node) in &others {
        let reason = match *key {
            "namespaceColumn" => "Hune has no node groups and no layers",
            "baselineRtUpper" => "a response time limit for each node is not in Hune",
            _ => {
                "Hune has one pair of columns for each edge: a row with an origin, an external system or a type of the plugin needs another query"
            }
        };
        no_equal(ctx, node.as_ref(), Some(&Value::String((*default).to_owned())), reason);
    }
    no_equal(ctx, delimiter.as_ref(), Some(&json!(".")), "Hune has no node groups and no layers");
    listed(
        ctx,
        delimiter_bug.as_ref(),
        &json!("."),
        "ignored by the plugin: the editor writes a member that the plugin never reads",
    );
    for (_, default, node) in &in_card {
        listed(
            ctx,
            node.as_ref(),
            &Value::String((*default).to_owned()),
            "the plugin shows this number in the text of a node; Hune shows every field of the row in the card",
        );
    }
    no_equal(ctx, dummy.as_ref(), Some(&json!(false)), "the sample data of the plugin is not in Hune");
    no_equal(ctx, baselines.as_ref(), Some(&json!(false)), "a response time limit for each node is not in Hune");
    no_equal(ctx, debug.as_ref(), Some(&json!(false)), "Hune has no debug information");

    if let Some(n) = sum_timings.as_ref() {
        if n.v.as_bool() == Some(false) {
            ctx.meta();
        } else {
            ctx.unsupported(
                &n.ptr,
                Some(n.v),
                "the plugin divides the response times by the count; Hune shows a field as it is: the query must return the mean",
                Fallback::MemberRemoved,
            );
        }
    }
    if let Some(n) = filter_empty.as_ref() {
        if n.v.as_bool() == Some(false) {
            ctx.meta();
        } else {
            ctx.changed(
                &n.ptr,
                Some(n.v),
                "the plugin hides an edge with no number; Hune draws each row that the query returns",
            );
        }
    }
    if let Some(n) = time_format.as_ref() {
        if n.str() == Some("m") {
            ctx.meta();
        } else {
            ctx.changed(
                &n.ptr,
                Some(n.v),
                "the plugin chooses the largest time unit of its text; Hune uses the unit of the field",
            );
        }
    }
    no_equal(ctx, icons.as_ref(), Some(&default_icons()), "Hune loads no icon image");
    no_equal(ctx, external_icons.as_ref(), Some(&default_external_icons()), "Hune loads no icon image");
    style_rest(ctx, &style, color.is_some());
    let link = drill_down(ctx, opts, drill.as_ref());

    Mapped {
        options: Out::obj([
            ("source_field", out_name(&source)),
            ("target_field", out_name(&target)),
            ("color_field", out_name(&color)),
            ("label_field", out_name(&label)),
        ]),
        thresholds,
        link,
    }
}

/// A health colour of `style`. The default of the plugin when the member is absent. `None` when the text is no colour.
fn style_colour(ctx: &mut Ctx, style: &Option<Node>, key: &str, default: &str) -> Option<String> {
    let Some(node) = style.as_ref().and_then(|s| s.get(key)).filter(|n| !n.is_null()) else {
        return Some(default.to_owned());
    };
    colour(ctx, &node, Fallback::other("no thresholds"))
}

/// The members of `style` that no colour of a threshold uses: the colour of a node with no data, and an unknown member.
fn style_rest(ctx: &mut Ctx, style: &Option<Node>, has_colour: bool) {
    let Some(s) = style else { return };
    let Some(map) = s.v.as_object() else {
        ctx.unsupported(&s.ptr, Some(s.v), "style must be an object", Fallback::MemberRemoved);
        return;
    };
    for key in map.keys() {
        let Some(n) = s.get(key) else { continue };
        match key.as_str() {
            "healthyColor" | "dangerColor" => {
                if !has_colour {
                    if n.str() == Some(if key == "healthyColor" { DEFAULT_HEALTHY } else { DEFAULT_DANGER }) {
                        ctx.meta();
                    } else {
                        ctx.dropped(&n.ptr, Some(n.v), "the panel has no colour field: the colour has no use");
                    }
                }
            }
            "noDataColor" => {
                if n.str() == Some(DEFAULT_NO_DATA) {
                    ctx.meta();
                } else {
                    ctx.dropped(&n.ptr, Some(n.v), "the colour of a node with no value is the neutral token of Hune");
                }
            }
            _ => ctx.unknown_member(&n.ptr, n.v),
        }
    }
}

/// The drill-down link of the plugin: the first `{}` is the node. It becomes one data link of the source field.
fn drill_down(ctx: &mut Ctx, opts: &ImportOptions, node: Option<&Node>) -> Option<Out> {
    let n = node?;
    let Some(text) = n.str() else {
        ctx.unsupported(&n.ptr, Some(n.v), "the link must be a text", Fallback::LinkRemoved);
        return None;
    };
    if text.is_empty() {
        ctx.meta();
        return None;
    }
    let url = check_link(ctx, opts, n, "Open", &text.replacen("{}", "${__value.text}", 1))?;
    ctx.changed(
        &n.ptr,
        Some(n.v),
        "the link becomes a data link of the source field: the first {} is the id of the node (${__value.text})",
    );
    Some(Out::obj([("title", Out::s("Open")), ("url", Out::Str(url)), ("target_blank", Out::Bool(true))]))
}

/// The `fieldConfig` of a panel of the plugin: the plugin ignores it. The members are metadata when they are empty.
pub(crate) fn ignore_field_config(ctx: &mut Ctx, node: Option<Node>) {
    let Some(n) = node.filter(|n| !n.is_null()) else { return };
    if is_trivial(n.v) {
        ctx.meta();
    } else {
        ctx.dropped(&n.ptr, Some(n.v), "ignored by the plugin");
    }
}

/// Puts the thresholds and the link in `fields.defaults`, in the order of 4.18.
pub(crate) fn merge_fields(fields: &mut Out, mapped: &Mapped) {
    let Out::Obj(top) = fields else { return };
    let Some((_, Out::Obj(defaults))) = top.iter_mut().find(|(k, _)| k == "defaults") else { return };
    if let Some(t) = &mapped.thresholds {
        defaults.push(("thresholds".to_owned(), t.clone()));
    }
    if let Some(l) = &mapped.link {
        defaults.push(("links".to_owned(), Out::Arr(vec![l.clone()])));
    }
}
