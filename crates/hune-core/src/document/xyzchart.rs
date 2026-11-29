// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the panel type `xyzchart` (4.33m): three fields for the three axes of a cube, the scale of a point
//! and the switch of the mouse wheel.
//!
//! The view of the cube (azimuth, elevation, distance) is state of the page, so the document holds no member for it.
//! The walk, the model and the canonical form of the options are in this module. `walk.rs`, `model.rs` and
//! `canonical.rs` call it.

use super::canonical::Out;
use super::read::{Ctx, Field, Obj, TextRule};
use crate::error::ErrorCode;
use crate::limits::MAX_VALUE_BYTES;

/// The largest `point_scale`: the diameter of a point as a percent of the side of the cube.
pub const XYZ_MAX_POINT_SCALE: i64 = 20;

/// A display name of a field: 1 to 1024 bytes.
const NAME: TextRule = TextRule::bytes(1, MAX_VALUE_BYTES);

/// Options of `xyzchart` (4.33m).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XyzchartOptions {
    /// The display name of the x field, or `None` for the first field of the kind `number`, `number_text` or `time`.
    pub x_field: Option<String>,
    /// The display name of the y field, or `None` for the first such field that is not the x field.
    pub y_field: Option<String>,
    /// The display name of the z field, or `None` for the first such field that is not the x field and not the y field.
    pub z_field: Option<String>,
    /// The diameter of a point, as a percent of the side of the cube: 1 to 20.
    pub point_scale: u8,
    /// `true`: the mouse wheel zooms the cube. `false`: the wheel scrolls the page.
    pub mouse_wheel_zoom: bool,
}

const OPTION_MEMBERS: [&str; 5] = ["x_field", "y_field", "z_field", "point_scale", "mouse_wheel_zoom"];

/// Reads a display name or `null`. It gives the field too, so that a rule can name its pointer.
fn name_or_null<'a>(cx: &mut Ctx, obj: &mut Obj<'a>, name: &str) -> Option<(Field<'a>, Option<String>)> {
    let f = obj.get(cx, name)?;
    let value = f.nullable(|f| f.text(cx, NAME))?;
    Some((f, value))
}

/// Reads the `options` of an `xyzchart` (4.33m). Each member is necessary, and the object is closed.
///
/// Rule 2: a name that is not `null` MUST NOT equal the name of an earlier member. The error is at the later member.
pub(super) fn options(cx: &mut Ctx, f: &Field<'_>) -> Option<XyzchartOptions> {
    let mut obj = f.object(cx, "options")?;
    let x = name_or_null(cx, &mut obj, "x_field");
    let y = name_or_null(cx, &mut obj, "y_field");
    let z = name_or_null(cx, &mut obj, "z_field");
    let point_scale = obj.int(cx, "point_scale", 1, XYZ_MAX_POINT_SCALE).and_then(|v| u8::try_from(v).ok());
    let mouse_wheel_zoom = obj.boolean(cx, "mouse_wheel_zoom");
    obj.finish(cx, &OPTION_MEMBERS);
    let mut unique = true;
    if let (Some((_, Some(a))), Some((fy, Some(b)))) = (&x, &y)
        && a == b
    {
        fy.fail(cx, ErrorCode::NotUnique, "must not name the same field as x_field");
        unique = false;
    }
    if let Some((fz, Some(c))) = &z {
        let same_x = matches!(&x, Some((_, Some(a))) if a == c);
        let same_y = matches!(&y, Some((_, Some(b))) if b == c);
        if same_x || same_y {
            let other = if same_x { "x_field" } else { "y_field" };
            fz.fail(cx, ErrorCode::NotUnique, &format!("must not name the same field as {other}"));
            unique = false;
        }
    }
    if !unique {
        return None;
    }
    Some(XyzchartOptions {
        x_field: x?.1,
        y_field: y?.1,
        z_field: z?.1,
        point_scale: point_scale?,
        mouse_wheel_zoom: mouse_wheel_zoom?,
    })
}

fn text_or_null(v: &Option<String>) -> Out {
    v.as_deref().map_or(Out::Null, |s| Out::Str(s.to_owned()))
}

/// The canonical form of the options (4.38): the members in the order of the table of 4.33m.
pub(super) fn canonical(o: &XyzchartOptions) -> Out {
    Out::Obj(vec![
        ("x_field", text_or_null(&o.x_field)),
        ("y_field", text_or_null(&o.y_field)),
        ("z_field", text_or_null(&o.z_field)),
        ("point_scale", Out::Int(i64::from(o.point_scale))),
        ("mouse_wheel_zoom", Out::Bool(o.mouse_wheel_zoom)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_five_members_in_order() {
        assert_eq!(OPTION_MEMBERS, ["x_field", "y_field", "z_field", "point_scale", "mouse_wheel_zoom"]);
        assert_eq!(XYZ_MAX_POINT_SCALE, 20);
    }
}
