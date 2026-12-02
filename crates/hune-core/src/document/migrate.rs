// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reader chain of the document format (4.42).
//!
//! A stored document can have any format that a release wrote. [`read_stored`] reads it, upgrades it in memory
//! to the current format, and validates it with the rules of the current format (4.36). The stored bytes never
//! change: a store keeps them until a save writes the current format.
//!
//! The chain is a table of steps. Each step is a pure function of the JSON tree. It changes the tree of
//! format `from` to the tree of format `from + 1`. The chain applies the steps in order, from the stored format
//! to the current one, then it sets `format_version` and runs the validation. A document that is not valid gives
//! the errors of the current format at the pointers of the stored document.
//!
//! - Format 2 adds the panel member `transparent` (4.13). [`step_1_to_2`] adds it.
//! - Format 3 adds the top-level member `links` (4.5a). [`step_2_to_3`] adds it.
//!
//! The errors of the steps make one list with the cap of 4.36, step 7. The list has `MAX_ERRORS` items at
//! most. When the list stops, its last item is `too_many_errors`.
//!
//! To change the format (expand and contract over two releases): release k adds the step to the table and reads
//! the new format, but it still writes the old format. Release k + 1 sets `FORMAT_VERSION` to the new format and
//! writes it. Each release keeps every step of the table, so it reads every format that a release wrote.

use super::json::{Json, Num};
use super::{CanonicalDocument, FORMAT_VERSION, parse_object, parse_object_max, validate_tree};
use crate::error::{ErrorCode, ValidationError};
use crate::ids::Uid;
use crate::report::SaveReport;

/// A stored document that the chain read: the document in the current format and the format of the stored bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredDocument {
    /// The document, upgraded in memory to the current format ([`FORMAT_VERSION`]). Its bytes and its etag are
    /// those of the upgraded document, not those of the stored bytes.
    pub doc: CanonicalDocument,
    /// The format version of the stored bytes: 1, 2 or [`FORMAT_VERSION`].
    pub format: u32,
}

/// One step of the chain: the function that changes a tree of format `from` to the tree of format `from + 1`.
/// The function gets the format of the stored document, for its messages.
pub(crate) struct Step {
    pub from: u32,
    pub apply: fn(&mut Json, u32, &mut SaveReport),
}

/// A chain: the steps in order and the current format. The first step names the oldest format. The step `i`
/// has `from` equal to the oldest format plus `i`, and the last step ends at `current`.
pub(crate) struct Chain<'a> {
    pub current: u32,
    pub steps: &'a [Step],
    /// The largest input of the kind of the chain, in bytes: `MAX_DOCUMENT_BYTES` for a dashboard, `MAX_ALERT_BYTES`
    /// for an alert (22.8).
    pub max_bytes: usize,
}

impl Chain<'_> {
    fn oldest(&self) -> u32 {
        self.steps.first().map_or(self.current, |s| s.from)
    }
}

/// The steps of this release (4.42).
static STEPS: [Step; 2] = [Step { from: 1, apply: step_1_to_2 }, Step { from: 2, apply: step_2_to_3 }];

/// The chain of this release: formats 1, 2 and 3.
pub(crate) static CHAIN: Chain<'static> =
    Chain { current: FORMAT_VERSION, steps: &STEPS, max_bytes: crate::limits::MAX_DOCUMENT_BYTES };

/// Sets the member `format_version` of the top-level object.
fn set_version(tree: &mut Json, version: u32) {
    if let Json::Obj(top) = tree {
        for (key, value) in top.iter_mut() {
            if key == "format_version" {
                *value = Json::Num(Num::integer(i64::from(version)));
            }
        }
    }
}

/// Step 1 to 2 on the tree: adds `transparent` with the value `false` to each panel. A panel
/// that already has the member gives `unknown_member`: format 1 has no such member. The step
/// stops when the list of errors stops (4.36, step 7).
fn step_1_to_2(tree: &mut Json, _from: u32, report: &mut SaveReport) {
    let Json::Obj(top) = tree else { return };
    let Some((_, Json::Arr(sections))) = top.iter_mut().find(|(k, _)| k == "sections") else { return };
    for (si, section) in sections.iter_mut().enumerate() {
        let Json::Obj(members) = section else { continue };
        let Some((_, Json::Arr(panels))) = members.iter_mut().find(|(k, _)| k == "panels") else { continue };
        for (pi, panel) in panels.iter_mut().enumerate() {
            let Json::Obj(items) = panel else { continue };
            if items.iter().any(|(k, _)| k == "transparent") {
                report.error_with(|| {
                    ValidationError::new(
                        format!("/sections/{si}/panels/{pi}/transparent"),
                        ErrorCode::UnknownMember,
                        "member transparent is not permitted in a panel of format 1",
                    )
                });
                if report.errors_stopped() {
                    return;
                }
                continue;
            }
            items.push(("transparent".to_owned(), Json::Bool(false)));
        }
    }
}

/// Step 2 to 3 on the tree: adds `links` with the value `[]` to the top-level object. A document
/// that already has `links` gives `unknown_member`: formats 1 and 2 have no such member.
/// `from` is the stored format of the document, for the message.
fn step_2_to_3(tree: &mut Json, from: u32, report: &mut SaveReport) {
    let Json::Obj(top) = tree else { return };
    if top.iter().any(|(k, _)| k == "links") {
        report.error_with(|| {
            ValidationError::new(
                "/links",
                ErrorCode::UnknownMember,
                format!("member links is not permitted in a document of format {from}"),
            )
        });
        return;
    }
    top.push(("links".to_owned(), Json::Arr(Vec::new())));
}

/// Reads the bytes and applies the steps from the stored format to the current format of `chain`. Gives the
/// tree of the current format and the stored format. The steps of one run put their errors into one list.
pub(crate) fn upgrade(chain: &Chain<'_>, bytes: &[u8]) -> Result<(Json, u32), Vec<ValidationError>> {
    debug_assert!(
        chain.steps.iter().enumerate().all(|(i, s)| u32::try_from(i).is_ok_and(|i| s.from == chain.oldest() + i))
    );
    debug_assert!(chain.steps.last().is_none_or(|s| s.from + 1 == chain.current));
    let (mut tree, stored) =
        parse_object_max(bytes, chain.oldest()..=chain.current, chain.max_bytes).map_err(|e| vec![e])?;
    let mut report = SaveReport::new();
    for step in chain.steps.iter().filter(|s| s.from >= stored) {
        (step.apply)(&mut tree, stored, &mut report);
    }
    let (errors, _) = report.into_parts();
    if !errors.is_empty() {
        return Err(errors);
    }
    set_version(&mut tree, chain.current);
    Ok((tree, stored))
}

/// Reads the bytes of a stored document of format 1, 2 or 3 (4.42). A document of an older format is upgraded in
/// memory by the pure steps 1 to 2 and 2 to 3, then validated with the rules of format 3 (4.36).
///
/// `expected_uid` is the location of the document (4.5): `None` skips that check. The result holds the upgraded
/// document and the stored format. The bytes of a document of format 3 give the same result as `validate`. A
/// format above 3, and the format 0, give one error `format_version` ("not loadable: format N"). A document that
/// is not valid gives the errors of format 3 at the pointers of the stored document.
///
/// A document of format 1 that has `transparent` gives `unknown_member`. A document of format 1 or 2 that has
/// `links` gives `unknown_member` too: the stored format has no such member. The function is pure: the same bytes
/// give the same result.
pub fn read_stored(bytes: &[u8], expected_uid: Option<&Uid>) -> Result<StoredDocument, Vec<ValidationError>> {
    let (tree, format) = upgrade(&CHAIN, bytes)?;
    validate_tree(tree, expected_uid).map(|doc| StoredDocument { doc, format })
}

/// The format version that the bytes name, or `None` when the bytes are not JSON, not an object, or have no
/// integer `format_version`. It parses the text and walks no member, so it costs much less than a validation.
/// A store uses it to find the documents that need an upgrade.
pub fn stored_format(bytes: &[u8]) -> Option<u32> {
    // The canonical bytes of the current format start with the member `format_version` (4.38).
    if bytes.starts_with(format!("{{\n  \"format_version\": {FORMAT_VERSION},\n").as_bytes()) {
        return Some(FORMAT_VERSION);
    }
    parse_object(bytes, 0..=u32::MAX).ok().map(|(_, format)| format)
}

#[cfg(test)]
mod tests;
