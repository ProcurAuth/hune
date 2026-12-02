// SPDX-License-Identifier: MIT OR Apache-2.0
//! The flag `hide_value` of a key: a value that can hold a secret, for example a connection string with a password.
//! The key keeps its three forms, but an error and the `Debug` text of the engine never show its value.

use hclconf::{check_text, BlockDesc, CapturedEnvironment, Forms, KeyDesc, Kind, Schema, TextRule};

static BLOCKS: [BlockDesc; 1] = [BlockDesc::new("app", "app", "The application.")];

static KEYS: [KeyDesc; 2] = [
    KeyDesc::new("app.uri", Kind::Text { min: 1, max: 40, rule: TextRule::NoControlNoSpace }, "A connection string.")
        .forms(Forms::Vef)
        .hide_value(),
    KeyDesc::new("app.name", Kind::Text { min: 1, max: 40, rule: TextRule::NoControlNoSpace }, "A name.")
        .forms(Forms::Vef),
];

fn schema() -> Schema {
    Schema { blocks: &BLOCKS, keys: &KEYS }
}

fn errors(text: &str, env: &[(&str, &str)]) -> Vec<String> {
    let env = CapturedEnvironment::from_pairs(env.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())));
    match check_text(text, &schema(), &env) {
        Ok(_) => Vec::new(),
        Err(list) => list.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn the_table_with_a_hidden_value_is_consistent() {
    schema().validate().unwrap();
    assert!(KEYS[0].hide_value && !KEYS[0].secret && KEYS[0].forms == Forms::Vef);
}

#[test]
fn an_error_of_a_hidden_value_never_shows_it_in_each_form() {
    // A value in the file with a blank: the error hides it, and the same error of another key shows its value.
    let e = errors("app {\n  uri = \"db://u:pw-marker@h x\"\n  name = \"n\"\n}\n", &[]);
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].starts_with("app.uri: expected a text of 1 to 40 bytes"), "{e:?}");
    assert!(e[0].contains("found (value hidden)") && !e[0].contains("pw-marker"), "{e:?}");
    let e = errors("app {\n  uri = \"u\"\n  name = \"a b\"\n}\n", &[]);
    assert!(e[0].contains("found \"a b\""), "{e:?}");
    // A value of a variable that is too long.
    let e = errors(
        "app {\n  uri_env = \"URI\"\n  name = \"n\"\n}\n",
        &[("URI", &format!("db://u:pw-marker@{}", "h".repeat(40)))],
    );
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].contains("(value hidden)") && !e[0].contains("pw-marker"), "{e:?}");
}

#[test]
fn the_debug_text_of_a_hidden_value_never_shows_it() {
    let env = CapturedEnvironment::from_pairs([("URI".to_string(), "db://u:pw-marker@h".to_string())]);
    let checked = check_text("app {\n  uri_env = \"URI\"\n  name = \"n\"\n}\n", &schema(), &env).unwrap();
    let key = checked.get("app.uri").unwrap();
    assert!(key.hide_value && !key.secret);
    let shown = format!("{key:?}");
    assert!(shown.contains("(value hidden)") && !shown.contains("pw-marker"), "{shown}");
    assert!(shown.contains("env:URI"), "{shown}");
}
