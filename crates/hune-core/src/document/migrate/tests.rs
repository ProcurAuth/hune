// SPDX-License-Identifier: MIT OR Apache-2.0
//! The framework of the reader chain (4.42): order, purity, error pointers and the error cap.
//!
//! The tests run the chain machinery with a fake format 4. They prove the rule for the next format change:
//! the steps of the table apply in order, from the stored format to the current one.

use super::*;
use crate::limits::MAX_ERRORS;

/// The fake step 3 to 4. It reads the tree after the steps 1 to 2 and 2 to 3, and it adds a member that
/// records what it saw. The order of the steps shows in the member `seen`.
fn fake_step_3_to_4(tree: &mut Json, from: u32, report: &mut SaveReport) {
    let Json::Obj(top) = tree else { return };
    let has_links = top.iter().any(|(k, _)| k == "links");
    let has_fake = top.iter().any(|(k, _)| k == "fake");
    if has_fake {
        report.error_with(|| {
            ValidationError::new(
                "/fake",
                ErrorCode::UnknownMember,
                format!("member fake is not permitted in format {from}"),
            )
        });
        return;
    }
    top.push(("fake".to_owned(), Json::Str(format!("from {from}, links {has_links}"))));
}

/// A fake step 3 to 4 that adds one error for each section, to test the cap of the list.
fn fake_step_with_many_errors(tree: &mut Json, _from: u32, report: &mut SaveReport) {
    let Json::Obj(top) = tree else { return };
    let Some((_, Json::Arr(sections))) = top.iter().find(|(k, _)| k == "sections") else { return };
    for i in 0..sections.len() {
        report.error_with(|| ValidationError::new(format!("/sections/{i}/fake"), ErrorCode::BadFormat, "fake fault"));
        if report.errors_stopped() {
            return;
        }
    }
}

static FAKE_STEPS: [Step; 3] = [
    Step { from: 1, apply: step_1_to_2 },
    Step { from: 2, apply: step_2_to_3 },
    Step { from: 3, apply: fake_step_3_to_4 },
];

fn fake_chain() -> Chain<'static> {
    Chain { current: 4, steps: &FAKE_STEPS, max_bytes: crate::limits::MAX_DOCUMENT_BYTES }
}

fn doc(format: u32, extra: &str) -> Vec<u8> {
    format!(
        "{{\"format_version\": {format}, \"title\": \"t\", \"sections\": [{{\"panels\": [{{\"id\": 1}}]}}]{extra}}}"
    )
    .into_bytes()
}

fn member<'a>(tree: &'a Json, name: &str) -> Option<&'a Json> {
    let Json::Obj(top) = tree else { return None };
    top.iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

fn names(tree: &Json) -> Vec<&str> {
    let Json::Obj(top) = tree else { return Vec::new() };
    top.iter().map(|(k, _)| k.as_str()).collect()
}

#[test]
fn the_steps_apply_in_order_from_the_stored_format() {
    let chain = fake_chain();
    let (tree, stored) = upgrade(&chain, &doc(1, "")).unwrap();
    assert_eq!(stored, 1);
    // Step 2 to 3 added `links` before the fake step ran, so the fake step saw it.
    assert_eq!(member(&tree, "fake"), Some(&Json::Str("from 1, links true".to_owned())));
    assert_eq!(names(&tree), ["format_version", "title", "sections", "links", "fake"]);
    assert_eq!(member(&tree, "format_version"), Some(&Json::Num(Num::integer(4))));
    // Step 1 to 2 added `transparent` to the panel.
    let Some(Json::Arr(sections)) = member(&tree, "sections") else { panic!("no sections") };
    assert_eq!(names(&sections[0]), ["panels"]);
    let Some(Json::Arr(panels)) = member(&sections[0], "panels") else { panic!("no panels") };
    assert_eq!(names(&panels[0]), ["id", "transparent"]);
}

#[test]
fn a_document_starts_at_its_own_format() {
    let chain = fake_chain();
    // Format 2 skips step 1 to 2: its panel gets no member.
    let (tree, stored) = upgrade(&chain, &doc(2, "")).unwrap();
    assert_eq!(stored, 2);
    let Some(Json::Arr(sections)) = member(&tree, "sections") else { panic!("no sections") };
    let Some(Json::Arr(panels)) = member(&sections[0], "panels") else { panic!("no panels") };
    assert_eq!(names(&panels[0]), ["id"]);
    assert_eq!(member(&tree, "fake"), Some(&Json::Str("from 2, links true".to_owned())));
    // Format 3 runs the fake step only.
    let (tree, stored) = upgrade(&chain, &doc(3, ", \"links\": []")).unwrap();
    assert_eq!(stored, 3);
    assert_eq!(member(&tree, "fake"), Some(&Json::Str("from 3, links true".to_owned())));
    assert_eq!(names(&tree), ["format_version", "title", "sections", "links", "fake"]);
    // The current format runs no step.
    let (tree, stored) = upgrade(&chain, &doc(4, "")).unwrap();
    assert_eq!(stored, 4);
    assert_eq!(names(&tree), ["format_version", "title", "sections"]);
}

#[test]
fn the_chain_is_pure() {
    let chain = fake_chain();
    for format in 1..=4 {
        let input = doc(format, if format == 3 { ", \"links\": []" } else { "" });
        let a = upgrade(&chain, &input).unwrap();
        let b = upgrade(&chain, &input).unwrap();
        assert_eq!(a, b, "format {format}");
    }
    // The same bytes give the same document and the same etag with the real chain.
    let a = read_stored(&doc(2, ""), None);
    let b = read_stored(&doc(2, ""), None);
    assert_eq!(a, b);
}

#[test]
fn a_format_outside_the_chain_is_not_loadable() {
    let chain = fake_chain();
    for (input, message) in [
        (doc(5, ""), "not loadable: format 5"),
        (doc(0, ""), "not loadable: format 0"),
        (b"{\"format_version\": -1}".to_vec(), "not loadable: format -1"),
        (b"{\"format_version\": 2.0}".to_vec(), "not loadable: format 2.0"),
        (b"{\"format_version\": \"3\"}".to_vec(), "not loadable: format \"3\""),
        (b"{\"title\": \"a\"}".to_vec(), "not loadable: format_version is absent"),
    ] {
        let e = upgrade(&chain, &input).unwrap_err();
        assert_eq!(e.len(), 1, "{message}");
        assert_eq!(
            (e[0].code, e[0].pointer.as_str(), e[0].message.as_str()),
            (ErrorCode::FormatVersion, "/format_version", message)
        );
    }
    // The real chain stops at 3: a format 4 is not loadable.
    let e = read_stored(&doc(4, ""), None).unwrap_err();
    assert_eq!((e[0].code, e[0].message.as_str()), (ErrorCode::FormatVersion, "not loadable: format 4"));
}

#[test]
fn the_error_of_a_step_has_its_pointer_and_the_stored_format() {
    let chain = fake_chain();
    let e = upgrade(&chain, &doc(3, ", \"links\": [], \"fake\": 1")).unwrap_err();
    assert_eq!(e.len(), 1);
    assert_eq!(
        (e[0].code, e[0].pointer.as_str(), e[0].message.as_str()),
        (ErrorCode::UnknownMember, "/fake", "member fake is not permitted in format 3")
    );
    // Errors of several steps come in one list, in the order of the steps.
    let e = upgrade(&chain, &doc(1, ", \"links\": [], \"fake\": 1")).unwrap_err();
    let got: Vec<(&str, ErrorCode)> = e.iter().map(|x| (x.pointer.as_str(), x.code)).collect();
    assert_eq!(got, [("/links", ErrorCode::UnknownMember), ("/fake", ErrorCode::UnknownMember)]);
    assert_eq!(e[0].message, "member links is not permitted in a document of format 1");
}

#[test]
fn the_errors_of_the_steps_have_the_cap_of_4_36_step_7() {
    let chain = Chain { current: 4, steps: &CAP_STEPS, max_bytes: crate::limits::MAX_DOCUMENT_BYTES };
    for count in [MAX_ERRORS, 20_000] {
        let sections = vec!["{}"; count].join(",");
        let input = format!("{{\"format_version\": 3, \"sections\": [{sections}]}}").into_bytes();
        let e = upgrade(&chain, &input).unwrap_err();
        assert_eq!(e.len(), MAX_ERRORS, "{count}");
        for (i, x) in e[..MAX_ERRORS - 1].iter().enumerate() {
            assert_eq!((x.code, x.pointer.clone()), (ErrorCode::BadFormat, format!("/sections/{i}/fake")));
        }
        let last = e.last().unwrap();
        assert_eq!((last.code, last.pointer.as_str()), (ErrorCode::TooManyErrors, ""));
    }
    // A list of `MAX_ERRORS - 1` items is not cut: it has no `too_many_errors`.
    for count in [2, MAX_ERRORS - 1] {
        let sections = vec!["{}"; count].join(",");
        let input = format!("{{\"format_version\": 3, \"sections\": [{sections}]}}").into_bytes();
        let e = upgrade(&chain, &input).unwrap_err();
        assert_eq!(e.len(), count);
        assert!(e.iter().all(|x| x.code == ErrorCode::BadFormat));
    }
}

static CAP_STEPS: [Step; 1] = [Step { from: 3, apply: fake_step_with_many_errors }];

#[test]
fn the_real_chain_runs_the_steps_that_the_table_lists() {
    let chain = &CHAIN;
    assert_eq!((chain.oldest(), chain.current), (1, FORMAT_VERSION));
    assert_eq!(chain.steps.iter().map(|s| s.from).collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn stored_format_reads_the_version_without_a_validation() {
    assert_eq!(stored_format(&doc(1, "")), Some(1));
    assert_eq!(stored_format(&doc(2, "")), Some(2));
    assert_eq!(stored_format(&doc(3, "")), Some(3));
    assert_eq!(stored_format(&doc(9, "")), Some(9));
    assert_eq!(stored_format(b"[]"), None);
    assert_eq!(stored_format(b"{\"title\": 1}"), None);
    assert_eq!(stored_format(b"{ nope"), None);
}
