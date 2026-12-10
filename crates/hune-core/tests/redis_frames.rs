// SPDX-License-Identifier: MIT OR Apache-2.0
//! The frames of the kind `redis` (7.84 to 7.86, 7.88) and the counting of 8f.7: the number rule, the reader of
//! INFO with the replies of the three servers, each query type, the value modes, the bounded sets of the walks,
//! and the overflow rules. The golden texts are the JSON of 7.16.

mod redis_common;

use hune_core::frame::{Frame, FrameStats, FrameValue, Kind};
use hune_core::redis::pattern::{KeyPattern, PatternUse};
use hune_core::redis::plan::{HashField, HashFieldType, InfoField, InfoFieldType, InfoPlan, InfoSection};
use hune_core::redis::{
    BuildFault, FrameCaps, HashScanBuilder, Key, KeyColumn, KeyReplies, KeyRowsBuilder, ListBuilder, ListRange,
    SetBuilder, SlowlogBuilder, SlowlogEntry, ValueMode, ZSetBuilder, count_frame, dbsize_frame, hash_fields_frame,
    info_frame, integer_cell, number_cell, parse_info, parse_info_within, slowlog_frame,
};
use redis_common::*;

fn caps(rows: u64, bytes: u64) -> FrameCaps {
    FrameCaps { max_rows: rows, max_result_bytes: bytes, rows_from_ceiling: false }
}

fn roomy() -> FrameCaps {
    caps(1_000, 1 << 20)
}

fn stats() -> FrameStats {
    FrameStats::default()
}

fn key(text: &str) -> Key {
    lists().check(text.as_bytes(), false).unwrap_or_else(|e| panic!("{text}: {e:?}"))
}

fn json(f: &Frame) -> String {
    f.to_json()
}

/// The values of a frame as the JSON text of each column. A number keeps its exact digits.
fn columns(f: &Frame) -> Vec<(String, String, String)> {
    f.columns
        .iter()
        .map(|c| {
            let items: Vec<String> = c
                .values()
                .map(|v| match v {
                    FrameValue::Null => "null".to_owned(),
                    FrameValue::Bool(b) => b.to_string(),
                    FrameValue::Number(d) => d.to_owned(),
                    FrameValue::Text(t) => serde_json::to_string(t).unwrap(),
                })
                .collect();
            (c.name.clone(), c.type_text.clone(), format!("[{}]", items.join(",")))
        })
        .collect()
}

fn cells(f: &Frame, col: usize) -> String {
    columns(f)[col].2.clone()
}

// ---- the number rule (7.88) ----

#[test]
fn the_number_rule() {
    let same =
        ["0", "-0", "7", "-7", "42", "123456789012345", "-123456789012345", "1.5", "-1.5", "0.5", "3.141592653589793"];
    for t in same {
        assert_eq!(number_cell(t.as_bytes()).as_deref(), Some(t), "{t}");
    }
    // The texts of the three servers (spike A8 and the notes of 7.88).
    let doubles = [
        ("0.10000000000000001", "0.1"),
        ("9.9999999999999995e-08", "1e-7"),
        ("1e+20", "1e+20"),
        ("1.2345678912345679e+8", "123456789.12345679"),
        ("1e-7", "1e-7"),
        ("9007199254740992", "9007199254740992.0"),
        ("1234567890123456", "1234567890123456.0"),
        ("-1234567890123456", "-1234567890123456.0"),
        ("1E5", "100000.0"),
        ("-1.5e-3", "-0.0015"),
        ("12345678901234567890", "1.2345678901234567e+19"),
    ];
    for (t, want) in doubles {
        let got = number_cell(t.as_bytes()).unwrap_or_else(|| panic!("{t}"));
        let f: f64 = t.parse().unwrap();
        assert_eq!(got, serde_json::Number::from_f64(f).unwrap().to_string(), "{t}");
        assert_eq!(got, want, "{t}");
    }
    assert_eq!(number_cell(b"nan").as_deref(), Some("\"nan\""));
    assert_eq!(number_cell(b"inf").as_deref(), Some("\"inf\""));
    assert_eq!(number_cell(b"-inf").as_deref(), Some("\"-inf\""));
    let invalid = [
        "", " 1", "1 ", "+1", "01", "-01", "1.", ".5", "0x10", "NaN", "Inf", "-Inf", "+inf", "infinity", "1e", "1e+",
        "e1", "1e999", "-1e999", "--1", "1,5", "1_0", "١٢", "1\n", "nan ", "NAN", "- 1", "1.5.5", "1e5e5", "null",
        "true", "\"1\"",
    ];
    for t in invalid {
        assert_eq!(number_cell(t.as_bytes()), None, "{t:?}");
    }
    assert_eq!(number_cell(&[0xff, 0x31]), None);
    // 1 to 64 bytes.
    assert!(number_cell(format!("1{}", "0".repeat(63)).as_bytes()).is_some());
    assert_eq!(number_cell(format!("1{}", "0".repeat(64)).as_bytes()), None);
    assert_eq!(number_cell(format!("0.{}", "0".repeat(62)).as_bytes()).as_deref(), Some("0.0"));
    assert_eq!(number_cell(format!("0.{}", "0".repeat(63)).as_bytes()), None);
    // The integers of the server follow the rule too: 15 digits keep their digits.
    assert_eq!(integer_cell(i64::MAX), serde_json::Number::from_f64(i64::MAX as f64).unwrap().to_string());
    assert_eq!(integer_cell(999_999_999_999_999), "999999999999999");
    assert_eq!(integer_cell(-5), "-5");
}

// ---- INFO (7.84) ----

// The files hold the replies of the servers with LF line ends (git writes LF on all systems). The reply of a
// server has CR LF: the test puts the CR back.
fn crlf(text: &str) -> Vec<u8> {
    text.replace('\n', "\r\n").into_bytes()
}

fn redis_server() -> Vec<u8> {
    crlf(include_str!("redis_common/info_server_redis.txt"))
}

fn valkey_server() -> Vec<u8> {
    crlf(include_str!("redis_common/info_server_valkey.txt"))
}

fn keydb_server() -> Vec<u8> {
    crlf(include_str!("redis_common/info_server_keydb.txt"))
}

fn info_plan(section: InfoSection, fields: &[(&str, InfoFieldType)]) -> InfoPlan {
    InfoPlan {
        section,
        fields: (!fields.is_empty())
            .then(|| fields.iter().map(|(f, t)| InfoField { field: (*f).to_owned(), field_type: *t }).collect()),
    }
}

#[test]
fn the_info_reader_reads_the_replies_of_the_three_servers() {
    for (name, reply, version) in
        [("redis", redis_server(), "8.12.0"), ("valkey", valkey_server(), "7.2.4"), ("keydb", keydb_server(), "6.3.4")]
    {
        let entries = parse_info(InfoSection::Server, &reply).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        // The header line is skipped; the fields keep the order of the reply.
        assert_eq!(entries[0].name, "redis_version", "{name}");
        assert_eq!(entries[0].value, version.as_bytes(), "{name}");
        assert!(entries.iter().all(|e| !e.name.starts_with('#')));
        let count = String::from_utf8_lossy(&reply).lines().filter(|l| !l.is_empty() && !l.starts_with('#')).count();
        assert_eq!(entries.len(), count, "{name}");
        // A value that has `=` and `,` stays one value in a section with no sub-field.
        if name != "keydb" {
            let l = entries.iter().find(|e| e.name == "listener0").unwrap();
            assert_eq!(l.value, b"name=tcp,bind=*,bind=-::*,port=6379");
        }
        // A value that is empty.
        assert_eq!(entries.iter().find(|e| e.name == "config_file").unwrap().value, b"");
        // The value of `server_time_usec` is 16 digits: more than 15 digits is a double in the column `value`.
        let rows = info_frame(&info_plan(InfoSection::Server, &[]), &reply, roomy(), "q".into(), stats()).unwrap();
        assert_eq!(
            rows.columns.iter().map(|c| (c.name.as_str(), c.type_text.as_str())).collect::<Vec<_>>(),
            [("name", "text"), ("value", "number"), ("text", "text")]
        );
        assert_eq!(rows.rows, count);
        assert_eq!(rows.columns[1].kind, Kind::Number);
        assert_eq!(rows.columns[2].kind, Kind::Text);
    }
}

#[test]
fn the_info_rows_without_fields() {
    let reply = b"# Memory\r\nused_memory:1048576\r\nused_memory_human:1.00M\r\nmem_fragmentation_ratio:inf\r\nx:\r\nbig:12345678901234567890\r\n\r\n";
    let f = info_frame(&info_plan(InfoSection::Memory, &[]), reply, roomy(), "q1".into(), stats()).unwrap();
    assert_eq!(
        json(&f),
        concat!(
            r#"{"query_id":"q1","columns":[{"name":"name","type":"text","kind":"text"},"#,
            r#"{"name":"value","type":"number","kind":"number"},{"name":"text","type":"text","kind":"text"}],"#,
            r#""values":[["used_memory","used_memory_human","mem_fragmentation_ratio","x","big"],"#,
            r#"[1048576,null,"inf",null,1.2345678901234567e+19],"#,
            r#"["1048576","1.00M","inf","","12345678901234567890"]],"rows":5,"#,
            r#""stats":{"elapsed_ms":0,"read_rows":null,"read_bytes":null,"result_bytes":"#,
        )
        .to_owned()
            + &f.stats.result_bytes.unwrap().to_string()
            + "}}"
    );
}

#[test]
fn the_info_frame_with_fields() {
    let fields = [
        ("uptime_in_seconds", InfoFieldType::Number),
        ("redis_version", InfoFieldType::Text),
        ("server_time_usec", InfoFieldType::Number),
        ("absent", InfoFieldType::Number),
        ("config_file", InfoFieldType::Text),
        ("hz", InfoFieldType::Number),
    ];
    let f =
        info_frame(&info_plan(InfoSection::Server, &fields), &redis_server(), roomy(), "q".into(), stats()).unwrap();
    assert_eq!(f.rows, 1);
    let cols = columns(&f);
    assert_eq!(
        cols.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
        ["uptime_in_seconds", "redis_version", "server_time_usec", "absent", "config_file", "hz"]
    );
    assert_eq!(
        cols.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(),
        ["number", "text", "number", "number", "text", "number"]
    );
    assert_eq!(cols[0].2, "[13]");
    assert_eq!(cols[1].2, r#"["8.12.0"]"#);
    assert_eq!(cols[2].2, "[1796004382587235.0]");
    assert_eq!(cols[3].2, "[null]");
    assert_eq!(cols[4].2, r#"[""]"#);
    assert_eq!(cols[5].2, "[10]");
    // The type `time_s`.
    let t = b"# Persistence\r\nrdb_last_save_time:1796004382\r\nbad:-5\r\nbig:253402300800\r\nlast:253402300799\r\nzero:0\r\nlead:007\r\n";
    let p = info_plan(
        InfoSection::Persistence,
        &[("rdb_last_save_time", InfoFieldType::TimeS), ("last", InfoFieldType::TimeS), ("zero", InfoFieldType::TimeS)],
    );
    let f = info_frame(&p, t, roomy(), "q".into(), stats()).unwrap();
    assert_eq!(columns(&f).iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["time", "time", "time"]);
    assert_eq!(cells(&f, 0), "[1796004382]");
    assert_eq!(cells(&f, 1), "[253402300799]");
    assert_eq!(f.columns[0].kind, Kind::Time);
    for f in ["bad", "big", "lead"] {
        let p = info_plan(InfoSection::Persistence, &[(f, InfoFieldType::TimeS)]);
        match info_frame(&p, t, roomy(), "q".into(), stats()) {
            Err(BuildFault::FieldType { message }) => {
                assert!(
                    message.contains(f) && message.contains("persistence") && message.contains("info"),
                    "{message}"
                );
                assert!(!message.contains("253402300800") && !message.contains("-5"), "{message}");
            }
            other => panic!("{f}: {other:?}"),
        }
    }
}

#[test]
fn a_value_that_does_not_fit_its_field_type_names_the_field_and_the_section_only() {
    let p = info_plan(InfoSection::Server, &[("redis_version", InfoFieldType::Number)]);
    match info_frame(&p, &redis_server(), roomy(), "q".into(), stats()) {
        Err(BuildFault::FieldType { message }) => {
            assert!(message.contains("redis_version") && message.contains("server"), "{message}");
            assert!(!message.contains("8.12"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    // A text field that is not valid UTF-8.
    let reply = b"# Server\r\nx:\xff\xfe\r\n";
    let p = info_plan(InfoSection::Server, &[("x", InfoFieldType::Text)]);
    assert!(matches!(info_frame(&p, reply, roomy(), "q".into(), stats()), Err(BuildFault::FieldType { .. })));
    // The same bytes in the frame with no fields: the text of the frame must be UTF-8.
    let p = info_plan(InfoSection::Server, &[]);
    assert!(matches!(info_frame(&p, reply, roomy(), "q".into(), stats()), Err(BuildFault::BadReply { .. })));
    // A field that the query does not name can hold any bytes.
    let p = info_plan(InfoSection::Server, &[("y", InfoFieldType::Text)]);
    let reply = b"# Server\r\nx:\xff\xfe\r\ny:ok\r\n";
    assert_eq!(cells(&info_frame(&p, reply, roomy(), "q".into(), stats()).unwrap(), 0), r#"["ok"]"#);
}

#[test]
fn the_sub_fields_of_keyspace_commandstats_errorstats_and_slaves() {
    // The keyspace lines of the three servers (spike A12).
    for line in [
        "db0:keys=1000001,expires=0,avg_ttl=0,subexpiry=0",
        "db0:keys=1000001,expires=0,avg_ttl=0,keys_with_volatile_items=0",
        "db0:keys=1000001,expires=0,avg_ttl=0,cached_keys=1000001",
    ] {
        let reply = format!("# Keyspace\r\n{line}\r\n\r\n");
        let e = parse_info(InfoSection::Keyspace, reply.as_bytes()).unwrap();
        assert_eq!(e[0].name, "db0.keys");
        assert_eq!(e[0].value, b"1000001");
        assert_eq!(e[1].name, "db0.expires");
        assert_eq!(e[2].name, "db0.avg_ttl");
        assert_eq!(e.len(), 4);
        let p = info_plan(
            InfoSection::Keyspace,
            &[("db0.keys", InfoFieldType::Number), ("db1.keys", InfoFieldType::Number)],
        );
        let f = info_frame(&p, reply.as_bytes(), roomy(), "q".into(), stats()).unwrap();
        assert_eq!(cells(&f, 0), "[1000001]");
        assert_eq!(cells(&f, 1), "[null]");
    }
    // An empty keyspace.
    assert!(parse_info(InfoSection::Keyspace, b"# Keyspace\r\n").unwrap().is_empty());
    assert!(parse_info(InfoSection::Keyspace, b"").unwrap().is_empty());
    // commandstats and errorstats.
    let cs = b"# Commandstats\r\ncmdstat_get:calls=10,usec=30,usec_per_call=3.00,rejected_calls=0,failed_calls=1\r\ncmdstat_client|id:calls=1,usec=2,usec_per_call=2.00,rejected_calls=0,failed_calls=0\r\n";
    let e = parse_info(InfoSection::Commandstats, cs).unwrap();
    assert_eq!(e.len(), 10);
    assert_eq!(e[0].name, "cmdstat_get.calls");
    assert_eq!(e[2].name, "cmdstat_get.usec_per_call");
    assert_eq!(e[2].value, b"3.00");
    assert_eq!(e[5].name, "cmdstat_client|id.calls");
    let p = info_plan(InfoSection::Commandstats, &[("cmdstat_client|id.usec_per_call", InfoFieldType::Number)]);
    assert_eq!(cells(&info_frame(&p, cs, roomy(), "q".into(), stats()).unwrap(), 0), "[2.0]");
    let es = b"# Errorstats\r\nerrorstat_ERR:count=3\r\nerrorstat_WRONGTYPE:count=1\r\n";
    let e = parse_info(InfoSection::Errorstats, es).unwrap();
    assert_eq!((e[0].name.as_str(), e[0].value), ("errorstat_ERR.count", &b"3"[..]));
    // The names `slaveN` of the section replication.
    let rep = b"# Replication\r\nrole:master\r\nconnected_slaves:2\r\nslave0:ip=127.0.0.1,port=6380,state=online,offset=56,lag=0\r\nslave12:ip=::1,port=1,state=wait_bgsave,offset=0,lag=1,type=replica\r\nslave_repl_offset:5\r\nslave_read_only:1\r\nslaves:x\r\nmaster_replid:abc\r\n";
    let e = parse_info(InfoSection::Replication, rep).unwrap();
    let names: Vec<&str> = e.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "role",
            "connected_slaves",
            "slave0.ip",
            "slave0.port",
            "slave0.state",
            "slave0.offset",
            "slave0.lag",
            "slave12.ip",
            "slave12.port",
            "slave12.state",
            "slave12.offset",
            "slave12.lag",
            "slave12.type",
            "slave_repl_offset",
            "slave_read_only",
            "slaves",
            "master_replid"
        ]
    );
    assert_eq!(e[7].value, b"::1");
    // `slave0` in another section is a plain value.
    let e = parse_info(InfoSection::Stats, b"# Stats\r\nslave0:ip=1,x=2\r\n").unwrap();
    assert_eq!((e[0].name.as_str(), e[0].value), ("slave0", &b"ip=1,x=2"[..]));
}

#[test]
fn the_faults_of_the_info_reply_are_faults_of_the_server() {
    let bad: &[(&str, InfoSection, &[u8])] = &[
        ("no colon", InfoSection::Server, b"# Server\r\nredis_version\r\n"),
        ("duplicate name", InfoSection::Server, b"# Server\r\na:1\r\nb:2\r\na:3\r\n"),
        ("empty name", InfoSection::Server, b"# Server\r\n:1\r\n"),
        ("no final CR LF", InfoSection::Server, b"# Server\r\na:1"),
        ("final LF only", InfoSection::Server, b"# Server\r\na:1\n"),
        ("bare LF", InfoSection::Server, b"a:1\nb:2\r\n"),
        ("bare CR", InfoSection::Server, b"a:1\rb:2\r\n"),
        ("name not UTF-8", InfoSection::Server, b"\xff:1\r\n"),
        ("sub-field with no =", InfoSection::Keyspace, b"db0:keys\r\n"),
        ("sub-field name with a capital", InfoSection::Keyspace, b"db0:Keys=1\r\n"),
        ("sub-field name with a digit", InfoSection::Keyspace, b"db0:k1=1\r\n"),
        ("empty sub-field name", InfoSection::Keyspace, b"db0:=1\r\n"),
        ("empty sub-field list", InfoSection::Keyspace, b"db0:\r\n"),
        ("trailing comma", InfoSection::Keyspace, b"db0:keys=1,\r\n"),
        ("sub-field twice", InfoSection::Keyspace, b"db0:keys=1,keys=2\r\n"),
        ("slave with a bad item", InfoSection::Replication, b"slave0:ip\r\n"),
        ("commandstats with a plain value", InfoSection::Commandstats, b"cmdstat_get:3\r\n"),
    ];
    for (what, section, reply) in bad {
        assert!(matches!(parse_info(*section, reply), Err(BuildFault::BadReply { .. })), "{what}");
        assert!(
            matches!(
                info_frame(&info_plan(*section, &[]), reply, roomy(), "q".into(), stats()),
                Err(BuildFault::BadReply { .. })
            ),
            "{what}"
        );
    }
    // These are valid.
    for reply in [&b"# A\r\n\r\n# B\r\n\r\n"[..], b"x:1:2\r\n", b"x:\r\n", b"# only\r\n"] {
        assert!(parse_info(InfoSection::Server, reply).is_ok(), "{reply:?}");
    }
    assert_eq!(parse_info(InfoSection::Server, b"x:1:2\r\n").unwrap()[0].value, b"1:2");
    // A message holds no value of the reply.
    match parse_info(InfoSection::Server, b"secret_name\r\n") {
        Err(BuildFault::BadReply { message }) => assert!(!message.contains("secret"), "{message}"),
        other => panic!("{other:?}"),
    }
}

// ---- dbsize, count and slowlog ----

#[test]
fn the_frames_dbsize_and_count() {
    let f = dbsize_frame(1_000_001, roomy(), "q".into(), stats()).unwrap();
    assert_eq!(
        json(&f),
        concat!(
            r#"{"query_id":"q","columns":[{"name":"keys","type":"number","kind":"number"}],"values":[[1000001]],"rows":1,"#,
            r#""stats":{"elapsed_ms":0,"read_rows":null,"read_bytes":null,"result_bytes":72}}"#
        )
    );
    // 64 + (7 + 1) = 72: the digits plus 1, and 64 for the row.
    assert_eq!(f.stats.result_bytes, Some(72));
}

#[test]
fn the_frame_count() {
    let f = count_frame(0, roomy(), "q".into(), stats()).unwrap();
    assert_eq!(cells(&f, 0), "[0]");
    assert_eq!(f.columns[0].name, "keys");
    let f = count_frame(u64::MAX, roomy(), "q".into(), stats());
    assert!(matches!(f, Err(BuildFault::BadReply { .. })));
    assert!(matches!(dbsize_frame(-1, roomy(), "q".into(), stats()), Err(BuildFault::BadReply { .. })));
}

#[test]
fn the_slow_log_entry_keeps_the_first_argument_only() {
    let e = SlowlogEntry::from_reply(14, 1_796_004_382, 123, Some(b"get")).unwrap();
    // The entry has no field for the other arguments, the address or the name of the client.
    assert_eq!(format!("{e:?}"), r#"SlowlogEntry { id: 14, time: 1796004382, duration_us: 123, command: "get" }"#);
    for (what, r) in [
        ("no argument", SlowlogEntry::from_reply(1, 1, 1, None)),
        ("not UTF-8", SlowlogEntry::from_reply(1, 1, 1, Some(b"\xff"))),
        ("negative time", SlowlogEntry::from_reply(1, -1, 1, None)),
        ("time too large", SlowlogEntry::from_reply(1, 253_402_300_800, 1, Some(b"get"))),
    ] {
        assert!(matches!(r, Err(BuildFault::BadReply { .. })), "{what}");
    }
    assert!(SlowlogEntry::from_reply(1, 253_402_300_799, 1, Some(b"")).is_ok());
}

#[test]
fn the_frame_of_the_slow_log() {
    let entries = vec![
        SlowlogEntry::from_reply(14, 1_796_004_382, 123, Some(b"set")).unwrap(),
        SlowlogEntry::from_reply(13, 1_796_004_000, 10_000_000_000_000_000, Some(b"CLIENT")).unwrap(),
        SlowlogEntry::from_reply(0, 0, 0, Some(b"a\"b")).unwrap(),
    ];
    let f = slowlog_frame(&entries, roomy(), "q".into(), stats()).unwrap();
    let cols = columns(&f);
    assert_eq!(
        cols.iter().map(|c| (c.0.as_str(), c.1.as_str())).collect::<Vec<_>>(),
        [("id", "number"), ("time", "time"), ("duration_us", "number"), ("command", "text")]
    );
    assert_eq!(cols[0].2, "[14,13,0]");
    assert_eq!(cols[1].2, "[1796004382,1796004000,0]");
    assert_eq!(cols[2].2, "[123,1e+16,0]");
    assert_eq!(cols[3].2, r#"["set","CLIENT","a\"b"]"#);
    assert_eq!(f.columns[1].kind, Kind::Time);
    // The count: 64 + (2+1) + (10+1) + (3+1) + (5+1) for the first row.
    let mut b = SlowlogBuilder::new(roomy());
    b.push(&entries[0]).unwrap();
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(f.stats.result_bytes, Some(64 + 3 + 11 + 4 + 6));
    // The frame of no entry has the four columns and no row.
    let f = slowlog_frame(&[], roomy(), "q".into(), stats()).unwrap();
    assert_eq!((f.rows, f.columns.len()), (0, 4));
    // The row cap and the byte cap.
    assert_eq!(
        slowlog_frame(&entries, caps(2, 1 << 20), "q".into(), stats()).unwrap_err(),
        BuildFault::RowLimit { effective: 2, from_ceiling: false }
    );
    assert_eq!(slowlog_frame(&entries, caps(10, 100), "q".into(), stats()).unwrap_err(), BuildFault::ByteLimit);
}

// ---- get and scan (7.85) ----

fn replies<'a>(key: &'a Key, ty: &'a [u8], pttl: i64, value: Option<&'a [u8]>) -> KeyReplies<'a> {
    KeyReplies { key, type_reply: Some(ty), pttl: Some(pttl), value }
}

#[test]
fn the_rows_of_get() {
    use KeyColumn::*;
    let cols = [Key, Type, TtlMs, Value, Redacted];
    let mut b = KeyRowsBuilder::new(&cols, Some(ValueMode::Text), false, roomy());
    assert!(b.needs_type() && b.needs_ttl());
    let (a, s, t, none, l) = (key("hb:a"), key("hb:s"), key("rpc:token:1"), key("hb:none"), key("hb:l"));
    assert!(b.reads_value(b"string", &a));
    assert!(!b.reads_value(b"list", &a));
    assert!(!b.reads_value(b"string", &t));
    b.push(replies(&a, b"string", 1500, Some("hé\"llo".as_bytes()))).unwrap();
    b.push(replies(&s, b"string", -1, Some(b""))).unwrap();
    b.push(replies(&t, b"string", 90, None)).unwrap();
    b.push(replies(&none, b"none", -2, None)).unwrap();
    b.push(replies(&l, b"list", 0, None)).unwrap();
    let f = b.finish("q".into(), stats()).unwrap();
    let c = columns(&f);
    assert_eq!(
        c.iter().map(|x| (x.0.as_str(), x.1.as_str())).collect::<Vec<_>>(),
        [("key", "text"), ("type", "text"), ("ttl_ms", "number"), ("value", "text"), ("redacted", "bool")]
    );
    assert_eq!(c[0].2, r#"["hb:a","hb:s","rpc:token:1","hb:none","hb:l"]"#);
    assert_eq!(c[1].2, r#"["string","string","string","none","list"]"#);
    assert_eq!(c[2].2, "[1500,null,90,null,0]");
    // The value of a redacted key, of a key that does not exist and of a list is `null`.
    assert_eq!(c[3].2, r#"["hé\"llo","",null,null,null]"#);
    assert_eq!(c[4].2, "[false,false,true,false,false]");
    assert_eq!(f.columns[2].kind, Kind::Number);
    assert_eq!(f.columns[4].kind, Kind::Bool);
}

#[test]
fn the_value_mode_of_get() {
    use KeyColumn::*;
    let k = key("hb:a");
    // base64: any bytes, with padding.
    let mut b = KeyRowsBuilder::new(&[Value, Key], Some(ValueMode::Base64), false, roomy());
    b.push(replies(&k, b"string", -1, Some(&[0xff, 0x00, 0xfe, 1, 2]))).unwrap();
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(columns(&f)[0].1, "base64");
    assert_eq!(cells(&f, 0), r#"["/wD+AQI="]"#);
    assert_eq!(f.columns[0].kind, Kind::Text);
    // text: invalid UTF-8 is a decode fault that names the query and the key, never a byte.
    let mut b = KeyRowsBuilder::new(&[Value], Some(ValueMode::Text), false, roomy());
    match b.push(replies(&k, b"string", -1, Some(b"ab\xffcd"))) {
        Err(BuildFault::DecodeFault { message }) => {
            assert_eq!(message, "A value of the key hb:a is not valid UTF-8 in the query get; use the mode base64.");
        }
        other => panic!("{other:?}"),
    }
    let mut b = KeyRowsBuilder::new(&[Value], Some(ValueMode::Text), true, roomy());
    match b.push(replies(&k, b"string", -1, Some(b"\xc3"))) {
        Err(BuildFault::DecodeFault { message }) => assert!(message.contains("query scan"), "{message}"),
        other => panic!("{other:?}"),
    }
    // A value of a redacted key is never read: even bytes that the caller gives do not enter the frame.
    let t = key("rpc:token:1");
    let mut b = KeyRowsBuilder::new(&[Value, Redacted], Some(ValueMode::Text), false, roomy());
    b.push(replies(&t, b"string", -1, Some(b"\xff"))).unwrap();
    assert_eq!(cells(&b.finish("q".into(), stats()).unwrap(), 0), "[null]");
}

#[test]
fn the_replies_of_type_and_pttl_follow_7_85() {
    use KeyColumn::*;
    let k = key("hb:a");
    let ok = |ty: &[u8]| KeyRowsBuilder::new(&[Type], None, false, roomy()).push(replies(&k, ty, -1, None));
    for good in ["string", "list", "set", "zset", "hash", "stream", "none", "ReJSON-RL", "a_b-C9", &"x".repeat(64)] {
        assert!(ok(good.as_bytes()).is_ok(), "{good}");
    }
    for bad in ["", "a b", "a:b", "é", &"x".repeat(65), "a\r\nb", "a*"] {
        assert!(matches!(ok(bad.as_bytes()), Err(BuildFault::BadReply { .. })), "{bad:?}");
    }
    let p = |n: i64| KeyRowsBuilder::new(&[TtlMs], None, false, roomy()).push(replies(&k, b"string", n, None));
    for good in [-2, -1, 0, 1, i64::MAX] {
        assert!(p(good).is_ok(), "{good}");
    }
    for bad in [-3, i64::MIN] {
        assert!(matches!(p(bad), Err(BuildFault::BadReply { .. })), "{bad}");
    }
    // The ttl is a double above 15 digits.
    let mut b = KeyRowsBuilder::new(&[TtlMs], None, false, roomy());
    b.push(replies(&k, b"string", 9_007_199_254_740_993, None)).unwrap();
    assert_eq!(cells(&b.finish("q".into(), stats()).unwrap(), 0), "[9007199254740992.0]");
    // A reply that a column needs and the call does not give.
    let miss = KeyReplies { key: &k, type_reply: None, pttl: None, value: None };
    for cols in [&[Type][..], &[Value][..], &[TtlMs][..]] {
        let value = cols.contains(&Value).then_some(ValueMode::Text);
        assert!(matches!(
            KeyRowsBuilder::new(cols, value, false, roomy()).push(miss),
            Err(BuildFault::BadReply { .. })
        ));
    }
    let mut b = KeyRowsBuilder::new(&[Value], Some(ValueMode::Text), false, roomy());
    assert!(matches!(b.push(replies(&k, b"string", -1, None)), Err(BuildFault::BadReply { .. })));
    // The columns with no `type` and no `value` need no TYPE.
    let b = KeyRowsBuilder::new(&[Key, TtlMs, Redacted], None, false, roomy());
    assert!(!b.needs_type() && b.needs_ttl());
    assert!(KeyRowsBuilder::new(&[Value], Some(ValueMode::Text), false, roomy()).needs_type());
    assert!(!KeyRowsBuilder::new(&[Key], None, false, roomy()).needs_ttl());
}

#[test]
fn the_rows_of_get_in_the_columns_order_of_the_query() {
    use KeyColumn::*;
    let k = key("hb:a");
    let mut b = KeyRowsBuilder::new(&[Redacted, TtlMs, Key], None, false, roomy());
    b.push(replies(&k, b"string", 5, None)).unwrap();
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(f.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["redacted", "ttl_ms", "key"]);
    // A frame of no key has the columns and no row.
    let f = KeyRowsBuilder::new(&[Key, Type], None, false, roomy()).finish("q".into(), stats()).unwrap();
    assert_eq!((f.rows, f.columns.len()), (0, 2));
}

// ---- hash with fields (7.86) ----

fn field(name: &str, t: HashFieldType) -> HashField {
    HashField { field: name.to_owned(), field_type: t }
}

#[test]
fn the_frame_of_hash_with_fields() {
    use HashFieldType::*;
    let k = key("hb:h");
    let fields = [
        field("t", Text),
        field("b", Base64),
        field("n", Number),
        field("ms", TimeMs),
        field("s", TimeS),
        field("missing", Number),
        field("n2", Number),
    ];
    let replies: Vec<Option<&[u8]>> = vec![
        Some("é".as_bytes()),
        Some(&[0xff, 0x00]),
        Some(b"1.5"),
        Some(b"1794211200125"),
        Some(b"1794211200"),
        None,
        Some(b"inf"),
    ];
    let f = hash_fields_frame(&k, &fields, &replies, roomy(), "q".into(), stats()).unwrap();
    let c = columns(&f);
    assert_eq!(
        c.iter().map(|x| (x.0.as_str(), x.1.as_str())).collect::<Vec<_>>(),
        [
            ("t", "text"),
            ("b", "base64"),
            ("n", "number"),
            ("ms", "time"),
            ("s", "time"),
            ("missing", "number"),
            ("n2", "number")
        ]
    );
    assert_eq!(c[0].2, r#"["é"]"#);
    assert_eq!(c[1].2, r#"["/wA="]"#);
    assert_eq!(c[2].2, "[1.5]");
    assert_eq!(c[3].2, "[1794211200.125]");
    assert_eq!(c[4].2, "[1794211200]");
    assert_eq!(c[5].2, "[null]");
    assert_eq!(c[6].2, r#"["inf"]"#);
    assert_eq!(f.rows, 1);
    // `time_ms` with no fraction and with a trailing zero.
    let f = hash_fields_frame(
        &k,
        &[field("a", TimeMs), field("b", TimeMs)],
        &[Some(b"1794211200000"), Some(b"1794211200500")],
        roomy(),
        "q".into(),
        stats(),
    )
    .unwrap();
    assert_eq!((cells(&f, 0), cells(&f, 1)), ("[1794211200]".to_owned(), "[1794211200.5]".to_owned()));
}

#[test]
fn a_field_of_another_type_names_the_field_and_the_key() {
    use HashFieldType::*;
    let k = key("hb:h");
    let bad: &[(&str, HashFieldType, &[u8])] = &[
        ("t", Text, b"\xff"),
        ("n", Number, b"abc"),
        ("n", Number, b""),
        ("n", Number, b"1e999"),
        ("ms", TimeMs, b"-1"),
        ("ms", TimeMs, b"253402300800000"),
        ("ms", TimeMs, b"1.5"),
        ("s", TimeS, b"253402300800"),
        ("s", TimeS, b"x"),
    ];
    for (name, ty, value) in bad {
        match hash_fields_frame(&k, &[field(name, *ty)], &[Some(*value)], roomy(), "q".into(), stats()) {
            Err(BuildFault::FieldType { message }) => {
                assert!(
                    message.contains(name) && message.contains("hb:h") && message.contains("query hash"),
                    "{message}"
                );
                assert!(!message.contains("abc") && !message.contains("1e999"), "{message}");
            }
            other => panic!("{name} {value:?}: {other:?}"),
        }
    }
    for (ty, value) in [(TimeMs, "253402300799999"), (TimeMs, "0"), (TimeS, "253402300799"), (Text, "")] {
        assert!(
            hash_fields_frame(&k, &[field("f", ty)], &[Some(value.as_bytes())], roomy(), "q".into(), stats()).is_ok()
        );
    }
    // The reply of HMGET has one item for each field.
    assert!(matches!(
        hash_fields_frame(&k, &[field("a", Text)], &[], roomy(), "q".into(), stats()),
        Err(BuildFault::BadReply { .. })
    ));
}

// ---- list, zset, set and the walk of hash ----

#[test]
fn the_frame_of_list() {
    let k = key("hb:l");
    let items: [&[u8]; 3] = [b"a", "é".as_bytes(), b"c\"d"];
    let mut b = ListBuilder::new(&k, ListRange::First(3), ValueMode::Text, 3, roomy());
    for i in items {
        b.push(i).unwrap();
    }
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(columns(&f)[0], ("index".into(), "number".into(), "[0,1,2]".into()));
    assert_eq!(columns(&f)[1], ("value".into(), "text".into(), r#"["a","é","c\"d"]"#.into()));
    // `last`: the last item has the index -1, from the head to the tail.
    let mut b = ListBuilder::new(&k, ListRange::Last(5), ValueMode::Base64, 3, roomy());
    for i in items {
        b.push(i).unwrap();
    }
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(cells(&f, 0), "[-3,-2,-1]");
    assert_eq!(columns(&f)[1].1, "base64");
    assert_eq!(cells(&f, 1), r#"["YQ==","w6k=","YyJk"]"#);
    // An empty list gives no row.
    let f = ListBuilder::new(&k, ListRange::Last(5), ValueMode::Text, 0, roomy()).finish("q".into(), stats()).unwrap();
    assert_eq!(f.rows, 0);
    // The number of items must be the total.
    let mut b = ListBuilder::new(&k, ListRange::First(3), ValueMode::Text, 2, roomy());
    b.push(b"a").unwrap();
    assert!(matches!(b.finish("q".into(), stats()), Err(BuildFault::BadReply { .. })));
    // A decode fault names the key.
    let mut b = ListBuilder::new(&k, ListRange::First(3), ValueMode::Text, 1, roomy());
    match b.push(b"\xff") {
        Err(BuildFault::DecodeFault { message }) => {
            assert_eq!(message, "An item of the key hb:l is not valid UTF-8 in the query list; use the mode base64.");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_frame_of_zset_with_the_scores_of_the_three_servers() {
    let k = key("hb:z");
    // The scores of spike A8 as Redis, KeyDB and Valkey write them.
    let redis = [
        ("minusinf", "-inf"),
        ("negzero", "0"),
        ("tiny", "1e-7"),
        ("tenth", "0.1"),
        ("pi", "3.141592653589793"),
        ("mixed", "1.2345678912345679e+8"),
        ("bigint", "9007199254740992"),
        ("e20", "1e+20"),
        ("plusinf", "inf"),
    ];
    let keydb = [
        ("negzero", "-0"),
        ("tiny", "9.9999999999999995e-08"),
        ("tenth", "0.10000000000000001"),
        ("pi", "3.1415926535897931"),
        ("mixed", "123456789.12345679"),
    ];
    for rows in [&redis[..], &keydb[..]] {
        let mut b = ZSetBuilder::new(&k, ValueMode::Text, roomy());
        for (m, s) in rows {
            b.push(m.as_bytes(), s.as_bytes()).unwrap();
        }
        let f = b.finish("q".into(), stats()).unwrap();
        assert_eq!(f.rows, rows.len());
        assert_eq!(f.columns.iter().map(|c| c.type_text.as_str()).collect::<Vec<_>>(), ["number", "text", "number"]);
        assert_eq!(
            cells(&f, 0),
            format!("[{}]", (1..=rows.len()).map(|i| i.to_string()).collect::<Vec<_>>().join(","))
        );
    }
    let mut b = ZSetBuilder::new(&k, ValueMode::Base64, roomy());
    for (m, s) in keydb {
        b.push(m.as_bytes(), s.as_bytes()).unwrap();
    }
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(cells(&f, 2), "[-0,1e-7,0.1,3.141592653589793,123456789.12345679]");
    assert_eq!(columns(&f)[1].1, "base64");
    // inf, -inf and nan are texts.
    let mut b = ZSetBuilder::new(&k, ValueMode::Text, roomy());
    for (m, s) in [("a", "-inf"), ("b", "inf"), ("c", "nan")] {
        b.push(m.as_bytes(), s.as_bytes()).unwrap();
    }
    assert_eq!(cells(&b.finish("q".into(), stats()).unwrap(), 2), r#"["-inf","inf","nan"]"#);
    // A score that is not a number is a fault of the server; a bad member is a decode fault.
    for bad in ["", "abc", "1e999", "+inf", "0x1"] {
        let mut b = ZSetBuilder::new(&k, ValueMode::Text, roomy());
        assert!(matches!(b.push(b"m", bad.as_bytes()), Err(BuildFault::BadReply { .. })), "{bad}");
    }
    let mut b = ZSetBuilder::new(&k, ValueMode::Text, roomy());
    assert!(matches!(b.push(b"\xff", b"1"), Err(BuildFault::DecodeFault { .. })));
}

#[test]
fn the_frames_of_hash_scan_and_set_are_in_byte_order() {
    let k = key("hb:h");
    let mut b = HashScanBuilder::new(&k, 10, ValueMode::Text, roomy());
    for (f, v) in [("b", "2"), ("a", "1"), ("B", "x"), ("é", "e"), ("a", "OTHER"), ("c", "")] {
        b.offer(f.as_bytes().to_vec(), v.as_bytes().to_vec()).unwrap();
    }
    let f = b.finish("q".into(), stats()).unwrap();
    // A field that the walk gives two times keeps its first value. The order is the byte order.
    assert_eq!(cells(&f, 0), r#"["B","a","b","c","é"]"#);
    assert_eq!(cells(&f, 1), r#"["x","1","2","","e"]"#);
    assert_eq!(f.columns.iter().map(|c| c.type_text.as_str()).collect::<Vec<_>>(), ["text", "text"]);
    let mut b = HashScanBuilder::new(&k, 10, ValueMode::Base64, roomy());
    b.offer(b"f".to_vec(), vec![0xff]).unwrap();
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(columns(&f)[1], ("value".into(), "base64".into(), r#"["/w=="]"#.into()));
    // The decode faults.
    let mut b = HashScanBuilder::new(&k, 10, ValueMode::Text, roomy());
    match b.offer(b"\xff".to_vec(), b"v".to_vec()) {
        Err(BuildFault::DecodeFault { message }) => {
            assert!(message.contains("hb:h") && message.contains("field name"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    // The field comes from the server: the message names the key of the query only (7.88, L3-01).
    match b.offer(b"fld".to_vec(), b"\xff".to_vec()) {
        Err(BuildFault::DecodeFault { message }) => {
            assert!(!message.contains("fld") && message.contains("hb:h"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    // The set.
    let mut b = SetBuilder::new(&k, 10, ValueMode::Text, roomy());
    for m in ["z", "a", "m", "a"] {
        b.offer(m.as_bytes().to_vec()).unwrap();
    }
    let f = b.finish("q".into(), stats()).unwrap();
    assert_eq!(columns(&f)[0], ("member".into(), "text".into(), r#"["a","m","z"]"#.into()));
    let mut b = SetBuilder::new(&k, 10, ValueMode::Text, roomy());
    assert!(matches!(b.offer(vec![0xc3, 0x28]), Err(BuildFault::DecodeFault { .. })));
    let mut b = SetBuilder::new(&k, 10, ValueMode::Base64, roomy());
    b.offer(vec![0xc3, 0x28]).unwrap();
    assert_eq!(b.finish("q".into(), stats()).unwrap().rows, 1);
}

#[test]
fn the_value_column_of_each_query_type() {
    use hune_core::redis::value_column;
    let v = |t: &str| value_column(&plan(t)).map(str::to_owned);
    assert_eq!(v(r#"{"info":{"section":"stats"}}"#).as_deref(), Some("value"));
    assert_eq!(
        v(r#"{"info":{"section":"stats","fields":[{"field":"b","type":"number"},{"field":"a","type":"text"}]}}"#)
            .as_deref(),
        Some("b")
    );
    assert_eq!(v(r#"{"dbsize":{}}"#).as_deref(), Some("keys"));
    assert_eq!(v(r#"{"count":{"pattern":"hb:*"}}"#).as_deref(), Some("keys"));
    assert_eq!(
        v(r#"{"hash":{"key":"hb:h","fields":[{"field":"x","type":"number"},{"field":"y","type":"text"}]}}"#).as_deref(),
        Some("x")
    );
    assert_eq!(
        v(r#"{"zset":{"key":"hb:z","order":"lowest_first","limit":1,"value":"text"}}"#).as_deref(),
        Some("score")
    );
    for t in [
        r#"{"slowlog":{"count":1}}"#,
        r#"{"get":{"keys":["hb:a"],"columns":["key"]}}"#,
        r#"{"scan":{"pattern":"hb:*","limit":1,"columns":["key"]}}"#,
        r#"{"hash":{"key":"hb:h","limit":1,"value":"text"}}"#,
        r#"{"list":{"key":"hb:l","first":1,"value":"text"}}"#,
        r#"{"set":{"key":"hb:s","limit":1,"value":"text"}}"#,
    ] {
        assert_eq!(v(t), None, "{t}");
    }
}

/// A fault of a key or a field that the server gave names the pattern or the key of the query, never the name of
/// the server. Each name in a message holds printable ASCII only: no control and no bidi mark (7.88, L3-01).
#[test]
fn a_decode_fault_never_names_a_key_or_a_field_of_the_server() {
    use KeyColumn::*;
    let hostile = |m: &str| m.contains("TOKEN") || m.chars().any(|c| c.is_control() || !c.is_ascii());
    let decode = |r: Result<(), BuildFault>| match r {
        Err(BuildFault::DecodeFault { message }) => message,
        other => panic!("{other:?}"),
    };
    // A key of a walk of SCAN, with a bidi mark, and a value that is not UTF-8.
    let pattern = KeyPattern::parse("hb:*", PatternUse::Keys).unwrap();
    let scanned = lists().admit_scanned(&pattern, b"hb:TOKEN\xe2\x80\xae".to_vec()).unwrap();
    let mut b = KeyRowsBuilder::for_scan(&[Key, Value], Some(ValueMode::Text), &pattern, roomy());
    let m = decode(b.push(replies(&scanned, b"string", -1, Some(b"\xff"))));
    assert!(!hostile(&m) && m.contains("hb:*"), "{m}");
    assert_eq!(m, "A value of a key of the pattern hb:* is not valid UTF-8 in the query scan; use the mode base64.");
    let mut b = KeyRowsBuilder::new(&[Value], Some(ValueMode::Text), true, roomy());
    assert!(!hostile(&decode(b.push(replies(&scanned, b"string", -1, Some(b"\xff"))))));
    // A field of a walk of HSCAN: its value, and a field name that is not UTF-8.
    let k = key("hb:a");
    let mut b = HashScanBuilder::new(&k, 10, ValueMode::Text, roomy());
    let m = decode(b.offer(b"f-TOKEN\xe2\x80\xae".to_vec(), b"\xff".to_vec()));
    assert!(!hostile(&m) && m.contains("hb:a"), "{m}");
    let m = decode(b.offer(b"f-TOKEN\xff".to_vec(), b"v".to_vec()));
    assert!(!hostile(&m), "{m}");
    // A key of the query with a control or a bidi mark: the message shows `?` in its place.
    for raw in ["hb:a\u{202e}b", "hb:a\u{1b}[31mb", "hb:a\nb", "hb:\u{2066}x\u{2069}"] {
        let q = key(raw);
        let m = decode(KeyRowsBuilder::new(&[Value], Some(ValueMode::Text), false, roomy()).push(replies(
            &q,
            b"string",
            -1,
            Some(b"\xff"),
        )));
        assert!(m.chars().all(|c| (' '..='~').contains(&c)), "{m:?}");
        assert!(m.contains("hb:"), "{m}");
        let m = decode(ListBuilder::new(&q, ListRange::First(1), ValueMode::Text, 1, roomy()).push(b"\xff"));
        assert!(m.chars().all(|c| (' '..='~').contains(&c)), "{m:?}");
        let m = decode(ZSetBuilder::new(&q, ValueMode::Text, roomy()).push(b"\xff", b"1"));
        assert!(m.chars().all(|c| (' '..='~').contains(&c)), "{m:?}");
        let m = decode(SetBuilder::new(&q, 10, ValueMode::Text, roomy()).offer(b"\xff".to_vec()));
        assert!(m.chars().all(|c| (' '..='~').contains(&c)), "{m:?}");
    }
    // A long key of the query is cut.
    let long = key(&format!("hb:{}", "\u{e9}".repeat(400)));
    let m = decode(SetBuilder::new(&long, 10, ValueMode::Text, roomy()).offer(b"\xff".to_vec()));
    assert!(m.len() < 400 && m.contains("..."), "{m}");
}

/// The reader of INFO copies a name into each of its sub-fields: a name of more than 128 bytes is a fault of the
/// server, and the count of the fields stops a reply of many sub-fields at `max_result_bytes` (7.84, L2-01).
/// Before the fix, a name of 32 KiB with 10,000 sub-fields made 320 MiB of names from 360 KiB of reply.
#[test]
fn timing_the_reader_of_info_bounds_its_memory() {
    // A different name of letters for each sub-field: the base 26 digits of its index.
    let k = |mut i: usize| {
        let mut out = String::new();
        loop {
            out.push(char::from(b'a' + (i % 26) as u8));
            i /= 26;
            if i == 0 {
                return out;
            }
        }
    };
    let reply = |name: &str, subfields: usize| {
        let items: Vec<String> = (0..subfields).map(|i| format!("{}=1", k(i))).collect();
        format!("# Keyspace\r\n{name}:{}\r\n", items.join(",")).into_bytes()
    };
    // A name of 32 KiB and 10,000 sub-fields.
    let big = reply(&"d".repeat(32 << 10), 10_000);
    let started = std::time::Instant::now();
    assert!(matches!(parse_info(InfoSection::Keyspace, &big), Err(BuildFault::BadReply { .. })));
    assert!(matches!(parse_info_within(InfoSection::Keyspace, &big, 1 << 20), Err(BuildFault::BadReply { .. })));
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
    // 128 bytes pass, 129 do not.
    assert!(parse_info(InfoSection::Server, format!("{}:1\r\n", "n".repeat(128)).as_bytes()).is_ok());
    assert!(matches!(
        parse_info(InfoSection::Server, format!("{}:1\r\n", "n".repeat(129)).as_bytes()),
        Err(BuildFault::BadReply { .. })
    ));
    // The count: name, value and 64 bytes for each field, against max_result_bytes.
    let one = parse_info_within(InfoSection::Server, b"ab:xyz\r\n", 2 + 3 + 64).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(parse_info_within(InfoSection::Server, b"ab:xyz\r\n", 2 + 3 + 63), Err(BuildFault::ByteLimit));
    // A sub-field counts its full name `<name>.<k>`.
    let sub = b"# Keyspace\r\ndb0:keys=1\r\n";
    assert!(parse_info_within(InfoSection::Keyspace, sub, 8 + 1 + 64).is_ok());
    assert_eq!(parse_info_within(InfoSection::Keyspace, sub, 8 + 1 + 63), Err(BuildFault::ByteLimit));
    // Many short sub-fields under a small cap: the limit, and the frame gives it too.
    let many = reply("db0", 100_000);
    assert_eq!(parse_info_within(InfoSection::Keyspace, &many, 1 << 20), Err(BuildFault::ByteLimit));
    let plan = InfoPlan { section: InfoSection::Keyspace, fields: None };
    assert_eq!(
        info_frame(&plan, &many, caps(1_000_000, 1 << 20), "q".into(), stats()).unwrap_err(),
        BuildFault::ByteLimit
    );
}
