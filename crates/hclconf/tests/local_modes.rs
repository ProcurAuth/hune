// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of a local mode key: a key of a labelled block that decides the other keys of the same block, the variants of
//! a key, a labelled block that a mode forbids, and the reference blocks (13.7, 13.21, 29.5).

use hclconf::{
    check_text, render_hcl, render_markdown, BlockDesc, CapturedEnvironment, Forms, KeyDesc, Kind, MarkdownSpec,
    Profile, Ref, RefBlock, Schema, Source, Term, TextRule, Value,
};

const ON: &[Term] = &[Term { key: "top.on", equals: "true" }];
const KIND_A: &[Term] = &[Term { key: "chan.kind", equals: "a" }];
const KIND_B: &[Term] = &[Term { key: "chan.kind", equals: "b" }];

const fn text(min: usize, max: usize) -> Kind {
    Kind::Text { min, max, rule: TextRule::NoControl }
}

static REFERENCE_BLOCKS: [RefBlock; 2] = [
    RefBlock {
        profile: Profile::Distributed,
        label: "first",
        values: &[("kind", Ref::Str("a")), ("shared", Ref::Str("one")), ("only_a", Ref::Str("x"))],
    },
    RefBlock {
        profile: Profile::Distributed,
        label: "second",
        values: &[("kind", Ref::Str("b")), ("shared", Ref::Str("two")), ("secret_b", Ref::File("/run/b"))],
    },
];

static BLOCKS: [BlockDesc; 2] = [
    BlockDesc::new("top", "top", "The top block."),
    BlockDesc::new("chan", "chan", "One channel.")
        .labelled(0, 3, "")
        .label_name("name")
        .when_optional(ON, "no condition")
        .reference_blocks(&REFERENCE_BLOCKS),
];

static KEYS: [KeyDesc; 6] = [
    KeyDesc::new("top.on", Kind::Bool, "On.").refs(Ref::Bool(false), Ref::Bool(true)),
    KeyDesc::new("chan.kind", Kind::Enum(&["a", "b", "c"]), "The kind."),
    KeyDesc::new("chan.shared", text(1, 4), "The shared key of the kind a.")
        .when(KIND_A)
        .necessary("the kind is `\"a\"`")
        .forbidden("the kind is another"),
    KeyDesc::new("chan.only_a", text(1, 8), "Only a.").when(KIND_A),
    KeyDesc::new("chan.secret_b", text(1, 8), "The secret of b.").secret().when(KIND_B),
    KeyDesc::new("chan.shared", text(1, 8), "The shared key of the kind b.")
        .forms(Forms::Vef)
        .when(KIND_B)
        .necessary("the kind is `\"b\"`")
        .forbidden("the kind is another")
        .doc_ref(Ref::Str("unused")),
];

fn schema() -> Schema {
    Schema { blocks: &BLOCKS, keys: &KEYS }
}

fn env() -> CapturedEnvironment {
    CapturedEnvironment::from_pairs([
        ("SHARED".to_string(), "fromenv".to_string()),
        ("SB".to_string(), "s".to_string()),
    ])
}

fn errors(text: &str) -> Vec<String> {
    match check_text(text, &schema(), &env()) {
        Ok(_) => Vec::new(),
        Err(list) => list.iter().map(ToString::to_string).collect(),
    }
}

fn file(chans: &str) -> String {
    format!("top {{\n  on = true\n}}\n{chans}")
}

#[test]
fn the_table_with_local_modes_and_variants_is_consistent() {
    schema().validate().unwrap();
}

#[test]
fn two_keys_with_one_path_need_a_local_term_on_one_mode_key_with_two_values() {
    static SAME: [KeyDesc; 3] = [
        KeyDesc::new("chan.kind", Kind::Enum(&["a", "b", "c"]), "K."),
        KeyDesc::new("chan.x", text(1, 2), "X.").when(KIND_A),
        KeyDesc::new("chan.x", text(1, 2), "X.").when(KIND_A),
    ];
    let err = Schema { blocks: &BLOCKS[..], keys: &SAME }.validate().unwrap_err();
    assert_eq!(err, "duplicate key chan.x");
    static NO_TERM: [KeyDesc; 3] = [
        KeyDesc::new("chan.kind", Kind::Enum(&["a", "b", "c"]), "K."),
        KeyDesc::new("chan.x", text(1, 2), "X.").when(KIND_A),
        KeyDesc::new("chan.x", text(1, 2), "X."),
    ];
    let err = Schema { blocks: &BLOCKS[..], keys: &NO_TERM }.validate().unwrap_err();
    assert_eq!(err, "duplicate key chan.x");
}

#[test]
fn a_local_term_needs_a_mode_key_of_the_same_block_that_is_always_present() {
    static OTHER_BLOCK: [BlockDesc; 3] = [
        BlockDesc::new("top", "top", "T."),
        BlockDesc::new("chan", "chan", "C.").labelled(0, 3, "x"),
        BlockDesc::new("other", "other", "O.").labelled(0, 3, "y"),
    ];
    static K1: [KeyDesc; 3] = [
        KeyDesc::new("chan.kind", Kind::Enum(&["a", "b"]), "K."),
        KeyDesc::new("other.x", text(1, 2), "X.").when(KIND_A),
        KeyDesc::new("top.on", Kind::Bool, "On."),
    ];
    let err = Schema { blocks: &OTHER_BLOCK, keys: &K1 }.validate().unwrap_err();
    assert_eq!(err, "other.x: the term key chan.kind is in a labelled block");
    static K2: [KeyDesc; 3] = [
        KeyDesc::new("chan.kind", Kind::Enum(&["a", "b"]), "K.").manual("sometimes", "never"),
        KeyDesc::new("chan.x", text(1, 2), "X.").when(KIND_A),
        KeyDesc::new("top.on", Kind::Bool, "On."),
    ];
    let err = Schema { blocks: &OTHER_BLOCK, keys: &K2 }.validate().unwrap_err();
    assert_eq!(err, "chan.x: the term key chan.kind is in a labelled block");
}

#[test]
fn a_reference_block_names_keys_that_apply_to_its_mode() {
    static BAD_NAME: [RefBlock; 1] =
        [RefBlock { profile: Profile::Local, label: "z", values: &[("kind", Ref::Str("a")), ("nope", Ref::Int(1))] }];
    static B1: [BlockDesc; 2] = [
        BlockDesc::new("top", "top", "T."),
        BlockDesc::new("chan", "chan", "C.").labelled(0, 3, "").reference_blocks(&BAD_NAME),
    ];
    let err = Schema { blocks: &B1, keys: &KEYS }.validate().unwrap_err();
    assert_eq!(err, "reference block z of chan: no key nope");
    static NOT_MODE: [RefBlock; 1] = [RefBlock {
        profile: Profile::Local,
        label: "z",
        values: &[("kind", Ref::Str("a")), ("secret_b", Ref::File("/s"))],
    }];
    static B2: [BlockDesc; 2] = [
        BlockDesc::new("top", "top", "T."),
        BlockDesc::new("chan", "chan", "C.").labelled(0, 3, "").reference_blocks(&NOT_MODE),
    ];
    let err = Schema { blocks: &B2, keys: &KEYS }.validate().unwrap_err();
    assert_eq!(err, "reference block z of chan: the key secret_b does not apply");
}

#[test]
fn the_mode_key_of_the_block_chooses_the_keys_and_the_variant() {
    let text = file(
        "chan \"x\" {\n  kind = \"a\"\n  shared = \"abcd\"\n  only_a = \"y\"\n}\nchan \"w\" {\n  kind = \"b\"\n  shared_env = \"SHARED\"\n  secret_b_env = \"SB\"\n}\n",
    );
    let checked = check_text(&text, &schema(), &env()).unwrap();
    let x = checked.get_in("x", "chan.shared").unwrap();
    assert_eq!(x.value, Value::Str("abcd".into()));
    let w = checked.get_in("w", "chan.shared").unwrap();
    assert_eq!(w.value, Value::Str("fromenv".into()));
    assert_eq!(w.source, Source::Env("SHARED".into()));
    // The keys keep the order of the table: each variant has its own place.
    let shown: Vec<&str> = checked.keys().iter().map(|k| k.display.as_str()).collect();
    assert_eq!(
        shown,
        [
            "top.on",
            "chan \"x\".kind",
            "chan \"x\".shared",
            "chan \"x\".only_a",
            "chan \"w\".kind",
            "chan \"w\".secret_b",
            "chan \"w\".shared",
        ]
    );
}

#[test]
fn the_variant_of_the_mode_checks_the_value_and_the_form() {
    // The variant of `a` accepts 1 to 4 bytes and the value form only.
    let e = errors(&file("chan \"x\" {\n  kind = \"a\"\n  shared = \"abcde\"\n  only_a = \"y\"\n}\n"));
    assert_eq!(
        e,
        ["chan \"x\".shared: expected a text of 1 to 4 bytes with no control character, found \"abcde\" (line 6)"]
    );
    let e = errors(&file("chan \"x\" {\n  kind = \"a\"\n  shared_env = \"SHARED\"\n  only_a = \"y\"\n}\n"));
    assert_eq!(e, ["chan \"x\".shared: `shared` accepts only a value in the file, not `_env` or `_file` (line 6)"]);
    // The variant of `b` accepts 1 to 8 bytes.
    let ok = file("chan \"x\" {\n  kind = \"b\"\n  shared = \"abcde\"\n  secret_b_env = \"SB\"\n}\n");
    assert_eq!(errors(&ok), Vec::<String>::new());
}

#[test]
fn a_key_of_another_mode_gives_the_mode_error_with_the_label_of_the_block() {
    let e = errors(&file(
        "chan \"x\" {\n  kind = \"a\"\n  shared = \"ab\"\n  only_a = \"y\"\n  secret_b_env = \"SB\"\n}\n",
    ));
    assert_eq!(
        e,
        ["chan \"x\".secret_b: not permitted when `chan \"x\".kind` is \"a\"; the key is only for `chan \"x\".kind` = \"b\" (line 8)"]
    );
    // A key with two variants is for the value of each variant.
    let e = errors(&file("chan \"x\" {\n  kind = \"c\"\n  shared = \"ab\"\n}\n"));
    assert_eq!(
        e,
        ["chan \"x\".shared: not permitted when `chan \"x\".kind` is \"c\"; the key is only for `chan \"x\".kind` = \"a\" or \"b\" (line 6)"]
    );
}

#[test]
fn a_key_that_the_mode_needs_is_missing_with_the_line_of_the_block() {
    let e = errors(&file("chan \"x\" {\n  kind = \"b\"\n  shared = \"ab\"\n}\n"));
    assert_eq!(e, ["chan \"x\".secret_b: missing secret; give `secret_b_env` or `secret_b_file` (line 4)"]);
    let e = errors(&file("chan \"x\" {\n  kind = \"a\"\n}\n"));
    assert_eq!(
        e,
        [
            "chan \"x\".shared: missing attribute; expected a text of 1 to 4 bytes with no control character (line 4)",
            "chan \"x\".only_a: missing attribute; expected a text of 1 to 8 bytes with no control character (line 4)",
        ]
    );
}

#[test]
fn a_mode_key_that_is_not_valid_gives_only_its_own_error() {
    let e = errors(&file("chan \"x\" {\n  kind = \"z\"\n  shared = \"ab\"\n}\n"));
    assert_eq!(e, ["chan \"x\".kind: expected \"a\", \"b\" or \"c\", found \"z\" (line 5)"]);
    let e = errors(&file("chan \"x\" {\n  shared = \"ab\"\n}\n"));
    assert_eq!(e, ["chan \"x\".kind: missing attribute; expected \"a\", \"b\" or \"c\" (line 4)"]);
}

#[test]
fn a_mode_forbids_each_labelled_block() {
    let text = "top {\n  on = false\n}\nchan \"x\" {\n  kind = \"c\"\n}\nchan \"y\" {\n  kind = \"c\"\n}\n";
    let e = errors(text);
    assert_eq!(
        e,
        [
            "chan \"x\": not permitted when `top.on` is false; the key is only for `top.on` = true (line 4)",
            "chan \"y\": not permitted when `top.on` is false; the key is only for `top.on` = true (line 7)",
        ]
    );
    // With the mode on, no block is valid too: the block is optional.
    assert_eq!(errors("top {\n  on = true\n}\n"), Vec::<String>::new());
    assert_eq!(errors("top {\n  on = false\n}\n"), Vec::<String>::new());
}

#[test]
fn the_reference_writes_each_reference_block_of_the_profile() {
    let hcl = render_hcl(&schema(), Profile::Distributed, &["Head."]);
    assert_eq!(
        hcl,
        "# Head.\n\ntop {\n  on = true\n}\n\nchan \"first\" {\n  kind   = \"a\"\n  shared = \"one\"\n  only_a = \"x\"\n}\n\nchan \"second\" {\n  kind          = \"b\"\n  secret_b_file = \"/run/b\"\n  shared        = \"two\"\n}\n"
    );
    let local = render_hcl(&schema(), Profile::Local, &["Head."]);
    assert_eq!(local, "# Head.\n\ntop {\n  on = false\n}\n");
    // The reference of the profile passes the check, with the file of the secret.
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("b");
    std::fs::write(&secret, "s\n").unwrap();
    let text = hcl.replace("/run/b", &secret.display().to_string());
    check_text(&text, &schema(), &env()).unwrap();
}

#[test]
fn the_reference_document_shows_the_label_name_the_variants_and_the_values_of_the_blocks() {
    let spec = MarkdownSpec { title: "T", intro: &[], profile_names: ["local", "distributed"] };
    let doc = render_markdown(&schema(), &spec);
    let lines: Vec<&str> = doc.lines().collect();
    for line in [
        "| `chan \"<name>\"` | 0 to 3 | no condition | `top.on = false` |",
        "## Block `chan \"<name>\"`",
        "| `chan \"<name>\".kind` | \"a\", \"b\" or \"c\" | no | V | always | never | absent (local), `\"a\"`, `\"b\"` (distributed) | The kind. |",
        "| `chan \"<name>\".shared` (kind `a`) | a text of 1 to 4 bytes with no control character | no | V | the kind is `\"a\"` | the kind is another | absent (local), `\"one\"` (distributed) | The shared key of the kind a. |",
        "| `chan \"<name>\".secret_b` | a text of 1 to 8 bytes with no control character | yes | E, F | `chan.kind = \"b\"` | `chan.kind = \"a\" or \"c\"` | absent (local), `secret_b_file = \"/run/b\"` (distributed) | The secret of b. |",
        "| `chan \"<name>\".shared` (kind `b`) | a text of 1 to 8 bytes with no control character | no | V, E, F | the kind is `\"b\"` | the kind is another | absent (local), `\"two\"` (distributed) | The shared key of the kind b. |",
    ] {
        assert!(lines.contains(&line), "{line}\n{doc}");
    }
}
