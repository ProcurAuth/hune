// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks at save for the kind `kafka` (7.47, items KQ1 to KQ8 and the warnings 1 to 3), the plan of a
//! text, and the errors of the run. The golden vectors of the grammar are in `kafka_golden.rs`.

mod kafka_common;

use hune_core::error::ErrorCode;
use hune_core::kafka::{
    BaseColumn, BytesMatch, FieldType, Filter, FromSpec, JsonMatch, JsonScalar, KafkaExpandError, KeyMode, LagBy,
    Order, PlanBody, SaveContext, UntilSpec, ValueMode, save_checks, save_checks_into,
};
use hune_core::mongo::WarnKind;
use hune_core::report::SaveReport;
use hune_core::sql::{SqlUse, VariableDef};
use kafka_common::*;

const PANEL: &str = "/sections/0/panels/2/data/query/sql";

// ---- the position of a fault ----

#[test]
fn the_pointer_and_the_position_name_the_sql_line() {
    let lines = [
        "{",
        "  \"messages\": {",
        "    \"topic\": \"orders\", \"from\": \"earliest\", \"until\": \"end\", \"limit\": 10,",
        "    \"value\": \"text\",",
        "    \"filter\": { \"key\": { \"regex\": \"x\" } }",
        "  }",
        "}",
    ];
    let (t, g) = (topics(), groups());
    let r = save_checks(&lines, &SaveContext { variables: &[], topics: &t, groups: Some(&g), usage: SqlUse::Panel });
    assert_eq!(r.faults.len(), 1);
    let f = &r.faults[0];
    assert_eq!(f.line_index, 4);
    assert_eq!(f.column, 26);
    assert!(f.message.contains("/messages/filter/key/regex"));
    let item = f.to_validation_error(PANEL);
    assert_eq!(item.pointer, format!("{PANEL}/4"));
    assert_eq!(item.code, ErrorCode::NotPermitted);
    assert!(
        item.message.starts_with("column 26: /messages/filter/key/regex: the member regex is not permitted here"),
        "{}",
        item.message
    );
    assert_eq!((item.line, item.column), (None, None));
    // A fault of the profile gives the line of the fault, and it is the only fault.
    let bad = ["{", "  \"messages\": {", "    \"topic\": \"orders\",,", "  }", "}"];
    let r = save_checks(&bad, &SaveContext { variables: &[], topics: &t, groups: Some(&g), usage: SqlUse::Panel });
    assert_eq!(r.faults.len(), 1);
    assert_eq!(r.faults[0].line_index, 2);
    assert_eq!(r.faults[0].code, ErrorCode::BadFormat);
    // The faults come in the order of their position in the text, not in the order of the walk.
    let many = [
        "{\"messages\":{",
        "\"zzz\":1,",
        "\"topic\":\"payments\",",
        "\"limit\":0,",
        "\"from\":\"earliest\",\"until\":\"end\",\"value\":\"text\"}}",
    ];
    let r = save_checks(&many, &SaveContext { variables: &[], topics: &t, groups: Some(&g), usage: SqlUse::Panel });
    assert_eq!(r.faults.iter().map(|f| f.line_index).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(
        r.faults.iter().map(|f| f.code).collect::<Vec<_>>(),
        [ErrorCode::NotPermitted, ErrorCode::BadReference, ErrorCode::BadFormat]
    );
}

#[test]
fn a_fault_of_the_profile_stops_the_text() {
    // Only the fault of the profile: the grammar does not run on a text that does not parse.
    for text in
        [r#"{"messages":{"topic":"nope","foo":1,}}"#, r#"{"$x":{"topic":"nope"}}"#, &format!("[{}]", "[".repeat(20))]
    {
        let r = save(text);
        assert_eq!(r.faults.len(), 1, "{text}");
    }
    assert_eq!(save(&"[".repeat(20)).faults[0].code, ErrorCode::TooDeep);
    assert_eq!(save(&format!("[{}]", vec!["0"; 10_001].join(","))).faults[0].code, ErrorCode::TooLarge);
}

#[test]
fn the_text_is_the_lines_joined_with_one_lf() {
    // A string cannot hold a raw line end: the join does not hide one.
    let r = save_with("{\"offsets\":{\"topic\":\"orders\"}}", &defs(), Some(&groups()));
    assert!(r.faults.is_empty());
    let (t, g) = (topics(), groups());
    let ctx = SaveContext { variables: &[], topics: &t, groups: Some(&g), usage: SqlUse::Panel };
    assert!(save_checks(&["{\"offsets\":{\"topic\":\"or", "ders\"}}"], &ctx).faults.len() == 1);
    assert!(save_checks(&["{\"offsets\"", ":{\"topic\":\"orders\"}}"], &ctx).faults.is_empty());
    let none: [&str; 0] = [];
    assert_eq!(save_checks(&none, &ctx).faults.len(), 1);
}

// ---- the lists of the source ----

#[test]
fn a_query_lag_needs_the_key_groups() {
    let text = r#"{"lag":{"groups":["billing"],"topics":["orders"]}}"#;
    assert!(save(text).faults.is_empty());
    let r = save_with(text, &defs(), None);
    assert_eq!(r.faults.len(), 1);
    assert_eq!(r.faults[0].code, ErrorCode::BadReference);
    assert!(r.faults[0].message.starts_with("/lag/groups: the source has no key groups"), "{}", r.faults[0].message);
    // The queries messages and offsets need no key groups.
    assert!(save_with(r#"{"offsets":{"topic":"orders"}}"#, &defs(), None).faults.is_empty());
    // The run refuses it too.
    match run_with(text, &defs(), &request(&[]), None) {
        Err(KafkaExpandError::Invalid(i)) => assert_eq!(i.pointer, "/lag/groups"),
        other => panic!("{other:?}"),
    }
    // An empty list of groups refuses each group.
    let empty: Vec<String> = Vec::new();
    let r = save_with(text, &defs(), Some(&empty));
    assert_eq!(r.faults.len(), 1);
    assert!(r.faults[0].message.starts_with("/lag/groups/0:"));
}

#[test]
fn the_lists_are_exact_and_case_sensitive() {
    let (t, g) = (vec!["a.b".to_owned(), "A.b".to_owned()], vec!["g".to_owned()]);
    let ctx = SaveContext { variables: &[], topics: &t, groups: Some(&g), usage: SqlUse::Panel };
    let ok = |topic: &str| {
        save_checks(&[format!(r#"{{"offsets":{{"topic":{}}}}}"#, serde_json::to_string(topic).unwrap())], &ctx)
            .faults
            .is_empty()
    };
    assert!(ok("a.b"));
    assert!(ok("A.b"));
    assert!(!ok("a.B"));
    assert!(!ok("a.b "));
    assert!(!ok("a"));
    assert!(!ok("a.b.c"));
    assert!(!ok(""));
    assert!(!ok("a.*"));
}

#[test]
fn the_limit_of_64_names_of_a_query_lag() {
    let names = |n: usize| (0..n).map(|i| format!("n{i}")).collect::<Vec<_>>();
    let (t, g) = (names(70), names(70));
    let ctx = SaveContext { variables: &[], topics: &t, groups: Some(&g), usage: SqlUse::Panel };
    let q = |n: usize| serde_json::json!({"lag": {"groups": names(n), "topics": names(n)}}).to_string();
    let r = save_checks(&[q(64)], &ctx);
    assert!(r.faults.is_empty(), "{:?}", r.faults);
    let r = save_checks(&[q(65)], &ctx);
    assert!(r.faults.iter().all(|f| f.code == ErrorCode::TooLarge), "{:?}", r.faults);
    assert_eq!(r.faults.len(), 2);
    assert!(prepare_lag(&q(64), &t, &g).is_ok());
    assert!(prepare_lag(&q(65), &t, &g).is_err());
}

fn prepare_lag(text: &str, t: &[String], g: &[String]) -> Result<hune_core::kafka::KafkaPlan, KafkaExpandError> {
    use hune_core::kafka::{KafkaExpandRequest, prepare};
    use hune_core::sql::{RequestValues, check_time_range, resolve_values};
    let values = resolve_values(&[], &RequestValues::new()).unwrap();
    prepare(
        &[text],
        &KafkaExpandRequest {
            values: &values,
            range: check_time_range(FROM_MS, TO_MS).unwrap(),
            topics: t,
            groups: Some(g),
        },
    )
}

#[test]
fn the_usage_does_not_change_a_check() {
    let texts = [
        r#"{"messages":{"topic":"orders","from":{"time":"$__from"},"until":"end","limit":5,"value":"text"}}"#,
        r#"{"messages":{"topic":"nope","from":"earliest","until":"end","limit":5,"value":"text"}}"#,
        r#"{"offsets":{"topic":"orders"}}"#,
    ];
    for t in texts {
        let (tp, g) = (topics(), groups());
        let by = |usage| save_checks(&[t], &SaveContext { variables: &[], topics: &tp, groups: Some(&g), usage });
        assert_eq!(by(SqlUse::Panel), by(SqlUse::Variable), "{t}");
        assert_eq!(by(SqlUse::Panel), by(SqlUse::Annotation), "{t}");
    }
}

// ---- the warnings ----

#[test]
fn the_warnings_1_to_3() {
    let body = |filter: &str| {
        format!(
            r#"{{"messages":{{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text","filter":{filter}}}}}"#
        )
    };
    // 1: a `${name}` whose name is not a variable. A `$name` gives no warning.
    let t = body(
        r#"{"and":[{"key":{"eq":"${cpu}"}},{"key":{"eq":"${cpu:json}"}},{"key":{"eq":"$cpu"}},{"key":{"eq":"x ${gpu} y"}}]}"#,
    );
    assert_eq!(warning_kinds(&t), [WarnKind::UnknownVariable; 3]);
    assert!(save(&t).faults.is_empty());
    // 2: a `[[name]]` whose name is a variable of the document.
    let t = body(r#"{"and":[{"key":{"eq":"[[host]]"}},{"key":{"eq":"[[cpu]]"}}]}"#);
    assert_eq!(warning_kinds(&t), [WarnKind::DoubleBracket]);
    // 3: a macro name in a longer string. The text stays as it is.
    let t = body(r#"{"key":{"eq":"from $__from to ${__to}"}}"#);
    assert_eq!(warning_kinds(&t), [WarnKind::MacroInText; 2]);
    let r = save(&t);
    assert!(r.faults.is_empty());
    let (pointer, message) = r.warnings[0].to_pointer_message(PANEL);
    assert_eq!(pointer, format!("{PANEL}/0"));
    assert!(message.starts_with("column "), "{message}");
    assert!(message.contains("/messages/filter/key/eq"), "{message}");
    // No warning for a placeholder that is declared, nor for a whole macro.
    assert!(warning_kinds(&body(r#"{"key":{"eq":"x${host}"}}"#)).is_empty());
    assert!(
        warning_kinds(
            r#"{"messages":{"topic":"orders","from":{"time":"$__from"},"until":"end","limit":5,"value":"text"}}"#
        )
        .is_empty()
    );
    // A warning of a text that has a fault stays in the list: the walk goes on.
    let t = body(r#"{"and":[{"key":{"eq":"${cpu}"}},{"key":{"regex":"a"}}]}"#);
    let r = save(&t);
    assert_eq!(r.warnings.len(), 1);
    assert_eq!(r.faults.len(), 1);
    // The positions of the warnings are in the order of the text.
    let t = body(r#"{"and":[{"key":{"eq":"${b1}"}},{"key":{"eq":"${b2}"}},{"key":{"eq":"${b3}"}}]}"#);
    let r = save(&t);
    let cols: Vec<usize> = r.warnings.iter().map(|w| w.column).collect();
    assert!(cols.windows(2).all(|w| w[0] < w[1]), "{cols:?}");
}

// ---- the lists of 4.35 ----

#[test]
fn the_report_is_bounded() {
    // 300 placeholders in the items of an `in`: 300 faults of KQ6.
    let items = vec!["\"$host\""; 300].join(",");
    let text = format!(
        r#"{{"messages":{{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text","filter":{{"key":{{"in":[{items}]}}}}}}}}"#
    );
    let (t, g) = (topics(), groups());
    let defs = defs();
    let ctx = SaveContext { variables: &defs, topics: &t, groups: Some(&g), usage: SqlUse::Panel };
    let r = save_checks(std::slice::from_ref(&text), &ctx);
    assert_eq!(r.faults.len(), 199);
    assert!(r.more_faults);
    let mut report = SaveReport::new();
    save_checks_into(&[text], &ctx, PANEL, &mut report);
    assert!(report.errors_stopped());
    assert_eq!(report.errors().len(), 200);
    assert_eq!(report.errors()[199].code, ErrorCode::TooManyErrors);
    assert_eq!(report.errors()[0].code, ErrorCode::NotPermitted);
    assert!(report.warnings().is_empty());
    // 300 warnings: the list stops with its last item.
    let items = (0..300).map(|i| format!("\"${{x{i}}}\"")).collect::<Vec<_>>().join(",");
    let text = format!(
        r#"{{"messages":{{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text","filter":{{"key":{{"in":[{items}]}}}}}}}}"#
    );
    let mut report = SaveReport::new();
    save_checks_into(&[text], &ctx, PANEL, &mut report);
    assert!(report.warnings_stopped());
    assert_eq!(report.warnings().len(), 200);
    assert!(report.warnings()[199].is_list_stop());
    assert!(report.errors().is_empty());
    // A report that has no room takes no more.
    let mut report = SaveReport::new();
    let text = r#"{"offsets":{"topic":"nope"}}"#;
    for _ in 0..205 {
        save_checks_into(&[text], &ctx, PANEL, &mut report);
    }
    assert_eq!(report.errors().len(), 200);
}

// ---- the plan ----

#[test]
fn the_plan_has_the_defaults() {
    let p = messages(r#"{"messages":{"topic":"refunds","from":"earliest","until":"end","limit":7,"value":"base64"}}"#);
    assert_eq!(p.topic, "refunds");
    assert_eq!(p.partitions, None);
    assert_eq!(p.from, FromSpec::Earliest);
    assert_eq!(p.until, UntilSpec::End);
    assert_eq!(p.limit, 7);
    assert_eq!(p.order, Order::OldestFirst);
    assert_eq!(p.filter, None);
    assert_eq!(p.key, KeyMode::Text);
    assert_eq!(p.value, ValueMode::Base64);
    assert_eq!(
        p.columns,
        [
            BaseColumn::Time,
            BaseColumn::Partition,
            BaseColumn::Offset,
            BaseColumn::Value,
            BaseColumn::Key,
            BaseColumn::Headers
        ]
    );
    assert!(p.fields.is_empty());
}

#[test]
fn the_plan_has_each_form() {
    let p = messages(
        r#"{"messages":{"topic":"orders","partitions":[3,1],"from":{"last":9},"until":{"offset":100},"limit":1000000000,
        "order":"newest_first","key":"base64","value":"json","columns":["headers","time"],
        "fields":[{"name":"a_1","path":"/a~1b/0","type":"time_s"}]}}"#,
    );
    assert_eq!(p.partitions, Some(vec![3, 1]));
    assert_eq!(p.from, FromSpec::Last(9));
    assert_eq!(p.until, UntilSpec::Offset(100));
    assert_eq!(p.limit, 1_000_000_000);
    assert_eq!(p.order, Order::NewestFirst);
    assert_eq!((p.key, p.value), (KeyMode::Base64, ValueMode::Json));
    assert_eq!(p.columns, [BaseColumn::Headers, BaseColumn::Time]);
    assert_eq!(p.fields.len(), 1);
    assert_eq!(p.fields[0].name, "a_1");
    assert_eq!(p.fields[0].ty, FieldType::TimeS);
    assert_eq!(p.fields[0].pointer.text, "/a~1b/0");
    assert_eq!(p.fields[0].pointer.steps, ["a/b", "0"]);
    let p =
        messages(r#"{"messages":{"topic":"orders","from":{"offset":5},"until":{"time":99},"limit":1,"value":"text"}}"#);
    assert_eq!((p.from, p.until), (FromSpec::Offset(5), UntilSpec::Time(99)));
    let p = messages(r#"{"messages":{"topic":"orders","from":{"time":0},"until":"end","limit":1,"value":"text"}}"#);
    assert_eq!(p.from, FromSpec::Time(0));
}

#[test]
fn the_plan_has_each_filter() {
    let p = messages(
        r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":1,"value":"json","filter":{"or":[
        {"and":[{"key":{"eq":"k"}},{"value":{"ne":"v"}},{"header":{"name":"h","in":["a","b"]}}]},
        {"not":{"field":{"path":"/a","gte":2.5}}},
        {"key":{"prefix":"p"}},{"value":{"contains":"c"}},{"key":{"exists":false}},
        {"field":{"path":"/b","in":[1,"x",true,null]}},{"field":{"path":"/c","prefix":"q"}},{"field":{"path":"/d","exists":true}}]}}}"#,
    );
    let Some(Filter::Or(items)) = p.filter else { panic!("no or") };
    assert_eq!(items.len(), 8);
    let Filter::And(inner) = &items[0] else { panic!() };
    assert_eq!(inner[0], Filter::Key(BytesMatch::Eq(b"k".to_vec())));
    assert_eq!(inner[1], Filter::Value(BytesMatch::Ne(b"v".to_vec())));
    assert_eq!(
        inner[2],
        Filter::Header { name: b"h".to_vec(), matcher: BytesMatch::In(vec![b"a".to_vec(), b"b".to_vec()]) }
    );
    let Filter::Not(n) = &items[1] else { panic!() };
    let Filter::Field { matcher, .. } = &**n else { panic!() };
    assert_eq!(*matcher, JsonMatch::Gte(2.5));
    assert_eq!(items[2], Filter::Key(BytesMatch::Prefix(b"p".to_vec())));
    assert_eq!(items[3], Filter::Value(BytesMatch::Contains(b"c".to_vec())));
    assert_eq!(items[4], Filter::Key(BytesMatch::Exists(false)));
    let Filter::Field { matcher, .. } = &items[5] else { panic!() };
    assert_eq!(
        *matcher,
        JsonMatch::In(vec![
            JsonScalar::Number(1.0),
            JsonScalar::String("x".into()),
            JsonScalar::Bool(true),
            JsonScalar::Null
        ])
    );
    let Filter::Field { matcher, .. } = &items[6] else { panic!() };
    assert_eq!(*matcher, JsonMatch::Prefix("q".into()));
    let Filter::Field { matcher, .. } = &items[7] else { panic!() };
    assert_eq!(*matcher, JsonMatch::Exists(true));
}

#[test]
fn the_plan_of_offsets_and_lag() {
    match run_plain(r#"{"offsets":{"topic":"audit","partitions":[2,0]}}"#).unwrap().body {
        PlanBody::Offsets(o) => {
            assert_eq!(o.topic, "audit");
            assert_eq!(o.partitions, Some(vec![2, 0]));
        }
        other => panic!("{other:?}"),
    }
    match run_plain(r#"{"offsets":{"topic":"audit"}}"#).unwrap().body {
        PlanBody::Offsets(o) => assert_eq!(o.partitions, None),
        other => panic!("{other:?}"),
    }
    match run_plain(r#"{"lag":{"groups":["shipping","billing"],"topics":["refunds","orders"],"by":"topic"}}"#)
        .unwrap()
        .body
    {
        PlanBody::Lag(l) => {
            assert_eq!(l.groups, ["shipping", "billing"]);
            assert_eq!(l.topics, ["refunds", "orders"]);
            assert_eq!(l.by, LagBy::Topic);
        }
        other => panic!("{other:?}"),
    }
    match run_plain(r#"{"lag":{"groups":["billing"],"topics":["orders"]}}"#).unwrap().body {
        PlanBody::Lag(l) => assert_eq!(l.by, LagBy::Partition),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_text_t1_is_the_compact_text_of_the_expanded_tree() {
    let t = r#"{
        "messages": { "topic": "orders", "from": {"time": "$__from"}, "until": "end", "limit": 5, "value": "json",
          "filter": { "field": { "path": "/n", "gt": "${n:number}" } } } }"#;
    let p = run(t, &request(&[("n", false, &["2.50"])])).unwrap();
    assert_eq!(
        p.t1_json,
        r#"{"messages":{"topic":"orders","from":{"time":1794211200000},"until":"end","limit":5,"value":"json","filter":{"field":{"path":"/n","gt":2.5}}}}"#
    );
    // The member order of the text is kept, and a number that the author wrote as a Double stays one.
    let t = r#"{"messages":{"limit":5,"value":"json","until":"end","from":"earliest","topic":"orders","filter":{"field":{"path":"/n","lt":3.0}}}}"#;
    assert_eq!(run_plain(t).unwrap().t1_json, t);
}

// ---- the errors of the run ----

#[test]
fn the_run_error_names_the_pointer_the_line_and_the_column() {
    let lines = [
        "{",
        "  \"messages\": {",
        "    \"topic\": \"orders\", \"from\": \"earliest\", \"until\": \"end\", \"limit\": 10,",
        "    \"value\": \"text\", \"foo\": 1",
        "  }",
        "}",
    ];
    use hune_core::kafka::{KafkaExpandRequest, prepare};
    use hune_core::sql::{RequestValues, check_time_range, resolve_values};
    let values = resolve_values(&[], &RequestValues::new()).unwrap();
    let (t, g) = (topics(), groups());
    let range = check_time_range(FROM_MS, TO_MS).unwrap();
    match prepare(&lines, &KafkaExpandRequest { values: &values, range, topics: &t, groups: Some(&g) }) {
        Err(KafkaExpandError::Invalid(i)) => {
            assert_eq!(i.pointer, "/messages/foo");
            assert_eq!((i.line, i.column), (Some(4), Some(22)));
            assert_eq!(i.to_string(), "/messages/foo: the member foo is not permitted here");
        }
        other => panic!("{other:?}"),
    }
    // The first fault in the text is the one that the error names.
    let lines = [
        "{\"messages\":{",
        "\"zzz\":1,",
        "\"topic\":\"payments\",\"from\":\"earliest\",\"until\":\"end\",\"limit\":5,\"value\":\"text\"}}",
    ];
    match prepare(&lines, &KafkaExpandRequest { values: &values, range, topics: &t, groups: Some(&g) }) {
        Err(KafkaExpandError::Invalid(i)) => assert_eq!(i.pointer, "/messages/zzz"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_api_codes_of_the_errors() {
    assert_eq!(run_plain("{").unwrap_err().api_code(), "sql_invalid");
    let t = r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"text","filter":{"key":{"eq":"${host}"}}}}"#;
    assert_eq!(run(t, &RequestValues::new()).unwrap_err().api_code(), "bad_request");
    let t = r#"{"messages":{"topic":"orders","from":"earliest","until":"end","limit":5,"value":"json","filter":{"field":{"path":"/a","eq":"${n:number}"}}}}"#;
    let e = run(t, &request(&[("n", false, &["x"])])).unwrap_err();
    assert_eq!(e.api_code(), "variable_value_refused");
    assert_eq!(e.to_string(), "variable n: The value is not a number.");
    assert_eq!(run(t, &request(&[])).unwrap_err().to_string(), "the request has no value for the variable n");
}

use hune_core::sql::RequestValues;

#[test]
fn a_variable_query_and_an_annotation_query_use_the_same_rules() {
    // 7.45: the macros of time are the only macros, and a variable query uses them too.
    let text = r#"{"messages":{"topic":"orders","from":{"time":"$__from"},"until":{"time":"$__to"},"limit":5,"value":"text"}}"#;
    let defs: Vec<VariableDef> = defs();
    for usage in [SqlUse::Panel, SqlUse::Variable, SqlUse::Annotation] {
        let (t, g) = (topics(), groups());
        let r = save_checks(&[text], &SaveContext { variables: &defs, topics: &t, groups: Some(&g), usage });
        assert!(r.faults.is_empty(), "{usage:?}");
    }
    // The macros of the interval do not exist in this language.
    let text = text.replace("$__to", "$__interval_ms");
    assert_eq!(save_codes(&text), [ErrorCode::BadFormat]);
}
