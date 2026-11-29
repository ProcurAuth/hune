// SPDX-License-Identifier: MIT OR Apache-2.0
//! The panel of the Vonage Status plugin (id `vonage-status-panel`) as a `status` panel (15.6, 4.33h).
//!
//! The plugin keeps its judge of a series in `fieldConfig.defaults.custom` (`thresholds` with a handler, `aggregation`,
//! `displayAliasType`) and in the overrides. The importer turns the numeric limits into threshold steps (4.21) and the
//! property `worse_when` (4.18). The standard thresholds, mappings, colour, limits and no-value text of the panel
//! are ignored by the plugin, so they are `dropped` and never mapped (D115).

use serde_json::{Value, json};

use crate::colour::colour;
use crate::fields::{FieldCx, Props, field_config, links, set_default_property};
use crate::item::{Ctx, Fallback, is_trivial};
use crate::options::ImportOptions;
use crate::out::Out;
use crate::util::{as_flag, as_int, chars, has_control};
use crate::walk::Node;

use super::OptWalk;

/// The colours of the plugin (its defaults): OK, warning, critical and disabled.
const DEFAULT_OK: &str = "#73BF69";
const DEFAULT_WARN: &str = "#FF9830";
const DEFAULT_CRIT: &str = "#F2495C";
const DEFAULT_DISABLE: &str = "#808080";
/// The default limits of the plugin: warning 70 and critical 90.
const DEFAULT_WARN_LIMIT: f64 = 70.0;
const DEFAULT_CRIT_LIMIT: f64 = 90.0;

/// The colours of the three steps that the importer writes, and the values of `fieldConfig.defaults.custom` that an
/// override inherits (the plugin merges them key by key).
#[derive(Debug, Default)]
pub(crate) struct StatusState {
    pub ok: String,
    pub warn: String,
    pub crit: String,
    defaults: std::cell::RefCell<std::collections::BTreeMap<&'static str, Value>>,
}

impl StatusState {
    fn default_of(&self, key: &str) -> Option<Value> {
        self.defaults.borrow().get(key).cloned()
    }

    fn remember(&self, key: &'static str, node: &Node) {
        self.defaults.borrow_mut().insert(key, node.v.clone());
    }
}

/// The result of the conversion of one panel.
pub(crate) struct Converted {
    pub fields: Out,
    pub options: Out,
    pub title: String,
    pub links: Vec<Out>,
}

/// The aggregation of the plugin as a `calc` of 4.26 (15.6). Another id has no row.
fn aggregation_calc(id: &str) -> Option<&'static str> {
    Some(match id {
        "last" => "last",
        "first" => "first",
        "max" => "max",
        "min" => "min",
        "sum" => "total",
        "mean" => "mean",
        "delta" => "delta",
        _ => return None,
    })
}

fn flag_option(ctx: &mut Ctx, node: Option<Node>, on: impl FnOnce(&mut Ctx, &Node)) {
    let Some(node) = node.filter(|n| !n.is_null()) else { return };
    match as_flag(node.v) {
        Some(false) => ctx.meta(),
        Some(true) => on(ctx, &node),
        None => ctx.unsupported(&node.ptr, Some(node.v), "the value must be true or false", Fallback::MemberRemoved),
    }
}

fn steps(values: [(Option<f64>, &str); 3]) -> Out {
    Out::Arr(
        values
            .iter()
            .map(|(v, c)| Out::obj([("value", v.map_or(Out::Null, Out::Num)), ("color", Out::s(c))]))
            .collect(),
    )
}

fn thresholds_out(list: Out) -> Out {
    Out::obj([("mode", Out::s("absolute")), ("steps", list)])
}

/// Reads a limit: a number, or a text of a number (the editor of the plugin saves the text of the field).
fn limit(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite() && !s.trim().is_empty()),
        _ => None,
    }
}

/// Tells if the standard thresholds have the Grafana default: green from the base, red from 80.
fn default_thresholds(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    let mode = o.get("mode").and_then(Value::as_str).unwrap_or("absolute");
    let Some(list) = o.get("steps").and_then(Value::as_array) else { return false };
    let step = |i: usize, color: &str, value: &dyn Fn(&Value) -> bool| {
        list.get(i).is_some_and(|s| s.get("color").and_then(Value::as_str) == Some(color) && value(&s["value"]))
    };
    mode == "absolute"
        && o.len() <= 2
        && list.len() == 2
        && step(0, "green", &|v| v.is_null() || v.as_f64() == Some(0.0))
        && step(1, "red", &|v| v.as_f64() == Some(80.0))
}

/// Maps one property of the field configuration of a status panel. Gives `true` when this function handled the key.
/// The units, the decimals and the display name go to the common code (15.6).
pub(crate) fn property(
    st: &StatusState,
    ctx: &mut Ctx,
    key: &str,
    node: &Node<'_>,
    in_defaults: bool,
    props: &mut Props,
) -> bool {
    let ignored = "ignored by the plugin";
    match key {
        "custom.aggregation" => {
            let Some(id) = node.str() else {
                ctx.unsupported(&node.ptr, Some(node.v), "the aggregation must be a text", Fallback::other("last"));
                return true;
            };
            if in_defaults {
                if aggregation_calc(id).is_some() {
                    st.remember("aggregation", node);
                    ctx.ok();
                } else {
                    ctx.unsupported(
                        &node.ptr,
                        Some(node.v),
                        "no row of 15.6 names this aggregation",
                        Fallback::other("last"),
                    );
                }
            } else {
                let same = st.default_of("aggregation").as_ref().and_then(Value::as_str).unwrap_or("last") == id;
                if same {
                    ctx.meta();
                } else {
                    let why = "the calculation is one value for the panel (4.26)";
                    ctx.unsupported(&node.ptr, Some(node.v), why, Fallback::PropertyRemoved);
                }
            }
        }
        "custom.displayAliasType" => {
            let Some(text) = node.str().filter(|t| matches!(*t, "Warning / Critical" | "Always")) else {
                ctx.unsupported(
                    &node.ptr,
                    Some(node.v),
                    "no row of 15.6 names this value",
                    if in_defaults { Fallback::other("problems") } else { Fallback::PropertyRemoved },
                );
                return true;
            };
            if in_defaults {
                st.remember("displayAliasType", node);
                ctx.ok();
            } else if st.default_of("displayAliasType").as_ref().and_then(Value::as_str).unwrap_or("Warning / Critical")
                == text
            {
                ctx.meta();
            } else {
                let why = "the option show has one value for the panel (4.33h)";
                ctx.unsupported(&node.ptr, Some(node.v), why, Fallback::PropertyRemoved);
            }
        }
        "custom.thresholds" => threshold_rows(st, ctx, node, in_defaults, props),
        "custom.displayValueWithAlias" => {
            if node.str() == Some("When Alias Displayed") {
                ctx.meta();
            } else {
                ctx.changed(&node.ptr, Some(node.v), "each line has the name and the text of the item (9.19j)");
            }
        }
        "custom.displayType" if node.str() == Some("Regular") => ctx.meta(),
        "custom.fontFormat" if node.str() == Some("Regular") => ctx.meta(),
        "custom.displayType" | "custom.fontFormat" => {
            ctx.dropped(&node.ptr, Some(node.v), "the status card has no such style (9.19j)");
        }
        "custom.valueDisplayRegex" => {
            if node.str() == Some("") {
                ctx.meta();
            } else {
                let why = "the status card has no replacement of a part of a value";
                ctx.unsupported(&node.ptr, Some(node.v), why, Fallback::PropertyRemoved);
            }
        }
        "custom.dateFormat" if node.str() == Some("YYYY-MM-DD HH:mm:ss") => ctx.meta(),
        "custom.dateFormat" | "custom.disabledValue" => {
            if is_trivial(node.v) {
                ctx.meta();
            } else {
                ctx.dropped(&node.ptr, Some(node.v), "the status panel has no date handler and no disabled state");
            }
        }
        "thresholds" => {
            if default_thresholds(node.v) {
                ctx.meta();
            } else {
                ctx.dropped(&node.ptr, Some(node.v), ignored);
            }
        }
        "color" => {
            let default =
                node.v.as_object().is_some_and(|o| o.len() == 1 && o.get("mode") == Some(&json!("thresholds")));
            if default || is_trivial(node.v) {
                ctx.meta();
            } else {
                ctx.dropped(&node.ptr, Some(node.v), ignored);
            }
        }
        "mappings" | "min" | "max" | "noValue" => {
            if is_trivial(node.v) {
                ctx.meta();
            } else {
                ctx.dropped(&node.ptr, Some(node.v), ignored);
            }
        }
        "links" => {
            if is_trivial(node.v) {
                ctx.meta();
            } else {
                ctx.unsupported(
                    &node.ptr,
                    Some(node.v),
                    "the status card has no link on a line",
                    Fallback::PropertyRemoved,
                );
            }
        }
        _ => return false,
    }
    true
}

/// The rows of `custom.thresholds` (15.6): the Number handler gives the steps and `worse_when`. Another handler has no row.
fn threshold_rows(st: &StatusState, ctx: &mut Ctx, node: &Node<'_>, in_defaults: bool, props: &mut Props) {
    let removed = Fallback::PropertyRemoved;
    let Some(own) = node.v.as_object() else {
        ctx.unsupported(&node.ptr, Some(node.v), "thresholds must be an object", removed);
        return;
    };
    let inherited = if in_defaults { None } else { st.default_of("thresholds") };
    // A key that the override does not set comes from the defaults, then from the plugin (lodash defaultsDeep).
    let pick = |key: &str| -> Option<(Value, String)> {
        if let Some(n) = node.get(key).filter(|n| !n.is_null()) {
            return Some((n.v.clone(), n.ptr));
        }
        let d = inherited.as_ref()?.get(key).filter(|v| !v.is_null())?;
        Some((d.clone(), node.ptr.clone()))
    };
    if in_defaults {
        st.remember("thresholds", node);
    }
    for key in own.keys().filter(|k| !matches!(k.as_str(), "valueHandler" | "warn" | "crit")) {
        if let Some(extra) = node.get(key) {
            ctx.unknown_member(&extra.ptr, extra.v);
        }
    }
    if let Some((h, ptr)) = pick("valueHandler")
        && h.as_str() != Some("Number Threshold")
    {
        let why = "an item of a status panel is a number, and its rank comes from the steps (9.19j)";
        ctx.unsupported(&ptr, Some(&h), why, removed);
        return;
    }
    let mut value = |key: &str, default: f64| -> Option<f64> {
        match pick(key) {
            None => Some(default),
            Some((v, ptr)) => {
                let read = limit(&v);
                if read.is_none() {
                    ctx.unsupported(&ptr, Some(&v), "the limit must be a number", Fallback::PropertyRemoved);
                }
                read
            }
        }
    };
    let (Some(warn), Some(crit)) = (value("warn", DEFAULT_WARN_LIMIT), value("crit", DEFAULT_CRIT_LIMIT)) else {
        return;
    };
    if warn == crit {
        let why = "the steps of 4.21 must grow, and the plugin gives one state to each value here";
        ctx.unsupported(&node.ptr, Some(node.v), why, Fallback::PropertyRemoved);
        return;
    }
    let low = warn > crit;
    let list = if low {
        steps([(None, &st.crit), (Some(crit), &st.warn), (Some(warn), &st.ok)])
    } else {
        steps([(None, &st.ok), (Some(warn), &st.warn), (Some(crit), &st.crit)])
    };
    props.set("thresholds", thresholds_out(list));
    if low || !in_defaults {
        props.set("worse_when", Out::s(if low { "low" } else { "high" }));
    }
    if low {
        let why = "low values are bad: the plugin is critical at the value crit and warning at the value warn, and a step of 4.21 starts at its value";
        ctx.changed(&node.ptr, Some(node.v), why);
    } else {
        ctx.ok();
    }
}

fn colour_of(ctx: &mut Ctx, node: Option<Node>, default: &str) -> String {
    match node.filter(|n| !n.is_null()) {
        None => default.to_owned(),
        Some(n) => colour(ctx, &n, Fallback::other(default)).unwrap_or_else(|| default.to_owned()),
    }
}

/// Converts the options and the field configuration of a status panel. `title` is the title of the panel.
pub(crate) fn convert(
    ctx: &mut Ctx,
    opts: &ImportOptions,
    fcx: &FieldCx<'_>,
    field_node: Option<Node>,
    options: Option<Node>,
    title: String,
) -> Converted {
    let mut w = OptWalk::new(ctx, options, "options");
    let name = w.take("clusterName");
    let url = w.take("clusterUrl");
    let blank = w.take("clusterTargetBlank");
    let max_alerts = w.take("maxAlertNumber");
    let radius = w.take("cornerRadius");
    let flip = w.take("flipCard");
    let flip_time = w.take("flipTime");
    let mode = w.take("colorMode");
    let colors = w.take("colors");
    let scroll = w.take("isAutoScrollOnOverflow");
    let gray = w.take("isGrayOnNoData");
    let ignore_ok = w.take("isIgnoreOKColors");
    let hide_disabled = w.take("isHideAlertsOnDisable");
    let prefix = w.take("namePrefix");
    w.finish(ctx);

    // The colours of the three states. The colour of the disabled state has no place in the panel.
    let (mut ok, mut warn, mut crit) = (DEFAULT_OK.to_owned(), DEFAULT_WARN.to_owned(), DEFAULT_CRIT.to_owned());
    if let Some(c) = colors.filter(|c| !c.is_null()) {
        match crate::walk::Walk::new(&c) {
            None => ctx.unsupported(&c.ptr, Some(c.v), "colors must be an object", Fallback::MemberRemoved),
            Some(mut cw) => {
                ok = colour_of(ctx, cw.take("ok"), DEFAULT_OK);
                warn = colour_of(ctx, cw.take("warn"), DEFAULT_WARN);
                crit = colour_of(ctx, cw.take("crit"), DEFAULT_CRIT);
                if let Some(d) = cw.take("disable").filter(|d| !d.is_null()) {
                    if d.str().is_some_and(|t| t.eq_ignore_ascii_case(DEFAULT_DISABLE)) {
                        ctx.meta();
                    } else {
                        ctx.dropped(&d.ptr, Some(d.v), "the status panel has no disabled state");
                    }
                }
                cw.finish(ctx);
            }
        }
    }
    flag_option(ctx, ignore_ok, |ctx, n| {
        ctx.changed(
            &n.ptr,
            Some(n.v),
            "the good step has the colour transparent, so the card has no fill when all items are good",
        );
        ok = "transparent".to_owned();
    });
    let cx = FieldCx {
        opts: fcx.opts,
        ptype: fcx.ptype,
        refs: fcx.refs,
        status: Some(StatusState { ok, warn, crit, defaults: Default::default() }),
    };
    let (mut fields, _customs) = field_config(&cx, ctx, field_node);
    let st = cx.status.as_ref().expect("the state of the status panel");
    if st.default_of("thresholds").is_none() {
        let list = steps([(None, &st.ok), (Some(DEFAULT_WARN_LIMIT), &st.warn), (Some(DEFAULT_CRIT_LIMIT), &st.crit)]);
        set_default_property(&mut fields, "thresholds", thresholds_out(list));
    }

    match mode.filter(|m| !m.is_null()) {
        None => {}
        Some(m) => match m.str() {
            Some("Panel") => ctx.ok(),
            Some("Metric") => {
                ctx.changed(&m.ptr, Some(m.v), "the status panel has no state word: the card keeps its fill (9.19j)")
            }
            Some("Disabled") => {
                ctx.changed(&m.ptr, Some(m.v), "the card has the colour transparent, so it has no fill");
                set_default_property(
                    &mut fields,
                    "color",
                    Out::obj([("mode", Out::s("fixed")), ("fixed", Out::s("transparent"))]),
                );
            }
            _ => ctx.unsupported(&m.ptr, Some(m.v), "no row of 15.6 names this value", Fallback::other("Panel")),
        },
    }

    let calc =
        st.default_of("aggregation").as_ref().and_then(Value::as_str).and_then(aggregation_calc).unwrap_or("last");
    let show = match st.default_of("displayAliasType").as_ref().and_then(Value::as_str) {
        Some("Always") => "all",
        _ => "problems",
    };
    let options_out = Out::obj([
        ("reduce", Out::obj([("calc", Out::s(calc)), ("fields", Out::Null), ("values", Out::Bool(false))])),
        ("show", Out::s(show)),
    ]);

    // The cluster name is the title when the panel has none. The cluster URL is a panel link.
    let mut title = title;
    let cluster = name.as_ref().and_then(|n| n.str().map(|t| (n, t))).filter(|(_, t)| !t.is_empty() && !has_control(t));
    if let Some(n) = name.as_ref().filter(|n| !n.is_null())
        && cluster.is_none()
        && n.str() != Some("")
    {
        let reason = "the cluster name must be a text with no control character";
        ctx.unsupported(&n.ptr, Some(n.v), reason, Fallback::MemberRemoved);
    }
    // An empty text is metadata (15.6).
    if name.as_ref().is_some_and(|n| n.str() == Some("")) {
        ctx.meta();
    }
    if let Some((n, text)) = cluster {
        if title.is_empty() && chars(text) <= 256 {
            ctx.changed(&n.ptr, Some(n.v), "the panel has no cluster name: the text is the title of the panel");
            title = text.to_owned();
        } else {
            ctx.dropped(&n.ptr, Some(n.v), "the panel has no cluster name, and its title is not empty");
        }
    }
    let mut link_out = Vec::new();
    match url.as_ref().filter(|u| !u.is_null()) {
        Some(u) if u.str() == Some("") => {
            ctx.meta();
            if blank.is_some() {
                ctx.meta();
            }
        }
        Some(u) => {
            let link_title = cluster.map_or("Link", |(_, t)| t);
            let target = blank.as_ref().and_then(|b| as_flag(b.v)).unwrap_or(false);
            let item = json!([{"title": link_title, "url": u.v, "targetBlank": target}]);
            let node = Node::root(&item, &u.ptr);
            ctx.changed(&u.ptr, Some(u.v), "the cluster URL is a link in the menu of the panel header (4.23)");
            link_out = links(ctx, opts, &node);
            if blank.is_some() {
                ctx.ok();
            }
        }
        None => {
            if blank.is_some() {
                ctx.meta();
            }
        }
    }

    if let Some(n) = max_alerts.filter(|n| !n.is_null()) {
        if as_int(n.v) == Some(-1) {
            ctx.meta();
        } else {
            let why = "the card lists each item in trouble (9.19j)";
            ctx.unsupported(&n.ptr, Some(n.v), why, Fallback::MemberRemoved);
        }
    }
    if let Some(n) = radius.filter(|n| !n.is_null()) {
        if n.str().is_some_and(|t| matches!(t, "" | "0" | "0rem" | "0%" | "0px")) || is_trivial(n.v) {
            ctx.meta();
        } else {
            ctx.dropped(&n.ptr, Some(n.v), "the card has the radius of the panel");
        }
    }
    flag_option(ctx, flip, |ctx, n| {
        ctx.unsupported(&n.ptr, Some(n.v), "a status card has one face (9.19j)", Fallback::MemberRemoved);
    });
    if flip_time.is_some() {
        ctx.meta();
    }
    flag_option(ctx, scroll, |ctx, n| {
        ctx.dropped(&n.ptr, Some(n.v), "the card scrolls by hand and has no motion (9.19j)");
    });
    flag_option(ctx, gray, |ctx, n| {
        ctx.changed(&n.ptr, Some(n.v), "a panel with no rows has the state empty and shows no card (9.19j)");
    });
    flag_option(ctx, hide_disabled, |ctx, n| {
        ctx.unsupported(&n.ptr, Some(n.v), "the status panel has no disabled state", Fallback::MemberRemoved);
    });
    if let Some(n) = prefix.filter(|n| !n.is_null()) {
        if is_trivial(n.v) {
            ctx.meta();
        } else {
            ctx.dropped(&n.ptr, Some(n.v), "no version of the plugin uses this option");
        }
    }
    Converted { fields, options: options_out, title, links: link_out }
}
