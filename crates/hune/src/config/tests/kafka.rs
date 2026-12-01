// SPDX-License-Identifier: MIT OR Apache-2.0
//! Case K25 of 16.8: the block `kafka "<id>"` (13.12d), the contradictions C14, C15 and C39 to C45, the
//! warnings W10 and W11, the output of `print-config` and the reference document.
//!
//! Each test starts from the example file LOCAL (mode `open`) or DISTRIBUTED (mode `authzen`) and the example
//! block of 13.12d. The secret files that the block names exist in the test directory.

use super::*;

/// The example block of 13.12d. `authzen` keeps the key `max_concurrent_per_subject`, which the mode `open` forbids.
pub(super) fn block(authzen: bool) -> String {
    let mut text = r#"kafka "events" {
  label                      = "Events"
  brokers                    = ["kafka-0:9093", "kafka-1:9093", "kafka-2:9093"]
  tls_mode                   = "verify-full"
  sasl_mechanism             = "scram-sha-512"
  user_file                  = "/run/secrets/kafka-events/username"
  password_file              = "/run/secrets/kafka-events/password"
  client_id                  = "hune"
  topics                     = ["orders", "refunds"]
  groups                     = ["billing", "audit"]
  isolation                  = "read_committed"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_scan_offsets           = 1000000
  max_fetch_bytes            = 268435456
  max_batch_bytes            = 8388608
  max_partitions             = 256
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file = "/run/secrets/kafka-events-ca/ca.crt"
  }
}
"#
    .to_string();
    if !authzen {
        text = text.replace("  max_concurrent_per_subject = 6\n", "");
    }
    text
}

/// The file LOCAL with the example block.
fn open_file(fx: &Fx) -> String {
    append(&fx.local(), &fx.substitute(&block(false)))
}

/// The file DISTRIBUTED with the example block.
fn authzen_file(fx: &Fx) -> String {
    append(&fx.distributed(), &fx.substitute(&block(true)))
}

/// Remove the block `tls` of the block `kafka`: the last block `tls` of the file.
fn remove_tls_of_kafka(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().rposition(|l| *l == "  tls {").unwrap();
    let last = first + lines[first..].iter().position(|l| *l == "  }").unwrap();
    let mut out: Vec<&str> = lines[..first].to_vec();
    if out.last() == Some(&"") {
        out.pop();
    }
    out.extend(&lines[last + 1..]);
    out.join("\n") + "\n"
}

/// The file LOCAL with the example block, without TLS: `tls_mode = "disable"` and no block `tls`.
fn disabled_file(fx: &Fx) -> String {
    set(&remove_tls_of_kafka(&open_file(fx)), "kafka.tls_mode", "\"disable\"")
}

/// The file LOCAL with the example block, without a login: `sasl_mechanism = "none"`, no `user` and no `password`.
fn no_login_file(fx: &Fx) -> String {
    let text = set(&open_file(fx), "kafka.sasl_mechanism", "\"none\"");
    remove(&remove(&text, "kafka.user_file"), "kafka.password_file")
}

/// Give the attribute `old` of the block `kafka` another name and another value, for example `user_file` to `user_env`.
fn use_form(text: &str, old: &str, new: &str, rhs: &str) -> String {
    let at = locate(text, "kafka", old).unwrap_or_else(|| panic!("{old}"));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[at] = format!("  {new} = {rhs}");
    lines.join("\n") + "\n"
}

/// Add an attribute line before the line `before` of the block `kafka`.
fn add_line(text: &str, before: &str, line: &str) -> String {
    replace_once(text, before, &format!("{line}\n{before}"))
}

/// The list of items as HCL text, for example `["a", "b"]`.
fn list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| format!("\"{i}\"")).collect();
    format!("[{}]", quoted.join(", "))
}

fn names(prefix: &str, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{prefix}{i}")).collect()
}

/// The lines of `print-config` for the block `kafka "events"`, with the paths of the example.
fn kafka_lines(fx: &Fx, loaded: &LoadedConfig) -> Vec<String> {
    fx.back(&render_print_config(loaded))
        .lines()
        .filter(|l| l.starts_with("kafka \"events\""))
        .map(str::to_string)
        .collect()
}

/// The warnings of the block `kafka "events"`.
fn kafka_warnings(loaded: &LoadedConfig) -> Vec<&Warning> {
    loaded.warnings.iter().filter(|w| w.key.starts_with("kafka")).collect()
}

fn load_mode(fx: &Fx, text: &str, mode: ReadMode) -> Result<LoadedConfig, Vec<String>> {
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, text).unwrap();
    load_with(&file, &CapturedEnvironment::default(), mode)
        .map_err(|list| list.iter().map(|e| fx.back(&e.to_string())).collect())
}

// ---------------------------------------------------------------------------------------
// The example block, the typed value and print-config.
// ---------------------------------------------------------------------------------------

#[test]
fn k25_the_example_block_loads_in_the_mode_open_and_in_the_mode_authzen_and_gives_no_warning() {
    let fx = Fx::new();
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "access.mode"), "{:?}", loaded.warnings);
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert!(loaded.warnings.iter().all(|w| w.key == "server.listen"), "{:?}", loaded.warnings);
}

#[test]
fn k25_the_typed_value_holds_each_key_and_the_bytes_of_the_ca_file() {
    use hune_source::{KafkaBroker, KafkaIsolation, KafkaSaslMechanism, KafkaTlsMode};
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    assert_eq!(loaded.config.kafka_sources.len(), 1);
    let k = &loaded.config.kafka_sources[0];
    assert_eq!(k.id.to_string(), "events");
    assert_eq!(k.label, "Events");
    let broker = |n: u8| KafkaBroker { host: format!("kafka-{n}"), port: 9093 };
    assert_eq!(k.brokers, [broker(0), broker(1), broker(2)]);
    assert_eq!(k.tls_mode, KafkaTlsMode::VerifyFull);
    assert_eq!(k.tls_ca_pem.as_deref(), Some(CA_A.as_bytes()));
    assert_eq!(k.sasl_mechanism, KafkaSaslMechanism::ScramSha512);
    assert_eq!(k.user.as_deref(), Some("hune_ro"));
    assert_eq!(k.password.as_deref(), Some("kfepass"));
    assert_eq!(k.client_id, "hune");
    assert_eq!(k.topics, ["orders", "refunds"]);
    assert_eq!(k.groups.as_deref(), Some(&["billing".to_string(), "audit".to_string()][..]));
    assert_eq!(k.isolation, KafkaIsolation::ReadCommitted);
    assert_eq!(k.connect_timeout, Duration::from_secs(5));
    assert_eq!(k.max_execution_time, Duration::from_secs(60));
    assert_eq!((k.max_result_rows, k.max_result_bytes, k.max_scan_offsets), (100_000, 33_554_432, 1_000_000));
    assert_eq!((k.max_fetch_bytes, k.max_batch_bytes, k.max_partitions), (268_435_456, 8_388_608, 256));
    assert_eq!((k.max_concurrent, k.queue_wait), (16, Duration::from_secs(5)));
    assert_eq!(k.max_concurrent_per_subject, Some(6));
    // The other values of the keys.
    let text = set(&open_file(&fx), "kafka.isolation", "\"read_uncommitted\"");
    assert_eq!(fx.load(&text).unwrap().config.kafka_sources[0].isolation, KafkaIsolation::ReadUncommitted);
    for (value, want) in [
        ("plain", KafkaSaslMechanism::Plain),
        ("scram-sha-256", KafkaSaslMechanism::ScramSha256),
        ("scram-sha-512", KafkaSaslMechanism::ScramSha512),
    ] {
        let text = set(&open_file(&fx), "kafka.sasl_mechanism", &quoted(value));
        assert_eq!(fx.load(&text).unwrap().config.kafka_sources[0].sasl_mechanism, want, "{value}");
    }
    // The mode `open` has no key per subject.
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert_eq!(loaded.config.kafka_sources[0].max_concurrent_per_subject, None);
    // `disable` has no CA bytes, and `none` has no user and no password.
    let k = &fx.load(&no_login_file(&fx)).unwrap().config.kafka_sources[0];
    assert_eq!((k.sasl_mechanism, k.user.as_deref(), k.password.as_deref()), (KafkaSaslMechanism::None, None, None));
    let k = &fx.load(&disabled_file(&fx)).unwrap().config.kafka_sources[0];
    assert_eq!((k.tls_mode, k.tls_ca_pem.as_ref()), (KafkaTlsMode::Disable, None));
    // The key `groups` is optional with no default.
    let text = remove(&open_file(&fx), "kafka.groups");
    assert_eq!(fx.load(&text).unwrap().config.kafka_sources[0].groups, None);
}

#[test]
fn k25_print_config_gives_each_key_with_its_source_and_hides_the_password() {
    let fx = Fx::new();
    let loaded = fx.load(&authzen_file(&fx)).unwrap();
    let expected = [
        "kafka \"events\".label = \"Events\"  # file",
        "kafka \"events\".brokers = [\"kafka-0:9093\", \"kafka-1:9093\", \"kafka-2:9093\"]  # file",
        "kafka \"events\".tls_mode = \"verify-full\"  # file",
        "kafka \"events\".tls.ca_file = \"/run/secrets/kafka-events-ca/ca.crt\"  # file",
        "kafka \"events\".sasl_mechanism = \"scram-sha-512\"  # file",
        "kafka \"events\".user = \"hune_ro\"  # file:/run/secrets/kafka-events/username",
        "kafka \"events\".password = <hidden>  # file:/run/secrets/kafka-events/password",
        "kafka \"events\".client_id = \"hune\"  # file",
        "kafka \"events\".topics = [\"orders\", \"refunds\"]  # file",
        "kafka \"events\".groups = [\"billing\", \"audit\"]  # file",
        "kafka \"events\".isolation = \"read_committed\"  # file",
        "kafka \"events\".connect_timeout = \"5s\"  # file",
        "kafka \"events\".max_execution_time = \"1m\"  # file",
        "kafka \"events\".max_result_rows = 100000  # file",
        "kafka \"events\".max_result_bytes = 33554432  # file",
        "kafka \"events\".max_scan_offsets = 1000000  # file",
        "kafka \"events\".max_fetch_bytes = 268435456  # file",
        "kafka \"events\".max_batch_bytes = 8388608  # file",
        "kafka \"events\".max_partitions = 256  # file",
        "kafka \"events\".max_concurrent = 16  # file",
        "kafka \"events\".queue_wait = \"5s\"  # file",
        "kafka \"events\".max_concurrent_per_subject = 6  # file",
    ];
    assert_eq!(kafka_lines(&fx, &loaded), expected);
    let out = render_print_config(&loaded);
    assert!(!out.contains("kfepass"));
    // The start log shows the source of each value that does not come from the file, and no secret.
    let config = start_log_config_json(&loaded);
    assert!(!config.contains("kfepass"));
    assert!(config.contains("\"kafka \\\"events\\\".password\":\"<hidden>\""), "{config}");
    assert!(config.contains("\"kafka \\\"events\\\".topics\":[\"orders\", \"refunds\"]"), "{config}");
    let sources = fx.back(&start_log_sources_json(&loaded));
    assert!(sources.contains("\"kafka \\\"events\\\".password\":\"file:/run/secrets/kafka-events/password\""));
    assert!(sources.contains("\"kafka \\\"events\\\".user\":\"file:/run/secrets/kafka-events/username\""));
    assert!(!format!("{:?}", loaded.config).contains("kfepass"));
    assert!(!format!("{loaded:?}").contains("kfepass"));
}

#[test]
fn k25_the_forms_env_and_file_show_their_source_and_the_password_stays_hidden() {
    let fx = Fx::new();
    let text = use_form(&open_file(&fx), "user_file", "user_env", "\"KFS_USER\"");
    let text = use_form(&text, "password_file", "password_env", "\"KFS_PASSWORD\"");
    let loaded = fx.load_env(&text, &[("KFS_USER", "role_a"), ("KFS_PASSWORD", "pw-from-env")]).unwrap();
    let out = render_print_config(&loaded);
    assert!(out.contains("kafka \"events\".user = \"role_a\"  # env:KFS_USER\n"), "{out}");
    assert!(out.contains("kafka \"events\".password = <hidden>  # env:KFS_PASSWORD\n"), "{out}");
    assert!(!out.contains("pw-from-env"));
    assert!(!format!("{loaded:?}").contains("pw-from-env"));
    let k = &loaded.config.kafka_sources[0];
    assert_eq!((k.user.as_deref(), k.password.as_deref()), (Some("role_a"), Some("pw-from-env")));
    // The form V of `user`.
    let text = use_form(&open_file(&fx), "user_file", "user", "\"role_b\"");
    let loaded = fx.load(&text).unwrap();
    assert!(render_print_config(&loaded).contains("kafka \"events\".user = \"role_b\"  # file\n"));
}

#[test]
fn k25_the_blocks_of_the_four_kinds_come_in_the_order_of_the_table() {
    let fx = Fx::new();
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let kf = |id: &str| fx.substitute(&block(false)).replace("kafka \"events\"", &format!("kafka \"{id}\""));
    let mg = fx.substitute(&mongodb::block(false, false));
    // The file order is kafka, mongodb, clickhouse: the output order is clickhouse, mongodb, kafka.
    let text = format!("{head}\n{}\n{}\n{mg}\nclickhouse \"prod\" {{{ch}", kf("zeta"), kf("alpha"));
    let loaded = fx.load(&text).unwrap();
    let ids: Vec<String> = loaded.config.kafka_sources.iter().map(|k| k.id.to_string()).collect();
    assert_eq!(ids, ["zeta", "alpha"]);
    let out = render_print_config(&loaded);
    let at = |needle: &str| out.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(at("clickhouse \"prod\".label") < at("mongodb \"events\".label"));
    assert!(at("mongodb \"events\".label") < at("kafka \"zeta\".label"));
    assert!(at("kafka \"zeta\".label") < at("kafka \"alpha\".label"));
}

#[test]
fn k25_a_partial_read_mode_loads_a_block_whose_files_do_not_exist() {
    let fx = Fx::new();
    let text = authzen_file(&fx);
    // The files of the block `kafka` do not exist: only a mode that reads no value of the block can load it.
    let no_secrets = text
        .replace(&fx.path("kfe-user"), &fx.path("missing/user"))
        .replace(&fx.path("kfe-pw"), &fx.path("missing/pw"));
    let no_files = no_secrets.replace(&fx.path("kfe-ca.crt"), &fx.path("missing/ca.crt"));
    assert!(fx.errors(&no_secrets).iter().any(|e| e.starts_with("kafka \"events\".user: cannot read the file")));
    // The modes of the store commands read no value outside `storage`, and check no value outside it.
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let loaded = load_mode(&fx, &no_files, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        assert_eq!(loaded.config.kafka_sources.len(), 1, "{mode:?}");
        assert!(!render_print_config(&loaded).contains("kfepass"));
    }
    // The mode `Nothing` reads no `_env` and no `_file` value, and it checks the CA file, which is a path of the file.
    let loaded = load_mode(&fx, &no_secrets, ReadMode::Nothing).unwrap_or_else(|e| panic!("{e:#?}"));
    let k = &loaded.config.kafka_sources[0];
    assert_eq!((k.user.as_deref(), k.password.as_deref()), (Some(""), Some("")));
    assert!(!render_print_config(&loaded).contains("kfepass"));
    let e = load_mode(&fx, &no_files, ReadMode::Nothing).unwrap_err();
    assert!(e[0].starts_with("kafka \"events\".tls.ca_file: cannot read the file"), "{e:?}");
    // A label that is not a source id: the mode `StoreCommands` does not check it and gives no entry.
    let bad = replace_once(&no_files, "kafka \"events\" {", "kafka \"Bad_Label\" {");
    let loaded = load_mode(&fx, &bad, ReadMode::StoreCommands).unwrap();
    assert!(loaded.config.kafka_sources.is_empty());
    let e = load_mode(&fx, &bad, ReadMode::ImportWrite).unwrap_err();
    assert!(e[0].starts_with("kafka \"Bad_Label\": expected a label that matches"), "{e:?}");
}

// ---------------------------------------------------------------------------------------
// The keys: necessary, forms, secrets, ranges and rules of values.
// ---------------------------------------------------------------------------------------

#[test]
fn k25_each_necessary_key_is_necessary_and_the_error_names_it() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let line = line_of(&base, "kafka \"events\" {");
    let not_necessary = ["kafka.max_concurrent_per_subject", "kafka.groups", "kafka.user", "kafka.password"];
    let mut count = 0;
    for key in SCHEMA.keys.iter().filter(|k| k.path.starts_with("kafka.") && !k.path.starts_with("kafka.tls.")) {
        if not_necessary.contains(&key.path) {
            continue;
        }
        let shown = key.path.replacen("kafka", "kafka \"events\"", 1);
        let errors = fx.errors(&remove(&base, key.path));
        assert_eq!(errors.len(), 1, "{shown}: {errors:?}");
        assert!(errors[0].starts_with(&format!("{shown}: missing attribute; expected ")), "{}", errors[0]);
        assert!(errors[0].ends_with(&format!("(line {line})")), "{}", errors[0]);
        count += 1;
    }
    assert_eq!(count, 17);
    // The key of the block `tls` is necessary when the block exists.
    let e = fx.one(&remove(&base, "kafka.tls.ca_file"));
    assert!(e.starts_with("kafka \"events\".tls.ca_file: missing attribute; expected an absolute path"), "{e}");
}

#[test]
fn k25_the_user_accepts_three_forms_and_the_password_two() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Two forms stop the start.
    let two = base.replace(
        "  user_file                  =",
        "  user                       = \"x\"\n  user_file                  =",
    );
    let e = fx.one(&two);
    assert!(e.starts_with("kafka \"events\".user: the file gives `user` at line"), "{e}");
    assert!(e.contains("and `user_file`; give exactly one form"), "{e}");
    // The password has no form V.
    let e = fx.one(&use_form(&base, "password_file", "password", "\"/x\""));
    assert!(e.contains("a secret accepts only `password_env` or `password_file`"), "{e}");
    // No form for the password: C43 gives the engine message of a necessary secret.
    let text = remove(&base, "kafka.password_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "kafka \"events\".password: missing secret; give `password_env` or `password_file` (line {})",
            line_of(&text, "kafka \"events\" {")
        )
    );
    // No form for the user.
    let text = remove(&base, "kafka.user_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "kafka \"events\".user: missing attribute; give `user`, `user_env` or `user_file` (a text of 1 to 255 bytes with no control character) (line {})",
            line_of(&text, "kafka \"events\" {")
        )
    );
    // A variable that does not exist, an empty variable, an absent file, an empty file.
    let env_form = |name: &str| use_form(&base, "password_file", "password_env", &quoted(name));
    let e = fx.one(&env_form("KFS_ABSENT"));
    assert_eq!(
        e,
        format!(
            "kafka \"events\".password: the environment variable KFS_ABSENT is not set (line {})",
            locate(&base, "kafka", "password_file").unwrap() + 1
        )
    );
    let e = fx.load_env(&env_form("KFS_EMPTY"), &[("KFS_EMPTY", "")]).unwrap_err();
    assert!(e[0].contains("the value of the environment variable KFS_EMPTY is empty"), "{e:?}");
    let e = fx.one(&set(&base, "kafka.password_file", "\"/nonexistent/kafka-password\""));
    assert!(e.starts_with("kafka \"events\".password: cannot read the file /nonexistent/kafka-password:"), "{e}");
    crate::config::test_support::write_file(fx.dir.path().join("empty"), "\n").unwrap();
    let e = fx.one(&set(&base, "kafka.password_file", &quoted(&fx.path("empty"))));
    assert!(e.contains(&format!("the file {} is empty", fx.path("empty"))), "{e}");
    let e = fx.one(&set(&base, "kafka.password_file", "\"relative\""));
    assert!(e.contains("expected an absolute path of 1 to 4096 bytes"), "{e}");
    let e = fx.one(&env_form("SSL_CERT_FILE"));
    assert!(e.contains("SSL_CERT_FILE"), "{e}");
    // The other keys refuse the forms E and F.
    let e = fx.one(&add_line(&base, "  brokers ", "  label_file = \"/x\""));
    assert!(e.contains("`label` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "client_id", "client_id_env", "\"X\""));
    assert!(e.contains("`client_id` accepts only a value in the file, not `_env` or `_file`"), "{e}");
    let e = fx.one(&use_form(&base, "sasl_mechanism", "sasl_mechanism_file", "\"/x\""));
    assert!(e.contains("`sasl_mechanism` accepts only a value in the file, not `_env` or `_file`"), "{e}");
}

#[test]
fn k25_a_secret_in_clear_text_stops_the_start_and_never_shows() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = use_form(&base, "password_file", "password", "\"hunter2\"");
    let e = fx.one(&text);
    assert_eq!(
        e,
        format!(
            "kafka \"events\".password: a secret accepts only `password_env` or `password_file`, but the file gives it in clear text (value hidden) (line {})",
            line_of(&text, "password = ")
        )
    );
    assert!(!e.contains("hunter2"));
    // Also with another form.
    let text = text.replace(
        "  password = \"hunter2\"",
        &format!("  password = \"hunter2\"\n  password_file = \"{}\"", fx.path("kfe-pw")),
    );
    let e = fx.one(&text);
    assert!(e.contains("in clear text") && !e.contains("hunter2"), "{e}");
}

#[test]
fn k25_a_value_outside_its_range_is_refused_with_the_key_the_type_and_the_value() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let cases = [
        ("kafka.max_concurrent", "257", "an integer from 1 to 256"),
        ("kafka.max_concurrent", "0", "an integer from 1 to 256"),
        ("kafka.max_concurrent_per_subject", "257", "an integer from 1 to 256"),
        ("kafka.max_concurrent_per_subject", "0", "an integer from 1 to 256"),
        ("kafka.max_partitions", "0", "an integer from 1 to 4096"),
        ("kafka.max_partitions", "4097", "an integer from 1 to 4096"),
        ("kafka.max_result_rows", "1000000001", "an integer from 1 to 1000000000"),
        ("kafka.max_result_rows", "0", "an integer from 1 to 1000000000"),
        ("kafka.max_result_bytes", "1048575", "a size in bytes from 1048576 to 1073741824"),
        ("kafka.max_result_bytes", "1073741825", "a size in bytes from 1048576 to 1073741824"),
        ("kafka.max_scan_offsets", "0", "an integer from 1 to 100000000"),
        ("kafka.max_scan_offsets", "100000001", "an integer from 1 to 100000000"),
        ("kafka.max_fetch_bytes", "1048575", "a size in bytes from 1048576 to 1073741824"),
        ("kafka.max_fetch_bytes", "1073741825", "a size in bytes from 1048576 to 1073741824"),
        ("kafka.max_batch_bytes", "1048575", "a size in bytes from 1048576 to 67108864"),
        ("kafka.max_batch_bytes", "67108865", "a size in bytes from 1048576 to 67108864"),
        ("kafka.connect_timeout", "\"99ms\"", "a duration from 100ms to 1m"),
        ("kafka.connect_timeout", "\"61s\"", "a duration from 100ms to 1m"),
        ("kafka.queue_wait", "\"61s\"", "a duration from 0s to 1m"),
        ("kafka.max_execution_time", "\"0s\"", "a duration from 1s to 1h"),
        ("kafka.max_execution_time", "\"3601s\"", "a duration from 1s to 1h"),
        ("kafka.tls_mode", "\"require\"", "\"verify-full\" or \"disable\""),
        ("kafka.isolation", "\"serializable\"", "\"read_committed\" or \"read_uncommitted\""),
        ("kafka.sasl_mechanism", "\"SCRAM-SHA-512\"", "\"none\", \"plain\", \"scram-sha-256\" or \"scram-sha-512\""),
    ];
    for (key, value, expected) in cases {
        let text = set(&base, key, value);
        let e = fx.one(&text);
        let shown = key.replacen("kafka", "kafka \"events\"", 1);
        assert!(e.starts_with(&format!("{shown}: expected {expected}, found {value}")), "{e}");
    }
    // No coercion: a text for an integer, an integer for a text, a text for a list.
    let e = fx.one(&set(&base, "kafka.max_partitions", "\"256\""));
    assert!(e.contains("expected an integer from 1 to 4096, found \"256\""), "{e}");
    let e = fx.one(&set(&base, "kafka.label", "7"));
    assert!(e.starts_with("kafka \"events\".label: expected a text"), "{e}");
    let e = fx.one(&set(&base, "kafka.topics", "\"orders\""));
    assert!(e.starts_with("kafka \"events\".topics: expected a list of 1 to 256 texts"), "{e}");
    let e = fx.one(&set(&base, "kafka.groups", "[1]"));
    assert!(e.starts_with("kafka \"events\".groups: expected a list of 1 to 256 texts"), "{e}");
    let e = fx.one(&set(&base, "kafka.brokers", "\"kafka-0:9093\""));
    assert!(e.starts_with("kafka \"events\".brokers: expected a list of 1 to 64 texts"), "{e}");
}

#[test]
fn k25_each_numeric_and_duration_key_accepts_its_minimum_and_its_maximum() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    // A key that depends on another goes with its companion: the contradictions C40, C41 and C45 hold.
    let budget = ("server.max_result_memory_bytes", "2147483648");
    let one_fetch = ("kafka.max_batch_bytes", "1048576");
    let one_slot = ("kafka.max_concurrent_per_subject", "1");
    type Companions<'a> = &'a [(&'a str, &'a str)];
    let cases: [(&str, &str, Companions); 27] = [
        ("kafka.max_result_rows", "1", &[]),
        ("kafka.max_result_rows", "1000000000", &[]),
        ("kafka.max_result_bytes", "1048576", &[]),
        ("kafka.max_result_bytes", "1073741824", &[budget]),
        ("kafka.max_scan_offsets", "1", &[]),
        ("kafka.max_scan_offsets", "100000000", &[]),
        ("kafka.max_fetch_bytes", "1048576", &[one_fetch]),
        ("kafka.max_fetch_bytes", "1073741824", &[]),
        ("kafka.max_batch_bytes", "1048576", &[]),
        ("kafka.max_batch_bytes", "67108864", &[]),
        ("kafka.max_partitions", "1", &[]),
        ("kafka.max_partitions", "4096", &[]),
        ("kafka.max_concurrent", "1", &[one_slot]),
        ("kafka.max_concurrent", "256", &[]),
        ("kafka.max_concurrent_per_subject", "1", &[]),
        ("kafka.max_concurrent_per_subject", "16", &[]),
        ("kafka.connect_timeout", "\"100ms\"", &[]),
        ("kafka.connect_timeout", "\"1m\"", &[]),
        ("kafka.queue_wait", "\"0s\"", &[]),
        ("kafka.queue_wait", "\"1m\"", &[]),
        ("kafka.max_execution_time", "\"1s\"", &[]),
        ("kafka.max_execution_time", "\"1h\"", &[]),
        ("kafka.label", "\"x\"", &[]),
        ("kafka.client_id", "\"a\"", &[]),
        ("kafka.isolation", "\"read_uncommitted\"", &[]),
        ("kafka.tls_mode", "\"verify-full\"", &[]),
        ("kafka.sasl_mechanism", "\"plain\"", &[]),
    ];
    for (key, value, companions) in cases {
        let mut text = set(&base, key, value);
        for (companion, v) in companions {
            text = set(&text, companion, v);
        }
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{key} = {value}");
    }
    // A label of 60 characters. A text of 61 characters is refused.
    assert!(fx.errors(&set(&base, "kafka.label", &quoted(&"é".repeat(60)))).is_empty());
    let e = fx.one(&set(&base, "kafka.label", &quoted(&"é".repeat(61))));
    assert!(e.contains("expected a text of 1 to 60 characters"), "{e}");
}

#[test]
fn k25_a_whole_number_of_seconds_is_necessary_for_max_execution_time() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let e = fx.one(&set(&base, "kafka.max_execution_time", "\"1500ms\""));
    assert!(
        e.starts_with("kafka \"events\".max_execution_time: expected a whole number of seconds, found \"1500ms\""),
        "{e}"
    );
    assert!(fx.errors(&set(&base, "kafka.max_execution_time", "\"2000ms\"")).is_empty());
}

#[test]
fn k25_the_block_label_follows_the_rule_of_13_12() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["0", "a-b", &"a".repeat(40)] {
        let text = replace_once(&base, "kafka \"events\" {", &format!("kafka \"{ok}\" {{"));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{ok}");
    }
    for bad in ["Events", "-a", "a_b", &"a".repeat(41)] {
        let text = replace_once(&base, "kafka \"events\" {", &format!("kafka \"{bad}\" {{"));
        let e = fx.one(&text);
        assert!(
            e.starts_with(&format!(
                "kafka \"{bad}\": expected a label that matches ^[a-z0-9][a-z0-9-]{{0,39}}$, found"
            )),
            "{e}"
        );
    }
}

#[test]
fn k25_the_client_id_matches_its_rule() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for ok in ["a", "A.b_c-d", "0", &"a".repeat(64)] {
        assert_eq!(fx.errors(&set(&base, "kafka.client_id", &quoted(ok))), Vec::<String>::new(), "{ok}");
    }
    for bad in ["a b", "a/b", "a:b", "é", "a@b", &"a".repeat(65)] {
        let e = fx.one(&set(&base, "kafka.client_id", &quoted(bad)));
        assert!(e.starts_with("kafka \"events\".client_id: expected a text"), "{bad}: {e}");
    }
    let e = fx.one(&set(&base, "kafka.client_id", "\"a b\""));
    assert!(e.contains("expected a text that matches ^[A-Za-z0-9._-]{1,64}$, found \"a b\""), "{e}");
}

#[test]
fn k25_the_list_topics_has_1_to_256_names_with_no_repeat() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for n in [1, 256] {
        let text = set(&base, "kafka.topics", &list(&names("t", n)));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{n}");
    }
    for n in [0, 257] {
        let e = fx.one(&set(&base, "kafka.topics", &list(&names("t", n))));
        assert!(
            e.starts_with("kafka \"events\".topics: expected a list of 1 to 256 texts, each of 1 to 249 bytes"),
            "{n}: {e}"
        );
    }
    for ok in ["a", "A", "a.b", "a_b", "a-b", "0", "...", "a..", &"t".repeat(249), "_a", "a__"] {
        assert_eq!(fx.errors(&set(&base, "kafka.topics", &format!("[\"{ok}\"]"))), Vec::<String>::new(), "{ok}");
    }
    for bad in ["a b", "a/b", "a:b", "é", "a$", "", &"t".repeat(250)] {
        let e = fx.one(&set(&base, "kafka.topics", &format!("[\"{bad}\"]")));
        assert!(e.starts_with("kafka \"events\".topics: expected "), "{bad}: {e}");
    }
    let e = fx.one(&set(&base, "kafka.topics", "[\"a b\"]"));
    assert!(e.contains("expected an item that matches ^[A-Za-z0-9._-]{1,249}$, found \"a b\""), "{e}");
    // The names `.` and `..`.
    for bad in [".", ".."] {
        let e = fx.one(&set(&base, "kafka.topics", &format!("[\"{bad}\"]")));
        assert!(e.contains(&format!("expected a topic that is not \".\" or \"..\", found \"{bad}\"")), "{e}");
    }
    // A repeated item: the comparison is exact and case-sensitive.
    let e = fx.one(&set(&base, "kafka.topics", "[\"a\", \"b\", \"a\"]"));
    assert!(e.contains("expected a list with no repeated item, found \"a\" more than once"), "{e}");
    assert_eq!(fx.errors(&set(&base, "kafka.topics", "[\"a\", \"A\"]")), Vec::<String>::new());
}

#[test]
fn k25_a_topic_that_starts_with_two_underscores_is_refused_with_the_text_of_13_13() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for name in ["__consumer_offsets", "__transaction_state", "__", "__a"] {
        let text = set(&base, "kafka.topics", &format!("[\"orders\", \"{name}\"]"));
        assert_eq!(
            fx.one(&text),
            format!(
                "kafka \"events\".topics: expected a topic that does not start with \"__\", found \"{name}\" (line {})",
                line_of(&text, "topics")
            )
        );
    }
    // One underscore, and two underscores that are not at the start, are valid.
    assert!(fx.errors(&set(&base, "kafka.topics", "[\"_a\", \"a__b\", \"a__\"]")).is_empty());
    // The rule is for `topics`. A group can start with two underscores.
    assert!(fx.errors(&set(&base, "kafka.groups", "[\"__g\"]")).is_empty());
}

#[test]
fn k25_the_list_groups_has_1_to_256_names_with_no_repeat() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for n in [1, 256] {
        let text = set(&base, "kafka.groups", &list(&names("g", n)));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{n}");
    }
    for n in [0, 257] {
        let e = fx.one(&set(&base, "kafka.groups", &list(&names("g", n))));
        assert!(
            e.starts_with("kafka \"events\".groups: expected a list of 1 to 256 texts, each of 1 to 249 bytes"),
            "{n}: {e}"
        );
    }
    for ok in ["a", "a:b", "a.b", "a_b", "a-b", ".", "..", &"g".repeat(249)] {
        assert_eq!(fx.errors(&set(&base, "kafka.groups", &format!("[\"{ok}\"]"))), Vec::<String>::new(), "{ok}");
    }
    for bad in ["a b", "a/b", "é", "a$", "a@b", "", &"g".repeat(250)] {
        let e = fx.one(&set(&base, "kafka.groups", &format!("[\"{bad}\"]")));
        assert!(e.starts_with("kafka \"events\".groups: expected "), "{bad}: {e}");
    }
    let e = fx.one(&set(&base, "kafka.groups", "[\"a b\"]"));
    assert!(e.contains("expected an item that matches ^[A-Za-z0-9._:-]{1,249}$, found \"a b\""), "{e}");
    let e = fx.one(&set(&base, "kafka.groups", "[\"x\", \"x\"]"));
    assert!(e.contains("expected a list with no repeated item, found \"x\" more than once"), "{e}");
    assert_eq!(fx.errors(&set(&base, "kafka.groups", "[\"x\", \"X\"]")), Vec::<String>::new());
}

#[test]
fn k25_the_list_brokers_has_1_to_64_items_of_the_form_host_and_port() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let brokers = |n: usize| list(&(0..n).map(|i| format!("kafka-{i}:9093")).collect::<Vec<_>>());
    for n in [1, 64] {
        assert_eq!(fx.errors(&set(&base, "kafka.brokers", &brokers(n))), Vec::<String>::new(), "{n}");
    }
    for n in [0, 65] {
        let e = fx.one(&set(&base, "kafka.brokers", &brokers(n)));
        assert!(e.starts_with("kafka \"events\".brokers: expected a list of 1 to 64 texts"), "{n}: {e}");
    }
    let with = |items: &[&str]| {
        let mut all: Vec<String> = vec!["kafka-0:9093".to_string()];
        all.extend(items.iter().map(|s| s.to_string()));
        set(&base, "kafka.brokers", &list(&all))
    };
    for ok in
        ["db:1", "db:65535", "10.0.0.5:9092", "[::1]:9092", "[2001:db8::1]:9093", "DB.Example.ORG:9093", "a-b.c:9"]
    {
        assert_eq!(fx.errors(&with(&[ok])), Vec::<String>::new(), "{ok}");
    }
    let rule =
        "expected an item that matches host:port, with an IPv6 address in brackets and a port from 1 to 65535, found";
    for bad in [
        "db",
        "db:",
        ":9093",
        "db:0",
        "db:65536",
        "db:09093",
        "db:+1",
        "db:1e3",
        "db:port",
        "::1:9093",
        "[::1]",
        "[::1]9093",
        "[::1:9093",
        "[db]:9093",
        "[10.0.0.1]:9093",
        "/var/run/kafka.sock",
        "/tmp/x:9093",
        "PLAINTEXT://db:9093",
        "kafka://db:9093",
        "user@db:9093",
        "@db:9093",
        "db:9093?x=1",
        "db:9093/x",
        "db/x:9093",
        "db :9093",
        " db:9093",
        "db:9093 ",
        "d_b:9093",
        "db:9093:9093",
    ] {
        let e = fx.one(&with(&[bad]));
        assert!(
            e.starts_with(&format!("kafka \"events\".brokers: {rule} {}", quoted(bad)))
                || e.starts_with("kafka \"events\".brokers: expected a list of 1 to 64 texts"),
            "{bad}: {e}"
        );
    }
    // A blank item and an item of one blank.
    for bad in ["", " "] {
        let e = fx.one(&with(&[bad]));
        assert!(e.starts_with("kafka \"events\".brokers: expected "), "{bad}: {e}");
    }
    // A repeat: names without case, equal ports, equal IP addresses.
    for dup in ["kafka-0:9093", "KAFKA-0:9093", "Kafka-0:9093"] {
        let e = fx.one(&with(&[dup]));
        assert!(e.contains("expected a list with no repeated item, found"), "{dup}: {e}");
    }
    assert_eq!(fx.errors(&with(&["kafka-0:9094"])), Vec::<String>::new());
    let e = fx.one(&set(&base, "kafka.brokers", "[\"[::1]:9093\", \"[0:0:0:0:0:0:0:1]:9093\"]"));
    assert!(e.contains("no repeated item"), "{e}");
    let e = fx.one(&set(&base, "kafka.brokers", "[\"[2001:DB8::1]:9093\", \"[2001:db8::1]:9093\"]"));
    assert!(e.contains("no repeated item"), "{e}");
    // The longest item has 262 bytes: 253 for the host, one colon and 5 for the port.
    let host = format!("{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(61));
    assert_eq!(host.len(), 253);
    assert_eq!(fx.errors(&set(&base, "kafka.brokers", &format!("[\"{host}:65535\"]"))), Vec::<String>::new());
    let e = fx.one(&set(&base, "kafka.brokers", &format!("[\"a{host}:65535\"]")));
    assert!(e.starts_with("kafka \"events\".brokers: expected "), "{e}");
}

#[test]
fn k25_an_unknown_key_and_a_duplicate_key_stop_the_start() {
    let fx = Fx::new();
    let base = open_file(&fx);
    for (name, value) in [
        ("bootstrap_servers", "\"kafka:9092\""),
        ("group_id", "\"hune\""),
        ("security_protocol", "\"SSL\""),
        ("jaas_config", "\"x\""),
        ("properties_file", "\"/x\""),
        ("tls_ca_file", "\"/x\""),
    ] {
        let text = add_line(&base, "  brokers ", &format!("  {name} = {value}"));
        let e = fx.one(&text);
        assert!(e.starts_with(&format!("kafka \"events\".{name}: unknown attribute")), "{e}");
    }
    let text = add_line(&base, "  topics ", "  topics = [\"x\"]");
    let errors = fx.errors(&text);
    assert!(errors.iter().any(|e| e.contains("duplicate attribute")), "{errors:?}");
    let at = base.rfind("  tls {").unwrap();
    let text = format!("{}  options {{\n  }}\n\n{}", &base[..at], &base[at..]);
    let e = fx.one(&text);
    assert!(e.starts_with("kafka \"events\".options: unknown block"), "{e}");
    let text = replace_once(&base, "    ca_file = ", "    server_name = \"kafka-0\"\n    ca_file = ");
    let e = fx.one(&text);
    assert!(e.starts_with("kafka \"events\".tls.server_name: unknown attribute"), "{e}");
}

// ---------------------------------------------------------------------------------------
// The modes of the keys: tls_mode, sasl_mechanism.
// ---------------------------------------------------------------------------------------

#[test]
fn k25_each_tls_mode_has_the_keys_that_it_needs_and_none_that_it_forbids() {
    let fx = Fx::new();
    for (mode, tls) in [("verify-full", true), ("disable", false)] {
        let base = if tls { open_file(&fx) } else { disabled_file(&fx) };
        assert_eq!(fx.errors(&base), Vec::<String>::new(), "{mode}");
        // The CA file is read and checked as the other CA files are.
        if tls {
            let e = fx.one(&set(&base, "kafka.tls.ca_file", "\"/nonexistent/ca.crt\""));
            assert!(e.starts_with("kafka \"events\".tls.ca_file: "), "{e}");
            crate::config::test_support::write_file(fx.dir.path().join("bad.pem"), "not a certificate\n").unwrap();
            let e = fx.one(&set(&base, "kafka.tls.ca_file", &quoted(&fx.path("bad.pem"))));
            assert!(e.starts_with("kafka \"events\".tls.ca_file: "), "{e}");
            let e = fx.one(&set(&base, "kafka.tls.ca_file", "\"relative.pem\""));
            assert!(e.contains("expected an absolute path"), "{e}");
        }
    }
}

#[test]
fn k25_each_sasl_mechanism_has_the_keys_that_it_needs_and_none_that_it_forbids() {
    let fx = Fx::new();
    let with_login = open_file(&fx);
    for mechanism in ["plain", "scram-sha-256", "scram-sha-512"] {
        let text = set(&with_login, "kafka.sasl_mechanism", &quoted(mechanism));
        assert_eq!(fx.errors(&text), Vec::<String>::new(), "{mechanism}");
        // The mechanism needs both keys.
        let line = line_of(&text, "kafka \"events\" {");
        let e = fx.one(&remove(&text, "kafka.user_file"));
        assert!(
            e.starts_with("kafka \"events\".user: missing attribute; give `user`, `user_env` or `user_file`"),
            "{e}"
        );
        assert!(e.ends_with(&format!("(line {line})")), "{e}");
        let e = fx.one(&remove(&text, "kafka.password_file"));
        assert_eq!(
            e,
            format!("kafka \"events\".password: missing secret; give `password_env` or `password_file` (line {line})")
        );
        // Without both keys the two errors come in the order of the table.
        let errors = fx.errors(&remove(&remove(&text, "kafka.user_file"), "kafka.password_file"));
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].starts_with("kafka \"events\".user: missing"), "{errors:?}");
        assert!(errors[1].starts_with("kafka \"events\".password: missing"), "{errors:?}");
    }
    // `none` has neither key.
    assert_eq!(fx.errors(&no_login_file(&fx)), Vec::<String>::new());
}

// ---------------------------------------------------------------------------------------
// The contradictions C14, C15 and C39 to C45.
// ---------------------------------------------------------------------------------------

#[test]
fn k25_c14_the_file_has_one_to_sixty_four_source_blocks_in_all_of_the_four_kinds() {
    let fx = Fx::new();
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let pg = fx.substitute(&postgres::block(false));
    let pg_body = pg.split_once("postgres \"metrics\" {").unwrap().1.to_string();
    let mg = fx.substitute(&mongodb::block(false, false));
    let mg_body = mg.split_once("mongodb \"events\" {").unwrap().1.to_string();
    let kf = fx.substitute(&block(false));
    let kf_body = kf.split_once("kafka \"events\" {").unwrap().1.to_string();
    let many = |clickhouse: usize, postgres: usize, mongodb: usize, kafka: usize| {
        let mut text = head.to_string();
        for i in 0..clickhouse {
            text.push_str(&format!("\nclickhouse \"c{i}\" {{{ch}"));
        }
        for i in 0..postgres {
            text.push_str(&format!("\npostgres \"p{i}\" {{{pg_body}"));
        }
        for i in 0..mongodb {
            text.push_str(&format!("\nmongodb \"m{i}\" {{{mg_body}"));
        }
        for i in 0..kafka {
            text.push_str(&format!("\nkafka \"k{i}\" {{{kf_body}"));
        }
        text
    };
    let all = "expected 1 to 64 blocks `clickhouse \"<label>\"`, `postgres \"<label>\"`, `mongodb \"<label>\"`, `kafka \"<label>\"`, `prometheus \"<label>\"`, `mysql \"<label>\"` or `redis \"<label>\"` in all";
    // 64 in all, of the four kinds of this test.
    let loaded = fx.load(&many(16, 16, 16, 16)).unwrap();
    assert_eq!((loaded.config.clickhouse.len(), loaded.config.kafka_sources.len()), (16, 16));
    // Only kafka blocks: one is enough, and 64 are enough.
    assert_eq!(fx.load(&many(0, 0, 0, 1)).unwrap().config.kafka_sources.len(), 1);
    assert_eq!(fx.load(&many(0, 0, 0, 64)).unwrap().config.kafka_sources.len(), 64);
    // 65 in all is a contradiction; 65 of one kind is an error of the engine.
    assert_eq!(
        fx.one(&many(16, 16, 16, 17)),
        format!("clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis: {all}, found 65")
    );
    assert_eq!(fx.one(&many(0, 0, 0, 65)), "kafka: expected 0 to 64 blocks `kafka \"<label>\"`, found 65");
    assert_eq!(
        fx.one(&many(0, 0, 0, 0)),
        format!("clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis: {all}, found 0")
    );
}

#[test]
fn k25_c15_a_label_is_unique_across_the_four_kinds() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // Later than a clickhouse block.
    let text = replace_once(&base, "kafka \"events\" {", "kafka \"prod\" {");
    let first = line_of(&text, "clickhouse \"prod\" {");
    let second = line_of(&text, "kafka \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "kafka \"prod\": duplicate label; the first block with this label is `clickhouse \"prod\"` at line {first} (line {second})"
        )
    );
    // Later than a mongodb block, and than a postgres block.
    for (other, kind_block) in [
        ("mongodb", fx.substitute(&mongodb::block(false, false))),
        ("postgres", fx.substitute(&postgres::block(false))),
    ] {
        let text = append(&base, &kind_block);
        let old = if other == "mongodb" { "mongodb \"events\" {" } else { "postgres \"metrics\" {" };
        let text = replace_once(&text, old, &format!("{other} \"events\" {{"));
        let first = line_of(&text, "kafka \"events\" {");
        let second = line_of(&text, &format!("{other} \"events\" {{"));
        assert_eq!(
            fx.one(&text),
            format!(
                "{other} \"events\": duplicate label; the first block with this label is `kafka \"events\"` at line {first} (line {second})"
            )
        );
    }
    // The first block in the file owns the label, also when it is a kafka block.
    let local = fx.local();
    let (head, ch) = local.split_once("\nclickhouse \"prod\" {").unwrap();
    let kf = fx.substitute(&block(false)).replace("kafka \"events\"", "kafka \"prod\"");
    let text = format!("{head}\n{kf}\nclickhouse \"prod\" {{{ch}");
    let first = line_of(&text, "kafka \"prod\" {");
    let second = line_of(&text, "clickhouse \"prod\" {");
    assert_eq!(
        fx.one(&text),
        format!(
            "clickhouse \"prod\": duplicate label; the first block with this label is `kafka \"prod\"` at line {first} (line {second})"
        )
    );
    // The same label inside one kind stays an error of the engine.
    let text = append(&base, &fx.substitute(&block(false)));
    let e = fx.one(&text);
    assert!(e.starts_with("kafka \"events\": duplicate label; the first block with this label is at line"), "{e}");
}

#[test]
fn k25_c15_the_action_document_never_sees_two_sources_with_one_label() {
    // In the mode `authzen`, the duplicate label is the only error: the check of the action document does not add one.
    let fx = Fx::new();
    let text = replace_once(&authzen_file(&fx), "kafka \"events\" {", "kafka \"prod\" {");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("duplicate label"), "{errors:?}");
}

#[test]
fn k25_c39_the_block_tls_exists_only_with_verify_full() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // verify-full without the block.
    let text = remove_tls_of_kafka(&base);
    assert_eq!(
        fx.one(&text),
        format!(
            "kafka \"events\".tls: missing block; expected when `kafka \"events\".tls_mode` is \"verify-full\" (line {})",
            line_of(&text, "kafka \"events\" {")
        )
    );
    // disable with the block.
    let text = set(&base, "kafka.tls_mode", "\"disable\"");
    let tls_line = text.lines().enumerate().filter(|(_, l)| *l == "  tls {").map(|(i, _)| i + 1).last().unwrap();
    assert_eq!(
        fx.one(&text),
        format!(
            "kafka \"events\".tls: not permitted when `kafka \"events\".tls_mode` is \"disable\"; the key is only for `kafka \"events\".tls_mode` = \"verify-full\" (line {tls_line})"
        )
    );
    // disable without the block is valid.
    assert!(fx.errors(&disabled_file(&fx)).is_empty());
}

#[test]
fn k25_c40_the_memory_budget_is_at_least_two_times_the_result_bytes_of_each_source() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // The ClickHouse block has the same limit: C11 also finds it.
    let text = set(&base, "server.max_result_memory_bytes", "33554432");
    let errors = fx.errors(&text);
    assert!(
        errors.contains(
            &"server.max_result_memory_bytes, kafka \"events\".max_result_bytes: `server.max_result_memory_bytes` (33554432) is less than 2 x `kafka \"events\".max_result_bytes` (33554432)".to_string()
        ),
        "{errors:#?}"
    );
    // The exact limit (2 x) is valid.
    let text = set(&text, "kafka.max_result_bytes", "16777216");
    let text = set(&text, "clickhouse.max_result_bytes", "16777216");
    assert!(fx.errors(&text).is_empty());
    let text = set(&text, "kafka.max_result_bytes", "16777217");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("(33554432) is less than 2 x `kafka \"events\".max_result_bytes` (16777217)"));
}

#[test]
fn k25_c41_the_value_for_each_subject_is_at_most_max_concurrent() {
    let fx = Fx::new();
    let base = authzen_file(&fx);
    let text = set(&base, "kafka.max_concurrent_per_subject", "20");
    assert_eq!(
        fx.one(&text),
        "kafka \"events\".max_concurrent_per_subject, kafka \"events\".max_concurrent: `kafka \"events\".max_concurrent_per_subject` (20) is more than `kafka \"events\".max_concurrent` (16)"
    );
    assert!(fx.errors(&set(&base, "kafka.max_concurrent_per_subject", "16")).is_empty());
    let text = set(&set(&base, "kafka.max_concurrent_per_subject", "256"), "kafka.max_concurrent", "256");
    assert!(fx.errors(&text).is_empty());
}

#[test]
fn k25_c42_max_concurrent_per_subject_exists_only_in_the_mode_authzen() {
    let fx = Fx::new();
    let text = append(&fx.local(), &fx.substitute(&block(true)));
    assert_eq!(
        fx.one(&text),
        format!(
            "kafka \"events\".max_concurrent_per_subject: not permitted when `access.mode` is \"open\"; the key is only for `access.mode` = \"authzen\" (line {})",
            line_of(&text, "max_concurrent_per_subject")
        )
    );
    let text = remove(&authzen_file(&fx), "kafka.max_concurrent_per_subject");
    assert_eq!(
        fx.one(&text),
        format!(
            "kafka \"events\".max_concurrent_per_subject: missing attribute; expected an integer from 1 to 256 (line {})",
            line_of(&text, "kafka \"events\" {")
        )
    );
}

#[test]
fn k25_c43_user_and_password_exist_exactly_when_the_mechanism_is_not_none() {
    let fx = Fx::new();
    let mode_error = |key: &str, text: &str, needle: &str| {
        format!(
            "kafka \"events\".{key}: not permitted when `kafka \"events\".sasl_mechanism` is \"none\"; the key is only for `kafka \"events\".sasl_mechanism` = \"plain\", \"scram-sha-256\" or \"scram-sha-512\" (line {})",
            locate(text, "kafka", needle).unwrap() + 1
        )
    };
    // `none` with both keys: two errors, in the order of the table.
    let text = set(&open_file(&fx), "kafka.sasl_mechanism", "\"none\"");
    let errors = fx.errors(&text);
    assert_eq!(errors, [mode_error("user", &text, "user_file"), mode_error("password", &text, "password_file")]);
    // `none` with one key.
    let only_user = remove(&text, "kafka.password_file");
    assert_eq!(fx.one(&only_user), mode_error("user", &only_user, "user_file"));
    let only_password = remove(&text, "kafka.user_file");
    assert_eq!(fx.one(&only_password), mode_error("password", &only_password, "password_file"));
    // The forms of the keys do not change the rule.
    let text = use_form(&only_user, "user_file", "user", "\"x\"");
    assert_eq!(fx.one(&text), mode_error("user", &text, "user"));
    // `none` with no key is valid, and a mechanism with both keys is valid.
    assert!(fx.errors(&no_login_file(&fx)).is_empty());
    assert!(fx.errors(&open_file(&fx)).is_empty());
}

#[test]
fn k25_c44_the_mechanism_plain_needs_tls() {
    let fx = Fx::new();
    let text = set(&disabled_file(&fx), "kafka.sasl_mechanism", "\"plain\"");
    assert_eq!(
        fx.one(&text),
        "kafka \"events\".sasl_mechanism, kafka \"events\".tls_mode: `kafka \"events\".sasl_mechanism` (\"plain\") sends the password in clear text, and `kafka \"events\".tls_mode` is \"disable\"; give tls_mode = \"verify-full\" or a SCRAM mechanism"
    );
    // `plain` with TLS, and the SCRAM mechanisms without TLS, are valid.
    assert!(fx.errors(&set(&open_file(&fx), "kafka.sasl_mechanism", "\"plain\"")).is_empty());
    for mechanism in ["scram-sha-256", "scram-sha-512"] {
        assert!(fx.errors(&set(&disabled_file(&fx), "kafka.sasl_mechanism", &quoted(mechanism))).is_empty());
    }
    // `none` and `disable` is valid: the warnings W10 and W11 tell it.
    let text = set(&no_login_file(&fx), "kafka.tls_mode", "\"disable\"");
    let text = remove_tls_of_kafka(&text);
    assert!(fx.errors(&text).is_empty());
}

#[test]
fn k25_c45_one_batch_fits_in_the_bytes_of_one_query() {
    let fx = Fx::new();
    let base = open_file(&fx);
    let text = set(&set(&base, "kafka.max_batch_bytes", "67108864"), "kafka.max_fetch_bytes", "33554432");
    assert_eq!(
        fx.one(&text),
        "kafka \"events\".max_batch_bytes, kafka \"events\".max_fetch_bytes: `kafka \"events\".max_batch_bytes` (67108864) is more than `kafka \"events\".max_fetch_bytes` (33554432)"
    );
    // Equal values are valid.
    let text = set(&set(&base, "kafka.max_batch_bytes", "33554432"), "kafka.max_fetch_bytes", "33554432");
    assert!(fx.errors(&text).is_empty());
    let text = set(&set(&base, "kafka.max_batch_bytes", "1048577"), "kafka.max_fetch_bytes", "1048576");
    assert_eq!(fx.errors(&text).len(), 1);
}

#[test]
fn k25_stage_2_and_3_do_not_run_when_the_stage_before_has_an_error() {
    let fx = Fx::new();
    let base = open_file(&fx);
    // A wrong range (stage 1) and a duplicate label (stage 3): only the first one shows.
    let text = replace_once(&base, "kafka \"events\" {", "kafka \"prod\" {");
    let text = set(&text, "kafka.max_partitions", "0");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("kafka \"prod\".max_partitions:"));
    // A bad item of a list (stage 2) hides C45 (stage 3).
    let text = set(&set(&base, "kafka.max_batch_bytes", "67108864"), "kafka.max_fetch_bytes", "33554432");
    let text = set(&text, "kafka.topics", "[\"a b\"]");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("expected an item that matches"), "{errors:?}");
}

// ---------------------------------------------------------------------------------------
// The warnings W10 and W11.
// ---------------------------------------------------------------------------------------

#[test]
fn k25_w10_tls_mode_disable_for_a_broker_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let base = disabled_file(&fx);
    let loaded = fx.load(&base).unwrap();
    let w = kafka_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "kafka \"events\".tls_mode");
    assert_eq!(w[0].message, "kafka \"events\".tls_mode is disable for a host that is not a loopback address.");
    assert_eq!(loaded.warnings.last().unwrap().key, "kafka \"events\".tls_mode");
    for host in ["127.0.0.1:9092", "127.9.9.9:9092", "localhost:9092", "LocalHost:9092", "[::1]:9092"] {
        let loaded = fx.load(&set(&base, "kafka.brokers", &format!("[\"{host}\"]"))).unwrap();
        assert!(kafka_warnings(&loaded).is_empty(), "{host}");
    }
    // One broker that is not a loopback address is enough. One warning for the block, not one for each broker.
    let one_remote = set(&base, "kafka.brokers", "[\"127.0.0.1:9092\", \"localhost:9093\", \"kafka-2:9094\"]");
    assert_eq!(kafka_warnings(&fx.load(&one_remote).unwrap()).len(), 1);
    let two_remote = set(&base, "kafka.brokers", "[\"kafka-0:9092\", \"kafka-1:9093\"]");
    assert_eq!(kafka_warnings(&fx.load(&two_remote).unwrap()).len(), 1);
    // No warning with verify-full.
    let loaded = fx.load(&open_file(&fx)).unwrap();
    assert!(kafka_warnings(&loaded).is_empty());
}

#[test]
fn k25_w11_sasl_mechanism_none_for_a_broker_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let base = no_login_file(&fx);
    let loaded = fx.load(&base).unwrap();
    let w = kafka_warnings(&loaded);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].key, "kafka \"events\".sasl_mechanism");
    assert_eq!(
        w[0].message,
        "kafka \"events\".sasl_mechanism is none for a host that is not a loopback address: the broker sees no user."
    );
    for host in ["127.0.0.1:9092", "localhost:9092", "[::1]:9092"] {
        let loaded = fx.load(&set(&base, "kafka.brokers", &format!("[\"{host}\"]"))).unwrap();
        assert!(kafka_warnings(&loaded).is_empty(), "{host}");
    }
    let one_remote = set(&base, "kafka.brokers", "[\"127.0.0.1:9092\", \"kafka-2:9094\"]");
    assert_eq!(kafka_warnings(&fx.load(&one_remote).unwrap()).len(), 1);
    // No warning with a login.
    assert!(kafka_warnings(&fx.load(&open_file(&fx)).unwrap()).is_empty());
}

#[test]
fn k25_w10_and_w11_come_together_in_the_order_of_the_table_after_w9() {
    let fx = Fx::new();
    let text = set(&remove_tls_of_kafka(&no_login_file(&fx)), "kafka.tls_mode", "\"disable\"");
    let loaded = fx.load(&text).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["access.mode", "kafka \"events\".tls_mode", "kafka \"events\".sasl_mechanism"]);
    // With the block `geomap`, W9 comes before W10.
    let geomap = "geomap {\n  tile_url    = \"https://tiles.example.org/osm/{z}/{x}/{y}.png\"\n  attribution = \"Map tiles: example.org\"\n  max_zoom    = 19\n}";
    let loaded = fx.load(&append(&text, geomap)).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(
        keys,
        ["access.mode", "geomap.tile_url", "kafka \"events\".tls_mode", "kafka \"events\".sasl_mechanism"]
    );
}

// ---------------------------------------------------------------------------------------
// The reference document.
// ---------------------------------------------------------------------------------------

#[test]
fn k25_the_reference_document_has_the_rows_of_13_12d() {
    let doc = REFERENCE_DOC;
    for row in [
        "| `kafka \"<id>\"` | 0 to 64 | always | never |",
        "| `kafka \"<id>\".tls` | 0 or 1 | `tls_mode = \"verify-full\"` of the block | `tls_mode = \"disable\"` of the block |",
        "| `kafka \"<id>\".brokers` | a list of 1 to 64 texts, each of 1 to 262 bytes with no space and no control character | no | V | always | never | `[\"kafka-0:9093\", \"kafka-1:9093\", \"kafka-2:9093\"]` |",
        "| `kafka \"<id>\".user` | a text of 1 to 255 bytes with no control character | no | V, E, F | `sasl_mechanism` is not `\"none\"` | `sasl_mechanism = \"none\"` | `user_file = \"/run/secrets/kafka-events/username\"` |",
        "| `kafka \"<id>\".password` | a text of 1 to 1024 bytes | yes | E, F | `sasl_mechanism` is not `\"none\"` | `sasl_mechanism = \"none\"` | `password_file = \"/run/secrets/kafka-events/password\"` |",
        "| `kafka \"<id>\".groups` | a list of 1 to 256 texts, each of 1 to 249 bytes with no control character | no | V | never (the key is optional) | never |",
        "| `kafka \"<id>\".tls.ca_file` | an absolute path of 1 to 4096 bytes | no | V | `tls_mode = \"verify-full\"` | `tls_mode = \"disable\"` |",
        "| `kafka \"<id>\".max_concurrent_per_subject` | an integer from 1 to 256 | no | V | `access.mode = \"authzen\"` | `access.mode = \"open\"` | `6` |",
    ] {
        assert!(doc.contains(row), "{row}");
    }
    // Each key of the block has its reference value of 13.12d.
    let values = [
        ("label", "`\"Events\"`"),
        ("tls_mode", "`\"verify-full\"`"),
        ("sasl_mechanism", "`\"scram-sha-512\"`"),
        ("client_id", "`\"hune\"`"),
        ("topics", "`[\"orders\", \"refunds\"]`"),
        ("groups", "`[\"billing\", \"audit\"]`"),
        ("isolation", "`\"read_committed\"`"),
        ("connect_timeout", "`\"5s\"`"),
        ("max_execution_time", "`\"1m\"`"),
        ("max_result_rows", "`100000`"),
        ("max_result_bytes", "`33554432`"),
        ("max_scan_offsets", "`1000000`"),
        ("max_fetch_bytes", "`268435456`"),
        ("max_batch_bytes", "`8388608`"),
        ("max_partitions", "`256`"),
        ("max_concurrent", "`16`"),
        ("queue_wait", "`\"5s\"`"),
    ];
    for (key, value) in values {
        let row = doc
            .lines()
            .find(|l| l.starts_with(&format!("| `kafka \"<id>\".{key}` |")))
            .unwrap_or_else(|| panic!("{key}"));
        assert!(row.contains(&format!("| {value} |")), "{row}");
    }
    // The reference files hold no `kafka` block.
    assert!(!LOCAL.contains("kafka") && !DISTRIBUTED.contains("kafka"));
}
