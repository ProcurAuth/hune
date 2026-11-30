// SPDX-License-Identifier: MIT OR Apache-2.0
//! The expansion of a Redis query (7.87): each key place, each format, the steps of the property PR (PR1 to
//! PR3), the keys outside the lists, the redacted keys, and the text of the member `inspect`.

mod redis_common;

use hune_core::redis::expand::InvalidKind;
use hune_core::redis::plan::{KeyColumn, RedisPlan};
use hune_core::redis::{RedisExpandError, RedisPrepared};
use hune_core::sql::VariableDef;
use redis_common::*;

const REASON: &str = "The value gives a key that the source does not list.";

fn keys_of(p: &RedisPrepared) -> Vec<String> {
    match &p.plan {
        RedisPlan::Get(g) => g.keys.iter().map(|k| String::from_utf8(k.as_bytes().to_vec()).unwrap()).collect(),
        other => panic!("{other:?}"),
    }
}

fn key_of(p: &RedisPrepared) -> Vec<u8> {
    match &p.plan {
        RedisPlan::Hash(hune_core::redis::plan::HashPlan::Scan { key, .. })
        | RedisPlan::Hash(hune_core::redis::plan::HashPlan::Fields { key, .. }) => key.as_bytes().to_vec(),
        RedisPlan::List(l) => l.key.as_bytes().to_vec(),
        RedisPlan::Set(s) => s.key.as_bytes().to_vec(),
        RedisPlan::ZSet(z) => z.key.as_bytes().to_vec(),
        other => panic!("{other:?}"),
    }
}

fn refused(r: Result<RedisPrepared, RedisExpandError>) -> (String, String) {
    match r {
        Err(RedisExpandError::ValueRefused(v)) => (v.variable, v.reason),
        other => panic!("{other:?}"),
    }
}

fn invalid(r: Result<RedisPrepared, RedisExpandError>) -> hune_core::redis::RedisInvalid {
    match r {
        Err(RedisExpandError::Invalid(i)) => i,
        other => panic!("{other:?}"),
    }
}

// ---- each key place ----

#[test]
fn a_whole_leaf_placeholder_in_an_item_of_keys() {
    let req = request(&[("host", false, &["a b*"])]);
    let p =
        run(r#"{"get":{"keys":["rpc:ban:${host}","hb:${host:text}","${one}board:daily"],"columns":["key"]}}"#, &req);
    // The third key names no variable value (`one` is absent): the request has no member for it.
    assert!(matches!(p, Err(RedisExpandError::MissingVariable(ref n)) if n == "one"));
    let req = request(&[("host", false, &["a b*"]), ("one", false, &[])]);
    let p =
        run(r#"{"get":{"keys":["rpc:ban:${host}","hb:${host:text}","${one}board:daily"],"columns":["key"]}}"#, &req)
            .unwrap();
    assert_eq!(keys_of(&p), ["rpc:ban:a b*", "hb:a b*", "board:daily"]);
    assert_eq!(p.t1_json, r#"{"get":{"keys":["rpc:ban:a b*","hb:a b*","board:daily"],"columns":["key"]}}"#);
}

#[test]
fn the_format_json_replaces_the_member_keys() {
    let req = request(&[("hosts", false, &["x", "y z", "w"])]);
    let p = run(r#"{"get":{"keys":"hb:${hosts:json}","columns":["key"]}}"#, &req);
    // The format json is a whole-leaf format: the text before the placeholder makes it embedded.
    assert_eq!(invalid(p).kind, InvalidKind::Placeholder);
    let l = lists();
    let hb: Vec<String> = ["hb:x", "hb:y z", "hb:w"].iter().map(|s| (*s).to_owned()).collect();
    let req = request(&[("hosts", false, &["hb:x", "hb:y z", "hb:w"])]);
    let p = run_with(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#, &defs(), &req, &l).unwrap();
    assert_eq!(keys_of(&p), hb);
    assert_eq!(p.t1_json, r#"{"get":{"keys":["hb:x","hb:y z","hb:w"],"columns":["key"]}}"#);
    // One value in a variable that is not a list: an array of one key.
    let req = request(&[("host", false, &["hb:one"])]);
    let p = run(r#"{"get":{"keys":"${host:json}","columns":["key","ttl_ms"]}}"#, &req).unwrap();
    assert_eq!(keys_of(&p), ["hb:one"]);
    // A list with 0 values gives the empty array, and the plan has no key.
    let req = request(&[("hosts", false, &[])]);
    let p = run(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#, &req).unwrap();
    assert_eq!(p.t1_json, r#"{"get":{"keys":[],"columns":["key"]}}"#);
    assert!(keys_of(&p).is_empty());
    // "All" with no all_value gives the list of the options of the variable (the request gives them).
    let req = request(&[("hosts", true, &["hb:a", "hb:b"])]);
    let p = run(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#, &req).unwrap();
    assert_eq!(keys_of(&p), ["hb:a", "hb:b"]);
}

#[test]
fn the_list_of_keys_has_at_most_64_items() {
    let values: Vec<String> = (0..65).map(|i| format!("hb:{i}")).collect();
    let refs: Vec<&str> = values.iter().map(String::as_str).collect();
    let req = request(&[("hosts", false, &refs)]);
    let (var, reason) = refused(run(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#, &req));
    assert_eq!(var, "hosts");
    assert_eq!(reason, "The list has more than 64 items.");
    let req = request(&[("hosts", false, &refs[..64])]);
    assert_eq!(keys_of(&run(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#, &req).unwrap()).len(), 64);
}

#[test]
fn a_duplicate_key_that_the_values_make_is_refused() {
    let req = request(&[("host", false, &["a"]), ("one", false, &["a"])]);
    let (var, reason) = refused(run(r#"{"get":{"keys":["hb:${host}","hb:${one}"],"columns":["key"]}}"#, &req));
    assert_eq!(var, "one");
    assert!(reason.starts_with("The value does not fit its place:"), "{reason}");
    assert!(reason.contains("two times"), "{reason}");
}

#[test]
fn a_literal_key_that_repeats_a_key_of_a_value_is_a_fault_of_the_value() {
    // The later key is a literal: the value made the repeat.
    let req = request(&[("host", false, &["board:daily"])]);
    let (var, reason) = refused(run(r#"{"get":{"keys":["${host}","board:daily"],"columns":["key"]}}"#, &req));
    assert_eq!(var, "host");
    assert!(reason.contains("two times"), "{reason}");
    // The later key is a value too, and the first one is the literal.
    let (var, _) = refused(run(r#"{"get":{"keys":["board:daily","${host}"],"columns":["key"]}}"#, &req));
    assert_eq!(var, "host");
    // Two literals that repeat are a fault of the document.
    let i = invalid(run_plain(r#"{"get":{"keys":["hb:a","hb:b","hb:a"],"columns":["key"]}}"#));
    assert_eq!((i.kind, i.pointer.as_str()), (InvalidKind::Grammar, "/get/keys/2"));
}

#[test]
fn the_key_of_each_content_query() {
    let req = request(&[("host", false, &["x*?[\\ y"])]);
    for text in [
        r#"{"hash":{"key":"hb:${host}","limit":1,"value":"text"}}"#,
        r#"{"hash":{"key":"hb:${host}","fields":[{"field":"a","type":"text"}]}}"#,
        r#"{"list":{"key":"hb:${host}","first":1,"value":"text"}}"#,
        r#"{"set":{"key":"hb:${host}","limit":1,"value":"text"}}"#,
        r#"{"zset":{"key":"hb:${host}","order":"lowest_first","limit":1,"value":"text"}}"#,
    ] {
        let p = run(text, &req).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(key_of(&p), b"hb:x*?[\\ y", "{text}");
    }
    // A whole-leaf placeholder gives the exact bytes of the value.
    let req = request(&[("host", false, &["hb:\"quote\" $x ${y} é"])]);
    let p = run(r#"{"set":{"key":"${host}","limit":1,"value":"text"}}"#, &req).unwrap();
    assert_eq!(key_of(&p), "hb:\"quote\" $x ${y} é".as_bytes());
}

// ---- PR3: the keys and the lists ----

#[test]
fn a_value_that_gives_a_key_outside_the_list_is_refused() {
    // The example of 7.87: the value `x` and the list that holds `hb:*` only.
    let l = hune_core::redis::KeyLists::new(
        vec![
            hune_core::redis::pattern::KeyPattern::parse("hb:*", hune_core::redis::pattern::PatternUse::Keys).unwrap(),
        ],
        vec![],
    );
    let req = request(&[("host", false, &["x"])]);
    let r = run_with(r#"{"get":{"keys":["rpc:ban:${host}"],"columns":["key"]}}"#, &defs(), &req, &l);
    // The key is a placeholder, so the save passes it and the run refuses its value.
    assert_eq!(refused(r), ("host".to_owned(), REASON.to_owned()));
    let req = request(&[("host", false, &["a b*"])]);
    let p = run_with(r#"{"get":{"keys":["hb:${host}"],"columns":["key"]}}"#, &defs(), &req, &l).unwrap();
    assert_eq!(keys_of(&p), ["hb:a b*"]);
}

#[test]
fn each_refusal_of_a_key_has_the_reason_of_pr3() {
    for (value, text) in [
        ("zzz", r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#),
        ("", r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#),
        ("", r#"{"get":{"keys":["${one}"],"columns":["key"]}}"#),
        (&"a".repeat(1_024), r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#),
        (&"a".repeat(1_022), r#"{"get":{"keys":["hb:${host}"],"columns":["key"]}}"#),
        ("hb:x", r#"{"get":{"keys":"${host:json}","columns":["key"]}}"#),
        ("zzz", r#"{"hash":{"key":"${host}","limit":1,"value":"text"}}"#),
        ("rpc:ban:zzz", r#"{"list":{"key":"x${host}","first":1,"value":"text"}}"#),
    ] {
        let req = request(&[("host", false, &[value]), ("one", false, &[value])]);
        let r = run(text, &req);
        if value == "hb:x" {
            // Not a refusal: the list holds it.
            assert!(r.is_ok());
            continue;
        }
        let (_, reason) = refused(r);
        assert_eq!(reason, REASON, "{text} with {} bytes", value.len());
    }
}

#[test]
fn a_redacted_key_that_a_value_gives_is_refused_by_the_content_queries() {
    let req = request(&[("host", false, &["rpc:token:7"])]);
    for text in [
        r#"{"hash":{"key":"${host}","limit":1,"value":"text"}}"#,
        r#"{"list":{"key":"${host}","first":1,"value":"text"}}"#,
        r#"{"set":{"key":"${host}","limit":1,"value":"text"}}"#,
        r#"{"zset":{"key":"${host}","order":"lowest_first","limit":1,"value":"text"}}"#,
        r#"{"hash":{"key":"${host}","fields":[{"field":"a","type":"text"}]}}"#,
    ] {
        assert_eq!(refused(run(text, &req)), ("host".to_owned(), REASON.to_owned()), "{text}");
    }
    // `get` accepts it: the plan marks the key as redacted.
    let p = run(r#"{"get":{"keys":["${host}"],"columns":["key","value","redacted"],"value":"text"}}"#, &req).unwrap();
    match &p.plan {
        RedisPlan::Get(g) => {
            assert!(g.keys[0].is_redacted());
            assert_eq!(g.columns, [KeyColumn::Key, KeyColumn::Value, KeyColumn::Redacted]);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_literal_key_outside_the_list_is_sql_invalid_at_run_time() {
    let i = invalid(run_plain(r#"{"get":{"keys":["hb:a","outside"],"columns":["key"]}}"#));
    assert_eq!(i.kind, InvalidKind::Reference);
    assert_eq!(i.pointer, "/get/keys/1");
    assert_eq!((i.line, i.column), (Some(1), Some(24)));
    let i = invalid(run_plain(r#"{"hash":{"key":"rpc:token:1","limit":1,"value":"text"}}"#));
    assert_eq!(i.kind, InvalidKind::Reference);
    let i = invalid(run_plain(r#"{"get":{"keys":[""],"columns":["key"]}}"#));
    assert_eq!(i.kind, InvalidKind::Grammar);
    let i = invalid(run_plain(r#"{"scan":{"pattern":"hb:x*","limit":1,"columns":["key"]}}"#));
    assert_eq!(i.kind, InvalidKind::Reference);
    assert_eq!(i.pointer, "/scan/pattern");
}

#[test]
fn a_literal_key_with_the_longest_length() {
    let l = hune_core::redis::KeyLists::new(
        vec![hune_core::redis::pattern::KeyPattern::parse("a*", hune_core::redis::pattern::PatternUse::Keys).unwrap()],
        vec![],
    );
    let ok = format!(r#"{{"get":{{"keys":["{}"],"columns":["key"]}}}}"#, "a".repeat(1_024));
    let p = run_with(&ok, &defs(), &request(&[]), &l).unwrap();
    assert_eq!(keys_of(&p)[0].len(), 1_024);
}

// ---- the places that refuse a value: PR2 ----

#[test]
fn a_placeholder_in_a_name_place_is_sql_invalid_at_run_time() {
    let req = request(&[("host", false, &["stats"]), ("n", false, &["5"])]);
    for (text, ptr) in [
        (r#"{"info":{"section":"${host}"}}"#, "/info/section"),
        (r#"{"slowlog":{"count":"${n}"}}"#, "/slowlog/count"),
        (r#"{"scan":{"pattern":"hb:${host}*","limit":1,"columns":["key"]}}"#, "/scan/pattern"),
        (r#"{"scan":{"pattern":"hb:*","limit":"${n}","columns":["key"]}}"#, "/scan/limit"),
        (r#"{"get":{"keys":["hb:a"],"columns":["${host}"]}}"#, "/get/columns/0"),
        (r#"{"hash":{"key":"hb:h","fields":[{"field":"${host}","type":"text"}]}}"#, "/hash/fields/0/field"),
        (r#"{"zset":{"key":"hb:z","order":"${host}","limit":1,"value":"text"}}"#, "/zset/order"),
    ] {
        let i = invalid(run(text, &req));
        assert_eq!(i.kind, InvalidKind::Placeholder, "{text}");
        assert_eq!(i.pointer, ptr, "{text}");
        assert!(i.line.is_some());
    }
    // A `$__name` is a fault at run time too.
    let i = invalid(run(r#"{"get":{"keys":["hb:$__from"],"columns":["key"]}}"#, &req));
    assert_eq!(i.kind, InvalidKind::Reserved);
    assert_eq!(i.pointer, "/get/keys/0");
}

#[test]
fn a_value_never_changes_a_name_place() {
    // Hostile values in the key place never change the structure: a `",` stays inside the key.
    let value = r#"x","limit":1,"y":""#;
    let l = hune_core::redis::KeyLists::new(
        vec![
            hune_core::redis::pattern::KeyPattern::parse("hb:*", hune_core::redis::pattern::PatternUse::Keys).unwrap(),
        ],
        vec![],
    );
    let v = format!("hb:{value}");
    let req = request(&[("host", false, &[v.as_str()])]);
    let p = run_with(r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#, &defs(), &req, &l).unwrap();
    assert_eq!(keys_of(&p), std::slice::from_ref(&v));
    // T1 reads back to the same structure: one member `get` with the two members `keys` and `columns`.
    let back: serde_json::Value = serde_json::from_str(&p.t1_json).unwrap();
    assert_eq!(back["get"].as_object().unwrap().len(), 2);
    assert_eq!(back["get"]["keys"][0], serde_json::Value::String(v));
}

// ---- the values: list, empty, all_value ----

#[test]
fn a_list_in_a_place_that_takes_one_value_is_refused() {
    // The variable `envs` can hold a list, so the save refuses its use in a key; at run time a list is refused too.
    let defs_one = vec![VariableDef::text("host", hune_core::sql::TextValueType::Text)];
    let req = request(&[("host", false, &["hb:a"])]);
    let p = run_with(r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#, &defs_one, &req, &lists());
    assert!(p.is_ok());
    // A request that gives a list for a variable of the run: the value is refused with the reason.
    let req = request(&[("hosts", false, &["hb:a", "hb:b"])]);
    let (var, reason) = refused(run(r#"{"get":{"keys":["${hosts}"],"columns":["key"]}}"#, &req));
    assert_eq!(var, "hosts");
    assert_eq!(reason, "The variable gives a list, and the place takes one value.");
    let (_, reason) = refused(run(r#"{"get":{"keys":["hb:${hosts}"],"columns":["key"]}}"#, &req));
    assert_eq!(reason, "The variable gives a list, and the place takes one value.");
    let (_, reason) = refused(run(r#"{"hash":{"key":"${hosts:text}","limit":1,"value":"text"}}"#, &req));
    assert_eq!(reason, "The variable gives a list, and the place takes one value.");
}

#[test]
fn the_empty_selection_gives_the_empty_text() {
    let req = request(&[("one", false, &[])]);
    let p = run(r#"{"get":{"keys":["hb:${one}"],"columns":["key"]}}"#, &req).unwrap();
    assert_eq!(keys_of(&p), ["hb:"]);
    // A key that is empty is refused: the lists and the length decide.
    let (_, reason) = refused(run(r#"{"get":{"keys":["${one}"],"columns":["key"]}}"#, &req));
    assert_eq!(reason, REASON);
}

#[test]
fn the_all_value_is_one_value_of_the_author() {
    let defs = vec![VariableDef::query("env", false, true, Some("hb:all"))];
    let mut req = hune_core::sql::RequestValues::new();
    req.insert("env", true, &[]);
    let p = run_with(r#"{"get":{"keys":["${env}"],"columns":["key"]}}"#, &defs, &req, &lists()).unwrap();
    assert_eq!(keys_of(&p), ["hb:all"]);
}

#[test]
fn an_inserted_value_is_never_read_again() {
    // A value that holds `$x`, `${host}` or `$__from` stays text.
    let l = hune_core::redis::KeyLists::new(
        vec![
            hune_core::redis::pattern::KeyPattern::parse("hb:*", hune_core::redis::pattern::PatternUse::Keys).unwrap(),
        ],
        vec![],
    );
    for v in ["hb:$host", "hb:${host}", "hb:$__from", "hb:${one:json}", "hb:[[host]]", "hb:$$", "hb:${"] {
        let req = request(&[("host", false, &[v]), ("one", false, &["unused"])]);
        let p = run_with(r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#, &defs(), &req, &l).unwrap();
        assert_eq!(keys_of(&p), [v], "{v}");
        let p = run_with(r#"{"get":{"keys":["x${host}"],"columns":["key"]}}"#, &defs(), &req, &list_x()).unwrap();
        assert_eq!(keys_of(&p), [format!("x{v}")], "{v}");
    }
}

fn list_x() -> hune_core::redis::KeyLists {
    hune_core::redis::KeyLists::new(
        vec![hune_core::redis::pattern::KeyPattern::parse("x*", hune_core::redis::pattern::PatternUse::Keys).unwrap()],
        vec![],
    )
}

// ---- errors of the text ----

#[test]
fn a_fault_of_the_text_is_sql_invalid_with_a_position() {
    let i = invalid(run_plain("{\n  \"get\": {,}\n}"));
    assert_eq!(i.kind, InvalidKind::Json);
    assert_eq!((i.line, i.column), (Some(2), Some(11)));
    let i = invalid(run_plain(&format!("[{}]", "[".repeat(9))));
    assert_eq!(i.kind, InvalidKind::Limit);
    let i = invalid(run_plain(r#"{"get":{"keys":["hb:a"],"columns":["key"],"limit":5}}"#));
    assert_eq!(i.kind, InvalidKind::Grammar);
    assert_eq!(i.pointer, "/get/limit");
    let i = invalid(run_plain(r#"{"flush":{}}"#));
    assert_eq!(i.kind, InvalidKind::Grammar);
    let i = invalid(run_plain("{}"));
    assert_eq!(i.kind, InvalidKind::Top);
}

#[test]
fn the_errors_have_the_api_codes() {
    assert_eq!(run_plain("{").unwrap_err().api_code(), "sql_invalid");
    assert_eq!(
        run_plain(r#"{"get":{"keys":["${nosuch2}"],"columns":["key"]}}"#).unwrap_err().api_code(),
        "sql_invalid"
    );
    let req = request(&[("host", false, &["zzz"])]);
    assert_eq!(
        run(r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#, &req).unwrap_err().api_code(),
        "variable_value_refused"
    );
    assert_eq!(
        run(r#"{"get":{"keys":["${host}"],"columns":["key"]}}"#, &request(&[])).unwrap_err().api_code(),
        "bad_request"
    );
}

#[test]
fn the_inspect_text_is_the_compact_json_of_t1() {
    let p = run_plain(
        "{\n \"scan\": {\n  \"pattern\": \"hb:*\", \"type\": \"hash\",\n  \"limit\": 10, \"columns\": [\"key\", \"redacted\"]\n }\n}",
    )
    .unwrap();
    assert_eq!(p.t1_json, r#"{"scan":{"pattern":"hb:*","type":"hash","limit":10,"columns":["key","redacted"]}}"#);
    // The text reads back to a tree that the grammar accepts, and the same inputs give the same bytes.
    let again = run_plain(&p.t1_json).unwrap();
    assert_eq!(again.t1_json, p.t1_json);
    assert_eq!(again.plan, p.plan);
}
