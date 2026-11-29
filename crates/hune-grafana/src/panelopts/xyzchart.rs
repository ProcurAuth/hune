// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the type `xyzchart` (15.6, 4.33m): the plugin `grafana-xyzchart-panel`.
//!
//! The plugin has no field configuration: it never reads `fieldConfig`. The importer drops each member of it, so that a
//! `unit` or a `color` does not change the picture. The colour of the points moves to `fields.defaults.color`.

use hune_core::document::is_valid_colour;

use super::{Ctx, Fallback, Node, OptWalk, Out, as_int};
use crate::fields::{Customs, set_default_property};
use crate::item::is_trivial;
use crate::util::has_control;
use crate::walk::Walk;

/// The hues of the 30 tokens that the colour picker of Grafana gives to the plugin.
const HUES: [&str; 6] = ["red", "orange", "yellow", "green", "blue", "purple"];

/// The colour that the plugin draws when it has no option `pointColor`.
const DEFAULT_COLOUR: &str = "red";

/// The colour that the plugin draws for a text that it cannot read.
const WHITE: &str = "#ffffff";

/// Tells if the plugin draws the text in its own colour: one of the 30 palette names, or `#rrggbb`.
fn plugin_colour(text: &str) -> bool {
    if let Some(hex) = text.strip_prefix('#') {
        return hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    HUES.iter().any(|hue| {
        text == *hue
            || ["super-light-", "light-", "semi-dark-", "dark-"]
                .iter()
                .any(|prefix| text.strip_prefix(prefix) == Some(hue))
    })
}

/// Maps `options.pointColor` to the colour of the property set `fields.defaults.color` (15.6).
fn point_colour(ctx: &mut Ctx, node: Option<Node>, fields: &mut Out) {
    let colour = match node.as_ref() {
        None => DEFAULT_COLOUR.to_owned(),
        Some(n) => match n.str() {
            Some(text) if plugin_colour(text) => {
                ctx.ok();
                text.to_owned()
            }
            Some(text) if is_valid_colour(text) => {
                ctx.changed(
                    &n.ptr,
                    Some(n.v),
                    "the plugin draws white points for this colour: the document keeps the colour",
                );
                text.to_owned()
            }
            _ => {
                ctx.unsupported(
                    &n.ptr,
                    Some(n.v),
                    "the value is not a colour of 4.19",
                    Fallback::other("the colour #ffffff, which the plugin draws"),
                );
                WHITE.to_owned()
            }
        },
    };
    set_default_property(fields, "color", Out::obj([("mode", Out::s("fixed")), ("fixed", Out::Str(colour))]));
}

/// Maps `options.pointSize`: the plugin unit is the side of the cube divided by 100, as `point_scale`.
fn point_scale(ctx: &mut Ctx, node: Option<&Node>) -> Out {
    let Some(n) = node else { return Out::Int(5) };
    match as_int(n.v).filter(|v| (1..=20).contains(v)) {
        Some(v) => {
            ctx.ok();
            Out::Int(v)
        }
        None => {
            ctx.unsupported(&n.ptr, Some(n.v), "the value must be a whole number from 1 to 20", Fallback::other("5"));
            Out::Int(5)
        }
    }
}

/// Reads a field name: a text of 1 to 1024 bytes. Another value is `unsupported`, with the fallback `null`.
fn name(ctx: &mut Ctx, node: Option<&Node>) -> Option<String> {
    let n = node?;
    match n.str().filter(|t| !t.is_empty() && t.len() <= 1024 && !has_control(t)) {
        Some(t) => {
            ctx.ok();
            Some(t.to_owned())
        }
        None => {
            ctx.unsupported(
                &n.ptr,
                Some(n.v),
                "the field must be a text of 1 to 1024 bytes with no control character",
                Fallback::other("null"),
            );
            None
        }
    }
}

/// A member that the plugin ignores: metadata at a trivial value, else a `dropped` item.
fn ignored(ctx: &mut Ctx, node: Option<&Node>, why: &str) {
    let Some(n) = node else { return };
    if is_trivial(n.v) {
        ctx.meta();
    } else {
        ctx.dropped(&n.ptr, Some(n.v), why);
    }
}

/// Maps the `options` of the plugin panel (15.6, 4.33m).
pub(super) fn xyzchart_options(ctx: &mut Ctx, options: Option<Node>, fields: &mut Out) -> Out {
    let mut w = OptWalk::new(ctx, options, "options");
    let mapping = w.take("seriesMapping");
    let dims_node = w.take("dims");
    let series_node = w.take("series");
    let colour_node = w.take("pointColor");
    let size_node = w.take("pointSize");
    let theme = w.take("themeColor");
    let hud = w.take("hudBgColor");
    w.finish(ctx);
    // The plugin acts as `manual` for the value `manual` only. Each other value acts as `auto`.
    let manual = match mapping.as_ref() {
        None => false,
        Some(m) => match m.str() {
            Some("auto") => {
                ctx.ok();
                false
            }
            Some("manual") => {
                ctx.ok();
                true
            }
            _ => {
                ctx.changed(
                    &m.ptr,
                    Some(m.v),
                    "the plugin acts as auto for this value: the document uses the rule of auto",
                );
                false
            }
        },
    };
    let mut x = None;
    let mut y = None;
    let mut z = None;
    if manual {
        ignored(ctx, dims_node.as_ref(), "ignored by the plugin in the manual mapping");
        let mut s = OptWalk::new(ctx, series_node.clone(), "series");
        let (sx, sy, sz) = (s.take("x"), s.take("y"), s.take("z"));
        s.finish(ctx);
        x = name(ctx, sx.as_ref());
        y = name(ctx, sy.as_ref());
        z = name(ctx, sz.as_ref());
        if sx.is_none() || sy.is_none() || sz.is_none() {
            let at = series_node.as_ref().or(mapping.as_ref());
            let (ptr, value) = at.map_or((String::new(), None), |n| (n.ptr.clone(), Some(n.v)));
            ctx.changed(
                &ptr,
                value,
                "the plugin shows Incorrect data when a field is not named: the document picks the field",
            );
        }
    } else {
        ignored(ctx, series_node.as_ref(), "ignored by the plugin in the auto mapping");
        if let Some(d) = dims_node.as_ref().filter(|d| !d.is_null()) {
            match Walk::new(d) {
                None => ctx.unsupported(&d.ptr, Some(d.v), "dims must be an object", Fallback::MemberRemoved),
                Some(mut dw) => {
                    let frame = dw.take("frame");
                    let dx = dw.take("x");
                    dw.finish(ctx);
                    match frame.as_ref().map(|f| (f, as_int(f.v))) {
                        None | Some((_, Some(0))) => ctx.meta(),
                        Some((f, _)) => ctx.unsupported(
                            &f.ptr,
                            Some(f.v),
                            "a panel has one frame in format 2",
                            Fallback::other("the first frame"),
                        ),
                    }
                    x = name(ctx, dx.as_ref());
                }
            }
        }
    }
    // Rule 2 of 4.33m: the three names differ. The later one of two equal names becomes `null`.
    let guard = |ctx: &mut Ctx, later: &mut Option<String>, earlier: &[&Option<String>], label: &str| {
        if later.as_ref().is_some_and(|l| earlier.iter().any(|e| e.as_ref() == Some(l))) {
            let at = series_node.as_ref().or(dims_node.as_ref());
            let (ptr, value) = at.map_or((String::new(), None), |n| (n.ptr.clone(), Some(n.v)));
            ctx.unsupported(
                &ptr,
                value,
                &format!("the three fields must differ (4.33m): the {label} field has the name of an earlier field"),
                Fallback::other("null"),
            );
            *later = None;
        }
    };
    guard(ctx, &mut y, &[&x], "y");
    guard(ctx, &mut z, &[&x, &y], "z");
    point_colour(ctx, colour_node, fields);
    let scale = point_scale(ctx, size_node.as_ref());
    for n in [theme.as_ref(), hud.as_ref()] {
        if n.is_some() {
            ctx.meta();
        }
    }
    Out::obj([
        ("x_field", Out::opt_s(x.as_deref())),
        ("y_field", Out::opt_s(y.as_deref())),
        ("z_field", Out::opt_s(z.as_deref())),
        ("point_scale", scale),
        ("mouse_wheel_zoom", Out::Bool(true)),
    ])
}

/// Maps `fieldConfig` of the plugin panel (15.6). The plugin ignores it: each member is `dropped`.
pub(crate) fn ignored_field_config<'a>(ctx: &mut Ctx, node: Option<Node<'a>>) -> (Out, Customs<'a>) {
    let empty = Out::obj([("defaults", Out::obj([])), ("overrides", Out::Arr(Vec::new()))]);
    let Some(node) = node.filter(|n| !n.is_null()) else { return (empty, Customs::new()) };
    let Some(mut w) = Walk::new(&node) else {
        ctx.unsupported(&node.ptr, Some(node.v), "fieldConfig must be an object", Fallback::MemberRemoved);
        return (empty, Customs::new());
    };
    let defaults = w.take("defaults");
    let overrides = w.take("overrides");
    w.finish(ctx);
    let why = "ignored by the plugin";
    if let Some(d) = defaults.filter(|d| !d.is_null()) {
        match d.v.as_object() {
            None => ctx.unsupported(&d.ptr, Some(d.v), "defaults must be an object", Fallback::MemberRemoved),
            Some(map) => {
                for key in map.keys() {
                    ignored(ctx, d.get(key).as_ref(), why);
                }
            }
        }
    }
    if let Some(o) = overrides.filter(|o| !o.is_null()) {
        match o.v.as_array() {
            None => ctx.unsupported(&o.ptr, Some(o.v), "overrides must be an array", Fallback::MemberRemoved),
            Some(_) => {
                for item in o.items() {
                    ctx.dropped(&item.ptr, Some(item.v), why);
                }
            }
        }
    }
    (empty, Customs::new())
}
