// SPDX-License-Identifier: MIT OR Apache-2.0
//! The alert document (sections 22 and 23): the vectors AL-V of 23.27 in their file of 32.3, the worked example of
//! 22.23, the canonical form and the etag (22.7), the steps of 22.4, the reader chain of 22.8 and the limits of 22.22
//! and 23.23.

use hune_core::alert::message::ChannelType;
use hune_core::alert::{
    ALERT_FORMAT_VERSION, AlertConfig, ChannelFacts, ChannelRole, ExpressionBody, FailureOption, LevelIs, Severity,
    SourceChecks, check_class_c, create_uid_fault, folder_gone, read_stored_alert, validate_alert,
};
use hune_core::document::parse_duration_ms;
use hune_core::error::{ErrorCode, ValidationError};
use hune_core::ids::Uid;
use hune_core::limits::*;
use hune_core::sql::Dialect;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/alerts/api-errors.alert.json");
const VECTORS: &str = include_str!("../../../tests/golden/alert/AL-V-validator.json");
const CONFIG: &str = include_str!("../../../tests/golden/alert/config.hcl");
const SPEC: &str = include_str!("../../../docs/09-alerting.md");

/// The configuration of 23.27, read from `tests/golden/alert/config.hcl` (32.3, item 1): the source blocks, the
/// channel blocks and `alerting.min_interval`.
struct Config {
    sources: Vec<(String, Dialect)>,
    prometheus: Vec<String>,
    channels: Vec<(String, ChannelFacts)>,
    min_interval_ms: u64,
}

/// The facts of a block `channel` from its attributes (28.1): a bot has no `chat_id` (type `telegram`) and no
/// `channel_id` (type `discord`, bot form). A block with the lock is locked. Any other block is fixed.
fn channel_facts(attrs: &[(String, String)]) -> ChannelFacts {
    let get = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.trim_matches('"'));
    let kind = match get("type").expect("a channel has a type") {
        "telegram" => ChannelType::Telegram,
        "discord" => ChannelType::Discord,
        "email" => ChannelType::Email,
        "webhook" => ChannelType::Webhook,
        "portal" => ChannelType::Portal,
        other => panic!("config.hcl: the channel type {other}"),
    };
    let role = match kind {
        ChannelType::Telegram if get("chat_id").is_some() => ChannelRole::Locked,
        ChannelType::Telegram if get("bot_token_file").is_some() => ChannelRole::Bot,
        ChannelType::Discord if get("channel_id").is_some() => ChannelRole::Locked,
        ChannelType::Discord if get("bot_token_file").is_some() => ChannelRole::Bot,
        _ => ChannelRole::Fixed,
    };
    ChannelFacts { kind, role }
}

impl Config {
    /// Reads the file. The policy of 16.18 keeps the HCL engine in the module `config` of `hune`, so the test reads the
    /// closed layout of this one file: a block header `<kind> "<label>" {` or `alerting {` at the start of a line, one
    /// attribute on each line, and `}` alone on a line. Another line outside a block stops the test.
    fn read() -> Config {
        let mut config =
            Config { sources: Vec::new(), prometheus: Vec::new(), channels: Vec::new(), min_interval_ms: 0 };
        let mut block: Option<(String, String)> = None;
        let mut attrs: Vec<(String, String)> = Vec::new();
        for line in CONFIG.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "}" {
                let (kind, label) = block.take().expect("config.hcl: a } with no block");
                if kind == "channel" {
                    config.channels.push((label, channel_facts(&attrs)));
                }
                attrs.clear();
                continue;
            }
            if let Some((kind, label)) = &block {
                let (name, value) = line.trim().split_once(" = ").unwrap_or_else(|| panic!("config.hcl: {line}"));
                let name = name.trim_end();
                if kind == "alerting" && name == "min_interval" {
                    let text = value.trim_matches('"');
                    config.min_interval_ms = parse_duration_ms(text).expect("a duration");
                }
                assert!(!label.is_empty() || kind == "alerting", "config.hcl: {line}");
                attrs.push((name.to_owned(), value.to_owned()));
                continue;
            }
            let header = line.strip_suffix(" {").unwrap_or_else(|| panic!("config.hcl: {line}"));
            let (kind, label) = match header.split_once(' ') {
                Some((kind, label)) => (kind, label.trim_matches('"')),
                None => (header, ""),
            };
            match kind {
                "clickhouse" | "postgres" | "mysql" => {
                    config.sources.push((label.to_owned(), Dialect::parse(kind).expect("a dialect")));
                }
                "prometheus" => config.prometheus.push(label.to_owned()),
                "channel" | "alerting" => {}
                other => panic!("config.hcl: the block {other} is not a block of the vectors"),
            }
            block = Some((kind.to_owned(), label.to_owned()));
        }
        assert!(block.is_none(), "config.hcl: a block has no }}");
        config
    }
}

impl AlertConfig for Config {
    fn source(&self, id: &str) -> Option<SourceChecks<'_>> {
        if let Some((_, dialect)) = self.sources.iter().find(|(s, _)| s == id) {
            return Some(SourceChecks::Sql(*dialect));
        }
        self.prometheus.iter().any(|s| s == id).then_some(SourceChecks::Prometheus)
    }

    fn channel(&self, name: &str) -> Option<ChannelFacts> {
        self.channels.iter().find(|(c, _)| c == name).map(|(_, f)| *f)
    }

    fn min_interval_ms(&self) -> u64 {
        self.min_interval_ms
    }
}

fn location() -> Uid {
    Uid::parse("api-errors").unwrap()
}

fn base() -> Value {
    serde_json::from_slice(FIXTURE).unwrap()
}

fn check(v: &Value) -> Result<hune_core::alert::ValidatedAlert, Vec<ValidationError>> {
    validate_alert(&serde_json::to_vec(v).unwrap(), Some(&location()), &Config::read())
}

/// Gives each error as (code, pointer, column).
fn errors(v: &Value) -> Vec<(String, String, Option<u32>)> {
    match check(v) {
        Ok(_) => Vec::new(),
        Err(e) => e.into_iter().map(|e| (e.code.as_str().to_owned(), e.pointer, e.column)).collect(),
    }
}

fn at<'a>(v: &'a mut Value, pointer: &str) -> &'a mut Value {
    v.pointer_mut(pointer).unwrap_or_else(|| panic!("no member {pointer}"))
}

fn set(v: &mut Value, pointer: &str, value: Value) {
    *at(v, pointer) = value;
}

/// `add P = v`: adds a member to an object, or appends an item to an array.
fn add(v: &mut Value, pointer: &str, value: Value) {
    let (parent, last) = pointer.rsplit_once('/').unwrap();
    match at(v, parent) {
        Value::Object(m) => {
            assert!(m.insert(last.to_owned(), value).is_none(), "{pointer} exists");
        }
        Value::Array(a) => {
            assert_eq!(last.parse::<usize>().unwrap(), a.len(), "{pointer}");
            a.push(value);
        }
        other => panic!("{parent} is {other}"),
    }
}

fn remove(v: &mut Value, pointer: &str) {
    let (parent, last) = pointer.rsplit_once('/').unwrap();
    at(v, parent).as_object_mut().unwrap().remove(last).unwrap();
}

/// A level written `severity is values` (23.27).
fn lv(severity: &str, is: &str, values: &[f64]) -> Value {
    json!({ "severity": severity, "is": is, "values": values })
}

type Expect = &'static [(&'static str, &'static str, Option<u32>)];

/// Reads an object of a vector file and fails on a member that the test does not know (32.3, item 4).
fn members<'a>(v: &'a Value, known: &[&str], what: &str) -> &'a serde_json::Map<String, Value> {
    let m = v.as_object().unwrap_or_else(|| panic!("{what} is not an object"));
    for k in m.keys() {
        assert!(known.contains(&k.as_str()), "{what}: unknown member {k}");
    }
    for k in known {
        assert!(m.contains_key(*k), "{what}: no member {k}");
    }
    m
}

/// Applies the changes of a vector: `replace`, `add` and `remove` of RFC 6902 with the notation of 23.27.
fn apply(v: &mut Value, patch: &Value, id: &str) {
    for op in patch.as_array().unwrap_or_else(|| panic!("{id}: patch is not an array")) {
        let kind = op["op"].as_str().unwrap_or_else(|| panic!("{id}: op"));
        let known: &[&str] = if kind == "remove" { &["op", "path"] } else { &["op", "path", "value"] };
        let m = members(op, known, id);
        let path = m["path"].as_str().unwrap();
        match kind {
            "replace" => set(v, path, m["value"].clone()),
            "add" => add(v, path, m["value"].clone()),
            "remove" => remove(v, path),
            other => panic!("{id}: unknown op {other}"),
        }
    }
}

/// The vectors AL-V of 23.27 in the file of 32.3: `id`, `patch` and `expect`. AL-V compares no message (32.3, item 7).
fn vectors() -> Vec<(String, Value, Value)> {
    let file: Value = serde_json::from_str(VECTORS).unwrap();
    let top = members(&file, &["cases"], "AL-V-validator.json");
    top["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let m = members(c, &["id", "patch", "expect"], "a case");
            (m["id"].as_str().unwrap().to_owned(), m["patch"].clone(), m["expect"].clone())
        })
        .collect()
}

#[test]
fn the_vectors_al_v_of_23_27() {
    let all = vectors();
    assert_eq!(all.len(), 76);
    let config = Config::read();
    let mut failures = Vec::new();
    for (id, patch, expect) in &all {
        let mut v = base();
        apply(&mut v, patch, id);
        let got: Value = match validate_alert(&serde_json::to_vec(&v).unwrap(), Some(&location()), &config) {
            Ok(_) => json!("valid"),
            Err(errors) => Value::Array(
                errors
                    .iter()
                    .map(|e| json!({"pointer": e.pointer, "code": e.code.as_str(), "line": e.line, "column": e.column}))
                    .collect(),
            ),
        };
        if let Value::Array(items) = expect {
            assert!(!items.is_empty(), "{id}: an empty expect");
            for item in items {
                members(item, &["pointer", "code", "line", "column"], id);
            }
        } else {
            assert_eq!(expect, &json!("valid"), "{id}: expect");
        }
        if &got != expect {
            failures.push(format!("{id}: got {got}, want {expect}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn each_vector_of_the_specification_has_a_case() {
    // The table of 23.27 and the file have the same ids in the same order, so a new row cannot pass in silence
    // (32.3, item 5).
    let in_spec: Vec<String> = SPEC
        .lines()
        .filter_map(|l| l.strip_prefix("| AL-V"))
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .map(|rest| format!("AL-V{}", rest.split(' ').next().unwrap()))
        .collect();
    let in_file: Vec<String> = vectors().into_iter().map(|(id, _, _)| id).collect();
    assert_eq!(in_spec, in_file);
}

#[test]
fn the_configuration_file_has_the_blocks_of_23_27() {
    let c = Config::read();
    assert_eq!(c.sources, [("logs".to_owned(), Dialect::ClickHouse)]);
    assert_eq!(c.prometheus, ["metrics"]);
    let names: Vec<&str> = c.channels.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["ops-telegram", "portal-oncall", "chat-bot", "team-discord", "locked-bot", "billing-webhook"]);
    let roles: Vec<ChannelRole> = c.channels.iter().map(|(_, f)| f.role).collect();
    use ChannelRole::{Bot, Fixed, Locked};
    assert_eq!(roles, [Locked, Fixed, Bot, Bot, Locked, Fixed]);
    assert_eq!(c.min_interval_ms, 30_000);
}

#[test]
fn the_math_errors_have_a_column_and_no_line() {
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!("$C * ($B == 1"));
    let e = check(&v).unwrap_err();
    assert_eq!((e[0].line, e[0].column), (None, Some(14)));
    assert!(e[0].message.contains("column 14"), "{}", e[0].message);
    // A query fault of 7.18 has `line` and `column` null; its message gives the column in the line.
    let mut v = base();
    set(&mut v, "/queries/0/sql/2", json!("WHERE $__timeFilter(ts) AND service = '$service'"));
    let e = check(&v).unwrap_err();
    assert_eq!((e[0].line, e[0].column), (None, None));
    assert!(e[0].message.starts_with("column 40:"), "{}", e[0].message);
}

// ------------------------------------------------------------------ the worked example of 22.23

#[test]
fn the_worked_example_is_valid_and_canonical() {
    // Step 1 of 22.23.
    assert_eq!(FIXTURE.len(), 1_738);
    let valid = validate_alert(FIXTURE, Some(&location()), &Config::read()).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(valid.warnings.is_empty(), "{:?}", valid.warnings);
    let alert = valid.alert;
    assert_eq!(alert.bytes(), FIXTURE);
    // Step 2: the SHA-256 of a library that is not the code of Hune.
    let digest = Sha256::digest(FIXTURE);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(alert.etag().to_hex(), hex);
    assert_eq!(alert.uid().as_str(), "api-errors");
    assert_eq!(alert.title(), "API error rate while the API answers");
    assert_eq!(alert.format_version(), hune_core::alert::ALERT_FORMAT_1);
    let a = alert.alert();
    assert!(a.enabled);
    assert_eq!(
        (a.every.ms(), a.fire_after.as_ref().map(|d| d.ms()), a.keep_firing_for.as_ref().map(|d| d.ms())),
        (60_000, Some(180_000), Some(300_000))
    );
    assert_eq!((a.if_no_data, a.if_error), (FailureOption::Error, FailureOption::Error));
    assert_eq!(a.sources(), ["logs", "metrics"]);
    assert_eq!(a.channels().collect::<Vec<_>>(), ["ops-telegram", "portal-oncall"]);
    assert_eq!(a.notify[1].after.ms(), 1_800_000);
    assert!(a.queries[1].instant && !a.queries[0].instant);
    assert_eq!(a.queries[1].min_interval, None);
    assert_eq!(a.queries[0].max_data_points, Some(60));
    let Some(ExpressionBody::Threshold { input, steps }) = a.condition_expression().map(|e| &e.body) else {
        panic!("the condition is not the Threshold")
    };
    assert_eq!(input, "D");
    assert_eq!(
        steps.iter().map(|l| (l.severity, l.is)).collect::<Vec<_>>(),
        [(Severity::Warning, LevelIs::Above), (Severity::Critical, LevelIs::Above)]
    );
    let ExpressionBody::Math { tree, .. } = &a.expressions[1].body else { panic!("D is not a Math") };
    assert_eq!(tree.root.to_string(), "(* $C (== $B 1))");
}

#[test]
fn the_canonical_writer_is_idempotent_and_reads_any_layout() {
    // Compact JSON with another member order gives the canonical bytes of the fixture.
    let compact = serde_json::to_vec(&base()).unwrap();
    assert_ne!(compact.as_slice(), FIXTURE);
    let alert = validate_alert(&compact, Some(&location()), &Config::read()).unwrap().alert;
    assert_eq!(alert.bytes(), FIXTURE);
    // The canonical form of canonical bytes is the same bytes (22.7, rule 8).
    let again = validate_alert(alert.bytes(), Some(&location()), &Config::read()).unwrap().alert;
    assert_eq!(again.bytes(), alert.bytes());
    assert_eq!(again.etag(), alert.etag());
}

#[test]
fn the_writer_leaves_out_instant_false_and_an_absent_time_shift_only() {
    let mut v = base();
    set(&mut v, "/queries/1/instant", json!(false));
    add(&mut v, "/queries/0/time_shift", json!("1h"));
    add(&mut v, "/queries/0/instant", json!(false));
    set(&mut v, "/fire_after", Value::Null);
    let bytes = check(&v).unwrap().alert.bytes().to_vec();
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("\"instant\""), "{text}");
    assert!(text.contains(
        "      \"time_from\": \"now-10m\",\n      \"time_shift\": \"1h\",\n      \"min_interval\": \"1m\",\n"
    ));
    assert!(text.contains("  \"fire_after\": null,\n"));
    assert!(text.contains("      \"min_interval\": null,\n"));
}

#[test]
fn a_change_of_enabled_changes_its_line_only() {
    let mut v = base();
    set(&mut v, "/enabled", json!(false));
    let bytes = check(&v).unwrap().alert.bytes().to_vec();
    // A change of `enabled` to `false` adds one byte (22.23).
    assert_eq!(bytes.len(), FIXTURE.len() + 1);
    let old: Vec<&[u8]> = FIXTURE.split(|b| *b == b'\n').collect();
    let new: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    let changed: Vec<usize> = (0..old.len()).filter(|&i| old[i] != new[i]).collect();
    assert_eq!(changed, [4]);
    assert_eq!(new[4], b"  \"enabled\": false,");
    assert_eq!(old[4], b"  \"enabled\": true,");
}

#[test]
fn the_numbers_of_the_levels_follow_rule_9_of_4_38() {
    let mut v = base();
    set(&mut v, "/expressions/2/steps", json!([lv("warning", "above", &[5.0]), lv("critical", "above", &[1e21])]));
    set(&mut v, "/expressions/2/steps/0/values/0", serde_json::from_str("5.000").unwrap());
    let text = String::from_utf8(check(&v).unwrap().alert.bytes().to_vec()).unwrap();
    assert!(text.contains("            5\n"), "{text}");
    assert!(text.contains("            1e+21\n"), "{text}");
}

// ------------------------------------------------------------------ the steps of 22.4

fn one(bytes: &[u8]) -> (ErrorCode, String) {
    let e = validate_alert(bytes, Some(&location()), &Config::read()).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    (e[0].code, e[0].pointer.clone())
}

#[test]
fn steps_2_to_4_stop_at_their_first_error() {
    // Step 2: the size, the encoding and the byte order mark.
    let big = vec![b' '; MAX_ALERT_BYTES + 1];
    assert_eq!(one(&big).0, ErrorCode::TooLarge);
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(FIXTURE);
    assert_eq!(one(&bom).0, ErrorCode::Encoding);
    assert_eq!(one(b"{\"title\": \"\xFF\"}").0, ErrorCode::Encoding);
    // Step 3: the JSON, the depth and a duplicate member.
    assert_eq!(one(b"{\"uid\": ").0, ErrorCode::Syntax);
    assert_eq!(one(b"{\"uid\": \"a\", \"uid\": \"b\"}").0, ErrorCode::DuplicateMember);
    let deep = format!("{{\"format_version\": 1, \"x\": {}1{}}}", "[".repeat(40), "]".repeat(40));
    assert_eq!(one(deep.as_bytes()).0, ErrorCode::TooDeep);
    // Step 4: an absent format, another format, and a text.
    assert_eq!(one(b"{\"uid\": \"api-errors\"}"), (ErrorCode::FormatVersion, "/format_version".to_owned()));
    assert_eq!(one(b"{\"format_version\": 0}").0, ErrorCode::FormatVersion);
    assert_eq!(one(b"{\"format_version\": \"1\"}").0, ErrorCode::FormatVersion);
    // A dashboard of format 3 is not an alert of format 1.
    assert_eq!(one(b"{\"format_version\": 3}").0, ErrorCode::FormatVersion);
}

#[test]
fn a_document_of_more_than_one_mib_is_too_large_even_when_a_dashboard_could_hold_it() {
    let mut v = base();
    // A valid SQL text with a long comment: more than 1 MiB in all, less than the 4 MiB of a dashboard.
    set(&mut v, "/queries/0/sql/1", json!(format!("FROM http_log -- {}", "x".repeat(200_000))));
    for i in 0..6 {
        let mut q = v.pointer("/queries/0").unwrap().clone();
        q["ref"] = json!(format!("Q{i}"));
        add(&mut v, &format!("/queries/{}", i + 2), q);
    }
    let bytes = serde_json::to_vec(&v).unwrap();
    assert!(bytes.len() > MAX_ALERT_BYTES && bytes.len() < MAX_DOCUMENT_BYTES);
    assert_eq!(one(&bytes), (ErrorCode::TooLarge, String::new()));
}

#[test]
fn step_9_refuses_canonical_bytes_above_the_limit() {
    // 131,072 lines of one character: the input fits in 1 MiB, the canonical form with its indentation does not.
    let mut v = base();
    set(&mut v, "/queries/0/sql", json!(vec!["a"; 131_072]));
    let bytes = serde_json::to_vec(&v).unwrap();
    assert!(bytes.len() <= MAX_ALERT_BYTES);
    // The class S checks alone, so that the checks of the kind of the source do not stop first.
    let e = read_stored_alert(&bytes, Some(&location())).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::TooLarge, ""));
    assert!(e[0].message.starts_with("canonical alert must have at most 1048576 bytes"), "{}", e[0].message);
}

#[test]
fn the_uid_must_equal_the_location() {
    let other = Uid::parse("other").unwrap();
    let e = validate_alert(FIXTURE, Some(&other), &Config::read()).unwrap_err();
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::UidMismatch, "/uid"));
    assert!(validate_alert(FIXTURE, None, &Config::read()).is_ok());
}

#[test]
fn the_list_stops_at_max_errors() {
    let mut v = base();
    for i in 0..300 {
        add(&mut v, &format!("/x{i:03}"), json!(1));
    }
    let e = check(&v).unwrap_err();
    assert_eq!(e.len(), MAX_ERRORS);
    assert_eq!(e[MAX_ERRORS - 2].code, ErrorCode::UnknownMember);
    assert_eq!(e[MAX_ERRORS - 1].code, ErrorCode::TooManyErrors);
}

#[test]
fn the_class_c_checks_run_only_after_a_valid_class_s() {
    // A class S error hides the class C errors of the same alert (22.4, rule 3).
    let mut v = base();
    set(&mut v, "/every", json!("20s"));
    set(&mut v, "/title", json!(""));
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/title".to_owned(), None)]);
}

#[test]
fn the_class_c_errors_come_in_the_order_of_the_document() {
    let mut v = base();
    set(&mut v, "/queries/1/source", json!("nope"));
    set(&mut v, "/queries/0/sql/2", json!("WHERE $__timeFilter(ts) AND service = '$service'"));
    add(&mut v, "/queries/0/instant", json!(true));
    set(&mut v, "/every", json!("10s"));
    set(&mut v, "/notify/0/channels", json!(["ops-pager"]));
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [
        ("not_permitted", "/queries/0/sql/2"),
        ("not_permitted", "/queries/0/instant"),
        ("bad_reference", "/queries/1/source"),
        ("out_of_range", "/every"),
        ("bad_reference", "/notify/0/channels/0"),
    ];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

#[test]
fn the_warnings_of_the_kind_stay_warnings() {
    // A3: warning 3 of 7.18 (FINAL) stays a warning in an alert.
    let mut v = base();
    set(&mut v, "/queries/0/sql/1", json!("FROM http_log FINAL"));
    let valid = check(&v).unwrap();
    assert_eq!(valid.warnings.len(), 1, "{:?}", valid.warnings);
    assert_eq!(valid.warnings[0].pointer, "/queries/0/sql/1");
}

#[test]
fn the_leader_runs_the_class_c_checks_and_the_folder_check() {
    let alert = read_stored_alert(FIXTURE, Some(&location())).unwrap().alert;
    assert_eq!(check_class_c(alert.alert(), &Config::read()), (Vec::new(), Vec::new()));
    struct Strict;
    impl AlertConfig for Strict {
        fn source(&self, _: &str) -> Option<SourceChecks<'_>> {
            Some(SourceChecks::Sql(Dialect::Postgres))
        }
        fn channel(&self, _: &str) -> Option<ChannelFacts> {
            Some(ChannelFacts { kind: ChannelType::Webhook, role: ChannelRole::Fixed })
        }
        fn min_interval_ms(&self) -> u64 {
            120_000
        }
    }
    let (errors, _) = check_class_c(alert.alert(), &Strict);
    let pointers: Vec<&str> = errors.iter().map(|e| e.pointer.as_str()).collect();
    // The ClickHouse text and the PromQL text break the dialect `postgres`, `instant` needs a `prometheus` source, and
    // `every` is below the key.
    assert!(pointers.contains(&"/queries/1/instant") && pointers.contains(&"/every"), "{errors:#?}");
    let e = folder_gone("api");
    assert_eq!((e.code, e.pointer.as_str()), (ErrorCode::BadReference, ""));
}

// ------------------------------------------------------------------ the member rules of 22.2

#[test]
fn the_title_rules() {
    for (title, code) in [
        ("", ErrorCode::OutOfRange),
        (" leading", ErrorCode::BadFormat),
        ("trailing ", ErrorCode::BadFormat),
        ("a\tb", ErrorCode::BadFormat),
        ("a\u{202e}b", ErrorCode::BadFormat),
        ("a<b>c", ErrorCode::BadFormat),
        ("a\u{200b}b", ErrorCode::BadFormat),
    ] {
        let mut v = base();
        set(&mut v, "/title", json!(title));
        assert_eq!(errors(&v), [(code.as_str().to_owned(), "/title".to_owned(), None)], "{title:?}");
    }
    let mut v = base();
    set(&mut v, "/title", json!("é".repeat(128)));
    assert!(check(&v).is_ok());
    set(&mut v, "/title", json!("é".repeat(129)));
    assert_eq!(errors(&v)[0].0, "out_of_range");
    set(&mut v, "/title", json!("a < b"));
    assert!(check(&v).is_ok());
}

#[test]
fn the_unit_rules() {
    for (unit, ok) in
        [("percent", true), ("suffix: req", true), ("prefix:<b>", false), ("suffix:\u{2066}x", false), ("bogus", false)]
    {
        let mut v = base();
        set(&mut v, "/unit", json!(unit));
        assert_eq!(check(&v).is_ok(), ok, "{unit}");
    }
}

#[test]
fn the_durations_of_the_top_level() {
    for (pointer, value, code) in [
        ("/every", "1d", None),
        ("/every", "7d", None),
        ("/every", "8d", Some("out_of_range")),
        ("/every", "999ms", Some("out_of_range")),
        ("/every", "1w", Some("bad_format")),
        ("/fire_after", "7d", None),
        ("/fire_after", "500ms", Some("out_of_range")),
        ("/keep_firing_for", "0s", Some("bad_format")),
        ("/keep_firing_for", "1s", None),
    ] {
        let mut v = base();
        set(&mut v, pointer, json!(value));
        let got: Vec<String> = errors(&v).into_iter().map(|(c, _, _)| c).collect();
        let want: Vec<String> = code.into_iter().map(str::to_owned).collect();
        assert_eq!(got, want, "{pointer} = {value}");
    }
}

#[test]
fn the_notify_rules() {
    let cases: [(Value, Expect); 7] = [
        (json!([{"after": "0m", "channels": ["ops-telegram"]}]), &[]),
        (json!([]), &[("out_of_range", "/notify", None)]),
        (
            json!([{"after": "0m", "channels": ["ops-telegram"]}, {"after": "30s", "channels": ["portal-oncall"]}]),
            &[("out_of_range", "/notify/1/after", None)],
        ),
        (
            json!([{"after": "0m", "channels": ["ops-telegram"]}, {"after": "0m", "channels": ["portal-oncall"]}]),
            &[("bad_format", "/notify/1/after", None)],
        ),
        (
            json!([
                {"after": "0m", "channels": ["ops-telegram"]},
                {"after": "1h", "channels": ["portal-oncall"]},
                {"after": "30m", "channels": ["x"]}
            ]),
            &[("out_of_range", "/notify/2/after", None)],
        ),
        (
            json!([{"after": "0m", "channels": ["ops-telegram", "Bad"]}]),
            &[("bad_format", "/notify/0/channels/1", None)],
        ),
        (json!([{"after": "0m", "channels": []}]), &[("out_of_range", "/notify/0/channels", None)]),
    ];
    for (notify, want) in cases {
        let mut v = base();
        set(&mut v, "/notify", notify.clone());
        let want: Vec<(String, String, Option<u32>)> =
            want.iter().map(|(c, p, col)| ((*c).to_owned(), (*p).to_owned(), *col)).collect();
        let got: Vec<_> = errors(&v).into_iter().filter(|(c, _, _)| c != "bad_reference").collect();
        assert_eq!(got, want, "{notify}");
    }
    // Nine channels in one step, and five steps.
    let mut v = base();
    let nine: Vec<String> = (0..9).map(|i| format!("c{i}")).collect();
    set(&mut v, "/notify/0/channels", json!(nine));
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/notify/0/channels".to_owned(), None)]);
    let mut v = base();
    let steps: Vec<Value> = (0..5)
        .map(
            |i| json!({"after": if i == 0 { "0m".to_owned() } else { format!("{i}h") }, "channels": [format!("c{i}")]}),
        )
        .collect();
    set(&mut v, "/notify", json!(steps));
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/notify".to_owned(), None)]);
}

#[test]
fn the_counts_of_queries_and_expressions() {
    let mut v = base();
    set(&mut v, "/queries", json!([]));
    assert_eq!(errors(&v)[0], ("out_of_range".to_owned(), "/queries".to_owned(), None));
    let mut v = base();
    let q = v.pointer("/queries/1").unwrap().clone();
    for i in 2..=MAX_ALERT_QUERIES {
        let mut g = q.clone();
        g["ref"] = json!(format!("G{i}"));
        add(&mut v, &format!("/queries/{i}"), g);
    }
    assert_eq!(errors(&v), [("out_of_range".to_owned(), "/queries".to_owned(), None)]);
    let mut v = base();
    set(&mut v, "/expressions", json!(vec![json!({}); MAX_ALERT_EXPRESSIONS + 1]));
    assert_eq!(errors(&v)[0], ("out_of_range".to_owned(), "/expressions".to_owned(), None));
    // No expression: the condition names no ref, and the queries feed nothing.
    let mut v = base();
    set(&mut v, "/expressions", json!([]));
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [("bad_reference", "/condition"), ("not_used", "/queries/0/ref"), ("not_used", "/queries/1/ref")];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

#[test]
fn an_alert_query_refuses_hide_time_override_and_reads_its_members_in_table_order() {
    let mut v = base();
    add(&mut v, "/queries/0/hide_time_override", json!(false));
    add(&mut v, "/queries/0/reuse", json!({}));
    remove(&mut v, "/queries/0/time_from");
    remove(&mut v, "/queries/0/source");
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    // The missing members in table order, then the other members in input order (sorted here by the JSON writer).
    let want = [
        ("missing_member", "/queries/0/source"),
        ("missing_member", "/queries/0/time_from"),
        ("not_permitted", "/queries/0/hide_time_override"),
        ("unknown_member", "/queries/0/reuse"),
    ];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

#[test]
fn the_static_types_of_23_21() {
    // A Math with one `$REF` of the type `series` is a `series`: the Threshold then refuses it.
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!("$C * ($B == 1) + $A"));
    assert_eq!(errors(&v), [("wrong_type".to_owned(), "/expressions/2/input".to_owned(), None)]);
    // A Reduce of a `numbers` ref is a save error.
    let mut v = base();
    set(&mut v, "/expressions/0/input", json!("B"));
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [("wrong_type", "/expressions/0/input"), ("not_used", "/queries/0/ref")];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
    // A query with a bad format has no known type: the check against it gives no second error.
    let mut v = base();
    set(&mut v, "/queries/0/format", json!("wide"));
    assert_eq!(errors(&v), [("bad_format".to_owned(), "/queries/0/format".to_owned(), None)]);
}

/// Gives the message of each error, with its code and pointer.
fn messages(v: &Value) -> Vec<(String, String, String)> {
    match check(v) {
        Ok(_) => Vec::new(),
        Err(e) => e.into_iter().map(|e| (e.code.as_str().to_owned(), e.pointer, e.message)).collect(),
    }
}

#[test]
fn the_message_of_wrong_type_names_the_ref_what_it_is_and_the_type_that_it_gives() {
    // A Reduce of a table query: the ref B, "a table query" and the type `numbers`. The code and the pointer do not change.
    let mut v = base();
    set(&mut v, "/expressions/0/input", json!("B"));
    let got: Vec<_> = messages(&v).into_iter().filter(|(c, ..)| c == "wrong_type").collect();
    assert_eq!(
        got,
        [(
            "wrong_type".to_owned(),
            "/expressions/0/input".to_owned(),
            "input must name a ref of the type series; ref \"B\" is a table query, which gives numbers. A time series query gives series.".to_owned()
        )]
    );
    // A Threshold of a time series query: the ref A, "a time series query" and the type `series`.
    let mut v = base();
    set(&mut v, "/expressions/2/input", json!("A"));
    let got: Vec<_> = messages(&v).into_iter().filter(|(c, ..)| c == "wrong_type").collect();
    assert_eq!(
        got,
        [(
            "wrong_type".to_owned(),
            "/expressions/2/input".to_owned(),
            "input must name a ref of the type numbers; ref \"A\" is a time series query, which gives series. A table query and a Reduce give numbers.".to_owned()
        )]
    );
    // A Reduce of an expression: the message says what the ref is.
    let mut v = base();
    set(&mut v, "/expressions/0/input", json!("B"));
    add(
        &mut v,
        "/expressions/3",
        json!({"ref": "F", "kind": "reduce", "input": "C", "function": "last", "mode": "strict"}),
    );
    let got = messages(&v);
    assert!(
        got.iter().any(|(c, p, m)| c == "wrong_type"
            && p == "/expressions/3/input"
            && m.contains("ref \"C\" is a Reduce, which gives numbers")),
        "{got:?}"
    );
}

#[test]
fn a_math_text_with_no_ref_and_an_empty_text() {
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!("1 + 1"));
    // The text reads no ref, so B feeds nothing. C is read by no expression now.
    let got = errors(&v);
    assert_eq!(got[0], ("bad_format".to_owned(), "/expressions/1/expression".to_owned(), Some(1)));
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!(""));
    assert_eq!(errors(&v)[0], ("out_of_range".to_owned(), "/expressions/1/expression".to_owned(), None));
    let mut v = base();
    set(&mut v, "/expressions/1/expression", json!(5));
    assert_eq!(errors(&v)[0], ("wrong_type".to_owned(), "/expressions/1/expression".to_owned(), None));
}

#[test]
fn the_levels_of_the_table_of_23_19() {
    // The level under, the level above it, and the expected code and member of the level above it.
    type Case = (Value, Value, Option<(&'static str, &'static str)>);
    let cases: [Case; 12] = [
        (lv("warning", "above", &[20.0]), lv("critical", "above", &[50.0]), None),
        (lv("warning", "above", &[20.0]), lv("critical", "above", &[20.0]), Some(("not_stricter", "values"))),
        (lv("info", "below", &[10.0]), lv("warning", "below", &[5.0]), None),
        (lv("warning", "within", &[0.0, 100.0]), lv("critical", "within", &[40.0, 60.0]), None),
        (lv("warning", "within", &[0.0, 100.0]), lv("critical", "within", &[0.0, 60.0]), None),
        (
            lv("warning", "within", &[0.0, 100.0]),
            lv("critical", "within", &[0.0, 100.0]),
            Some(("not_stricter", "values")),
        ),
        (
            lv("warning", "within", &[0.0, 100.0]),
            lv("critical", "within", &[-10.0, 60.0]),
            Some(("not_stricter", "values")),
        ),
        (lv("warning", "outside", &[10.0, 90.0]), lv("critical", "outside", &[0.0, 100.0]), None),
        (
            lv("warning", "outside", &[10.0, 90.0]),
            lv("critical", "outside", &[20.0, 80.0]),
            Some(("not_stricter", "values")),
        ),
        (lv("critical", "above", &[5.0]), lv("warning", "above", &[20.0]), Some(("not_ordered", "severity"))),
        (lv("warning", "above", &[5.0]), lv("warning", "above", &[20.0]), Some(("not_unique", "severity"))),
        (lv("warning", "above", &[5.0]), lv("critical", "below", &[1.0]), Some(("mixed_direction", "is"))),
    ];
    for (low, high, want) in cases {
        let mut v = base();
        set(&mut v, "/expressions/2/steps", json!([low.clone(), high.clone()]));
        let want: Vec<(String, String, Option<u32>)> =
            want.into_iter().map(|(c, m)| (c.to_owned(), format!("/expressions/2/steps/1/{m}"), None)).collect();
        assert_eq!(errors(&v), want, "{low} then {high}");
    }
    // Three levels: the level under a level is the nearest earlier level that passed its member checks.
    let mut v = base();
    let levels =
        [lv("info", "above", &[1.0]), lv("warning", "above", &["x".len() as f64]), lv("critical", "above", &[3.0])];
    set(&mut v, "/expressions/2/steps", json!(levels));
    set(&mut v, "/expressions/2/steps/1/values/0", json!("x"));
    assert_eq!(errors(&v), [("wrong_type".to_owned(), "/expressions/2/steps/1/values/0".to_owned(), None)]);
    // A level with no member.
    let mut v = base();
    set(&mut v, "/expressions/2/steps/0", json!({}));
    let got: Vec<String> = errors(&v).into_iter().map(|(_, p, _)| p).collect();
    assert_eq!(got, ["/expressions/2/steps/0/severity", "/expressions/2/steps/0/is", "/expressions/2/steps/0/values"]);
}

#[test]
fn the_resample_window_and_the_reduce_function_of_a_resample() {
    let mut v = base();
    let r = json!({"ref": "C", "kind": "resample", "input": "A", "window": "1d", "function": "last"});
    set(&mut v, "/expressions/0", r);
    let r2 = json!({"ref": "R", "kind": "reduce", "input": "C", "function": "max", "mode": "strict"});
    add(&mut v, "/expressions/3", r2);
    // C is a `series` now, so D is a `series`; E refuses it. R reads C, and R itself feeds nothing.
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [("wrong_type", "/expressions/2/input"), ("not_used", "/expressions/3/ref")];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
    let mut v = base();
    set(
        &mut v,
        "/expressions/0",
        json!({"ref": "C", "kind": "resample", "input": "A", "window": "2d", "function": "x"}),
    );
    let got: Vec<(String, String)> = errors(&v).into_iter().map(|(c, p, _)| (c, p)).collect();
    let want = [
        ("out_of_range", "/expressions/0/window"),
        ("bad_format", "/expressions/0/function"),
        ("wrong_type", "/expressions/2/input"),
    ];
    assert_eq!(got, want.map(|(c, p)| (c.to_owned(), p.to_owned())));
}

// ------------------------------------------------------------------ the reader chain of 22.8

#[test]
fn the_reader_chain_reads_the_formats_1_and_2_and_refuses_a_later_format() {
    let stored = read_stored_alert(FIXTURE, Some(&location())).unwrap();
    assert_eq!(stored.format, 1);
    assert_eq!(stored.alert.bytes(), FIXTURE);
    // A document of format 2 needs a destination (22.8 rule 4): the format 2 with texts only is `bad_format`.
    let mut v = base();
    set(&mut v, "/format_version", json!(2));
    let e = read_stored_alert(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
    assert_eq!(e.len(), 1);
    assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::BadFormat, "/format_version"));
    // The formats 0 and 3 are not loadable.
    for format in [0, 3] {
        set(&mut v, "/format_version", json!(format));
        let e = read_stored_alert(&serde_json::to_vec(&v).unwrap(), None).unwrap_err();
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].code, e[0].pointer.as_str()), (ErrorCode::FormatVersion, "/format_version"));
        assert_eq!(e[0].message, format!("not loadable: format {format}"));
    }
}

const DESTINATION_FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/alerts/api-errors-destination.alert.json");

#[test]
fn the_format_2_fixture_is_valid_canonical_and_format_2() {
    let stored = read_stored_alert(DESTINATION_FIXTURE, Some(&location())).unwrap();
    assert_eq!(stored.format, 2);
    assert_eq!(stored.alert.format_version(), 2);
    assert_eq!(stored.alert.bytes(), DESTINATION_FIXTURE);
    let a = stored.alert.alert();
    assert_eq!(a.format_version(), 2);
    let item = &a.notify[0].channels[0];
    assert_eq!(
        (item.channel(), item.to(), item.label()),
        ("team-discord", Some("1103456789012345678"), Some("Ops \u{203a} #api-alerts"))
    );
    assert_eq!(a.message.as_deref(), Some("{{title}} is {{word}} ({{level}})"));
    assert_eq!(a.series_line.as_deref(), Some("{{key}} = {{value}}"));
    // The class C checks hold with the bot of the configuration of 23.27.
    let config = Config::read();
    assert!(validate_alert(DESTINATION_FIXTURE, Some(&location()), &config).is_ok());
    // The same document with `format_version` 1 gives `bad_format` at the item (22.8 rule 4).
    let mut v: Value = serde_json::from_slice(DESTINATION_FIXTURE).unwrap();
    set(&mut v, "/format_version", json!(1));
    assert_eq!(errors(&v), [("bad_format".to_owned(), "/notify/0/channels/0".to_owned(), None)]);
    // The same document with a text item only and `format_version` 2 gives `bad_format` at `/format_version`.
    let mut v: Value = serde_json::from_slice(DESTINATION_FIXTURE).unwrap();
    set(&mut v, "/notify/0/channels", json!(["ops-telegram"]));
    assert_eq!(errors(&v), [("bad_format".to_owned(), "/format_version".to_owned(), None)]);
    // The writer gives the lowest format that holds the document: the same alert with texts only writes format 1.
    set(&mut v, "/format_version", json!(1));
    let ok = check(&v).unwrap();
    assert_eq!(ok.alert.format_version(), 1);
    assert!(String::from_utf8(ok.alert.bytes().to_vec()).unwrap().contains("\"format_version\": 1,"));
    // A message and a series line are valid in format 1 (22.8 rule 8) and the writer keeps them last.
    let text = String::from_utf8(ok.alert.bytes().to_vec()).unwrap();
    assert!(text.ends_with(
        "  ],\n  \"message\": \"{{title}} is {{word}} ({{level}})\",\n  \"series_line\": \"{{key}} = {{value}}\"\n}\n"
    ));
}

/// The result of a document that adds a destination to the step 1 of the base alert, as (code, pointer, line,
/// column).
fn run(patch: &[Value]) -> Vec<(String, String, Option<u32>, Option<u32>)> {
    let mut v = base();
    apply(&mut v, &Value::Array(patch.to_vec()), "variant");
    match check(&v) {
        Ok(_) => Vec::new(),
        Err(e) => e.into_iter().map(|e| (e.code.as_str().to_owned(), e.pointer, e.line, e.column)).collect(),
    }
}

fn op(kind: &str, path: &str, value: Value) -> Value {
    json!({"op": kind, "path": path, "value": value})
}

/// The variants of the vectors AL-V57 to AL-V76 that the file of 32.3 cannot hold: one patch for each id.
#[test]
fn the_variants_of_the_vectors_of_destinations_and_templates() {
    let f2 = op("replace", "/format_version", json!(2));
    let dest = |channel: &str, to: &str| json!({"channel": channel, "to": to});
    let item = |value: Value| op("add", "/notify/0/channels/1", value);
    let e = |code: &str, pointer: &str| (code.to_owned(), pointer.to_owned(), None, None);
    let valid: Vec<(String, String, Option<u32>, Option<u32>)> = Vec::new();

    // AL-V61: a public name, then a letter.
    assert_eq!(run(&[f2.clone(), item(dest("chat-bot", "12a"))]), [e("bad_format", "/notify/0/channels/1/to")]);
    // The form of the type: a Discord id has no sign, a Telegram id can have one. 20 digits at most.
    assert_eq!(run(&[f2.clone(), item(dest("team-discord", "-5"))]), [e("bad_format", "/notify/0/channels/1/to")]);
    assert_eq!(run(&[f2.clone(), item(dest("chat-bot", "-1001234567890"))]), valid);
    assert_eq!(
        run(&[f2.clone(), item(dest("chat-bot", &"9".repeat(21)))]),
        [e("bad_format", "/notify/0/channels/1/to")]
    );
    assert_eq!(run(&[f2.clone(), item(dest("chat-bot", &"9".repeat(20)))]), valid);
    assert_eq!(run(&[f2.clone(), item(dest("chat-bot", ""))]), [e("bad_format", "/notify/0/channels/1/to")]);
    // AL-V64: the same object in step 2.
    let twice = [f2.clone(), item(dest("chat-bot", "311")), op("add", "/notify/1/channels/1", dest("chat-bot", "311"))];
    assert_eq!(run(&twice), [e("not_unique", "/notify/1/channels/1")]);
    // Two destinations of one bot with two ids are two pairs.
    assert_eq!(
        run(&[f2.clone(), item(dest("chat-bot", "311")), op("add", "/notify/0/channels/2", dest("chat-bot", "312"))]),
        valid
    );
    // AL-V65 in the other order: the destination after the text item of the same channel name.
    let both = [f2.clone(), op("replace", "/notify/0/channels", json!(["ops-telegram", "chat-bot"]))];
    assert_eq!(run(&both), [e("bad_format", "/format_version")]);
    // A text item in two steps is `not_unique` (22.2 rule 3).
    assert_eq!(
        run(&[op("add", "/notify/1/channels/1", json!("ops-telegram"))]),
        [e("not_unique", "/notify/1/channels/1")]
    );
    // AL-V66: a label of 101 characters, 0 characters, null.
    let label = |v: Value| run(&[f2.clone(), item(json!({"channel": "chat-bot", "to": "311", "label": v}))]);
    assert_eq!(label(json!("a".repeat(101))), [e("out_of_range", "/notify/0/channels/1/label")]);
    assert_eq!(label(json!("")), [e("out_of_range", "/notify/0/channels/1/label")]);
    assert_eq!(label(Value::Null), [e("wrong_type", "/notify/0/channels/1/label")]);
    assert_eq!(label(json!(" lead")), [e("bad_format", "/notify/0/channels/1/label")]);
    assert_eq!(label(json!("trail ")), [e("bad_format", "/notify/0/channels/1/label")]);
    assert_eq!(label(json!("tab\there")), [e("bad_format", "/notify/0/channels/1/label")]);
    assert_eq!(label(json!("Ops \u{203a} #incidents")), valid);
    // AL-V68: a series line with an open `{{`.
    assert_eq!(
        run(&[op("add", "/series_line", json!("{{title}}x{{"))]),
        [("bad_format".to_owned(), "/series_line".to_owned(), Some(1), Some(11))]
    );
    // AL-V67: line and column of a fault on the second line of a message.
    assert_eq!(
        run(&[op("add", "/message", json!("a\n b {{lag}}"))]),
        [("bad_format".to_owned(), "/message".to_owned(), Some(2), Some(4))]
    );
    // AL-V69: 501 characters and 201 characters.
    assert_eq!(run(&[op("add", "/message", json!("a".repeat(501)))]), [e("out_of_range", "/message")]);
    assert_eq!(run(&[op("add", "/series_line", json!("a".repeat(200)))]), valid);
    assert_eq!(run(&[op("add", "/series_line", json!("a".repeat(201)))]), [e("out_of_range", "/series_line")]);
    // AL-V70: an empty text, null, a TAB, an LF. Only `message` can hold an LF.
    assert_eq!(run(&[op("add", "/series_line", json!(""))]), [e("out_of_range", "/series_line")]);
    assert_eq!(run(&[op("add", "/message", Value::Null)]), [e("wrong_type", "/message")]);
    assert_eq!(run(&[op("add", "/message", json!("a\tb"))]), [e("bad_format", "/message")]);
    assert_eq!(run(&[op("add", "/message", json!("a\nb"))]), valid);
    assert_eq!(run(&[op("add", "/series_line", json!("a\nb"))]), [e("bad_format", "/series_line")]);
    // AL-V71: a text item that names a bot is not permitted. A block with a lock is a fixed channel (28.1 rule 3):
    // a text item that names it is valid, and a destination in it is refused (AL-V63).
    assert_eq!(run(&[item(json!("chat-bot"))]), [e("not_permitted", "/notify/0/channels/1")]);
    assert_eq!(run(&[item(json!("team-discord"))]), [e("not_permitted", "/notify/0/channels/1")]);
    assert_eq!(run(&[item(json!("locked-bot")), item_at(2, json!("billing-webhook"))]), valid);
    assert_eq!(run(&[item(json!("gone"))]), [e("bad_reference", "/notify/0/channels/1")]);
    assert_eq!(run(&[f2.clone(), item(dest("gone", "311"))]), [e("bad_reference", "/notify/0/channels/1/channel")]);
    // AL-V73 to AL-V76 with the second variant of each.
    let discord = |m: Value| [f2.clone(), op("replace", "/notify/0/channels/0", dest("team-discord", "311")), m];
    let five = ["{{title}}"; 5].join(" ");
    assert_eq!(
        run(&discord(op("add", "/message", json!(format!("{five}{}", "x".repeat(216)))))),
        [e("out_of_range", "/message")]
    );
    assert_eq!(
        run(&[
            f2.clone(),
            op("replace", "/notify/0/channels/0", dest("team-discord", "311")),
            op("add", "/series_line", json!("{{key}} {{key}} {{key}}"))
        ])[0]
            .1,
        "/series_line"
    );
    assert_eq!(run(&[op("add", "/series_line", json!("{{key}} {{key}} {{key}}"))]), valid);
    // Each error has its message with the figures of 28.3 rule 28.
    let mut v = base();
    let eight = op("add", "/message", json!(["{{title}}"; 8].join(" ")));
    apply(&mut v, &Value::Array(discord(eight).to_vec()), "x");
    let errs = check(&v).unwrap_err();
    assert_eq!(
        errs[0].message,
        "the longest text is 2,556 units, above the limit 2,000 of the channel team-discord (discord)"
    );
    // AL-V76 message.
    apply_in_place(&mut v, "/message");
    let errs = check(&v).unwrap_err();
    assert_eq!(
        errs[0].message,
        "the longest text is 3,074 units, above the limit 2,000 of the channel team-discord (discord)"
    );
}

fn item_at(i: usize, value: Value) -> Value {
    op("add", &format!("/notify/0/channels/{i}"), value)
}

/// Replaces the member `message` of `v` by a `series_line` of three keys (AL-V76).
fn apply_in_place(v: &mut Value, message: &str) {
    remove(v, message);
    add(v, "/series_line", json!("{{key}} {{key}} {{key}}"));
}

#[test]
fn a_stored_alert_needs_the_class_s_checks_only() {
    // A source and a channel that the configuration does not declare: the stored alert stays a valid document (22.5).
    let mut v = base();
    set(&mut v, "/queries/0/source", json!("gone"));
    set(&mut v, "/notify/1/channels", json!(["gone"]));
    set(&mut v, "/every", json!("1s"));
    let bytes = serde_json::to_vec(&v).unwrap();
    assert!(read_stored_alert(&bytes, None).is_ok());
    assert!(validate_alert(&bytes, None, &Config::read()).is_err());
}

// ------------------------------------------------------------------ the limits of 22.22 and 23.23

/// Gives the number of the row `| \`NAME\` | value |` of the specification.
fn spec_value(name: &str) -> usize {
    let row = SPEC
        .lines()
        .find(|l| l.starts_with(&format!("| `{name}` |")))
        .unwrap_or_else(|| panic!("{name} has no row in 22.22 or 23.23"));
    let cell = row.split('|').nth(2).unwrap().trim();
    cell.split(' ').next().unwrap().replace(',', "").parse().unwrap()
}

#[test]
fn the_constants_equal_the_tables_of_22_22_and_23_23() {
    for (name, value) in [
        ("MAX_ALERT_BYTES", MAX_ALERT_BYTES),
        ("MAX_ALERT_QUERIES", MAX_ALERT_QUERIES),
        ("MAX_ALERT_EXPRESSIONS", MAX_ALERT_EXPRESSIONS),
        ("MAX_MATH_BYTES", MAX_MATH_BYTES),
        ("MAX_MATH_TOKENS", MAX_MATH_TOKENS),
        ("MAX_MATH_DEPTH", MAX_MATH_DEPTH),
        ("MAX_ALERT_LEVELS", MAX_ALERT_LEVELS),
        ("MAX_NOTIFY_STEPS", MAX_NOTIFY_STEPS),
        ("MAX_STEP_CHANNELS", MAX_STEP_CHANNELS),
        ("ALERT_FORMAT_VERSION", ALERT_FORMAT_VERSION as usize),
    ] {
        assert_eq!(spec_value(name), value, "{name}");
    }
    assert_eq!(MAX_ALERT_QUERIES, MAX_QUERIES_PER_PANEL);
    assert_eq!(MAX_MATH_DEPTH, MAX_JSON_DEPTH);
    assert_eq!(hune_core::alert::MAX_ALERT_TITLE_CHARS, 128);
}

#[test]
fn a_create_refuses_the_words_of_the_routes_after_step_9() {
    for word in ["validate", "dry-run", "run-query"] {
        let mut v = base();
        set(&mut v, "/uid", json!(word));
        let bytes = serde_json::to_vec(&v).unwrap();
        // The document is valid: the refusal comes after step 9, at a create only (22.4, rule 6).
        let alert = validate_alert(&bytes, None, &Config::read()).unwrap().alert;
        let e = create_uid_fault(alert.uid()).expect(word);
        assert_eq!((e.code, e.pointer.as_str()), (ErrorCode::NotPermitted, "/uid"));
    }
    assert_eq!(create_uid_fault(&location()), None);
}

// ------------------------------------------------------------------ one query alone (30.12a)

/// The query `i` of the fixture alert, as the bytes of the member `query` of the body of the route "run query".
fn query_bytes(v: &Value, i: usize) -> Vec<u8> {
    serde_json::to_vec(&v["queries"][i]).unwrap()
}

#[test]
fn one_query_alone_passes_the_checks_of_its_members_and_needs_no_expression() {
    let v = base();
    // The first query of the fixture is a good query of a declared source.
    let q = hune_core::alert::class_s_query(&query_bytes(&v, 0)).unwrap();
    assert_eq!(q.query_ref, "A");
    assert!(hune_core::alert::class_c_query(&q, &Config::read()).is_empty());
}

#[test]
fn one_query_alone_gives_the_errors_of_the_save_with_the_pointers_of_the_body() {
    let v = base();
    // Class S: the same members and the same codes as in the alert, under `/query`.
    let mut bad = v["queries"][0].clone();
    bad.as_object_mut().unwrap().remove("time_from");
    bad["hide"] = json!(true);
    bad["max_data_points"] = Value::Null;
    let alone = hune_core::alert::class_s_query(&serde_json::to_vec(&bad).unwrap()).unwrap_err();
    let got: Vec<(&str, &str)> = alone.iter().map(|e| (e.code.as_str(), e.pointer.as_str())).collect();
    let mut as_alert = v.clone();
    as_alert["queries"][0] = bad;
    let in_alert: Vec<(String, String)> = errors(&as_alert)
        .into_iter()
        .filter(|(_, p, _)| p.starts_with("/queries/0/"))
        .map(|(c, p, _)| (c, p.replacen("/queries/0", "/query", 1)))
        .collect();
    let got_owned: Vec<(String, String)> = got.iter().map(|(c, p)| ((*c).to_owned(), (*p).to_owned())).collect();
    assert!(!got.is_empty());
    for e in &got_owned {
        assert!(in_alert.contains(e), "{e:?} is not an error of the alert: {in_alert:?}");
    }
    // A query that is not an object, and a text that is not JSON.
    assert_eq!(hune_core::alert::class_s_query(b"[]").unwrap_err()[0].pointer, "/query");
    assert_eq!(hune_core::alert::class_s_query(b"{").unwrap_err()[0].code, ErrorCode::Syntax);
}

#[test]
fn one_query_alone_gives_k1_to_k3_as_the_save_does() {
    let mut v = base();
    // K3: `instant` on a source that is not a `prometheus` source. The message is the message of the save.
    add(&mut v, "/queries/0/instant", json!(true));
    let q = hune_core::alert::class_s_query(&query_bytes(&v, 0)).unwrap();
    let alone = hune_core::alert::class_c_query(&q, &Config::read());
    assert_eq!(alone.len(), 1, "{alone:#?}");
    assert_eq!((alone[0].code, alone[0].pointer.as_str()), (ErrorCode::NotPermitted, "/query/instant"));
    let saved = check(&v).unwrap_err();
    let in_alert = saved.iter().find(|e| e.pointer == "/queries/0/instant").unwrap();
    assert_eq!(alone[0].message, in_alert.message);
    // K1: a source that the configuration does not declare.
    let mut v = base();
    set(&mut v, "/queries/0/source", json!("nowhere"));
    let q = hune_core::alert::class_s_query(&query_bytes(&v, 0)).unwrap();
    let alone = hune_core::alert::class_c_query(&q, &Config::read());
    assert_eq!((alone[0].code, alone[0].pointer.as_str()), (ErrorCode::BadReference, "/query/source"));
    // K2: the text breaks the dialect of the source (a PromQL text on a `postgres` source).
    let mut v = base();
    set(&mut v, "/queries/0/sql", json!(["SELECT $name"]));
    let q = hune_core::alert::class_s_query(&query_bytes(&v, 0)).unwrap();
    let alone = hune_core::alert::class_c_query(&q, &Config::read());
    assert!(alone.iter().any(|e| e.pointer.starts_with("/query/sql/")), "{alone:#?}");
}
