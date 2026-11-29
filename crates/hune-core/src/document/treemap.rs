// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the panel type `treemap` (4.33j): the tiling, the five field names, the extra labels and the path separator.
//!
//! Each member is necessary and `null` means "automatic" where the page chooses (4.33j, rule 1). The walk, the model and
//! the canonical form of the options are in this module. `walk.rs`, `model.rs` and `canonical.rs` call it.

use super::canonical::Out;
use super::model::{PanelType, QueryFormat, TextEnum, TreemapTiling};
use super::read::{Ctx, Field, Obj, TextRule};
use super::walk::unique;
use crate::error::ErrorCode;
use crate::limits::{MAX_LABEL_FIELDS, MAX_VALUE_BYTES};

/// The fewest and the most characters of `path_separator`.
pub const TREEMAP_SEPARATOR_MIN: usize = 1;
/// The most characters of `path_separator`.
pub const TREEMAP_SEPARATOR_MAX: usize = 16;

/// A display name of a field: 1 to 1024 bytes.
const NAME: TextRule = TextRule::bytes(1, MAX_VALUE_BYTES);
/// The text that splits a label: 1 to 16 characters.
const SEPARATOR: TextRule = TextRule::chars(TREEMAP_SEPARATOR_MIN, TREEMAP_SEPARATOR_MAX);

/// The members of `options`, in the order of the table of 4.33j.
const OPTION_MEMBERS: [&str; 7] =
    ["tiling", "label_field", "size_field", "color_field", "group_field", "label_fields", "path_separator"];

/// Checks the rule of the query format (4.33j, rule 4): a `treemap` has no `time_series` query, because the page reads
/// one table with a text column and a number column. `pointer` is the pointer of the member `format` of `data.query`.
pub(super) fn check_format(cx: &mut Ctx, pointer: &str, format: QueryFormat, panel_type: Option<PanelType>) {
    if format == QueryFormat::TimeSeries && panel_type == Some(PanelType::Treemap) {
        cx.push(
            pointer,
            ErrorCode::NotPermitted,
            "format time_series is not permitted in a panel of the type treemap (4.33j); value \"time_series\""
                .to_owned(),
        );
    }
}

/// Options of `treemap` (4.33j).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreemapOptions {
    /// The rule that places the tiles in a group.
    pub tiling: TreemapTiling,
    /// The display name of the field that gives the label of a tile, or `None` for the first field of the kind `text`.
    pub label_field: Option<String>,
    /// The display name of the field that gives the size, or `None` for the first number field.
    pub size_field: Option<String>,
    /// The display name of the field whose colour gives the colour of a tile, or `None` for the first number field.
    pub color_field: Option<String>,
    /// The display name of the field that gives the group, or `None` for no group field.
    pub group_field: Option<String>,
    /// The display names of the extra rows of the card: 0 to 16 names, no two equal.
    pub label_fields: Vec<String>,
    /// The text that splits a label into a path: 1 to 16 characters, or `None` for no split.
    pub path_separator: Option<String>,
}

/// Reads a display name or `null`.
fn name_or_null(cx: &mut Ctx, obj: &mut Obj<'_>, name: &str) -> Option<Option<String>> {
    obj.get(cx, name).and_then(|f| f.nullable(|f| f.text(cx, NAME)))
}

/// Reads the array `label_fields`: 0 to `MAX_LABEL_FIELDS` names, no two equal.
fn label_fields(cx: &mut Ctx, f: &Field<'_>) -> Option<Vec<String>> {
    let items = f.items(cx, 0, MAX_LABEL_FIELDS, ErrorCode::TooLarge)?;
    let parsed: Vec<Option<String>> = items.iter().map(|i| i.text(cx, NAME)).collect();
    unique(cx, &items, &parsed);
    parsed.into_iter().collect()
}

/// Reads the `options` of a `treemap` (4.33j). Each member is necessary, and the object is closed.
pub(super) fn options(cx: &mut Ctx, f: &Field<'_>) -> Option<TreemapOptions> {
    let mut obj = f.object(cx, "options")?;
    let tiling = obj.en::<TreemapTiling>(cx, "tiling");
    let label_field = name_or_null(cx, &mut obj, "label_field");
    let size_field = name_or_null(cx, &mut obj, "size_field");
    let color_field = name_or_null(cx, &mut obj, "color_field");
    let group_field = name_or_null(cx, &mut obj, "group_field");
    let label_fields = obj.get(cx, "label_fields").and_then(|f| label_fields(cx, &f));
    let path_separator = obj.get(cx, "path_separator").and_then(|f| f.nullable(|f| f.text(cx, SEPARATOR)));
    obj.finish(cx, &OPTION_MEMBERS);
    Some(TreemapOptions {
        tiling: tiling?,
        label_field: label_field?,
        size_field: size_field?,
        color_field: color_field?,
        group_field: group_field?,
        label_fields: label_fields?,
        path_separator: path_separator?,
    })
}

fn text_or_null(v: &Option<String>) -> Out {
    v.as_deref().map_or(Out::Null, |s| Out::Str(s.to_owned()))
}

/// The canonical form of the options (4.38): the members in the order of the table of 4.33j.
pub(super) fn canonical(o: &TreemapOptions) -> Out {
    Out::Obj(vec![
        ("tiling", Out::Str(o.tiling.as_str().to_owned())),
        ("label_field", text_or_null(&o.label_field)),
        ("size_field", text_or_null(&o.size_field)),
        ("color_field", text_or_null(&o.color_field)),
        ("group_field", text_or_null(&o.group_field)),
        ("label_fields", Out::Arr(o.label_fields.iter().map(|s| Out::Str(s.clone())).collect())),
        ("path_separator", text_or_null(&o.path_separator)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_members_and_the_tilings_are_the_ones_of_the_table() {
        assert_eq!(OPTION_MEMBERS.len(), 7);
        for v in TreemapTiling::ALL {
            assert_eq!(TreemapTiling::parse(v.as_str()), Some(*v));
        }
        assert_eq!(TreemapTiling::NAMES, ["squarify", "binary", "slice", "dice", "slice_dice"]);
        for bad in ["", "Squarify", "treemapSquarify", "slicedice", "slice-dice"] {
            assert_eq!(TreemapTiling::parse(bad), None);
        }
    }
}
