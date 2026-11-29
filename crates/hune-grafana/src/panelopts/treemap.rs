// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the Grafana panel `marcusolsson-treemap-panel` (15.6, 4.33j).
//!
//! The plugin keeps the tiling, the field names and the extra labels in `options`, and the separator of a label in
//! `fieldConfig.defaults.custom`. A separator in an override has no equal: the field configuration reports it. A member
//! that no row names is an item of the report (15.5).

use crate::fields::Customs;
use crate::item::{Ctx, Fallback};
use crate::out::Out;
use crate::util::has_control;
use crate::walk::Node;

use super::{OptWalk, custom, enum_opt, text_or_null_with};

/// The most names in `label_fields` (4.33j, `MAX_LABEL_FIELDS`).
const MAX_LABELS: usize = 16;
/// The most items of `labelFields` that the importer reads one by one. The items after them give one item of the report.
const MAX_READ: usize = 64;
/// The most bytes of a field name (4.35, `MAX_VALUE_BYTES`).
const MAX_NAME: usize = 1024;
/// The most characters of `path_separator` (4.33j).
const MAX_SEPARATOR: usize = 16;

/// The values of `options.tiling` and their texts in the document.
const TILINGS: [(&str, &str, bool); 5] = [
    ("treemapSquarify", "squarify", false),
    ("treemapBinary", "binary", false),
    ("treemapSlice", "slice", false),
    ("treemapDice", "dice", false),
    ("treemapSliceDice", "slice_dice", false),
];

/// Maps `options.labelFields` to `label_fields`: the names that are valid, once each, up to 16.
fn label_fields(ctx: &mut Ctx, node: Option<Node>) -> Out {
    let Some(node) = node.filter(|n| !n.is_null()) else {
        ctx.ok();
        return Out::Arr(Vec::new());
    };
    if node.v.as_array().is_none() {
        ctx.unsupported(&node.ptr, Some(node.v), "the value must be an array of names", Fallback::other("[]"));
        return Out::Arr(Vec::new());
    }
    let mut kept: Vec<String> = Vec::new();
    let total = node.v.as_array().map_or(0, Vec::len);
    if total > MAX_READ {
        let reason = "the array has more than 64 items: the items after the 64th are not read (4.33j)";
        ctx.unsupported(&node.ptr, None, reason, Fallback::other("items removed"));
    }
    for item in (0..total.min(MAX_READ)).filter_map(|i| node.at(i)) {
        let Some(name) = item.str().filter(|t| !t.is_empty() && t.len() <= MAX_NAME && !has_control(t)) else {
            let reason = "the item must be a text of 1 to 1024 bytes with no control character";
            ctx.unsupported(&item.ptr, Some(item.v), reason, Fallback::other("item removed"));
            continue;
        };
        if kept.iter().any(|k| k == name) {
            ctx.changed(&item.ptr, Some(item.v), "two equal names become one name");
        } else if kept.len() >= MAX_LABELS {
            let reason = "a treemap has 16 names at most in the extra rows of the card (4.33j)";
            ctx.unsupported(&item.ptr, Some(item.v), reason, Fallback::other("item removed"));
        } else {
            ctx.ok();
            kept.push(name.to_owned());
        }
    }
    Out::Arr(kept.into_iter().map(Out::Str).collect())
}

/// Maps `fieldConfig.defaults.custom.separator` to `path_separator`. The plugin splits a label into single characters
/// with the empty text: the empty text becomes `null`, with a `changed` item.
fn separator(ctx: &mut Ctx, customs: &Customs) -> Out {
    let Some(node) = custom(customs, "separator") else { return Out::Null };
    match node.str() {
        Some("") => {
            ctx.changed(
                &node.ptr,
                Some(node.v),
                "the empty text splits a label into single characters in the plugin: a label is not split",
            );
            Out::Null
        }
        Some(t) if t.chars().count() <= MAX_SEPARATOR && !has_control(t) => {
            ctx.ok();
            Out::s(t)
        }
        _ => {
            let reason = "the separator must be a text of 1 to 16 characters with no control character";
            ctx.unsupported(&node.ptr, Some(node.v), reason, Fallback::other("null"));
            Out::Null
        }
    }
}

/// The fallback of a field name that breaks its rule (15.6).
fn null_fallback() -> Fallback {
    Fallback::other("null")
}

/// Maps the `options` of a Grafana treemap and `custom.separator` of the defaults to the member `options` of 4.33j.
pub(super) fn treemap_options(ctx: &mut Ctx, options: Option<Node>, customs: &Customs) -> Out {
    let mut w = OptWalk::new(ctx, options, "options");
    let tiling = w.take("tiling");
    let text = w.take("textField");
    let size = w.take("sizeField");
    let colour = w.take("colorByField");
    let group = w.take("groupByField");
    let labels = w.take("labelFields");
    w.finish(ctx);
    let tiling_fallback = |ctx: &mut Ctx, n: &Node| {
        ctx.unsupported(&n.ptr, Some(n.v), "no value table of 15.6 names this value", Fallback::other("squarify"));
    };
    let tiling = match tiling.as_ref() {
        Some(n) if n.str().is_some_and(|t| TILINGS.iter().any(|r| r.0 == t)) => {
            enum_opt(ctx, Some(n), &TILINGS, "squarify")
        }
        Some(n) => {
            tiling_fallback(ctx, n);
            Out::s("squarify")
        }
        None => Out::s("squarify"),
    };
    Out::obj([
        ("tiling", tiling),
        ("label_field", text_or_null_with(ctx, text.as_ref(), null_fallback)),
        ("size_field", text_or_null_with(ctx, size.as_ref(), null_fallback)),
        ("color_field", text_or_null_with(ctx, colour.as_ref(), null_fallback)),
        ("group_field", text_or_null_with(ctx, group.as_ref(), null_fallback)),
        ("label_fields", label_fields(ctx, labels)),
        ("path_separator", separator(ctx, customs)),
    ])
}
