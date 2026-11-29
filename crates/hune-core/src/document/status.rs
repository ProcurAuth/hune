// SPDX-License-Identifier: MIT OR Apache-2.0
//! The options of the panel type `status` (4.33h): one card for all the items of the panel.
//!
//! The members are `reduce` (4.26, with `values` equal to `false`) and `show`. The walk, the model and the canonical
//! form of the options are in this module. `walk.rs`, `model.rs` and `canonical.rs` call it.

use super::canonical::{Out, reduce as reduce_out};
use super::model::{Reduce, StatusShow, TextEnum};
use super::read::{Ctx, Field};
use super::walk::reduce;
use crate::error::ErrorCode;

/// The members of the object `options`, in the order of the table of 4.33h.
pub const STATUS_OPTION_MEMBERS: [&str; 2] = ["reduce", "show"];

/// Options of `status` (4.33h).
#[derive(Debug, Clone, PartialEq)]
pub struct StatusOptions {
    /// The reduction of each field to one item. `values` is `false`.
    pub reduce: Reduce,
    /// `problems`: the card lists the items in trouble. `all`: it lists all the items.
    pub show: StatusShow,
}

/// Reads the `options` of a `status` panel (4.33h). Each member is necessary, and the object is closed.
pub(super) fn options(cx: &mut Ctx, f: &Field<'_>) -> Option<StatusOptions> {
    let mut obj = f.object(cx, "options")?;
    let mut ok = true;
    let reduce_field = obj.get(cx, "reduce");
    let read = reduce_field.as_ref().and_then(|r| reduce(cx, r));
    if let (Some(r), Some(red)) = (&reduce_field, &read)
        && red.values
    {
        cx.push(
            &format!("{}/values", r.ptr()),
            ErrorCode::NotPermitted,
            "values must be false: a status panel draws one item for each field (4.33h, rule 2)".to_owned(),
        );
        ok = false;
    }
    let show = obj.en::<StatusShow>(cx, "show");
    obj.finish(cx, &STATUS_OPTION_MEMBERS);
    if !ok {
        return None;
    }
    Some(StatusOptions { reduce: read?, show: show? })
}

/// The canonical form of the options (4.38): the members in the order of the table of 4.33h.
pub(super) fn canonical(o: &StatusOptions) -> Out {
    Out::Obj(vec![("reduce", reduce_out(&o.reduce)), ("show", Out::Str(o.show.as_str().to_owned()))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_enum_reads_and_writes_its_texts() {
        for v in [StatusShow::Problems, StatusShow::All] {
            assert_eq!(StatusShow::parse(v.as_str()), Some(v));
        }
        for bad in ["", "Problems", "none", "list"] {
            assert_eq!(StatusShow::parse(bad), None);
        }
        assert_eq!(STATUS_OPTION_MEMBERS.len(), 2);
    }
}
