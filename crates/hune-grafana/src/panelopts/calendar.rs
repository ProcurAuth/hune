// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the Calendar Heatmap panel (15.6, 4.33l).
//!
//! The plugin reads its own options and the data links of the field. It ignores the other members of the field
//! configuration, so the importer drops them (15.6). The unit of the plugin is the option `conversionUnit`: it becomes
//! `fields.defaults.unit`. The colour scheme of the plugin becomes the colour scale of 4.33c, with four steps.

use hune_core::document::is_valid_unit;
use serde_json::Value;

use crate::item::{Ctx, Fallback};
use crate::out::Out;
use crate::walk::Node;

use super::{OptWalk, Row, bool_opt, default_fallback, enum_opt, int_opt, same};

/// The default `customColor` of the plugin.
const DEFAULT_CUSTOM: &str = "#22c55e";

/// The colour scale of 4.33c for a scheme of Hune, with four steps that start at 0 (9.19n, section 11).
fn scale(mode: &str, scheme: &str, fill: &str, steps: i64) -> Out {
    Out::obj([
        ("mode", Out::s(mode)),
        ("scheme", Out::s(scheme)),
        ("fill", Out::s(fill)),
        ("scale", Out::s("exponential")),
        ("exponent", Out::Num(0.5)),
        ("steps", Out::Int(steps)),
        ("reverse", Out::Bool(false)),
        ("min", Out::Num(0.0)),
        ("max", Out::Null),
    ])
}

/// Maps the colour options. `scheme` is the plugin `colorScheme`. The colours of the other schemes are metadata.
fn colour_scale(
    ctx: &mut Ctx,
    scheme: Option<Node>,
    custom: Option<Node>,
    low: Option<Node>,
    high: Option<Node>,
    at: &str,
) -> Out {
    let default = scale("scheme", "greens", "dark-green", 4);
    let name = scheme.as_ref().and_then(Node::str);
    let used = match name {
        Some("custom") => 1,
        Some("custom-gradient") => 2,
        _ => 0,
    };
    // A colour member that the scheme does not use is hidden in the plugin: metadata.
    if custom.is_some() && used != 1 {
        ctx.meta();
    }
    if (low.is_some() || high.is_some()) && used != 2 {
        if low.is_some() {
            ctx.meta();
        }
        if high.is_some() {
            ctx.meta();
        }
    }
    let Some(node) = scheme else { return default };
    let named = |ctx: &mut Ctx, to: &str| {
        let reason = format!(
            "the four shades of the plugin become the four steps of the scheme {to} (4.33c): the hue is the same, the shades differ"
        );
        ctx.changed(&node.ptr, Some(node.v), &reason);
        scale("scheme", to, "dark-green", 4)
    };
    match name {
        Some("green") => named(ctx, "greens"),
        Some("blue") => named(ctx, "blues"),
        Some("red") => named(ctx, "reds"),
        Some("purple") => named(ctx, "purples"),
        Some("orange") => named(ctx, "oranges"),
        Some("yellow") => {
            ctx.changed(
                &node.ptr,
                Some(node.v),
                "the scales of 4.33c have no plain yellow scheme: the scheme is yl_or_rd",
            );
            scale("scheme", "yl_or_rd", "dark-green", 4)
        }
        Some("custom") => {
            let fill = match custom.as_ref() {
                Some(c) => crate::colour::colour(ctx, c, Fallback::other("the scheme greens")),
                None => {
                    // The plugin has the default colour when the member is absent.
                    let value = Value::String(DEFAULT_CUSTOM.to_owned());
                    let absent = Node::root(&value, &format!("{at}/customColor"));
                    crate::colour::colour(ctx, &absent, Fallback::other("the scheme greens"))
                }
            };
            match fill {
                Some(fill) => {
                    let why = "the plugin lightens and darkens the colour for four shades: the scale draws one colour with four opacities";
                    ctx.changed(&node.ptr, Some(node.v), why);
                    scale("opacity", "greens", &fill, 4)
                }
                None => default,
            }
        }
        Some("custom-gradient") => {
            let why = "the colour scale has no gradient between two colours";
            ctx.unsupported(&node.ptr, Some(node.v), why, Fallback::other("the scheme blues with 10 steps"));
            if low.is_some() {
                ctx.meta();
            }
            if high.is_some() {
                ctx.meta();
            }
            scale("scheme", "blues", "dark-green", 10)
        }
        _ => {
            ctx.unsupported(
                &node.ptr,
                Some(node.v),
                "no colour scheme of the plugin has this name",
                Fallback::other("the scheme greens"),
            );
            default
        }
    }
}

/// Maps a label mode and its custom list. The names of Hune are English: `number` and `custom` are listed.
fn labels(ctx: &mut Ctx, mode: Option<Node>, custom: Option<Node>) {
    let default = match mode.as_ref() {
        None => true,
        Some(m) if m.str() == Some("default") => {
            ctx.meta();
            true
        }
        Some(m) => {
            ctx.changed(&m.ptr, Some(m.v), "Hune writes the English names of the months and of the days (9.19n)");
            false
        }
    };
    if let Some(c) = custom {
        if default {
            ctx.meta();
        } else {
            ctx.dropped(&c.ptr, Some(c.v), "the custom names have no member (4.33l)");
        }
    }
}

/// The aggregations of the plugin and their names in 4.26.
const CALC: [Row; 7] = [
    ("sum", "total", false),
    ("count", "count", false),
    ("avg", "mean", false),
    ("max", "max", false),
    ("min", "min", false),
    ("last", "last_not_null", false),
    ("first", "first_not_null", false),
];

/// Removes `links` from `fields.defaults`.
fn remove_default_links(fields: &mut Out) {
    let Out::Obj(members) = fields else { return };
    if let Some((_, Out::Obj(props))) = members.iter_mut().find(|(k, _)| k == "defaults") {
        props.retain(|(k, _)| k != "links");
    }
}

/// Maps the `options` of the plugin. `fields` is the field configuration: the unit goes in, and the data links go out
/// when the plugin has them off.
pub(super) fn calendar_options(ctx: &mut Ctx, options: Option<Node>, fields: &mut Out, at: &str) -> Out {
    let mut w = OptWalk::new(ctx, options, "options");
    let aggregation = w.take("aggregation");
    // The plugin rounds a day value to 2 decimals. Hune uses `decimals` (9.15), so the text of a value can differ.
    let rounding_ptr = aggregation.as_ref().map_or_else(|| format!("{at}/aggregation"), |n| n.ptr.clone());
    ctx.changed(
        &rounding_ptr,
        aggregation.as_ref().map(|n| n.v),
        "the plugin rounds a day value to 2 decimals: Hune uses the decimals of the field, so the text of a value can have more decimals (9.15)",
    );
    let use_data = w.take("useTimeRangeOfData");
    let week_start = w.take("weekStart");
    let scheme = w.take("colorScheme");
    let custom = w.take("customColor");
    let low = w.take("gradientColorLow");
    let high = w.take("gradientColorHigh");
    let empty = w.take("emptyColor");
    let auto_size = w.take("autoRectSize");
    let rect_size = w.take("rectSize");
    let space = w.take("space");
    let radius = w.take("radius");
    let legend = w.take("showLegend");
    let month_show = w.take("showMonthLabels");
    let month_mode = w.take("monthLabelMode");
    let month_custom = w.take("monthLabelCustom");
    let week_show = w.take("showWeekLabels");
    let week_mode = w.take("weekLabelMode");
    let week_custom = w.take("weekLabelCustom");
    let unit = w.take("conversionUnit");
    let tooltip = w.take("showTooltip");
    let links = w.take("enableDataLinks");
    w.finish(ctx);

    let range = match use_data.as_ref() {
        None => {
            ctx.ok();
            "panel"
        }
        Some(n) => match bool_opt(ctx, Some(n), false) {
            Out::Bool(true) => "data",
            _ => "panel",
        },
    };
    // An absent scheme is the default of the plugin, `green`, with its item.
    let green = Value::String("green".to_owned());
    let scheme = scheme.or_else(|| Some(Node::root(&green, &format!("{at}/colorScheme"))));
    let color = colour_scale(ctx, scheme, custom, low, high, at);
    // The colour of an empty day is a token of the theme: another colour is listed.
    if let Some(n) = empty.as_ref() {
        if n.str().is_some_and(str::is_empty) || n.v.is_null() {
            ctx.meta();
        } else {
            ctx.changed(&n.ptr, Some(n.v), "Hune draws an empty day with the colour of the page (9.19n)");
        }
    }
    // The cell size of Hune is automatic.
    let fixed_size = match auto_size.as_ref() {
        None => false,
        Some(n) => match crate::util::as_flag(n.v) {
            Some(true) => {
                ctx.meta();
                false
            }
            Some(false) => {
                ctx.changed(&n.ptr, Some(n.v), "the cell size of Hune is automatic (9.19n)");
                true
            }
            None => {
                ctx.unsupported(&n.ptr, Some(n.v), "the value must be true or false", default_fallback());
                false
            }
        },
    };
    if let Some(n) = rect_size.as_ref() {
        if fixed_size {
            ctx.dropped(&n.ptr, Some(n.v), "a fixed cell size has no member (4.33l)");
        } else {
            ctx.meta();
        }
    }
    if let Some(n) = radius.as_ref() {
        if crate::util::as_num(n.v) == Some(2.0) {
            ctx.meta();
        } else {
            ctx.dropped(&n.ptr, Some(n.v), "Hune draws a corner radius of 2 (9.19n)");
        }
    }
    labels(ctx, month_mode, month_custom);
    labels(ctx, week_mode, week_custom);
    // The unit of the plugin is the unit of the field.
    if let Some(n) = unit.as_ref() {
        match n.str() {
            Some("") | Some("none") => ctx.ok(),
            Some(u) if is_valid_unit(u) => {
                super::super::fields::set_default_property(fields, "unit", Out::s(u));
                ctx.changed(
                    &n.ptr,
                    Some(n.v),
                    "the plugin applies the unit to the tooltip and the legend only: Hune applies it to the card, the legend and View data",
                );
            }
            Some(_) => ctx.unsupported(
                &n.ptr,
                Some(n.v),
                "the unit is not in the list of 4.20",
                Fallback::other("unit removed"),
            ),
            None => ctx.unsupported(&n.ptr, Some(n.v), "the unit must be a text", Fallback::other("unit removed")),
        }
    }
    // A field with links is a link in Hune: the plugin switch has no member.
    if let Some(n) = links.as_ref() {
        match crate::util::as_flag(n.v) {
            Some(true) => ctx.meta(),
            Some(false) => {
                remove_default_links(fields);
                ctx.changed(&n.ptr, Some(n.v), "the plugin has its data links off: the field links are not written");
            }
            None => ctx.unsupported(&n.ptr, Some(n.v), "the value must be true or false", default_fallback()),
        }
    }
    let tooltip_mode = match bool_opt(ctx, tooltip.as_ref(), true) {
        Out::Bool(false) => "hidden",
        _ => "single",
    };
    Out::obj([
        ("calc", enum_opt(ctx, aggregation.as_ref(), &CALC, "total")),
        ("range", Out::s(range)),
        ("week_start", enum_opt(ctx, week_start.as_ref(), &same(&["sunday", "monday", "saturday"]), "sunday")),
        ("color", color),
        ("hide_le", Out::Num(0.0)),
        ("cell_gap", int_opt(ctx, space.as_ref(), 0, 25, 3)),
        ("show_month_labels", bool_opt(ctx, month_show.as_ref(), true)),
        ("show_weekday_labels", bool_opt(ctx, week_show.as_ref(), true)),
        ("show_legend", bool_opt(ctx, legend.as_ref(), true)),
        ("tooltip", Out::obj([("mode", Out::s(tooltip_mode))])),
    ])
}
