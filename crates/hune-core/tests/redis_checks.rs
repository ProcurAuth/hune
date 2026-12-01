// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks at save for the kind `redis` (7.89, items RQ1 to RQ8 and the warnings 1 and 2) and the grammar
//! vectors of 7.82 to 7.86: each row of each table, and each item.

mod redis_common;

use hune_core::error::ErrorCode;
use hune_core::mongo::WarnKind;
use hune_core::redis::pattern::{KeyPattern, PatternUse};
use hune_core::redis::plan::{
    CountPlan, GetPlan, HashField, HashFieldType, HashPlan, InfoField, InfoFieldType, InfoPlan, InfoSection, KeyColumn,
    KeyType, ListPlan, ListRange, RedisPlan, ScanPlan, SetPlan, ValueMode, ZOrder, ZSetPlan,
};
use hune_core::redis::{KeyLists, SaveContext, save_checks, save_checks_into};
use hune_core::report::SaveReport;
use hune_core::sql::{SqlUse, VariableDef};
use redis_common::*;

const PANEL: &str = "/sections/0/panels/2/data/query/sql";

/// The faults of a save as (code, message).
fn faults(text: &str) -> Vec<(ErrorCode, String)> {
    save(text).faults.into_iter().map(|f| (f.code, f.message)).collect()
}

/// One fault is expected: its code and a part of its message (the JSON pointer).
fn one(text: &str, code: ErrorCode, part: &str) {
    let f = faults(text);
    assert_eq!(f.len(), 1, "{text}: {f:?}");
    assert_eq!(f[0].0, code, "{text}: {f:?}");
    assert!(f[0].1.contains(part), "{text}: {:?} does not hold {part}", f[0].1);
}

fn ok(text: &str) {
    let f = faults(text);
    assert!(f.is_empty(), "{text}: {f:?}");
}

// ---- the position of a fault ----

#[test]
fn the_pointer_and_the_position_name_the_sql_line() {
    let lines =
        ["{", "  \"get\": {", "    \"keys\": [\"hb:a\", \"outside:1\"],", "    \"columns\": [\"key\"]", "  }", "}"];
    let l = lists();
    let r = save_checks(&lines, &SaveContext { variables: &[], lists: &l, usage: SqlUse::Panel });
    assert_eq!(r.faults.len(), 1);
    let f = &r.faults[0];
    assert_eq!(f.line_index, 2);
    assert_eq!(f.column, 22);
    assert_eq!(f.code, ErrorCode::BadReference);
    let item = f.to_validation_error(PANEL);
    assert_eq!(item.pointer, format!("{PANEL}/2"));
    assert!(item.message.starts_with("column 22: /get/keys/1: the key"), "{}", item.message);
    assert_eq!((item.line, item.column), (None, None));
    // A fault of the profile gives the line of the fault, and it is the only fault.
    let bad = ["{", "  \"get\": {", "    \"keys\": [\"hb:a\"],,", "  }", "}"];
    let r = save_checks(&bad, &SaveContext { variables: &[], lists: &l, usage: SqlUse::Panel });
    assert_eq!(r.faults.len(), 1);
    assert_eq!(r.faults[0].line_index, 2);
    assert_eq!(r.faults[0].code, ErrorCode::BadFormat);
    // The faults come in the order of their position in the text, not in the order of the walk.
    let many = ["{\"scan\":{", "\"zzz\":1,", "\"pattern\":\"x:*\",", "\"limit\":0,", "\"columns\":[\"key\"]}}"];
    let r = save_checks(&many, &SaveContext { variables: &[], lists: &l, usage: SqlUse::Panel });
    assert_eq!(r.faults.iter().map(|f| f.line_index).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(
        r.faults.iter().map(|f| f.code).collect::<Vec<_>>(),
        [ErrorCode::NotPermitted, ErrorCode::BadReference, ErrorCode::BadFormat]
    );
}

#[test]
fn the_report_is_bounded() {
    // 64 fields with 3 faults each, and 10 unknown members: more than 199 faults.
    let fields = vec![r#"{"field":"a b","type":"x","z":1}"#; 64].join(",");
    let extra: String = (0..10).map(|i| format!(r#","x{i}":1"#)).collect();
    let text = format!(r#"{{"info":{{"section":"stats","fields":[{fields}]{extra}}}}}"#);
    let (defs, l) = (defs(), lists());
    let ctx = SaveContext { variables: &defs, lists: &l, usage: SqlUse::Panel };
    let r = save_checks(std::slice::from_ref(&text), &ctx);
    assert_eq!(r.faults.len(), 199);
    assert!(r.more_faults);
    let mut report = SaveReport::new();
    save_checks_into(&[text], &ctx, PANEL, &mut report);
    assert!(report.errors_stopped());
    assert_eq!(report.errors().len(), 200);
    assert_eq!(report.errors()[199].code, ErrorCode::TooManyErrors);
    assert!(report.warnings().is_empty());
    // 320 warnings: the list stops with its last item.
    let items: Vec<String> = (0..64).map(|i| format!("\"hb:{i}${{a1}}${{a2}}${{a3}}${{a4}}${{a5}}\"")).collect();
    let text = format!(r#"{{"get":{{"keys":[{}],"columns":["key"]}}}}"#, items.join(","));
    let mut report = SaveReport::new();
    save_checks_into(&[text], &ctx, PANEL, &mut report);
    assert!(report.warnings_stopped());
    assert_eq!(report.warnings().len(), 200);
    assert!(report.warnings()[199].is_list_stop());
    assert!(report.errors().is_empty());
    // A report that has no room takes no more.
    let mut report = SaveReport::new();
    let text = r#"{"get":{"keys":["nope"],"columns":["key"]}}"#;
    for _ in 0..205 {
        save_checks_into(&[text], &ctx, PANEL, &mut report);
    }
    assert_eq!(report.errors().len(), 200);
}

// ---- RQ1: the profile and the limits of 7.81 ----

#[test]
fn rq1_a_fault_of_the_profile_stops_the_text() {
    // Only the fault of the profile: the grammar does not run on a text that does not parse.
    for text in [
        r#"{"get":{"keys":["outside"],"columns":["key"],}}"#,
        r#"{"$x":{}}"#,
        r#"{"get":{"keys":["a"],"keys":["b"]}}"#,
        "",
        "[]]",
    ] {
        let r = save(text);
        assert_eq!(r.faults.len(), 1, "{text}");
        assert_eq!(r.faults[0].code, ErrorCode::BadFormat, "{text}");
    }
    // The limits of 7.81: depth 8, 1,000 values and 1,024 bytes of a string.
    assert_eq!(save(&"[".repeat(9)).faults[0].code, ErrorCode::TooDeep);
    assert_eq!(save(&format!("[{}]", vec!["0"; 1_001].join(","))).faults[0].code, ErrorCode::TooLarge);
    let long = format!(r#"{{"get":{{"keys":["{}"],"columns":["key"]}}}}"#, "a".repeat(1_025));
    assert_eq!(save(&long).faults[0].code, ErrorCode::TooLarge);
}

#[test]
fn rq1_the_arrays_have_at_most_64_items() {
    let keys: Vec<String> = (0..65).map(|i| format!("\"hb:{i}\"")).collect();
    one(&format!(r#"{{"get":{{"keys":[{}],"columns":["key"]}}}}"#, keys.join(",")), ErrorCode::TooLarge, "/get/keys");
    ok(&format!(r#"{{"get":{{"keys":[{}],"columns":["key"]}}}}"#, keys[..64].join(",")));
    let fields: Vec<String> = (0..65).map(|i| format!(r#"{{"field":"f{i}","type":"text"}}"#)).collect();
    one(
        &format!(r#"{{"hash":{{"key":"hb:h","fields":[{}]}}}}"#, fields.join(",")),
        ErrorCode::TooLarge,
        "/hash/fields",
    );
    ok(&format!(r#"{{"hash":{{"key":"hb:h","fields":[{}]}}}}"#, fields[..64].join(",")));
    let fields: Vec<String> = (0..65).map(|i| format!(r#"{{"field":"f{i}","type":"number"}}"#)).collect();
    one(
        &format!(r#"{{"info":{{"section":"stats","fields":[{}]}}}}"#, fields.join(",")),
        ErrorCode::TooLarge,
        "/info/fields",
    );
}

// ---- RQ2: the top object and the necessary members ----

#[test]
fn rq2_the_top_object_has_one_member() {
    for text in ["[]", "1", r#""info""#, "{}", r#"{"info":{"section":"stats"},"dbsize":{}}"#, "null"] {
        one(text, ErrorCode::BadFormat, "");
        assert_eq!(save(text).faults[0].line_index, 0);
    }
}

#[test]
fn rq2_each_necessary_member() {
    let cases: &[(&str, &str)] = &[
        (r#"{"info":{}}"#, "section"),
        (r#"{"slowlog":{}}"#, "count"),
        (r#"{"get":{"columns":["key"]}}"#, "keys"),
        (r#"{"get":{"keys":["hb:a"]}}"#, "columns"),
        (r#"{"get":{"keys":["hb:a"],"columns":["value"]}}"#, "value"),
        (r#"{"scan":{"limit":1,"columns":["key"]}}"#, "pattern"),
        (r#"{"scan":{"pattern":"hb:*","columns":["key"]}}"#, "limit"),
        (r#"{"scan":{"pattern":"hb:*","limit":1}}"#, "columns"),
        (r#"{"scan":{"pattern":"hb:*","limit":1,"columns":["value"]}}"#, "value"),
        (r#"{"count":{}}"#, "pattern"),
        (r#"{"hash":{}}"#, "key"),
        (r#"{"hash":{"key":"hb:h","value":"text"}}"#, "limit"),
        (r#"{"hash":{"key":"hb:h","limit":1}}"#, "value"),
        (r#"{"list":{"first":1,"value":"text"}}"#, "key"),
        (r#"{"list":{"key":"hb:l","first":1}}"#, "value"),
        (r#"{"list":{"key":"hb:l","value":"text"}}"#, "first and last"),
        (r#"{"set":{"limit":1,"value":"text"}}"#, "key"),
        (r#"{"set":{"key":"hb:s","value":"text"}}"#, "limit"),
        (r#"{"set":{"key":"hb:s","limit":1}}"#, "value"),
        (r#"{"zset":{"order":"lowest_first","limit":1,"value":"text"}}"#, "key"),
        (r#"{"zset":{"key":"hb:z","limit":1,"value":"text"}}"#, "order"),
        (r#"{"zset":{"key":"hb:z","order":"lowest_first","value":"text"}}"#, "limit"),
        (r#"{"zset":{"key":"hb:z","order":"lowest_first","limit":1}}"#, "value"),
        (r#"{"info":{"section":"stats","fields":[{"field":"a"}]}}"#, "type"),
        (r#"{"info":{"section":"stats","fields":[{"type":"text"}]}}"#, "field"),
        (r#"{"hash":{"key":"hb:h","fields":[{"field":"a"}]}}"#, "type"),
        (r#"{"hash":{"key":"hb:h","fields":[{"type":"text"}]}}"#, "field"),
    ];
    for (text, member) in cases {
        let f = faults(text);
        assert!(!f.is_empty(), "{text}");
        assert!(f.iter().all(|(c, _)| *c == ErrorCode::BadFormat), "{text}: {f:?}");
        assert!(f.iter().any(|(_, m)| m.contains(member) && m.contains("necessary")), "{text}: {f:?}");
    }
}

// ---- RQ3: the unknown names ----

#[test]
fn rq3_an_unknown_query_type_or_member() {
    one(r#"{"keys":{}}"#, ErrorCode::NotPermitted, "/keys: the member keys is not permitted here");
    one(r#"{"flushall":{}}"#, ErrorCode::NotPermitted, "/flushall");
    one(r#"{"INFO":{"section":"stats"}}"#, ErrorCode::NotPermitted, "/INFO");
    one(r#"{"dbsize":{"x":1}}"#, ErrorCode::NotPermitted, "/dbsize/x");
    one(r#"{"info":{"section":"stats","where":1}}"#, ErrorCode::NotPermitted, "/info/where");
    one(r#"{"slowlog":{"count":1,"all":true}}"#, ErrorCode::NotPermitted, "/slowlog/all");
    one(r#"{"get":{"keys":["hb:a"],"columns":["key"],"limit":1}}"#, ErrorCode::NotPermitted, "/get/limit");
    one(r#"{"scan":{"pattern":"hb:*","limit":1,"columns":["key"],"count":5}}"#, ErrorCode::NotPermitted, "/scan/count");
    one(r#"{"count":{"pattern":"hb:*","limit":5}}"#, ErrorCode::NotPermitted, "/count/limit");
    one(r#"{"hash":{"key":"hb:h","limit":1,"value":"text","cursor":0}}"#, ErrorCode::NotPermitted, "/hash/cursor");
    one(r#"{"list":{"key":"hb:l","first":1,"value":"text","rev":true}}"#, ErrorCode::NotPermitted, "/list/rev");
    one(r#"{"set":{"key":"hb:s","limit":1,"value":"text","match":"a"}}"#, ErrorCode::NotPermitted, "/set/match");
    one(
        r#"{"zset":{"key":"hb:z","order":"lowest_first","limit":1,"value":"text","withscores":true}}"#,
        ErrorCode::NotPermitted,
        "/zset/withscores",
    );
    one(
        r#"{"info":{"section":"stats","fields":[{"field":"a","type":"text","as":"b"}]}}"#,
        ErrorCode::NotPermitted,
        "/info/fields/0/as",
    );
    one(
        r#"{"hash":{"key":"hb:h","fields":[{"field":"a","type":"text","as":"b"}]}}"#,
        ErrorCode::NotPermitted,
        "/hash/fields/0/as",
    );
}

// ---- RQ4: the rows of 7.84 to 7.86 ----

#[test]
fn rq4_info() {
    for s in [
        "server",
        "clients",
        "memory",
        "persistence",
        "stats",
        "replication",
        "cpu",
        "commandstats",
        "errorstats",
        "keyspace",
    ] {
        ok(&format!(r#"{{"info":{{"section":"{s}"}}}}"#));
    }
    for s in ["all", "everything", "default", "Server", "", "modules", "latencystats", "server memory"] {
        one(&format!(r#"{{"info":{{"section":"{s}"}}}}"#), ErrorCode::BadFormat, "/info/section");
    }
    one(r#"{"info":{"section":1}}"#, ErrorCode::BadFormat, "section must be a text");
    one(r#"{"info":{"section":"stats","fields":[]}}"#, ErrorCode::BadFormat, "1 to 64");
    one(r#"{"info":{"section":"stats","fields":{}}}"#, ErrorCode::BadFormat, "array");
    one(r#"{"info":{"section":"stats","fields":["a"]}}"#, ErrorCode::BadFormat, "/info/fields/0");
    one(
        r#"{"info":{"section":"stats","fields":[{"field":"a","type":"number"},{"field":"a","type":"text"}]}}"#,
        ErrorCode::BadFormat,
        "/info/fields/1/field",
    );
    for name in ["a b", "", "é", "a/b", "a,b", "a:b", "a=b", &"x".repeat(129)] {
        one(
            &format!(r#"{{"info":{{"section":"stats","fields":[{{"field":"{name}","type":"number"}}]}}}}"#),
            ErrorCode::BadFormat,
            "/info/fields/0/field",
        );
    }
    for name in ["db0.keys", "cmdstat_client|id", "a-b_C.1", &"x".repeat(128)] {
        ok(&format!(r#"{{"info":{{"section":"stats","fields":[{{"field":"{name}","type":"number"}}]}}}}"#));
    }
    for t in ["number", "text", "time_s"] {
        ok(&format!(r#"{{"info":{{"section":"stats","fields":[{{"field":"a","type":"{t}"}}]}}}}"#));
    }
    for t in ["time_ms", "bool", "base64", "Number", "int"] {
        one(
            &format!(r#"{{"info":{{"section":"stats","fields":[{{"field":"a","type":"{t}"}}]}}}}"#),
            ErrorCode::BadFormat,
            "/info/fields/0/type",
        );
    }
}

#[test]
fn rq4_dbsize_and_slowlog() {
    ok(r#"{"dbsize":{}}"#);
    one(r#"{"dbsize":[]}"#, ErrorCode::BadFormat, "must be an object");
    one(r#"{"dbsize":null}"#, ErrorCode::BadFormat, "must be an object");
    for n in ["1", "64", "128"] {
        ok(&format!(r#"{{"slowlog":{{"count":{n}}}}}"#));
    }
    for n in ["0", "129", "-1", "1.5", "\"5\"", "null", "true", "1.0"] {
        one(&format!(r#"{{"slowlog":{{"count":{n}}}}}"#), ErrorCode::BadFormat, "/slowlog/count");
    }
}

#[test]
fn rq4_get_and_scan() {
    ok(r#"{"get":{"keys":["hb:a"],"columns":["key","type","ttl_ms","redacted"]}}"#);
    ok(r#"{"get":{"keys":["hb:a","hb:b"],"columns":["value","key"],"value":"base64"}}"#);
    one(r#"{"get":{"keys":[],"columns":["key"]}}"#, ErrorCode::BadFormat, "1 to 64");
    one(r#"{"get":{"keys":["hb:a","hb:a"],"columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys/1");
    one(r#"{"get":{"keys":["hb:a",1],"columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys/1");
    one(r#"{"get":{"keys":"hb:a","columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys");
    one(r#"{"get":{"keys":[""],"columns":["key"]}}"#, ErrorCode::BadFormat, "1 to 1024");
    one(r#"{"get":{"keys":["hb:a"],"columns":[]}}"#, ErrorCode::BadFormat, "1 to 5");
    one(r#"{"get":{"keys":["hb:a"],"columns":["key","key"]}}"#, ErrorCode::BadFormat, "/get/columns/1");
    one(
        r#"{"get":{"keys":["hb:a"],"columns":["key","type","ttl_ms","value","redacted","key"],"value":"text"}}"#,
        ErrorCode::BadFormat,
        "1 to 5",
    );
    one(r#"{"get":{"keys":["hb:a"],"columns":["size"]}}"#, ErrorCode::BadFormat, "/get/columns/0");
    one(r#"{"get":{"keys":["hb:a"],"columns":"key"}}"#, ErrorCode::BadFormat, "/get/columns");
    // `value` only with the column `value`.
    one(r#"{"get":{"keys":["hb:a"],"columns":["key"],"value":"text"}}"#, ErrorCode::BadFormat, "/get/value");
    one(r#"{"get":{"keys":["hb:a"],"columns":["value"],"value":"json"}}"#, ErrorCode::BadFormat, "/get/value");
    one(r#"{"get":{"keys":["hb:a"],"columns":["value"],"value":1}}"#, ErrorCode::BadFormat, "/get/value");
    // The rows of `scan`.
    ok(r#"{"scan":{"pattern":"hb:*","limit":1000000000,"columns":["key"]}}"#);
    for t in ["string", "list", "set", "zset", "hash", "stream"] {
        ok(&format!(r#"{{"scan":{{"pattern":"hb:*","type":"{t}","limit":1,"columns":["key"]}}}}"#));
    }
    for t in ["module", "none", "String", ""] {
        one(
            &format!(r#"{{"scan":{{"pattern":"hb:*","type":"{t}","limit":1,"columns":["key"]}}}}"#),
            ErrorCode::BadFormat,
            "/scan/type",
        );
    }
    for n in ["0", "1000000001", "-5", "1.5", "\"7\"", "null"] {
        one(
            &format!(r#"{{"scan":{{"pattern":"hb:*","limit":{n},"columns":["key"]}}}}"#),
            ErrorCode::BadFormat,
            "/scan/limit",
        );
    }
    one(
        r#"{"scan":{"pattern":"hb:*","limit":1,"columns":["key"],"value":"text"}}"#,
        ErrorCode::BadFormat,
        "/scan/value",
    );
    one(r#"{"count":{"pattern":"hb:*","type":"x"}}"#, ErrorCode::BadFormat, "/count/type");
    ok(r#"{"count":{"pattern":"hb:*"}}"#);
    ok(r#"{"count":{"pattern":"hb:*","type":"hash"}}"#);
    one(r#"{"count":{"pattern":5}}"#, ErrorCode::BadFormat, "pattern must be a text");
}

#[test]
fn rq4_hash_list_set_zset() {
    // hash
    ok(r#"{"hash":{"key":"hb:h","limit":5,"value":"text"}}"#);
    ok(r#"{"hash":{"key":"hb:h","fields":[{"field":"a b","type":"time_ms"}]}}"#);
    one(
        r#"{"hash":{"key":"hb:h","fields":[{"field":"a","type":"number"}],"limit":1}}"#,
        ErrorCode::BadFormat,
        "/hash/limit",
    );
    one(
        r#"{"hash":{"key":"hb:h","fields":[{"field":"a","type":"number"}],"value":"text"}}"#,
        ErrorCode::BadFormat,
        "/hash/value",
    );
    one(r#"{"hash":{"key":"hb:h","fields":[]}}"#, ErrorCode::BadFormat, "1 to 64");
    one(
        r#"{"hash":{"key":"hb:h","fields":[{"field":"a","type":"text"},{"field":"a","type":"number"}]}}"#,
        ErrorCode::BadFormat,
        "/hash/fields/1/field",
    );
    for t in ["text", "base64", "number", "time_ms", "time_s"] {
        ok(&format!(r#"{{"hash":{{"key":"hb:h","fields":[{{"field":"a","type":"{t}"}}]}}}}"#));
    }
    for t in ["json", "bool", "Text"] {
        one(
            &format!(r#"{{"hash":{{"key":"hb:h","fields":[{{"field":"a","type":"{t}"}}]}}}}"#),
            ErrorCode::BadFormat,
            "/hash/fields/0/type",
        );
    }
    for name in ["", &"x".repeat(257), "a\\u0001b", "a\\u007fb", "a\\nb"] {
        one(
            &format!(r#"{{"hash":{{"key":"hb:h","fields":[{{"field":"{name}","type":"text"}}]}}}}"#),
            ErrorCode::BadFormat,
            "/hash/fields/0/field",
        );
    }
    ok(&format!(r#"{{"hash":{{"key":"hb:h","fields":[{{"field":"{}","type":"text"}}]}}}}"#, "é".repeat(128)));
    one(
        &format!(r#"{{"hash":{{"key":"hb:h","fields":[{{"field":"{}","type":"text"}}]}}}}"#, "é".repeat(129)),
        ErrorCode::BadFormat,
        "/hash/fields/0/field",
    );
    one(r#"{"hash":{"key":"hb:h","limit":0,"value":"text"}}"#, ErrorCode::BadFormat, "/hash/limit");
    one(r#"{"hash":{"key":"hb:h","limit":1,"value":"hex"}}"#, ErrorCode::BadFormat, "/hash/value");
    // list
    ok(r#"{"list":{"key":"hb:l","first":3,"value":"text"}}"#);
    ok(r#"{"list":{"key":"hb:l","last":1000000000,"value":"base64"}}"#);
    one(r#"{"list":{"key":"hb:l","first":1,"last":1,"value":"text"}}"#, ErrorCode::BadFormat, "/list/last");
    one(r#"{"list":{"key":"hb:l","first":0,"value":"text"}}"#, ErrorCode::BadFormat, "/list/first");
    one(r#"{"list":{"key":"hb:l","last":-1,"value":"text"}}"#, ErrorCode::BadFormat, "/list/last");
    one(r#"{"list":{"key":"hb:l","last":1000000001,"value":"text"}}"#, ErrorCode::BadFormat, "/list/last");
    // set
    ok(r#"{"set":{"key":"hb:s","limit":5,"value":"base64"}}"#);
    one(r#"{"set":{"key":"hb:s","limit":0,"value":"text"}}"#, ErrorCode::BadFormat, "/set/limit");
    // zset
    ok(r#"{"zset":{"key":"hb:z","order":"highest_first","limit":10,"value":"text"}}"#);
    ok(r#"{"zset":{"key":"hb:z","order":"lowest_first","limit":10,"value":"base64"}}"#);
    for o in ["asc", "highest", "LOWEST_FIRST", ""] {
        one(
            &format!(r#"{{"zset":{{"key":"hb:z","order":"{o}","limit":10,"value":"text"}}}}"#),
            ErrorCode::BadFormat,
            "/zset/order",
        );
    }
    one(r#"{"zset":{"key":"hb:z","order":1,"limit":10,"value":"text"}}"#, ErrorCode::BadFormat, "/zset/order");
    // Each query value is an object.
    for t in ["info", "slowlog", "get", "scan", "count", "hash", "list", "set", "zset"] {
        one(&format!(r#"{{"{t}":[]}}"#), ErrorCode::BadFormat, "must be an object");
        one(&format!(r#"{{"{t}":"x"}}"#), ErrorCode::BadFormat, "must be an object");
    }
}

// ---- RQ5, RQ6 and RQ7: the placeholders ----

#[test]
fn rq5_a_text_with_dollar_dollar_underscore_is_a_fault() {
    for s in ["$__from", "$__", "${__to}", "x$__y", "hb:$__interval_ms", "${__from:text}", "hb:${__x}"] {
        one(&format!(r#"{{"get":{{"keys":["{s}"],"columns":["key"]}}}}"#), ErrorCode::BadFormat, "/get/keys/0");
        assert!(
            save(&format!(r#"{{"get":{{"keys":["{s}"],"columns":["key"]}}}}"#)).faults[0].message.contains("no macro")
        );
    }
    // Also in a name place, in a value of an enumeration and in a number place.
    one(r#"{"info":{"section":"$__x"}}"#, ErrorCode::BadFormat, "/info/section");
    one(r#"{"slowlog":{"count":"$__x"}}"#, ErrorCode::BadFormat, "/slowlog/count");
    one(r#"{"scan":{"pattern":"hb:$__x*","limit":1,"columns":["key"]}}"#, ErrorCode::BadFormat, "/scan/pattern");
    one(
        r#"{"hash":{"key":"hb:h","fields":[{"field":"f$__x","type":"text"}]}}"#,
        ErrorCode::BadFormat,
        "/hash/fields/0/field",
    );
    // A `$` that is not a placeholder is text.
    ok(r#"{"get":{"keys":["hb:a$b","hb:$","hb:$1","hb:${"],"columns":["key"]}}"#);
}

#[test]
fn rq6_a_placeholder_in_a_name_place() {
    let places: &[(&str, &str)] = &[
        (r#"{"info":{"section":"$host"}}"#, "/info/section"),
        (r#"{"info":{"section":"stats","fields":"${hosts:json}"}}"#, "/info/fields"),
        (r#"{"info":{"section":"stats","fields":[{"field":"${host}","type":"number"}]}}"#, "/info/fields/0/field"),
        (r#"{"info":{"section":"stats","fields":[{"field":"a","type":"$host"}]}}"#, "/info/fields/0/type"),
        (r#"{"slowlog":{"count":"${n}"}}"#, "/slowlog/count"),
        (r#"{"slowlog":{"count":"${n:number}"}}"#, "/slowlog/count"),
        (r#"{"get":{"keys":["hb:a"],"columns":["${host}"]}}"#, "/get/columns/0"),
        (r#"{"get":{"keys":["hb:a"],"columns":"${hosts:json}"}}"#, "/get/columns"),
        (r#"{"get":{"keys":["hb:a"],"columns":["value"],"value":"${host}"}}"#, "/get/value"),
        (r#"{"scan":{"pattern":"hb:${host}*","limit":1,"columns":["key"]}}"#, "/scan/pattern"),
        (r#"{"scan":{"pattern":"${host}","limit":1,"columns":["key"]}}"#, "/scan/pattern"),
        (r#"{"scan":{"pattern":"hb:*","type":"${host}","limit":1,"columns":["key"]}}"#, "/scan/type"),
        (r#"{"scan":{"pattern":"hb:*","limit":"${n}","columns":["key"]}}"#, "/scan/limit"),
        (r#"{"count":{"pattern":"${host}"}}"#, "/count/pattern"),
        (r#"{"hash":{"key":"hb:h","limit":"${n}","value":"text"}}"#, "/hash/limit"),
        (r#"{"hash":{"key":"hb:h","fields":[{"field":"a${host}","type":"text"}]}}"#, "/hash/fields/0/field"),
        (r#"{"hash":{"key":"hb:h","fields":[{"field":"a","type":"${host}"}]}}"#, "/hash/fields/0/type"),
        (r#"{"list":{"key":"hb:l","first":"${n}","value":"text"}}"#, "/list/first"),
        (r#"{"list":{"key":"hb:l","last":"${n}","value":"text"}}"#, "/list/last"),
        (r#"{"list":{"key":"hb:l","first":1,"value":"${host}"}}"#, "/list/value"),
        (r#"{"set":{"key":"hb:s","limit":1,"value":"${host}"}}"#, "/set/value"),
        (r#"{"zset":{"key":"hb:z","order":"${host}","limit":1,"value":"text"}}"#, "/zset/order"),
        (r#"{"zset":{"key":"hb:z","order":"lowest_first","limit":"${n}","value":"text"}}"#, "/zset/limit"),
    ];
    for (text, ptr) in places {
        one(text, ErrorCode::NotPermitted, ptr);
    }
    // The placeholder is a placeholder only when its name is a variable of the document.
    ok(r#"{"info":{"section":"stats","fields":[{"field":"a","type":"number"}]}}"#);
    // A placeholder in a member name, and a placeholder in an unknown query type.
    one(r#"{"get":{"keys":["hb:a"],"columns":["key"],"${host}":1}}"#, ErrorCode::BadFormat, "starts with $");
    one(r#"{"get":{"keys":["hb:a"],"columns":["key"],"a${host}":1}}"#, ErrorCode::NotPermitted, "member name");
    one(r#"{"${host}":{}}"#, ErrorCode::BadFormat, "starts with $");
    one(r#"{"a${host}":{}}"#, ErrorCode::NotPermitted, "member name");
    one(
        r#"{"info":{"section":"stats","fields":[{"field":"a","type":"text","x${host}":1}]}}"#,
        ErrorCode::NotPermitted,
        "member name",
    );
    // A member name with `$` that is no placeholder is an unknown member.
    one(r#"{"get":{"keys":["hb:a"],"columns":["key"],"a$b":1}}"#, ErrorCode::NotPermitted, "not permitted here");
    // A member name that starts with `$` is a fault of the profile (RQ1).
    one(r#"{"get":{"$keys":[]}}"#, ErrorCode::BadFormat, "");
}

#[test]
fn rq6_an_embedded_placeholder_in_the_member_keys() {
    one(r#"{"get":{"keys":"x${host}","columns":["key"]}}"#, ErrorCode::NotPermitted, "/get/keys");
}

#[test]
fn rq7_the_formats_of_the_key_places() {
    // A key item takes no format, or `text`.
    ok(r#"{"get":{"keys":["${host}","${host:text}","hb:${host}","hb:${one:text}x"],"columns":["key"]}}"#);
    ok(r#"{"hash":{"key":"${host}","limit":1,"value":"text"}}"#);
    ok(r#"{"list":{"key":"hb:${host:text}","first":1,"value":"text"}}"#);
    ok(r#"{"set":{"key":"${one}","limit":1,"value":"text"}}"#);
    ok(r#"{"zset":{"key":"x${one}","order":"lowest_first","limit":1,"value":"text"}}"#);
    // The member `keys` takes the format json.
    ok(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#);
    ok(r#"{"get":{"keys":"${host:json}","columns":["key"]}}"#);
    for f in
        ["raw", "csv", "number", "bool", "json_number", "singlequote", "sqlstring", "pipe", "regex", "nosuch", "date"]
    {
        one(
            &format!(r#"{{"get":{{"keys":["${{host:{f}}}"],"columns":["key"]}}}}"#),
            ErrorCode::BadFormat,
            "/get/keys/0",
        );
        one(
            &format!(r#"{{"get":{{"keys":["a${{host:{f}}}"],"columns":["key"]}}}}"#),
            ErrorCode::BadFormat,
            "/get/keys/0",
        );
        one(
            &format!(r#"{{"hash":{{"key":"${{host:{f}}}","limit":1,"value":"text"}}}}"#),
            ErrorCode::BadFormat,
            "/hash/key",
        );
        one(&format!(r#"{{"get":{{"keys":"${{hosts:{f}}}","columns":["key"]}}}}"#), ErrorCode::BadFormat, "/get/keys");
    }
    // The format json in an item, and no format in the member `keys`.
    one(r#"{"get":{"keys":["${host:json}"],"columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys/0");
    one(r#"{"hash":{"key":"${host:json}","limit":1,"value":"text"}}"#, ErrorCode::BadFormat, "/hash/key");
    one(r#"{"get":{"keys":"${host}","columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys");
    one(r#"{"get":{"keys":"${host:text}","columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys");
    // A variable that can hold a list: a whole-leaf placeholder with no format, and an embedded one.
    one(r#"{"get":{"keys":["${hosts}"],"columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys/0");
    one(r#"{"get":{"keys":["${envs:text}"],"columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys/0");
    one(r#"{"get":{"keys":["hb:${hosts}"],"columns":["key"]}}"#, ErrorCode::BadFormat, "/get/keys/0");
    one(r#"{"hash":{"key":"${hosts}","limit":1,"value":"text"}}"#, ErrorCode::BadFormat, "/hash/key");
    ok(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#);
    ok(r#"{"get":{"keys":"${envs:json}","columns":["key"]}}"#);
}

// ---- RQ8: the lists of the source ----

#[test]
fn rq8_a_literal_key_outside_the_list_keys() {
    ok(r#"{"get":{"keys":["rpc:ban:x","hb:","board:daily","cfg:main"],"columns":["key"]}}"#);
    for k in ["board:daily:2", "board:dail", "RPC:ban:x", "rpc:ban", "other", "hb", "cfg:mai"] {
        one(&format!(r#"{{"get":{{"keys":["{k}"],"columns":["key"]}}}}"#), ErrorCode::BadReference, "/get/keys/0");
    }
    // The key of a content query.
    one(r#"{"hash":{"key":"zzz","limit":1,"value":"text"}}"#, ErrorCode::BadReference, "/hash/key");
    one(r#"{"list":{"key":"zzz","first":1,"value":"text"}}"#, ErrorCode::BadReference, "/list/key");
    one(r#"{"set":{"key":"zzz","limit":1,"value":"text"}}"#, ErrorCode::BadReference, "/set/key");
    one(
        r#"{"zset":{"key":"zzz","order":"lowest_first","limit":1,"value":"text"}}"#,
        ErrorCode::BadReference,
        "/zset/key",
    );
    // A key with a placeholder is checked at run time only.
    ok(r#"{"get":{"keys":["zzz:${host}"],"columns":["key"]}}"#);
    ok(r#"{"get":{"keys":"${hosts:json}","columns":["key"]}}"#);
}

#[test]
fn rq8_the_pattern_is_an_item_of_keys_that_ends_with_a_star() {
    ok(r#"{"scan":{"pattern":"rpc:ban:*","limit":1,"columns":["key"]}}"#);
    ok(r#"{"count":{"pattern":"hb:*"}}"#);
    for p in ["rpc:ban:x*", "rpc:*", "hb:", "board:daily", "*", "hb:*x", "other:*", "RPC:BAN:*", "hb:* "] {
        one(
            &format!(r#"{{"scan":{{"pattern":"{p}","limit":1,"columns":["key"]}}}}"#),
            ErrorCode::BadReference,
            "/scan/pattern",
        );
        one(&format!(r#"{{"count":{{"pattern":"{p}"}}}}"#), ErrorCode::BadReference, "/count/pattern");
    }
}

#[test]
fn rq8_a_redacted_key_is_refused_by_the_content_queries_only() {
    for k in ["rpc:token:1", "cfg:secret", "rpc:token:"] {
        one(&format!(r#"{{"hash":{{"key":"{k}","limit":1,"value":"text"}}}}"#), ErrorCode::BadReference, "/hash/key");
        one(&format!(r#"{{"list":{{"key":"{k}","first":1,"value":"text"}}}}"#), ErrorCode::BadReference, "/list/key");
        one(&format!(r#"{{"set":{{"key":"{k}","limit":1,"value":"text"}}}}"#), ErrorCode::BadReference, "/set/key");
        one(
            &format!(r#"{{"zset":{{"key":"{k}","order":"lowest_first","limit":1,"value":"text"}}}}"#),
            ErrorCode::BadReference,
            "/zset/key",
        );
        ok(&format!(r#"{{"get":{{"keys":["{k}"],"columns":["key","type","ttl_ms","redacted"]}}}}"#));
    }
    ok(r#"{"scan":{"pattern":"rpc:token:*","limit":1,"columns":["key","value","redacted"],"value":"text"}}"#);
    ok(r#"{"count":{"pattern":"rpc:token:*"}}"#);
}

#[test]
fn the_lists_of_a_source_with_a_redact_star() {
    let keys = vec![KeyPattern::parse("a:*", PatternUse::Keys).unwrap()];
    let redact = vec![KeyPattern::parse("*", PatternUse::Redact).unwrap()];
    let l = KeyLists::new(keys, redact);
    let r = save_with(r#"{"hash":{"key":"a:1","limit":1,"value":"text"}}"#, &defs(), &l);
    assert_eq!(r.faults.len(), 1);
    let r = save_with(r#"{"get":{"keys":["a:1"],"columns":["value","redacted"],"value":"text"}}"#, &defs(), &l);
    assert!(r.faults.is_empty());
    // A source with no pattern refuses each key.
    let none = KeyLists::new(vec![], vec![]);
    let r = save_with(r#"{"get":{"keys":["a:1"],"columns":["key"]}}"#, &defs(), &none);
    assert_eq!(r.faults[0].code, ErrorCode::BadReference);
    // The lists of this moment decide: the same text can pass and fail.
    let text = r#"{"get":{"keys":["a:1"],"columns":["key"]}}"#;
    assert!(save_with(text, &defs(), &l).faults.is_empty());
}

// ---- the warnings ----

#[test]
fn warnings_one_and_two() {
    assert_eq!(warning_kinds(r#"{"get":{"keys":["hb:${nosuch}"],"columns":["key"]}}"#), [WarnKind::UnknownVariable]);
    assert_eq!(warning_kinds(r#"{"get":{"keys":["hb:[[host]]"],"columns":["key"]}}"#), [WarnKind::DoubleBracket]);
    assert!(warning_kinds(r#"{"get":{"keys":["hb:[[nosuch]]"],"columns":["key"]}}"#).is_empty());
    assert!(warning_kinds(r#"{"get":{"keys":["hb:${host}"],"columns":["key"]}}"#).is_empty());
    // A warning never stops a save: the fault list is empty here.
    assert!(faults(r#"{"get":{"keys":["hb:${nosuch}","hb:[[host]]"],"columns":["key"]}}"#).is_empty());
    // The warning has the pointer and the position of the string.
    let r = save(r#"{"get":{"keys":["hb:a","hb:${nosuch}"],"columns":["key"]}}"#);
    assert_eq!(r.warnings.len(), 1);
    assert!(r.warnings[0].message.starts_with("/get/keys/1:"), "{}", r.warnings[0].message);
    assert_eq!(r.warnings[0].column, 24);
    // A text that is no placeholder has no warning, and a name place gives its warnings too.
    assert_eq!(warning_kinds(r#"{"info":{"section":"${nosuch}"}}"#), [WarnKind::UnknownVariable]);
}

// ---- the plans ----

fn keys_of(plan: &RedisPlan) -> Vec<Vec<u8>> {
    match plan {
        RedisPlan::Get(g) => g.keys.iter().map(|k| k.as_bytes().to_vec()).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_plan_of_each_query_type() {
    assert_eq!(
        plan(r#"{"info":{"section":"memory"}}"#),
        RedisPlan::Info(InfoPlan { section: InfoSection::Memory, fields: None })
    );
    assert_eq!(
        plan(
            r#"{"info":{"section":"keyspace","fields":[{"field":"db0.keys","type":"number"},{"field":"x","type":"time_s"},{"field":"y","type":"text"}]}}"#
        ),
        RedisPlan::Info(InfoPlan {
            section: InfoSection::Keyspace,
            fields: Some(vec![
                InfoField { field: "db0.keys".into(), field_type: InfoFieldType::Number },
                InfoField { field: "x".into(), field_type: InfoFieldType::TimeS },
                InfoField { field: "y".into(), field_type: InfoFieldType::Text },
            ])
        })
    );
    assert_eq!(plan(r#"{"dbsize":{}}"#), RedisPlan::DbSize);
    assert_eq!(plan(r#"{"slowlog":{"count":128}}"#), RedisPlan::Slowlog { count: 128 });
    let p = plan(r#"{"get":{"keys":["rpc:token:1","hb:a"],"columns":["value","key","redacted"],"value":"base64"}}"#);
    match &p {
        RedisPlan::Get(GetPlan { keys, columns, value }) => {
            assert!(keys[0].is_redacted() && !keys[1].is_redacted());
            assert_eq!(columns, &[KeyColumn::Value, KeyColumn::Key, KeyColumn::Redacted]);
            assert_eq!(*value, Some(ValueMode::Base64));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(keys_of(&p), [b"rpc:token:1".to_vec(), b"hb:a".to_vec()]);
    match plan(r#"{"get":{"keys":["hb:a"],"columns":["key","ttl_ms"]}}"#) {
        RedisPlan::Get(g) => assert_eq!(g.value, None),
        other => panic!("{other:?}"),
    }
    match plan(r#"{"scan":{"pattern":"hb:*","type":"zset","limit":7,"columns":["ttl_ms"]}}"#) {
        RedisPlan::Scan(ScanPlan { pattern, key_type, limit, columns, value }) => {
            assert_eq!(pattern.as_str(), "hb:*");
            assert_eq!((key_type, limit, value), (Some(KeyType::ZSet), 7, None));
            assert_eq!(columns, [KeyColumn::TtlMs]);
        }
        other => panic!("{other:?}"),
    }
    match plan(r#"{"count":{"pattern":"rpc:ban:*"}}"#) {
        RedisPlan::Count(CountPlan { pattern, key_type }) => {
            assert_eq!(pattern.as_str(), "rpc:ban:*");
            assert_eq!(key_type, None);
        }
        other => panic!("{other:?}"),
    }
    match plan(r#"{"hash":{"key":"hb:h","fields":[{"field":"a","type":"time_ms"},{"field":"b","type":"base64"}]}}"#) {
        RedisPlan::Hash(HashPlan::Fields { key, fields }) => {
            assert_eq!(key.as_bytes(), b"hb:h");
            assert_eq!(
                fields,
                [
                    HashField { field: "a".into(), field_type: HashFieldType::TimeMs },
                    HashField { field: "b".into(), field_type: HashFieldType::Base64 }
                ]
            );
        }
        other => panic!("{other:?}"),
    }
    match plan(r#"{"hash":{"key":"hb:h","limit":9,"value":"text"}}"#) {
        RedisPlan::Hash(HashPlan::Scan { limit, value, .. }) => assert_eq!((limit, value), (9, ValueMode::Text)),
        other => panic!("{other:?}"),
    }
    match plan(r#"{"list":{"key":"hb:l","last":4,"value":"base64"}}"#) {
        RedisPlan::List(ListPlan { range, value, .. }) => {
            assert_eq!((range, value), (ListRange::Last(4), ValueMode::Base64));
        }
        other => panic!("{other:?}"),
    }
    match plan(r#"{"list":{"key":"hb:l","first":2,"value":"text"}}"#) {
        RedisPlan::List(ListPlan { range, .. }) => assert_eq!(range, ListRange::First(2)),
        other => panic!("{other:?}"),
    }
    match plan(r#"{"set":{"key":"hb:s","limit":3,"value":"text"}}"#) {
        RedisPlan::Set(SetPlan { limit, value, .. }) => assert_eq!((limit, value), (3, ValueMode::Text)),
        other => panic!("{other:?}"),
    }
    match plan(r#"{"zset":{"key":"hb:z","order":"highest_first","limit":3,"value":"text"}}"#) {
        RedisPlan::ZSet(ZSetPlan { order, limit, .. }) => assert_eq!((order, limit), (ZOrder::HighestFirst, 3)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_definition_of_a_variable_with_the_variables_given_is_not_needed_for_a_plain_text() {
    let none: &[VariableDef] = &[];
    let l = lists();
    assert!(save_with(r#"{"dbsize":{}}"#, none, &l).faults.is_empty());
}
