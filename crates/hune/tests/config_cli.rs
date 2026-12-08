// SPDX-License-Identifier: MIT OR Apache-2.0
//! Black-box tests of the command line of the configuration: `check-config`,
//! `print-config`, `print-reference` and `version`, with the exit codes of 14.12.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/config");
const REFERENCE_DOC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/configuration-reference.md");

/// The secret files that the example files name.
const FILES: [(&str, &str, &str); 37] = [
    ("/run/secrets/clickhouse/password", "ch-pw", "chpass\n"),
    ("/run/secrets/clickhouse/ca.pem", "ch-ca.pem", "@ca-a.pem"),
    ("/run/secrets/pg/username", "pg-user", "app\n"),
    ("/run/secrets/pg/password", "pg-pw", "pgpass\n"),
    ("/run/secrets/pg-owner/username", "pg-owner-user", "hune_owner\n"),
    ("/run/secrets/pg-owner/password", "pg-owner-pw", "ownerpass\n"),
    ("/run/secrets/pg-ca/ca.crt", "pg-ca.crt", "@ca-b.pem"),
    ("/run/secrets/edge/jwks.json", "jwks.json", "@jwks.json"),
    ("/run/secrets/pdp/token", "pdp-token", "pdptoken\n"),
    ("/run/secrets/pdp/ca.pem", "pdp-ca.pem", "@ca-a.pem"),
    ("/run/secrets/postgres-metrics/username", "pgm-user", "hune_ro\n"),
    ("/run/secrets/postgres-metrics/password", "pgm-pw", "pgmpass-cli\n"),
    ("/run/secrets/postgres-metrics-ca/ca.crt", "pgm-ca.crt", "@ca-a.pem"),
    // The URI of 13.12b. `Setup::new` writes it with the path of the test CA file in `tlsCAFile`.
    ("/run/secrets/mongodb-events/uri", "mge-uri", ""),
    ("/run/secrets/mongodb-events/client.pem", "mge-client.pem", "@client-cert-key.pem"),
    ("/run/secrets/mongodb-events-ca/ca.crt", "mge-ca.crt", "@ca-a.pem"),
    ("/run/secrets/kafka-events/username", "kfe-user", "hune_ro\n"),
    ("/run/secrets/kafka-events/password", "kfe-pw", "kfepass-cli\n"),
    ("/run/secrets/kafka-events-ca/ca.crt", "kfe-ca.crt", "@ca-a.pem"),
    ("/run/secrets/prometheus/username", "prm-user", "hune_ro\n"),
    ("/run/secrets/prometheus/password", "prm-pw", "prmpass-cli\n"),
    ("/run/secrets/prometheus-ca/ca.crt", "prm-ca.crt", "@ca-a.pem"),
    ("/run/secrets/mysql-shop/username", "mys-user", "hune_ro\n"),
    ("/run/secrets/mysql-shop/password", "mys-pw", "myspass-cli\n"),
    ("/run/secrets/mysql-shop-ca/ca.crt", "mys-ca.crt", "@ca-a.pem"),
    ("/run/secrets/redis-cache/username", "rdc-user", "hune_ro\n"),
    ("/run/secrets/redis-cache/password", "rdc-pw", "rdcpass-cli\n"),
    ("/run/secrets/redis-cache-ca/ca.crt", "rdc-ca.crt", "@ca-a.pem"),
    ("/run/secrets/alerting-ca/ca.pem", "alerting-ca.pem", "@ca-b.pem"),
    ("/run/secrets/telegram/token", "tg-token", "123456:tg-token-cli\n"),
    ("/run/secrets/portal-oncall/api-key", "portal-key", "api_portal-key-cli\n"),
    ("/run/secrets/billing-webhook/api-key", "webhook-key", "webhook key cli\n"),
    ("/run/secrets/alerting-pg/username", "apg-user", "hune_alerting\n"),
    ("/run/secrets/alerting-pg/password", "apg-pw", "apgpass-cli\n"),
    ("/run/secrets/alerting-pg-owner/username", "apg-owner-user", "hune_alerting_owner\n"),
    ("/run/secrets/alerting-pg-owner/password", "apg-owner-pw", "apgownerpass-cli\n"),
    ("/run/secrets/alerting-pg-ca/ca.crt", "apg-ca.crt", "@ca-a.pem"),
];

/// The example block of 13.12a, for the mode `open`.
const POSTGRES_BLOCK: &str = r#"
postgres "metrics" {
  label                      = "Metrics"
  host                       = "hune-pg-ro"
  port                       = 5432
  database                   = "analytics"
  user_file                  = "/run/secrets/postgres-metrics/username"
  password_file              = "/run/secrets/postgres-metrics/password"
  search_path                = "metrics"
  tls_mode                   = "verify-full"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  ca_file                    = "/run/secrets/postgres-metrics-ca/ca.crt"
}
"#;

/// The example block of 13.12b, for the mode `open`.
const MONGODB_BLOCK: &str = r#"
mongodb "events" {
  label                      = "Events"
  uri_file                   = "/run/secrets/mongodb-events/uri"
  databases                  = ["analytics"]
  collections                = ["node_load", "node_events"]
  read_preference            = "secondaryPreferred"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
}
"#;

/// The example block of 13.12r, for the mode `open`.
const REDIS_BLOCK: &str = r#"
redis "cache" {
  label                      = "Cache"
  host                       = "keydb"
  port                       = 6379
  tls_mode                   = "verify-full"
  user_file                  = "/run/secrets/redis-cache/username"
  password_file              = "/run/secrets/redis-cache/password"
  account_check              = "acl"
  keys                       = ["rpc:ban:*", "hb:*"]
  redact                     = ["rpc:token:*"]
  connect_timeout            = "5s"
  max_execution_time         = "30s"
  max_result_rows            = 10000
  max_result_bytes           = 16777216
  max_value_bytes            = 1048576
  max_scan_steps             = 10000
  scan_count                 = 100
  max_concurrent             = 4
  queue_wait                 = "5s"
  ca_file                    = "/run/secrets/redis-cache-ca/ca.crt"
}
"#;

/// The example block of 13.12d, for the mode `open`.
const KAFKA_BLOCK: &str = r#"
kafka "events" {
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
  ca_file                    = "/run/secrets/kafka-events-ca/ca.crt"
}
"#;

/// The example block of 13.12p, for the mode `open`.
const PROMETHEUS_BLOCK: &str = r#"
prometheus "metrics" {
  label                      = "Metrics"
  url                        = "https://prometheus:9090"
  auth                       = "basic"
  user_file                  = "/run/secrets/prometheus/username"
  password_file              = "/run/secrets/prometheus/password"
  scrape_interval            = "15s"
  flags_check                = "required"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_series                 = 2000
  max_query_size             = 16384
  max_concurrent             = 16
  queue_wait                 = "5s"
  ca_file                    = "/run/secrets/prometheus-ca/ca.crt"
}
"#;

/// The example block of 13.12e, for the mode `open`.
const MYSQL_BLOCK: &str = r#"
mysql "shop" {
  label                      = "Shop"
  host                       = "hune-mysql-ro"
  port                       = 3306
  database                   = "shop"
  user_file                  = "/run/secrets/mysql-shop/username"
  password_file              = "/run/secrets/mysql-shop/password"
  auth_plugin                = "caching_sha2_password"
  tls_mode                   = "verify-full"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  ca_file                    = "/run/secrets/mysql-shop-ca/ca.crt"
}
"#;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(Path::new(FIXTURES).join(name)).unwrap()
}

struct Setup {
    dir: tempfile::TempDir,
}

impl Setup {
    fn new() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        for (_, name, content) in FILES {
            let content = match content.strip_prefix('@') {
                Some(f) => fixture(f),
                None => content.to_string(),
            };
            std::fs::write(dir.path().join(name), content).unwrap();
        }
        let setup = Setup { dir };
        let uri = format!(
            "mongodb://hune_ro:mgepass-cli@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile={}\n",
            setup.path("mge-ca.crt")
        );
        std::fs::write(setup.dir.path().join("mge-uri"), uri).unwrap();
        setup
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).display().to_string()
    }

    /// The text of an example file with the paths of the test files.
    fn config_text(&self, fixture_name: &str) -> String {
        let mut text = fixture(fixture_name);
        for (original, name, _) in FILES {
            text = text.replace(original, &self.path(name));
        }
        text
    }

    fn config(&self, fixture_name: &str) -> PathBuf {
        self.write("hune.hcl", &self.config_text(fixture_name))
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    /// The text of a block with the paths of the test files.
    fn back_paths(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (original, name, _) in FILES {
            out = out.replace(original, &self.path(name));
        }
        out
    }

    fn back(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (original, name, _) in FILES {
            out = out.replace(&self.path(name), original);
        }
        out
    }
}

fn hune(args: &[&str], env: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hune")).args(args).env_clear().envs(env.iter().copied()).output().unwrap()
}

fn text_of(bytes: &[u8]) -> String {
    text(bytes)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn check_config_on_a_good_file_prints_no_error_and_exits_0() {
    let s = Setup::new();
    let config = s.config("local.hcl");
    let out = hune(&["check-config", "--config", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "");
    // The warning W1 goes on the standard error.
    assert_eq!(
        text(&out.stderr),
        "warning: access.mode: access.mode is open: Hune checks no identity and asks no PDP. A proxy that authenticates the users must guard each route of server.listen.\n"
    );
}

#[test]
fn check_config_accepts_the_short_option_and_the_distributed_file() {
    let s = Setup::new();
    let config = s.config("distributed.hcl");
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(
        text(&out.stderr),
        "warning: server.listen: server.listen has a wildcard host: make sure that only the edge reaches this port (ProcurAuth 9.4).\n"
    );
}

#[test]
fn k10_check_config_on_a_file_with_five_errors_prints_five_errors_and_exits_1() {
    let s = Setup::new();
    let text_in = s
        .config_text("local.hcl")
        .replace("max_connections         = 1024", "max_connections         = \"1024\"")
        .replace("level = \"info\"", "level = \"loud\"")
        .replace("history_keep    = 100", "history_keep    = 0")
        .replace("queue_wait         = \"5s\"", "queue_wait         = \"2m\"")
        .replace(
            "ops_listen              = \"0.0.0.0:9090\"",
            "ops_listen              = \"0.0.0.0:9090\"\n  colour = \"red\"",
        );
    let config = s.write("bad.hcl", &text_in);
    let out = hune(&["check-config", "--config", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stdout), "");
    let err = text(&out.stderr);
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(lines.len(), 5, "{err}");
    assert!(lines[0].starts_with("server.colour: unknown attribute (line "), "{err}");
    assert!(
        lines
            .iter()
            .any(|l| l
                .starts_with("server.max_connections: expected an integer from 16 to 65536, found \"1024\" (line "))
    );
    assert!(lines.iter().any(|l| {
        l.starts_with("log.level: expected \"error\", \"warn\", \"info\" or \"debug\", found \"loud\" (line ")
    }));
    assert!(lines.iter().any(|l| {
        l.starts_with("storage.volume.history_keep: expected an integer from 1 to 10000, found 0 (line ")
    }));
    assert!(lines.iter().any(|l| {
        l.starts_with("clickhouse \"prod\".queue_wait: expected a duration from 0s to 1m, found \"2m\" (line ")
    }));
}

#[test]
fn a_missing_secret_file_stops_check_config_with_the_path() {
    let s = Setup::new();
    let config = s.config("local.hcl");
    std::fs::remove_file(s.dir.path().join("ch-pw")).unwrap();
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    let err = text(&out.stderr);
    assert!(err.contains("clickhouse \"prod\".password: cannot read the file "), "{err}");
    assert!(err.contains("ch-pw: No such file or directory"), "{err}");
}

#[test]
fn k11_print_config_prints_the_value_and_the_source_of_each_key() {
    let s = Setup::new();
    let config = s.config("local.hcl");
    let out = hune(&["print-config", "--config", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(s.back(&text(&out.stdout)), fixture("local.print-config.txt"));
    assert!(!text(&out.stdout).contains("chpass"));
    assert!(text(&out.stderr).starts_with("warning: access.mode:"));
}

#[test]
fn print_config_shows_the_key_query_inspect_with_its_default_and_its_source() {
    let s = Setup::new();
    let base = s.config_text("local.hcl");
    // The key is absent: the default `false` applies, with the source `default`.
    let config = s.write("absent.hcl", &base);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).contains("server.query_inspect = false  # default\n"), "{}", text(&out.stdout));
    // The key is in the file.
    let with = base.replace(
        "  ops_listen              = \"0.0.0.0:9090\"\n",
        "  ops_listen              = \"0.0.0.0:9090\"\n  query_inspect           = true\n",
    );
    let config = s.write("true.hcl", &with);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).contains("server.query_inspect = true  # file\n"), "{}", text(&out.stdout));
    // A variable that the file does not name changes nothing, and the key has no `_env` form.
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[("HUNE_QUERY_INSPECT", "false")]);
    assert!(text(&out.stdout).contains("server.query_inspect = true  # file\n"));
    let env_form = base.replace(
        "  ops_listen              = \"0.0.0.0:9090\"\n",
        "  ops_listen              = \"0.0.0.0:9090\"\n  query_inspect_env       = \"HUNE_QUERY_INSPECT\"\n",
    );
    let config = s.write("env.hcl", &env_form);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[("HUNE_QUERY_INSPECT", "true")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("server.query_inspect:"), "{}", text(&out.stderr));
    // A wrong type and the contradiction of the mode authzen.
    let bad = base.replace(
        "  ops_listen              = \"0.0.0.0:9090\"\n",
        "  ops_listen              = \"0.0.0.0:9090\"\n  query_inspect           = \"true\"\n",
    );
    let config = s.write("type.hcl", &bad);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("server.query_inspect: expected a boolean, found \"true\""),
        "{}",
        text(&out.stderr)
    );
    // A read-only store refuses the key: `storage.read_only = true` and `server.query_inspect` stop the start.
    let read_only = s
        .config_text("distributed.hcl")
        .replace(
            "  ops_listen              = \"0.0.0.0:9090\"\n",
            "  ops_listen              = \"0.0.0.0:9090\"\n  query_inspect           = true\n",
        )
        .replace("  read_only = false\n", "  read_only = true\n")
        .replace("  history                 = true\n", "")
        .replace("    history_keep        = 100\n", "");
    let config = s.write("read-only.hcl", &read_only);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains(
            "server.query_inspect: not permitted when `storage.read_only` is true; the key is only for `storage.read_only` = false (line "
        ),
        "{}",
        text(&out.stderr)
    );
}

/// The read-only example (a volume, the block `alerting.postgres`) as a writable volume with no block `alerting.postgres`:
/// the state of the alerts is the SQLite file of the volume.
fn writable_volume_text(s: &Setup) -> String {
    let text = s.config_text("read-only.hcl");
    let start = text.find("\n  postgres {\n").unwrap();
    let end = start + text[start..].find("\n  }\n").unwrap() + "\n  }\n".len();
    let text = format!("{}{}", &text[..start], &text[end..]);
    text.replace("  read_only = true\n", "  read_only = false\n")
        .replace(
            "  ops_listen              = \"0.0.0.0:9090\"\n",
            "  ops_listen              = \"0.0.0.0:9090\"\n  history                 = true\n",
        )
        .replace("    rescan_interval = \"5s\"\n", "    rescan_interval = \"5s\"\n    history_keep    = 100\n")
}

#[test]
fn print_config_shows_the_keys_of_the_single_store_with_their_sources() {
    let s = Setup::new();
    // A writable volume with the alert module on and no state key: the SQLite file of the volume, source `default`.
    let config = s.write("rw.hcl", &writable_volume_text(&s));
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = s.back(&text(&out.stdout));
    for line in [
        "storage.read_only = false  # file",
        "storage.volume.path = \"/var/lib/hune/dashboards\"  # file",
        "storage.volume.history_keep = 100  # file",
        "alerting.state_path = \"/var/lib/hune/dashboards/.hune/state.sqlite3\"  # default",
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    // A read-only volume with `alerting.state_path` in the file: the source is `file`, and the keys of a writable store
    // are absent.
    let state = s.path("state.sqlite3");
    let text_ro = writable_volume_text(&s)
        .replace("  read_only = false\n", "  read_only = true\n")
        .replace("  history                 = true\n", "")
        .replace("    history_keep    = 100\n", "")
        .replace(
            "  public_url                 = \"https://hune.example.org\"\n",
            &format!("  public_url                 = \"https://hune.example.org\"\n  state_path                 = \"{state}\"\n"),
        );
    let config = s.write("ro.hcl", &text_ro);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = s.back(&text(&out.stdout));
    for line in ["storage.read_only = true  # file", &format!("alerting.state_path = \"{}\"  # file", s.back(&state))] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(!stdout.contains("server.history") && !stdout.contains("history_keep"), "{stdout}");
    // The PostgreSQL store with a seed path.
    let dist = s.config_text("distributed.hcl").replace(
        "    history_keep        = 100\n",
        "    history_keep        = 100\n    seed_path           = \"/srv/hune/seed\"\n",
    );
    let config = s.write("seed.hcl", &dist);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = s.back(&text(&out.stdout));
    for line in ["storage.read_only = false  # file", "storage.postgres.seed_path = \"/srv/hune/seed\"  # file"] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(!stdout.contains("alerting.state_path"), "{stdout}");
}

#[test]
fn each_key_of_the_old_model_stops_check_config_and_print_config_with_its_name() {
    let s = Setup::new();
    let local = s.config_text("local.hcl");
    let dist = s.config_text("distributed.hcl");
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "primary of the volume",
            local.replace(
                "    rescan_interval = \"5s\"\n",
                "    rescan_interval = \"5s\"\n    primary         = true\n",
            ),
            "storage.volume.primary: unknown attribute (line ",
        ),
        (
            "title of the volume",
            local.replace(
                "    rescan_interval = \"5s\"\n",
                "    rescan_interval = \"5s\"\n    title           = \"Main\"\n",
            ),
            "storage.volume.title: unknown attribute (line ",
        ),
        (
            "primary of the PostgreSQL store",
            dist.replace(
                "    port                = 5432\n",
                "    port                = 5432\n    primary             = true\n",
            ),
            "storage.postgres.primary: unknown attribute (line ",
        ),
        (
            "title of the PostgreSQL store",
            dist.replace(
                "    port                = 5432\n",
                "    port                = 5432\n    title               = \"Archive\"\n",
            ),
            "storage.postgres.title: unknown attribute (line ",
        ),
        ("label of the volume", local.replace("  volume {\n", "  volume \"main\" {\n"), "storage.volume \"main\": "),
        (
            "a second volume",
            local.replace(
                "    history_keep    = 100\n  }\n",
                "    history_keep    = 100\n  }\n\n  volume {\n    path = \"/var/lib/hune/b\"\n  }\n",
            ),
            "storage.volume: duplicate block; the first one is at line ",
        ),
    ];
    for (name, text_in, expected) in cases {
        let config = s.write("old.hcl", &text_in);
        for command in ["check-config", "print-config"] {
            let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
            assert_eq!(out.status.code(), Some(1), "{name}: {command}");
            assert_eq!(text(&out.stdout), "", "{name}: {command}");
            assert!(text(&out.stderr).contains(expected), "{name}: {command}: {}", text(&out.stderr));
        }
    }
}

#[test]
fn k16_print_config_of_a_postgres_block_shows_the_sources_and_hides_the_password() {
    let s = Setup::new();
    let text = format!("{}{}", s.config_text("local.hcl"), s.back_paths(POSTGRES_BLOCK));
    let config = s.write("pg.hcl", &text);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    for line in [
        "postgres \"metrics\".host = \"hune-pg-ro\"  # file",
        "postgres \"metrics\".user = \"hune_ro\"  # file:/run/secrets/postgres-metrics/username",
        "postgres \"metrics\".password = <hidden>  # file:/run/secrets/postgres-metrics/password",
        "postgres \"metrics\".server_name = \"hune-pg-ro\"  # default",
        "postgres \"metrics\".max_concurrent = 16  # file",
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(!text_of(&out.stdout).contains("pgmpass-cli") && !text_of(&out.stderr).contains("pgmpass-cli"));
    // The ClickHouse blocks come before the PostgreSQL blocks.
    assert!(
        stdout.find("clickhouse \"prod\".queue_wait").unwrap() < stdout.find("postgres \"metrics\".label").unwrap()
    );
    // check-config accepts the file and a shared label stops it (C11).
    let check = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(0), "{}", text_of(&check.stderr));
    let shared = s.write("shared.hcl", &text.replace("postgres \"metrics\" {", "postgres \"prod\" {"));
    let check = hune(&["check-config", "-c", shared.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(1));
    assert!(
        text_of(&check.stderr).contains(
            "postgres \"prod\": duplicate label; the first block with this label is `clickhouse \"prod\"` at line"
        ),
        "{}",
        text_of(&check.stderr)
    );
    // A secret in clear text stops the start and the error never shows it.
    let clear = s.write("clear.hcl", &text.replace("password_file              =", "password                   ="));
    let check = hune(&["check-config", "-c", clear.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(1));
    assert!(text_of(&check.stderr).contains("postgres \"metrics\".password: a secret accepts only"));
    // The value comes from the named variable and from nothing else.
    let env_form = text.replace(
        &format!("password_file              = \"{}\"", s.path("pgm-pw")),
        "password_env               = \"PGS_CLI_PASSWORD\"",
    );
    let config = s.write("env.hcl", &env_form);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[("PGS_CLI_PASSWORD", "from-env")]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    assert!(text_of(&out.stdout).contains("postgres \"metrics\".password = <hidden>  # env:PGS_CLI_PASSWORD\n"));
    assert!(!text_of(&out.stdout).contains("from-env"));
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[("PGPASSWORD", "x"), ("PGHOST", "y")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text_of(&out.stderr).contains("the environment variable PGS_CLI_PASSWORD is not set"));
}

/// The refusal of a `mongodb` block by a build without the driver (8b.2): `check-config` and
/// `print-config` give the same error, and `print-config` writes nothing on the standard output.
#[cfg(not(feature = "mongo-driver"))]
#[test]
fn k18_a_build_without_the_driver_refuses_a_mongodb_block_in_check_config_and_print_config() {
    let s = Setup::new();
    let source = format!("{}{}", s.config_text("local.hcl"), s.back_paths(MONGODB_BLOCK));
    let config = s.write("mongo.hcl", &source);
    let line = source.lines().position(|l| l.starts_with("mongodb \"events\" {")).unwrap() + 1;
    let expected = format!("mongodb \"events\": this build has no MongoDB driver (line {line})\n");
    let check = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(1));
    assert_eq!(text(&check.stdout), "");
    assert_eq!(text(&check.stderr), expected);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(text(&out.stderr), expected);
    // The checks of the stage still find a mistake of the block, with the refusal in the same list.
    let bad = s.write(
        "bad.hcl",
        &source.replace("databases                  = [\"analytics\"]", "databases                  = [\"a.b\"]"),
    );
    let check = hune(&["check-config", "-c", bad.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(1));
    assert!(text(&check.stderr).contains("mongodb \"events\".databases: expected an item that matches"));
    assert!(text(&check.stderr).contains("this build has no MongoDB driver"));
    // A mistake of the key table comes first, alone (stage 1).
    let bad = s.write("bad1.hcl", &source.replace("max_concurrent             = 16", "max_concurrent             = 0"));
    let check = hune(&["check-config", "-c", bad.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(1));
    assert!(
        text(&check.stderr).contains("mongodb \"events\".max_concurrent: expected an integer from 1 to 256, found 0")
    );
    assert!(!text(&check.stderr).contains("MongoDB driver"));
    // A file with no `mongodb` block is valid.
    let good = hune(&["check-config", "-c", s.config("local.hcl").to_str().unwrap()], &[]);
    assert_eq!(good.status.code(), Some(0), "{}", text(&good.stderr));
}

/// With the driver, the example block of 13.12b gives the lines of 13.20 and hides the password of the URI.
#[cfg(feature = "mongo-driver")]
#[test]
fn k18_print_config_of_a_mongodb_block_shows_the_sources_and_hides_the_password() {
    let s = Setup::new();
    let text = format!("{}{}", s.config_text("local.hcl"), s.back_paths(MONGODB_BLOCK));
    let config = s.write("mongo.hcl", &text);
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    for line in [
        "mongodb \"events\".uri = \"mongodb://hune_ro:<hidden>@hune-mongo-ro:27017/?authSource=admin&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt\"  # file:/run/secrets/mongodb-events/uri",
        "mongodb \"events\".databases = [\"analytics\"]  # file",
        "mongodb \"events\".collections = [\"node_load\", \"node_events\"]  # file",
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(!text_of(&out.stdout).contains("mgepass-cli") && !text_of(&out.stderr).contains("mgepass-cli"));
}

/// K18: a URI in the file with a password stops `check-config`, and the error never holds the password. A key file of
/// `tlsCertificateKeyFile` that does not exist stops the start with the path and the option. The option `tlsInsecure`
/// gives the warning W14 on the standard error.
#[cfg(feature = "mongo-driver")]
#[test]
fn k18_the_uri_checks_stop_check_config_and_tls_insecure_gives_a_warning() {
    let s = Setup::new();
    let base = format!("{}{}", s.config_text("local.hcl"), s.back_paths(MONGODB_BLOCK));
    let with_uri = |uri: &str| {
        base.replace(
            &format!("uri_file                   = \"{}\"", s.path("mge-uri")),
            &format!("uri = \"{}\"", s.back_paths(uri)),
        )
    };
    let clear = s.write("clear.hcl", &with_uri("mongodb://hune_ro:pw-cli-marker@db/?tls=true"));
    let check = hune(&["check-config", "-c", clear.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(1));
    assert!(
        text(&check.stderr).contains("found a password in the user information (value hidden)"),
        "{}",
        text(&check.stderr)
    );
    assert!(!text(&check.stderr).contains("pw-cli-marker"));
    let x509 = |key: &str| {
        format!(
            "mongodb://hune-mongo-ro:27017/analytics?authMechanism=MONGODB-X509&authSource=%24external&tls=true&tlsCAFile=/run/secrets/mongodb-events-ca/ca.crt&tlsCertificateKeyFile={key}&tlsInsecure=true&directConnection=true&serverSelectionTimeoutMS=5000"
        )
    };
    let missing = s.write("missing.hcl", &with_uri(&x509("/nonexistent/client.pem")));
    let check = hune(&["check-config", "-c", missing.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(1));
    let stderr = text(&check.stderr);
    assert!(stderr.contains("mongodb \"events\".uri: cannot read the file /nonexistent/client.pem: "), "{stderr}");
    assert!(stderr.contains("(option tlsCertificateKeyFile)"), "{stderr}");
    let good = s.write("x509.hcl", &with_uri(&x509("/run/secrets/mongodb-events/client.pem")));
    let check = hune(&["check-config", "-c", good.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(0), "{}", text(&check.stderr));
    assert!(
        text(&check.stderr).contains("warning: mongodb \"events\".uri: mongodb \"events\".uri has tlsInsecure=true: Hune does not check the certificate"),
        "{}",
        text(&check.stderr)
    );
}

/// The kind `kafka` has no driver feature: each build accepts the example block of 13.12d. `check-config` and
/// `print-config` show every key with its source and hide the password.
#[test]
fn k25_a_kafka_block_passes_check_config_and_print_config_and_hides_the_password() {
    let s = Setup::new();
    let text = format!("{}{}", s.config_text("local.hcl"), s.back_paths(KAFKA_BLOCK));
    let config = s.write("kafka.hcl", &text);
    let check = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(0), "{}", text_of(&check.stderr));
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    for line in [
        "kafka \"events\".label = \"Events\"  # file",
        "kafka \"events\".brokers = [\"kafka-0:9093\", \"kafka-1:9093\", \"kafka-2:9093\"]  # file",
        "kafka \"events\".tls_mode = \"verify-full\"  # file",
        "kafka \"events\".ca_file = \"/run/secrets/kafka-events-ca/ca.crt\"  # file",
        "kafka \"events\".sasl_mechanism = \"scram-sha-512\"  # file",
        "kafka \"events\".user = \"hune_ro\"  # file:/run/secrets/kafka-events/username",
        "kafka \"events\".password = <hidden>  # file:/run/secrets/kafka-events/password",
        "kafka \"events\".topics = [\"orders\", \"refunds\"]  # file",
        "kafka \"events\".groups = [\"billing\", \"audit\"]  # file",
        "kafka \"events\".max_batch_bytes = 8388608  # file",
        "kafka \"events\".queue_wait = \"5s\"  # file",
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert_eq!(stdout.lines().filter(|l| l.starts_with("kafka \"events\".")).count(), 21);
    assert!(!text_of(&out.stdout).contains("kfepass-cli") && !text_of(&out.stderr).contains("kfepass-cli"));
    // The password comes from a variable: the source shows the name and never the value.
    let env_text = text.replace(
        &format!("password_file              = \"{}\"", s.path("kfe-pw")),
        "password_env               = \"KFS_CLI_PASSWORD\"",
    );
    let config = s.write("kafka-env.hcl", &env_text);
    let args = ["print-config", "-c", config.to_str().unwrap()];
    let out = hune(&args, &[("KFS_CLI_PASSWORD", "from-env")]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    assert!(text_of(&out.stdout).contains("kafka \"events\".password = <hidden>  # env:KFS_CLI_PASSWORD\n"));
    assert!(!text_of(&out.stdout).contains("from-env"));
    let out = hune(&args, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text_of(&out.stderr)
            .contains("kafka \"events\".password: the environment variable KFS_CLI_PASSWORD is not set")
    );
}

/// A mistake in a `kafka` block stops `check-config` and `print-config` with the line of the key, and a warning shows.
#[test]
fn k25_a_bad_kafka_block_stops_check_config_and_a_warning_shows_on_the_standard_error() {
    let s = Setup::new();
    let source = format!("{}{}", s.config_text("local.hcl"), s.back_paths(KAFKA_BLOCK));
    let line = |body: &str, needle: &str| body.lines().position(|l| l.contains(needle)).unwrap() + 1;
    for (from, to, expected) in [
        (
            "topics                     = [\"orders\", \"refunds\"]",
            "topics                     = [\"orders\", \"__consumer_offsets\"]",
            "kafka \"events\".topics: expected a topic that does not start with \"__\", found \"__consumer_offsets\"",
        ),
        (
            "brokers                    = [\"kafka-0:9093\", \"kafka-1:9093\", \"kafka-2:9093\"]",
            "brokers                    = [\"PLAINTEXT://kafka-0:9093\"]",
            "kafka \"events\".brokers: expected an item that matches host:port",
        ),
        (
            "max_partitions             = 256",
            "max_partitions             = 0",
            "kafka \"events\".max_partitions: expected an integer from 1 to 4096, found 0",
        ),
    ] {
        let bad = source.replace(from, to);
        assert_ne!(bad, source);
        let config = s.write("bad.hcl", &bad);
        for command in ["check-config", "print-config"] {
            let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
            assert_eq!(out.status.code(), Some(1), "{command}");
            assert_eq!(text(&out.stdout), "");
            let at = line(&bad, to.split_whitespace().next().unwrap());
            assert!(text(&out.stderr).contains(expected), "{}", text(&out.stderr));
            assert!(text(&out.stderr).contains(&format!("(line {at})")), "{}", text(&out.stderr));
        }
    }
    // W8 and W11 are warnings: the exit code is 0 and the line is on the standard error.
    let warn = source
        .replace("tls_mode                   = \"verify-full\"", "tls_mode                   = \"disable\"")
        .replace("sasl_mechanism             = \"scram-sha-512\"", "sasl_mechanism             = \"none\"")
        .replace(&format!("  user_file                  = \"{}\"\n", s.path("kfe-user")), "")
        .replace(&format!("  password_file              = \"{}\"\n", s.path("kfe-pw")), "")
        .replace(&format!("  ca_file                    = \"{}\"\n", s.path("kfe-ca.crt")), "");
    let config = s.write("warn.hcl", &warn);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(err.contains("warning: kafka \"events\".tls_mode: kafka \"events\".tls_mode is disable for a host that is not a loopback address."), "{err}");
    assert!(err.contains("warning: kafka \"events\".sasl_mechanism: kafka \"events\".sasl_mechanism is none for a host that is not a loopback address: the broker sees no user."), "{err}");
}

/// The kind `prometheus` has no driver feature: each build accepts the example block of 13.12p. `check-config` and
/// `print-config` show every key with its source and hide the password.
#[test]
fn k25p_a_prometheus_block_passes_check_config_and_print_config_and_hides_the_password() {
    let s = Setup::new();
    let text = format!("{}{}", s.config_text("local.hcl"), s.back_paths(PROMETHEUS_BLOCK));
    let config = s.write("prometheus.hcl", &text);
    let check = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(0), "{}", text_of(&check.stderr));
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    for line in [
        "prometheus \"metrics\".label = \"Metrics\"  # file",
        "prometheus \"metrics\".url = \"https://prometheus:9090\"  # file",
        "prometheus \"metrics\".ca_file = \"/run/secrets/prometheus-ca/ca.crt\"  # file",
        "prometheus \"metrics\".server_name = \"prometheus\"  # default",
        "prometheus \"metrics\".auth = \"basic\"  # file",
        "prometheus \"metrics\".user = \"hune_ro\"  # file:/run/secrets/prometheus/username",
        "prometheus \"metrics\".password = <hidden>  # file:/run/secrets/prometheus/password",
        "prometheus \"metrics\".scrape_interval = \"15s\"  # file",
        "prometheus \"metrics\".flags_check = \"required\"  # file",
        "prometheus \"metrics\".max_series = 2000  # file",
        "prometheus \"metrics\".max_query_size = 16384  # file",
        "prometheus \"metrics\".queue_wait = \"5s\"  # file",
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert_eq!(stdout.lines().filter(|l| l.starts_with("prometheus \"metrics\".")).count(), 17);
    assert!(!text_of(&out.stdout).contains("prmpass-cli") && !text_of(&out.stderr).contains("prmpass-cli"));
    // The password comes from a variable: the source shows the name and never the value.
    let env_text = text.replace(
        &format!("password_file              = \"{}\"", s.path("prm-pw")),
        "password_env               = \"PRS_CLI_PASSWORD\"",
    );
    let config = s.write("prometheus-env.hcl", &env_text);
    let args = ["print-config", "-c", config.to_str().unwrap()];
    let out = hune(&args, &[("PRS_CLI_PASSWORD", "from-env")]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    assert!(text_of(&out.stdout).contains("prometheus \"metrics\".password = <hidden>  # env:PRS_CLI_PASSWORD\n"));
    assert!(!text_of(&out.stdout).contains("from-env"));
    let out = hune(&args, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text_of(&out.stderr)
            .contains("prometheus \"metrics\".password: the environment variable PRS_CLI_PASSWORD is not set")
    );
}

/// A mistake in a `prometheus` block stops `check-config` and `print-config` with the line of the key, and the warnings
/// W4, W12 and W13 show on the standard error.
#[test]
fn k25p_a_bad_prometheus_block_stops_check_config_and_a_warning_shows_on_the_standard_error() {
    let s = Setup::new();
    let source = format!("{}{}", s.config_text("local.hcl"), s.back_paths(PROMETHEUS_BLOCK));
    let line = |body: &str, needle: &str| body.lines().position(|l| l.contains(needle)).unwrap() + 1;
    for (from, to, expected) in [
        (
            "url                        = \"https://prometheus:9090\"",
            "url                        = \"https://prometheus:9090/a//b\"",
            "prometheus \"metrics\".url: expected a path prefix of 1 to 8 segments of [A-Za-z0-9._~-], found \"/a//b\"",
        ),
        (
            "max_series                 = 2000",
            "max_series                 = 0",
            "prometheus \"metrics\".max_series: expected an integer from 1 to 100000, found 0",
        ),
        (
            "max_query_size             = 16384",
            "max_query_size             = 65537",
            "prometheus \"metrics\".max_query_size: expected a size in bytes from 1024 to 65536, found 65537",
        ),
    ] {
        let bad = source.replace(from, to);
        assert_ne!(bad, source);
        let config = s.write("bad.hcl", &bad);
        for command in ["check-config", "print-config"] {
            let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
            assert_eq!(out.status.code(), Some(1), "{command}");
            assert_eq!(text(&out.stdout), "");
            let at = line(&bad, to);
            assert!(text(&out.stderr).contains(expected), "{}", text(&out.stderr));
            assert!(text(&out.stderr).contains(&format!("(line {at})")), "{}", text(&out.stderr));
        }
    }
    // W4, W12 and W13 are warnings: the exit code is 0 and the lines are on the standard error.
    let warn = source
        .replace(
            "url                        = \"https://prometheus:9090\"",
            "url                        = \"http://prometheus:9090\"",
        )
        .replace("auth                       = \"basic\"", "auth                       = \"none\"")
        .replace("flags_check                = \"required\"", "flags_check                = \"none\"")
        .replace(&format!("  user_file                  = \"{}\"\n", s.path("prm-user")), "")
        .replace(&format!("  password_file              = \"{}\"\n", s.path("prm-pw")), "")
        .replace(&format!("  ca_file                    = \"{}\"\n", s.path("prm-ca.crt")), "");
    let config = s.write("warn.hcl", &warn);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    for expected in [
        "warning: prometheus \"metrics\".url: prometheus \"metrics\".url has no TLS to a host that is not a loopback address.",
        "warning: prometheus \"metrics\".flags_check: prometheus \"metrics\".flags_check is none: the probe does not check the write routes of the server; the network must guard them (8d.12).",
        "warning: prometheus \"metrics\".auth: prometheus \"metrics\".auth is none for a host that is not a loopback address: the server sees no credential.",
    ] {
        assert!(err.contains(expected), "{expected}\n{err}");
    }
}

/// The kind `redis` has no driver feature: each build accepts the example block of 13.12r. `check-config` and
/// `print-config` show every key with its source and hide the password.
#[test]
fn k26_a_redis_block_passes_check_config_and_print_config_and_hides_the_password() {
    let s = Setup::new();
    let text = format!("{}{}", s.config_text("local.hcl"), s.back_paths(REDIS_BLOCK));
    let config = s.write("redis.hcl", &text);
    let check = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(0), "{}", text_of(&check.stderr));
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    for line in [
        "redis \"cache\".label = \"Cache\"  # file",
        "redis \"cache\".host = \"keydb\"  # file",
        "redis \"cache\".port = 6379  # file",
        "redis \"cache\".tls_mode = \"verify-full\"  # file",
        "redis \"cache\".ca_file = \"/run/secrets/redis-cache-ca/ca.crt\"  # file",
        "redis \"cache\".user = \"hune_ro\"  # file:/run/secrets/redis-cache/username",
        "redis \"cache\".password = <hidden>  # file:/run/secrets/redis-cache/password",
        "redis \"cache\".account_check = \"acl\"  # file",
        "redis \"cache\".keys = [\"rpc:ban:*\", \"hb:*\"]  # file",
        "redis \"cache\".redact = [\"rpc:token:*\"]  # file",
        "redis \"cache\".max_value_bytes = 1048576  # file",
        "redis \"cache\".queue_wait = \"5s\"  # file",
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert_eq!(stdout.lines().filter(|l| l.starts_with("redis \"cache\".")).count(), 19);
    assert!(!text_of(&out.stdout).contains("rdcpass-cli") && !text_of(&out.stderr).contains("rdcpass-cli"));
    // The password comes from a variable: the source shows the name and never the value.
    let env_text = text.replace(
        &format!("password_file              = \"{}\"", s.path("rdc-pw")),
        "password_env               = \"RDS_CLI_PASSWORD\"",
    );
    let config = s.write("redis-env.hcl", &env_text);
    let args = ["print-config", "-c", config.to_str().unwrap()];
    let out = hune(&args, &[("RDS_CLI_PASSWORD", "from-env")]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    assert!(text_of(&out.stdout).contains("redis \"cache\".password = <hidden>  # env:RDS_CLI_PASSWORD\n"));
    assert!(!text_of(&out.stdout).contains("from-env"));
    let out = hune(&args, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text_of(&out.stderr).contains("redis \"cache\".password: the environment variable RDS_CLI_PASSWORD is not set")
    );
}

/// A mistake in a `redis` block stops `check-config` and `print-config` with the line of the key, and a warning shows.
#[test]
fn k26_a_bad_redis_block_stops_check_config_and_a_warning_shows_on_the_standard_error() {
    let s = Setup::new();
    let source = format!("{}{}", s.config_text("local.hcl"), s.back_paths(REDIS_BLOCK));
    let line = |body: &str, needle: &str| body.lines().position(|l| l.contains(needle)).unwrap() + 1;
    for (from, to, expected) in [
        (
            "keys                       = [\"rpc:ban:*\", \"hb:*\"]",
            "keys                       = [\"*\"]",
            "redis \"cache\".keys: expected a key pattern with a prefix of 1 byte or more, found \"*\"",
        ),
        (
            "host                       = \"keydb\"",
            "host                       = \"[::1]\"",
            "redis \"cache\".host: expected a DNS name",
        ),
        (
            "scan_count                 = 100",
            "scan_count                 = 9",
            "redis \"cache\".scan_count: expected an integer from 10 to 1000, found 9",
        ),
        (
            "max_value_bytes            = 1048576",
            "max_value_bytes            = 67108864",
            "redis \"cache\".max_value_bytes, redis \"cache\".max_result_bytes: `redis \"cache\".max_value_bytes` (67108864) is more than `redis \"cache\".max_result_bytes` (16777216)",
        ),
    ] {
        let bad = source.replace(from, to);
        assert_ne!(bad, source);
        let config = s.write("bad.hcl", &bad);
        for command in ["check-config", "print-config"] {
            let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
            assert_eq!(out.status.code(), Some(1), "{command}");
            assert_eq!(text(&out.stdout), "");
            assert!(text(&out.stderr).contains(expected), "{}", text(&out.stderr));
            // A contradiction has no line. The other errors have the line of the key.
            if !expected.contains(", redis") {
                let at = line(&bad, to);
                assert!(text(&out.stderr).contains(&format!("(line {at})")), "{}", text(&out.stderr));
            }
        }
    }
    // W15 and W8 are warnings: the exit code is 0 and the line is on the standard error.
    let warn = source
        .replace("tls_mode                   = \"verify-full\"", "tls_mode                   = \"disable\"")
        .replace("account_check              = \"acl\"", "account_check              = \"none\"")
        .replace(&format!("  ca_file                    = \"{}\"\n", s.path("rdc-ca.crt")), "");
    let config = s.write("warn.hcl", &warn);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(err.contains("warning: redis \"cache\".account_check: redis \"cache\".account_check is none: the probe does not check that the account only reads."), "{err}");
    assert!(err.contains("warning: redis \"cache\".tls_mode: redis \"cache\".tls_mode is disable for a host that is not a loopback address: the password and the values cross the network in clear text."), "{err}");
}

/// The kind `mysql` has no driver feature: each build accepts the example block of 13.12e. `check-config` and
/// `print-config` show every key with its source and hide the password.
#[test]
fn my_a_mysql_block_passes_check_config_and_print_config_and_hides_the_password() {
    let s = Setup::new();
    let text = format!("{}{}", s.config_text("local.hcl"), s.back_paths(MYSQL_BLOCK));
    let config = s.write("mysql.hcl", &text);
    let check = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(check.status.code(), Some(0), "{}", text_of(&check.stderr));
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    let lines: Vec<&str> = stdout.lines().filter(|l| l.starts_with("mysql \"shop\".")).collect();
    assert_eq!(
        lines,
        [
            "mysql \"shop\".label = \"Shop\"  # file",
            "mysql \"shop\".host = \"hune-mysql-ro\"  # file",
            "mysql \"shop\".port = 3306  # file",
            "mysql \"shop\".database = \"shop\"  # file",
            "mysql \"shop\".user = \"hune_ro\"  # file:/run/secrets/mysql-shop/username",
            "mysql \"shop\".password = <hidden>  # file:/run/secrets/mysql-shop/password",
            "mysql \"shop\".auth_plugin = \"caching_sha2_password\"  # file",
            "mysql \"shop\".tls_mode = \"verify-full\"  # file",
            "mysql \"shop\".ca_file = \"/run/secrets/mysql-shop-ca/ca.crt\"  # file",
            "mysql \"shop\".connect_timeout = \"5s\"  # file",
            "mysql \"shop\".max_execution_time = \"1m\"  # file",
            "mysql \"shop\".max_result_rows = 100000  # file",
            "mysql \"shop\".max_result_bytes = 33554432  # file",
            "mysql \"shop\".max_query_size = 1048576  # file",
            "mysql \"shop\".max_concurrent = 16  # file",
            "mysql \"shop\".queue_wait = \"5s\"  # file",
        ]
    );
    // The `mysql` lines come after the `clickhouse` lines.
    assert!(stdout.find("clickhouse \"prod\".label").unwrap() < stdout.find("mysql \"shop\".label").unwrap());
    assert!(!text_of(&out.stdout).contains("myspass-cli") && !text_of(&out.stderr).contains("myspass-cli"));
    // The password comes from a variable: the source shows the name and never the value.
    let env_text = text.replace(
        &format!("password_file              = \"{}\"", s.path("mys-pw")),
        "password_env               = \"MYS_CLI_PASSWORD\"",
    );
    let config = s.write("mysql-env.hcl", &env_text);
    let args = ["print-config", "-c", config.to_str().unwrap()];
    let out = hune(&args, &[("MYS_CLI_PASSWORD", "from-env")]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    assert!(text_of(&out.stdout).contains("mysql \"shop\".password = <hidden>  # env:MYS_CLI_PASSWORD\n"));
    assert!(!text_of(&out.stdout).contains("from-env"));
    let out = hune(&args, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text_of(&out.stderr).contains("mysql \"shop\".password: the environment variable MYS_CLI_PASSWORD is not set")
    );
}

/// A mistake in a `mysql` block stops `check-config` and `print-config` with the line of the key, and a warning shows.
#[test]
fn my_a_bad_mysql_block_stops_check_config_and_a_warning_shows_on_the_standard_error() {
    let s = Setup::new();
    let source = format!("{}{}", s.config_text("local.hcl"), s.back_paths(MYSQL_BLOCK));
    let line = |body: &str, needle: &str| body.lines().position(|l| l.contains(needle)).unwrap() + 1;
    for (from, to, expected) in [
        (
            "host                       = \"hune-mysql-ro\"",
            "host                       = \"/var/run/mysqld/mysqld.sock\"",
            "mysql \"shop\".host: expected a DNS name of 1 to 253 bytes, or an IP address, found \"/var/run/mysqld/mysqld.sock\"",
        ),
        (
            "database                   = \"shop\"",
            "database                   = \"shop-db\"",
            "mysql \"shop\".database: expected a text that matches ^[A-Za-z0-9_]{1,64}$, found \"shop-db\"",
        ),
        (
            "max_concurrent             = 16",
            "max_concurrent             = 0",
            "mysql \"shop\".max_concurrent: expected an integer from 1 to 256, found 0",
        ),
    ] {
        let bad = source.replace(from, to);
        assert_ne!(bad, source);
        let config = s.write("bad.hcl", &bad);
        for command in ["check-config", "print-config"] {
            let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
            assert_eq!(out.status.code(), Some(1), "{command}");
            assert_eq!(text(&out.stdout), "");
            let at = line(&bad, to);
            assert!(text(&out.stderr).contains(expected), "{}", text(&out.stderr));
            assert!(text(&out.stderr).contains(&format!("(line {at})")), "{}", text(&out.stderr));
        }
    }
    // C30 stops the start: the plugin `caching_sha2_password` needs TLS.
    let no_tls = source
        .replace("tls_mode                   = \"verify-full\"", "tls_mode                   = \"disable\"")
        .replace(&format!("  ca_file                    = \"{}\"\n", s.path("mys-ca.crt")), "");
    let config = s.write("c74.hcl", &no_tls);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("mysql \"shop\".auth_plugin, mysql \"shop\".tls_mode: `mysql \"shop\".auth_plugin` (\"caching_sha2_password\") sends the password in clear text on its full login"), "{}", text(&out.stderr));
    // W8 is a warning: the exit code is 0 and the line is on the standard error.
    let warn = no_tls.replace(
        "auth_plugin                = \"caching_sha2_password\"",
        "auth_plugin                = \"mysql_native_password\"",
    );
    let config = s.write("warn.hcl", &warn);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(err.contains("warning: mysql \"shop\".tls_mode: mysql \"shop\".tls_mode is disable for a host that is not a loopback address."), "{err}");
}

#[test]
fn print_config_with_an_error_exits_1_and_prints_nothing_on_the_standard_output() {
    let s = Setup::new();
    let config = s.write("bad.hcl", "server {\n}\n");
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stdout), "");
    assert!(
        text(&out.stderr)
            .contains("server.listen: missing attribute; expected an IP address and a port in canonical form (line 1)")
    );
}

#[test]
fn print_config_reads_a_value_from_the_named_variable_and_nothing_else() {
    let s = Setup::new();
    let config =
        s.config_text("local.hcl").replace("user               = \"hune\"", "user_env           = \"CH_USER\"");
    let config = s.write("env.hcl", &config);
    let args = ["print-config", "-c", config.to_str().unwrap()];
    // The variable is not set.
    let out = hune(&args, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("clickhouse \"prod\".user: the environment variable CH_USER is not set (line "));
    // The variable is set.
    let out = hune(&args, &[("CH_USER", "reader")]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).contains("clickhouse \"prod\".user = \"reader\"  # env:CH_USER\n"));
}

/// A block `channel` of the type `email` whose login and password come from the variables that the file names (29.6).
const EMAIL_CHANNEL: &str = r#"
channel "mail-oncall" {
  type          = "email"
  label         = "Mail on-call"
  timeout       = "10s"
  smtp_host     = "smtp.example.org"
  smtp_port     = 465
  tls_mode      = "implicit"
  user_env      = "HUNE_TEST_SMTP_USER"
  password_env  = "HUNE_TEST_SMTP_PASSWORD"
  from          = "alerts@example.org"
  to            = ["oncall@example.org"]
}
"#;

#[test]
fn k14_variables_that_the_file_does_not_name_change_nothing() {
    let s = Setup::new();
    // The file has a `redis` block, so the rows of 13.24 for the kind `redis` have a block to change. The alert module is
    // on with a channel of each HTTP type (AL-K10), the token of the bot comes from a variable, and an `email` channel
    // takes its login and its password from variables (29.6).
    let redis = s.back_paths(REDIS_BLOCK).replace(
        "  queue_wait                 = \"5s\"\n",
        "  queue_wait                 = \"5s\"\n  max_concurrent_per_subject = 2\n",
    );
    let distributed = s
        .config_text("distributed.hcl")
        .replace(&format!("bot_token_file = \"{}\"", s.path("tg-token")), "bot_token_env  = \"HUNE_TEST_TG_TOKEN\"");
    assert!(distributed.contains("bot_token_env"));
    let config = s.write("hune.hcl", &format!("{distributed}{redis}{EMAIL_CHANNEL}"));
    let args = ["print-config", "-c", config.to_str().unwrap()];
    let named = [
        ("HUNE_TEST_TG_TOKEN", "123456:tg-token-env"),
        ("HUNE_TEST_SMTP_USER", "bot@example.org"),
        ("HUNE_TEST_SMTP_PASSWORD", "smtp-env-password"),
    ];
    let clean = hune(&args, &named);
    assert_eq!(clean.status.code(), Some(0), "{}", text(&clean.stderr));
    let bad = [
        ("RUST_LOG", "trace"),
        ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://127.0.0.2:4318"),
        ("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "http://127.0.0.2:4318"),
        ("OTEL_SDK_DISABLED", "true"),
        ("OTEL_SERVICE_NAME", "wrong"),
        ("OTEL_RESOURCE_ATTRIBUTES", "service.name=wrong"),
        ("OTEL_TRACES_SAMPLER", "always_off"),
        ("HTTP_PROXY", "http://127.0.0.3:3128"),
        ("HTTPS_PROXY", "http://127.0.0.3:3128"),
        ("ALL_PROXY", "http://127.0.0.3:3128"),
        ("NO_PROXY", "*"),
        ("http_proxy", "http://127.0.0.3:3128"),
        ("https_proxy", "http://127.0.0.3:3128"),
        ("SSL_CERT_FILE", "/nonexistent"),
        ("SSL_CERT_DIR", "/nonexistent"),
        ("PGHOST", "127.0.0.4"),
        ("PGPASSWORD", "wrong"),
        ("PGSSLMODE", "disable"),
        ("MONGODB_URI", "mongodb://127.0.0.4:27017/?tls=false&authMechanism=PLAIN"),
        ("MONGODB_HOST", "127.0.0.4"),
        ("MONGODB_USER", "wrong"),
        ("MONGODB_PASSWORD", "wrong"),
        ("MONGODB_TLS", "false"),
        ("MONGODB_AUTH_MECHANISM", "PLAIN"),
        ("MONGODB_READ_PREFERENCE", "primary"),
        ("MONGOSH_HOME", "/nonexistent"),
        ("REDIS_URL", "redis://127.0.0.4:6379"),
        ("REDIS_HOST", "127.0.0.4"),
        ("REDIS_PORT", "6380"),
        ("REDIS_PASSWORD", "wrong"),
        ("REDISCLI_AUTH", "wrong"),
        ("VALKEYCLI_AUTH", "wrong"),
        ("TZ", "Pacific/Kiritimati"),
        ("HUNE_LOG_LEVEL", "debug"),
        ("HUNE_LISTEN", "127.0.0.1:1"),
    ];
    let bad: Vec<(&str, &str)> = bad.iter().chain(named.iter()).copied().collect();
    let with_bad = hune(&args, &bad);
    assert_eq!(with_bad.status.code(), Some(0));
    assert_eq!(with_bad.stdout, clean.stdout, "print-config is byte-equal");
    assert_eq!(with_bad.stderr, clean.stderr);
    // The `redis` block keeps the values of the file: its host, its port and its login.
    let shown = text_of(&clean.stdout);
    for line in [
        "redis \"cache\".host = \"keydb\"  # file",
        "redis \"cache\".port = 6379  # file",
        "redis \"cache\".password = <hidden>  # file:",
        "channel \"ops-telegram\".bot_token = <hidden>  # env:HUNE_TEST_TG_TOKEN",
        "channel \"billing-webhook\".url = \"https://hooks.example.org/v1/alerts\"  # file",
        "channel \"mail-oncall\".user = \"bot@example.org\"  # env:HUNE_TEST_SMTP_USER",
        "channel \"mail-oncall\".password = <hidden>  # env:HUNE_TEST_SMTP_PASSWORD",
    ] {
        assert!(shown.contains(line), "{line}");
    }
    assert!(!shown.contains("127.0.0.4") && !shown.contains("6380") && !shown.contains("wrong"));
}

#[test]
fn al_k07_print_config_of_the_distributed_file_gives_the_lines_of_29_10() {
    let s = Setup::new();
    let config = s.config("distributed.hcl");
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = s.back(&text(&out.stdout));
    for line in [
        "alerting.max_series = 1000  # file",
        "alerting.value_retention = \"720h\"  # file",
        "channel \"ops-telegram\".bot_token = <hidden>  # file:/run/secrets/telegram/token",
        "channel \"ops-telegram\".chat_id = \"-1001234567890\"  # file",
        "channel \"portal-oncall\".base_url = \"https://portal.example.org\"  # file",
        "channel \"billing-webhook\".url = \"https://hooks.example.org/v1/alerts\"  # file",
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(stdout.ends_with(
        "channel \"billing-webhook\".header_value = <hidden>  # file:/run/secrets/billing-webhook/api-key\n"
    ));
    assert!(!stdout.contains("plain_http"), "{stdout}");
    for secret in ["tg-token-cli", "api_portal-key-cli", "webhook key cli"] {
        assert!(!text(&out.stdout).contains(secret) && !text(&out.stderr).contains(secret), "{secret}");
    }
    let local = hune(&["print-config", "-c", s.config("local.hcl").to_str().unwrap()], &[]);
    assert!(
        text(&local.stdout)
            .ends_with("clickhouse \"prod\".queue_wait = \"5s\"  # file\nalerting.enabled = false  # file\n")
    );
}

#[test]
fn al_k02_check_config_refuses_a_file_without_the_block_alerting() {
    let s = Setup::new();
    let without = s.config_text("local.hcl").replace("\nalerting {\n  enabled = false\n}\n", "");
    let config = s.write("old.hcl", &without);
    for command in ["check-config", "print-config"] {
        let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
        assert_eq!(out.status.code(), Some(1), "{command}");
        assert_eq!(text(&out.stdout), "", "{command}");
        assert_eq!(text(&out.stderr), "alerting: missing block\n", "{command}");
    }
}

#[test]
fn print_reference_gives_the_two_files_and_the_document() {
    let local = hune(&["print-reference", "--format", "hcl", "--profile", "local"], &[]);
    assert_eq!(local.status.code(), Some(0));
    assert_eq!(text(&local.stdout), fixture("local.hcl"));
    assert_eq!(text(&local.stderr), "");
    let distributed = hune(&["print-reference", "--profile", "distributed", "--format", "hcl"], &[]);
    assert_eq!(text(&distributed.stdout), fixture("distributed.hcl"));
    // K13: the committed document equals the output.
    let doc = hune(&["print-reference", "--format", "markdown"], &[]);
    assert_eq!(text(&doc.stdout), std::fs::read_to_string(REFERENCE_DOC).unwrap());
}

#[test]
fn print_reference_output_passes_check_config() {
    let s = Setup::new();
    for profile in ["local", "distributed"] {
        let out = hune(&["print-reference", "--format", "hcl", "--profile", profile], &[]);
        let mut generated = text(&out.stdout);
        for (original, name, _) in FILES {
            generated = generated.replace(original, &s.path(name));
        }
        let path = s.write("generated.hcl", &generated);
        let check = hune(&["check-config", "-c", path.to_str().unwrap()], &[]);
        assert_eq!(check.status.code(), Some(0), "{profile}: {}", text(&check.stderr));
    }
}

#[test]
fn command_line_errors_exit_with_2() {
    for args in [
        &[][..],
        &["check-config"][..],
        &["print-config"][..],
        &["check-config", "--config"][..],
        &["check-config", "--bogus", "x"][..],
        &["print-reference"][..],
        &["print-reference", "--format", "hcl"][..],
        &["print-reference", "--format", "xml", "--profile", "local"][..],
        &["no-such-command"][..],
    ] {
        let out = hune(args, &[]);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(text(&out.stdout), "", "{args:?}");
        assert!(text(&out.stderr).starts_with("hune: "), "{args:?}");
    }
}

#[test]
fn version_prints_the_version_and_reads_no_file() {
    let out = hune(&["version"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let line = text(&out.stdout);
    assert!(line.starts_with("hune 0.10.1 "), "{line}");
    assert_eq!(line.lines().count(), 1);
}

/// The block `owner` of the file DISTRIBUTED, with the paths of the test files. The reference files hold no block `owner`
/// (B6: it is optional).
const OWNER_BLOCK: &str = "\n    owner {\n      host              = \"hune-pg-rw\"\n      port              = 5432\n      user_file         = \"/run/secrets/pg-owner/username\"\n      password_file     = \"/run/secrets/pg-owner/password\"\n      statement_timeout = \"120s\"\n    }\n";

/// The text of the file DISTRIBUTED with the block `owner` after the block `storage.postgres`.
fn with_owner(s: &Setup) -> String {
    let text = s.config_text("distributed.hcl");
    let anchor = "    history_keep        = 100\n";
    assert_eq!(text.matches(anchor).count(), 1);
    text.replace(anchor, &format!("{anchor}{}", s.back_paths(OWNER_BLOCK)))
}

#[test]
fn print_config_shows_the_owner_values_of_a_store_without_the_block_owner_and_never_connects() {
    let s = Setup::new();
    let config = s.config("distributed.hcl");
    // The host `hune-pg-rw` does not exist here: the command reads the file and writes the lines, and no more.
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    for line in [
        "storage.postgres.schema_lock_timeout = \"1m\"  # file".to_string(),
        "storage.postgres.server_name = \"hune-pg-rw\"  # default".to_string(),
        "storage.postgres.owner.host = \"hune-pg-rw\"  # default".to_string(),
        "storage.postgres.owner.port = 5432  # default".to_string(),
        "storage.postgres.owner.user = \"app\"  # default".to_string(),
        "storage.postgres.owner.password = <hidden>  # default".to_string(),
        "storage.postgres.owner.statement_timeout = \"2m\"  # default".to_string(),
        format!("storage.postgres.schema_version = {}  # derived", hune_store::SCHEMA_VERSION),
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(!text_of(&out.stdout).contains("pgpass"));
    assert!(!text_of(&out.stderr).contains("pgpass"));
}

#[test]
fn print_config_shows_the_owner_block_with_its_sources_and_the_schema_number_and_never_connects() {
    let s = Setup::new();
    let config = s.write("owner.hcl", &with_owner(&s));
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let stdout = s.back(&text_of(&out.stdout));
    for line in [
        "storage.postgres.schema_lock_timeout = \"1m\"  # file".to_string(),
        "storage.postgres.owner.host = \"hune-pg-rw\"  # file".to_string(),
        "storage.postgres.owner.port = 5432  # file".to_string(),
        "storage.postgres.owner.user = \"hune_owner\"  # file:/run/secrets/pg-owner/username".to_string(),
        "storage.postgres.owner.password = <hidden>  # file:/run/secrets/pg-owner/password".to_string(),
        "storage.postgres.owner.statement_timeout = \"2m\"  # file".to_string(),
        format!("storage.postgres.schema_version = {}  # derived", hune_store::SCHEMA_VERSION),
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(!text_of(&out.stdout).contains("ownerpass"));
    assert!(!text_of(&out.stderr).contains("ownerpass"));
}

#[test]
fn an_empty_block_owner_stops_check_config_and_print_config_with_the_keys() {
    let s = Setup::new();
    let text = s.config_text("distributed.hcl");
    let anchor = "    history_keep        = 100\n";
    let empty = text.replace(anchor, &format!("{anchor}\n    owner {{\n    }}\n"));
    let config = s.write("empty-owner.hcl", &empty);
    for command in ["check-config", "print-config"] {
        let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
        assert_eq!(out.status.code(), Some(1), "{command}");
        assert_eq!(text_of(&out.stdout), "", "{command}");
        let err = text_of(&out.stderr);
        for key in ["user", "password", "statement_timeout"] {
            assert!(err.contains(&format!("storage.postgres.owner.{key}: missing")), "{command}: {err}");
        }
        assert!(!err.contains("storage.postgres.owner.host"), "{command}: {err}");
    }
    // Without the block the file is valid: the application role is the owner (B6).
    let config = s.config("distributed.hcl");
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
}

#[test]
fn the_owner_user_can_be_the_store_user_and_a_short_statement_timeout_stops_check_config() {
    let s = Setup::new();
    // One role for both (5.25, item 2): the owner role can be the role of `serve`, so the file loads.
    let same_role = with_owner(&s).replace(&s.path("pg-owner-user"), &s.path("pg-user"));
    let config = s.write("same-role.hcl", &same_role);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text_of(&out.stderr));
    let short = with_owner(&s).replace("statement_timeout = \"120s\"", "statement_timeout = \"30s\"");
    let config = s.write("short-timeout.hcl", &short);
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text_of(&out.stderr)
            .starts_with("storage.postgres.owner.statement_timeout, storage.postgres.schema_lock_timeout:"),
        "{}",
        text_of(&out.stderr)
    );
}

#[test]
fn al_k14_the_read_only_example_passes_check_config_and_print_config_shows_the_block() {
    let s = Setup::new();
    let config = s.config("read-only.hcl");
    let out = hune(&["check-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
    // The file gives W2 only.
    assert!(text(&out.stderr).starts_with("warning: server.listen: "), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr).lines().count(), 1, "{}", text(&out.stderr));
    // The host `hune-alerting-rw` does not exist here: the command reads the file and writes the lines, and no more.
    let out = hune(&["print-config", "-c", config.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = s.back(&text(&out.stdout));
    for line in [
        "storage.read_only = true  # file".to_string(),
        "alerting.postgres.host = \"hune-alerting-rw\"  # file".to_string(),
        "alerting.postgres.user = \"hune_alerting\"  # file:/run/secrets/alerting-pg/username".to_string(),
        "alerting.postgres.password = <hidden>  # file:/run/secrets/alerting-pg/password".to_string(),
        "alerting.postgres.owner.password = <hidden>  # file:/run/secrets/alerting-pg-owner/password".to_string(),
        format!("alerting.postgres.schema_version = {}  # derived", hune_store::SCHEMA_VERSION),
    ] {
        assert!(stdout.lines().any(|l| l == line), "{line}\n{stdout}");
    }
    assert!(!stdout.contains("storage.postgres."), "{stdout}");
    for secret in ["apgpass-cli", "apgownerpass-cli"] {
        assert!(!text(&out.stdout).contains(secret) && !text(&out.stderr).contains(secret), "{secret}");
    }
    // C46: a read-only volume with no block and no `alerting.state_path`: the two commands stop with the keys.
    let without = s.config_text("read-only.hcl");
    let start = without.find("\n  postgres {\n").unwrap();
    let end = start + without[start..].find("\n  }\n").unwrap() + "\n  }".len();
    let config = s.write("no-state.hcl", &format!("{}{}", &without[..start], &without[end..]));
    for command in ["check-config", "print-config"] {
        let out = hune(&[command, "-c", config.to_str().unwrap()], &[]);
        assert_eq!(out.status.code(), Some(1), "{command}");
        assert_eq!(text(&out.stdout), "", "{command}");
        assert_eq!(
            text(&out.stderr).trim_end(),
            "alerting.state_path, alerting.postgres: expected `alerting.state_path` or the block `alerting.postgres`: the volume is read-only, so Hune cannot keep the state of the alerts in it",
            "{command}"
        );
    }
}
