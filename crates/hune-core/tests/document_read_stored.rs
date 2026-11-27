// SPDX-License-Identifier: MIT OR Apache-2.0
//! The reader chain of the document format (4.42): golden files per format, errors and purity.
//!
//! The golden files are in `tests/fixtures/dashboards/`: `format1/` holds the documents of format 1,
//! `format2/` holds the documents of format 2, and the folder itself holds the documents of format 3.
//! `read_stored` upgrades a document of format 1 or 2 to the bytes of the files of format 3, and
//! `bytes_in_format` gives back the canonical bytes of the older formats.

use hune_core::document::{FORMAT_VERSION, StoredDocument, read_stored, validate};
use hune_core::error::ErrorCode;
use hune_core::ids::Uid;
use hune_core::limits::MAX_ERRORS;
use serde_json::{Value, json};

const IN1_MINIMAL: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format1/minimal.json");
const IN1_NODES: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format1/nodes.json");
const IN1_ALL: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format1/all_types.json");
const IN1_ALL_COMPACT: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format1/all_types.compact.json");

const V2_MINIMAL: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format2/minimal.json");
const V2_NODES: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format2/nodes.json");
const V2_ALL: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format2/all_types.json");
const V2_ALL_COMPACT: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format2/all_types.compact.json");
const V2_F_MEMBERS: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/format2/f_members.json");

const OUT_MINIMAL: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/minimal.json");
const OUT_NODES: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/nodes.json");
const OUT_ALL: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/all_types.json");
const OUT_ALL_COMPACT: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/all_types.compact.json");
const OUT_F_MEMBERS: &[u8] = include_bytes!("../../../tests/fixtures/dashboards/f_members.json");

/// The files of `format1/` with the output that the chain gives for each of them.
const CHAIN: [(&[u8], &[u8]); 4] =
    [(IN1_MINIMAL, OUT_MINIMAL), (IN1_NODES, OUT_NODES), (IN1_ALL, OUT_ALL), (IN1_ALL_COMPACT, OUT_ALL)];

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

/// The description of `all_types` names the format. The input of format 1 says "format 1", and
/// the files of the next formats keep that text, because an upgrade changes no text.
fn with_format_1_description(bytes: &[u8]) -> String {
    text(bytes).replace("format 2 at least once", "format 1 at least once")
}

fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

fn read(bytes: &[u8]) -> StoredDocument {
    read_stored(bytes, None).unwrap_or_else(|e| panic!("{e:#?}"))
}

#[test]
fn the_format_is_3() {
    assert_eq!(FORMAT_VERSION, 3);
}

// ------------------------------------------------------------- golden files per format

#[test]
fn golden_format_1_gives_the_bytes_of_format_3() {
    let uid = Uid::parse("nodes").unwrap();
    let out = read_stored(IN1_NODES, Some(&uid)).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(out.format, 1);
    assert_eq!(text(out.doc.bytes()), text(OUT_NODES));
    assert_eq!(out.doc.format_version(), 3);
    for (input, output) in CHAIN {
        let out = read(input);
        assert_eq!(out.format, 1);
        assert_eq!(text(out.doc.bytes()), with_format_1_description(output));
    }
}

#[test]
fn golden_format_2_gives_the_bytes_of_format_3() {
    let uid = Uid::parse("nodes").unwrap();
    let out = read_stored(V2_NODES, Some(&uid)).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(out.format, 2);
    assert_eq!(text(out.doc.bytes()), text(OUT_NODES));
    for (input, output) in
        [(V2_MINIMAL, OUT_MINIMAL), (V2_ALL, OUT_ALL), (V2_ALL_COMPACT, OUT_ALL), (V2_F_MEMBERS, OUT_F_MEMBERS)]
    {
        let out = read(input);
        assert_eq!(out.format, 2);
        assert_eq!(text(out.doc.bytes()), text(output));
    }
}

#[test]
fn golden_format_3_is_read_as_it_is() {
    for output in [OUT_MINIMAL, OUT_NODES, OUT_ALL, OUT_F_MEMBERS] {
        let out = read(output);
        assert_eq!(out.format, 3);
        assert_eq!(out.doc.bytes(), output);
        assert_eq!(out.doc.bytes(), validate(output, None).unwrap().bytes());
    }
    let again = validate(OUT_ALL_COMPACT, None).unwrap();
    assert_eq!(text(again.bytes()), text(OUT_ALL));
    assert_eq!(read(OUT_ALL_COMPACT).doc, again);
}

#[test]
fn the_canonical_form_of_format_2_is_the_file_of_format_2() {
    // The files of format2/ that are canonical are what a binary of format 2 wrote.
    assert_eq!(read(IN1_MINIMAL).doc.bytes_in_format(2).unwrap(), V2_MINIMAL);
    assert_eq!(read(IN1_NODES).doc.bytes_in_format(2).unwrap(), V2_NODES);
    assert_eq!(read(V2_NODES).doc.bytes_in_format(2).unwrap(), V2_NODES);
    assert_eq!(text(&read(IN1_ALL).doc.bytes_in_format(2).unwrap()), with_format_1_description(V2_ALL));
    // The compact file of format 2 is not canonical, but it reads to the canonical file.
    assert_eq!(read(V2_ALL_COMPACT).doc.bytes_in_format(2).unwrap(), V2_ALL);
}

#[test]
fn the_canonical_form_of_format_1_is_the_file_of_format_1() {
    assert_eq!(read(IN1_MINIMAL).doc.bytes_in_format(1).unwrap(), IN1_MINIMAL);
    assert_eq!(read(IN1_NODES).doc.bytes_in_format(1).unwrap(), IN1_NODES);
    // Each older form reads back to the same document of format 3.
    for input in [IN1_MINIMAL, IN1_NODES, IN1_ALL] {
        let doc = read(input).doc;
        for format in [1, 2, 3] {
            let lowered = doc.bytes_in_format(format).unwrap();
            let back = read(&lowered);
            assert_eq!(back.format, format);
            assert_eq!(back.doc, doc);
            // The lowering is canonical in its own format: it is its own fixed point.
            assert_eq!(back.doc.bytes_in_format(format).unwrap(), lowered);
        }
    }
    assert_eq!(read(IN1_NODES).doc.bytes_in_format(0), None);
    assert_eq!(read(IN1_NODES).doc.bytes_in_format(4), None);
}

#[test]
fn only_the_version_the_transparent_members_and_links_differ_between_the_formats() {
    let doc = read(OUT_ALL).doc;
    let v3 = json_of(&doc.bytes_in_format(3).unwrap());
    let mut v2 = v3.clone();
    v2["format_version"] = json!(2);
    v2.as_object_mut().unwrap().remove("links");
    assert_eq!(json_of(&doc.bytes_in_format(2).unwrap()), v2);
    let mut v1 = v2.clone();
    v1["format_version"] = json!(1);
    for section in v1["sections"].as_array_mut().unwrap() {
        for panel in section["panels"].as_array_mut().unwrap() {
            panel.as_object_mut().unwrap().remove("transparent");
        }
    }
    assert_eq!(json_of(&doc.bytes_in_format(1).unwrap()), v1);
}

#[test]
fn every_panel_gets_false_and_the_rest_is_unchanged() {
    let out = read(IN1_ALL).doc;
    let mut old = json_of(IN1_ALL);
    old["format_version"] = json!(3);
    old["links"] = json!([]);
    for section in old["sections"].as_array_mut().unwrap() {
        for panel in section["panels"].as_array_mut().unwrap() {
            panel.as_object_mut().unwrap().insert("transparent".to_owned(), json!(false));
        }
    }
    assert_eq!(json_of(out.bytes()), old);
}

#[test]
fn the_worked_example_grows_by_one_line() {
    // 4.42: the change from format 2 is `"links": [],` and the new version number. 4.40 gives the size and the etag.
    let out = read(V2_NODES).doc;
    assert_eq!(V2_NODES.len(), 8382);
    assert_eq!(out.bytes().len(), 8397);
    assert_eq!(out.bytes().len() - V2_NODES.len(), "  \"links\": [],\n".len());
    assert_eq!(out.etag().to_hex(), "50b23d1cbce77a9fdcc19931973a8ba41299a08a497b713b8b6e45c4b992d501");
    assert_eq!(text(V2_NODES).lines().count() + 1, text(out.bytes()).lines().count());
    // The format 1 file has 3 lines less: one `transparent` for each of the 3 panels.
    assert_eq!(text(IN1_NODES).lines().count() + 4, text(out.bytes()).lines().count());
}

#[test]
fn the_reader_is_pure_and_its_result_is_valid() {
    for input in
        [IN1_MINIMAL, IN1_NODES, IN1_ALL, IN1_ALL_COMPACT, V2_MINIMAL, V2_NODES, V2_ALL, V2_ALL_COMPACT, V2_F_MEMBERS]
    {
        let a = read(input);
        let b = read(input);
        assert_eq!(a, b);
        assert_eq!(a.doc.etag(), b.doc.etag());
        let again = validate(a.doc.bytes(), None).unwrap_or_else(|e| panic!("{e:#?}"));
        assert_eq!(again.bytes(), a.doc.bytes());
        assert_eq!(again.etag(), a.doc.etag());
    }
}

#[test]
fn the_strict_validation_still_refuses_the_older_formats() {
    // `validate` checks the bytes of a write: it accepts format 3 only (4.36).
    for (input, message) in [(IN1_NODES, "not loadable: format 1"), (V2_NODES, "not loadable: format 2")] {
        let e = validate(input, None).unwrap_err();
        assert_eq!((e[0].code, e[0].message.as_str()), (ErrorCode::FormatVersion, message));
    }
}

// ------------------------------------------------------------- errors

#[test]
fn a_document_that_is_not_loadable_gives_format_version() {
    for (input, message) in [
        (b"{\"format_version\": 4}".as_slice(), "not loadable: format 4"),
        (b"{\"format_version\": 0}".as_slice(), "not loadable: format 0"),
        (b"{\"format_version\": 1.0}".as_slice(), "not loadable: format 1.0"),
        (b"{\"title\": \"a\"}".as_slice(), "not loadable: format_version is absent"),
    ] {
        let e = read_stored(input, None).unwrap_err();
        assert_eq!(e.len(), 1, "{message}");
        assert_eq!(
            (e[0].code, e[0].pointer.as_str(), e[0].message.as_str()),
            (ErrorCode::FormatVersion, "/format_version", message)
        );
    }
}

#[test]
fn a_panel_that_already_has_transparent_is_not_a_format_1_panel() {
    let mut v = json_of(IN1_NODES);
    v["sections"][1]["panels"][0].as_object_mut().unwrap().insert("transparent".to_owned(), json!(true));
    let e = read_stored(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::UnknownMember, "/sections/1/panels/0/transparent"));
}

/// A document of format 1 whose first section has `count` panels that already have `transparent`, and `links`.
/// The steps find their errors before the validation, so a panel needs no other member.
fn transparent_panels(count: usize) -> Vec<u8> {
    let mut v = json_of(IN1_NODES);
    v["sections"][0]["panels"] = Value::Array(vec![json!({"transparent": true}); count]);
    v["links"] = json!([]);
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn d7_the_errors_of_the_steps_have_the_cap_of_4_36_step_7() {
    // D7 (c) of the security review of 2026-11-16: the list of the first step had no cap. A long list stops at
    // `MAX_ERRORS` items, and the last item is `too_many_errors`.
    for count in [MAX_ERRORS - 1, MAX_ERRORS, 20_000] {
        let e = read_stored(&transparent_panels(count), None).unwrap_err();
        assert_eq!(e.len(), MAX_ERRORS, "{count}");
        for (i, x) in e[..MAX_ERRORS - 1].iter().enumerate() {
            assert_eq!(
                (x.code, x.pointer.clone()),
                (ErrorCode::UnknownMember, format!("/sections/0/panels/{i}/transparent"))
            );
        }
        let last = e.last().unwrap();
        assert_eq!((last.code, last.pointer.as_str()), (ErrorCode::TooManyErrors, ""));
    }
    // A short list keeps each error, and `links` comes last, with no `too_many_errors`.
    for count in [1, MAX_ERRORS - 2] {
        let e = read_stored(&transparent_panels(count), None).unwrap_err();
        assert_eq!(e.len(), count + 1);
        assert_eq!((e[count].code, e[count].pointer.as_str()), (ErrorCode::UnknownMember, "/links"));
    }
}

#[test]
fn a_document_of_an_older_format_with_links_gives_unknown_member() {
    for (input, format) in [(IN1_MINIMAL, 1), (V2_MINIMAL, 2)] {
        let mut v = json_of(input);
        v["links"] = json!([]);
        let e = read_stored(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
        assert_eq!(e.len(), 1, "{e:#?}");
        assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::UnknownMember, "/links"));
        assert_eq!(e[0].message, format!("member links is not permitted in a document of format {format}"));
    }
}

#[test]
fn errors_of_the_document_have_the_pointers_of_the_input() {
    for input in [IN1_NODES, V2_NODES] {
        let mut v = json_of(input);
        v["title"] = json!(5);
        v["sections"][0]["panels"][1]["grid"]["w"] = json!(30);
        let e = read_stored(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
        let got: Vec<(&str, ErrorCode)> = e.iter().map(|x| (x.pointer.as_str(), x.code)).collect();
        assert!(got.contains(&("/title", ErrorCode::WrongType)), "{got:?}");
        assert!(got.contains(&("/sections/0/panels/1/grid/w", ErrorCode::OutOfRange)), "{got:?}");
        assert!(e.iter().all(|x| !x.pointer.ends_with("/transparent") && x.pointer != "/links"), "{got:?}");
    }
}

#[test]
fn the_uid_is_checked_against_the_location() {
    let other = Uid::parse("other").unwrap();
    for input in [IN1_NODES, V2_NODES, OUT_NODES] {
        let e = read_stored(input, Some(&other)).unwrap_err();
        assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::UidMismatch, "/uid"));
    }
}

#[test]
fn bytes_that_are_not_json_give_the_syntax_error() {
    for version in [1, 2, 3] {
        let input = format!("{{\n  \"format_version\": {version},\n  \"uid\": x}}");
        let e = read_stored(input.as_bytes(), None).unwrap_err();
        assert_eq!((e[0].code, e[0].line), (ErrorCode::Syntax, Some(3)));
    }
    let e = read_stored(b"[]", None).unwrap_err();
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::WrongType, ""));
}

#[test]
fn a_wrong_shape_is_left_to_the_validation() {
    // `sections` is not an array and a panel is not an object: the steps add nothing there,
    // and the validation gives the errors.
    let mut v = json_of(IN1_NODES);
    v["sections"][0]["panels"][0] = json!(7);
    let e = read_stored(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::WrongType, "/sections/0/panels/0"));
    let mut v = json_of(IN1_NODES);
    v["sections"] = json!("x");
    let e = read_stored(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::WrongType, "/sections"));
}

#[test]
fn a_document_of_format_2_that_is_not_valid_gives_the_errors_of_format_3() {
    let mut v = json_of(V2_NODES);
    v["title"] = json!("");
    v["time"]["timezone"] = json!("UTC");
    let e = read_stored(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
    let got: Vec<(&str, ErrorCode)> = e.iter().map(|x| (x.pointer.as_str(), x.code)).collect();
    assert_eq!(got, [("/title", ErrorCode::OutOfRange), ("/time/timezone", ErrorCode::BadFormat)]);
}

#[test]
fn the_reader_does_not_check_for_the_optional_members_of_format_3() {
    // A hand edit of a format 2 document can add a member of format 3. The reader keeps it.
    let mut v = json_of(V2_NODES);
    v["time"]["timezone"] = json!("Europe/Paris");
    let out = read(&serde_json::to_vec(&v).unwrap());
    assert!(text(out.doc.bytes()).contains("\"timezone\": \"Europe/Paris\""));
}

#[test]
fn a_number_in_the_input_keeps_its_value() {
    // The numbers of the compact fixture have non-canonical texts (1.50, 1e3, -0). The canonical
    // output has the form of 4.38 and the same values.
    let out = read(IN1_ALL_COMPACT).doc;
    let out = text(out.bytes());
    assert!(out.contains("\"value\": 1.5"));
    assert!(out.contains("\"value\": 1000"));
    assert!(!out.contains("1.50"));
}
