// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the panel type `service_graph` (4.33k): four field names of the edges frame, and the optional width
//! field and fit to the width.
//!
//! The first four members are necessary, and the object is closed. The walk, the model and the canonical form of the
//! options are in this module. `walk.rs`, `model.rs` and `canonical.rs` call it.

use super::canonical::Out;
use super::model::{PanelType, QueryFormat};
use super::read::{Ctx, Field, Obj, TextRule};
use crate::error::ErrorCode;
use crate::limits::MAX_VALUE_BYTES;

/// A display name of a field: 1 to 1024 bytes.
const NAME: TextRule = TextRule::bytes(1, MAX_VALUE_BYTES);

/// Options of `service_graph` (4.33k).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceGraphOptions {
    /// The display name of the field with the id of the source node, or `None` for the field named `source`.
    pub source_field: Option<String>,
    /// The display name of the field with the id of the target node, or `None` for the field named `target`.
    pub target_field: Option<String>,
    /// The display name of the number field that gives the colour of an edge and of a node, or `None`.
    pub color_field: Option<String>,
    /// The display name of the field whose display text shows on each edge, or `None`.
    pub label_field: Option<String>,
    /// The display name of the number field of the edges frame that gives the width of an edge. `None`: the member is
    /// absent, and each edge has one width.
    pub width_field: Option<String>,
    /// `true`: the picture takes the width of the panel (9.19m, section 4). Absent and `false` are the same value.
    pub fit_width: bool,
}

const OPTION_MEMBERS: [&str; 6] =
    ["source_field", "target_field", "color_field", "label_field", "width_field", "fit_width"];

/// Reads a display name or `null`. The error is in `cx`. The field comes back for the checks across members.
fn name_or_null<'a>(cx: &mut Ctx, obj: &mut Obj<'a>, name: &str) -> (Option<Option<String>>, Option<Field<'a>>) {
    match obj.get(cx, name) {
        Some(f) => (f.nullable(|f| f.text(cx, NAME)), Some(f)),
        None => (None, None),
    }
}

/// Reads the `options` of a `service_graph` (4.33k). The first four members are necessary, `width_field` and `fit_width`
/// are optional, and the object is closed. An optional member has one form: `null` is not a value of `width_field`.
pub(super) fn options(cx: &mut Ctx, f: &Field<'_>) -> Option<ServiceGraphOptions> {
    let mut obj = f.object(cx, "options")?;
    let (source, _) = name_or_null(cx, &mut obj, "source_field");
    let (target, target_at) = name_or_null(cx, &mut obj, "target_field");
    let (color, _) = name_or_null(cx, &mut obj, "color_field");
    let (label, _) = name_or_null(cx, &mut obj, "label_field");
    let width = match obj.opt("width_field") {
        None => Some(None),
        Some(f) => f.text(cx, NAME).map(Some),
    };
    let fit = match obj.opt("fit_width") {
        None => Some(false),
        Some(f) => f.boolean(cx),
    };
    obj.finish(cx, &OPTION_MEMBERS);
    // Rule 2 of 4.33k: two names that are set are not equal.
    if let (Some(Some(s)), Some(Some(t)), Some(at)) = (&source, &target, &target_at)
        && s == t
    {
        at.fail(cx, ErrorCode::NotUnique, "must differ from source_field (4.33k)");
        return None;
    }
    Some(ServiceGraphOptions {
        source_field: source?,
        target_field: target?,
        color_field: color?,
        label_field: label?,
        width_field: width?,
        fit_width: fit?,
    })
}

/// Checks the rule of the query format (4.33k, rule 3): a `service_graph` has no `time_series` query, because a
/// long-to-wide frame has no edge list and no node list. `pointer` is the pointer of the member `format` of
/// `data.query` or of the nodes query.
pub(super) fn check_format(cx: &mut Ctx, pointer: &str, format: QueryFormat, panel_type: Option<PanelType>) {
    if format == QueryFormat::TimeSeries && panel_type == Some(PanelType::ServiceGraph) {
        cx.push(
            pointer,
            ErrorCode::NotPermitted,
            "format time_series is not permitted in a panel of the type service_graph (4.33k); value \"time_series\""
                .to_owned(),
        );
    }
}

fn text_or_null(v: &Option<String>) -> Out {
    v.as_deref().map_or(Out::Null, |s| Out::Str(s.to_owned()))
}

/// The canonical form of the options (4.38): the members in the order of the table of 4.33k. An absent `width_field`
/// stays absent, and `fit_width` is written only when it is `true` (as `hide` of a query).
pub(super) fn canonical(o: &ServiceGraphOptions) -> Out {
    let mut m = vec![
        ("source_field", text_or_null(&o.source_field)),
        ("target_field", text_or_null(&o.target_field)),
        ("color_field", text_or_null(&o.color_field)),
        ("label_field", text_or_null(&o.label_field)),
    ];
    if let Some(w) = &o.width_field {
        m.push(("width_field", Out::Str(w.clone())));
    }
    if o.fit_width {
        m.push(("fit_width", Out::Bool(true)));
    }
    Out::Obj(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_members_are_listed_in_the_canonical_order() {
        assert_eq!(
            OPTION_MEMBERS,
            ["source_field", "target_field", "color_field", "label_field", "width_field", "fit_width"]
        );
    }
}
