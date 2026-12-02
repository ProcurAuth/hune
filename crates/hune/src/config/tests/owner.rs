// SPDX-License-Identifier: MIT OR Apache-2.0
//! The block `storage.postgres.owner` and the key `storage.postgres.schema_lock_timeout` (13.10), the
//! contradictions C37 and C38 (13.14), the lines of `print-config` for them (13.20) and their read mode (13.18).
//!
//! Each test starts from the example file DISTRIBUTED. The owner files that it names exist in the test directory.
//! Each test fails on 0.3.4: that version has no block `owner` and no key `schema_lock_timeout`, so it stops the
//! start with `unknown block` and `unknown attribute` on this file.

use super::*;

const OWNER_USER_LINE: &str = "      user_file         = \"/run/secrets/pg-owner/username\"\n";
const OWNER_PASSWORD_LINE: &str = "      password_file     = \"/run/secrets/pg-owner/password\"\n";
const OWNER_PORT_LINE: &str = "      port              = 5432\n";
const OWNER_TIMEOUT_LINE: &str = "      statement_timeout = \"120s\"\n";
const LOCK_LINE: &str = "    schema_lock_timeout = \"60s\"\n";

/// The text of the whole block `owner` of the file DISTRIBUTED.
const OWNER_BLOCK: &str = "
    owner {
      host              = \"hune-pg-rw\"
      port              = 5432
      user_file         = \"/run/secrets/pg-owner/username\"
      password_file     = \"/run/secrets/pg-owner/password\"
      statement_timeout = \"120s\"
    }
";

/// The file DISTRIBUTED with the text of the test files, and one change in the block `owner`.
fn owner_with(fx: &Fx, from: &str, to: &str) -> String {
    replace_once(&fx.distributed(), &fx.substitute(from), &fx.substitute(to))
}

fn has(errors: &[String], needle: &str) -> bool {
    errors.iter().any(|e| e.contains(needle))
}

fn entry<'a>(loaded: &'a LoadedConfig, key: &str) -> &'a EffectiveEntry {
    loaded.effective.iter().find(|e| e.key == key).unwrap_or_else(|| panic!("{key}"))
}

#[test]
fn the_example_file_loads_and_the_typed_structure_holds_the_owner_block() {
    let fx = Fx::new();
    let pg = fx.load(&fx.distributed()).unwrap().config.storage.postgres.unwrap();
    assert_eq!(pg.connection.schema_lock_timeout, Duration::from_secs(60));
    assert_eq!(pg.connection.owner.host, "hune-pg-rw");
    assert_eq!(pg.connection.owner.port, 5432);
    // The line end of the file is not part of the value (13.5).
    assert_eq!(pg.connection.owner.user, "hune_owner");
    assert_eq!(pg.connection.owner.password.expose(), "ownerpass");
    assert_eq!(pg.connection.owner.statement_timeout, Duration::from_secs(120));
    // The debug output never shows the secret.
    assert!(!format!("{:?}", pg.connection.owner).contains("ownerpass"));
}

#[test]
fn a_store_without_the_block_owner_stops_the_start_and_the_error_names_the_block() {
    let fx = Fx::new();
    let text = replace_once(&fx.distributed(), &fx.substitute(OWNER_BLOCK), "");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].starts_with("storage.postgres.owner: missing block"), "{errors:#?}");
}

#[test]
fn an_empty_block_owner_names_each_missing_key() {
    let fx = Fx::new();
    let text = replace_once(&fx.distributed(), &fx.substitute(OWNER_BLOCK), "\n    owner {\n    }\n");
    let errors = fx.errors(&text);
    for key in ["host", "port", "user", "password", "statement_timeout"] {
        assert!(has(&errors, &format!("storage.postgres.owner.{key}: missing")), "{key}: {errors:#?}");
    }
    assert!(has(&errors, "storage.postgres.owner.password: missing secret; give `password_env` or `password_file`"));
}

#[test]
fn a_store_without_schema_lock_timeout_stops_the_start() {
    let fx = Fx::new();
    let text = replace_once(&fx.distributed(), LOCK_LINE, "");
    let error = fx.one(&text);
    assert!(
        error
            .starts_with("storage.postgres.schema_lock_timeout: missing attribute; expected a duration from 1s to 10m"),
        "{error}"
    );
}

#[test]
fn each_new_key_outside_its_range_is_refused_with_the_key_the_range_and_the_value() {
    let fx = Fx::new();
    let cases: [(&str, &str, &str, &str); 8] = [
        (LOCK_LINE, "    schema_lock_timeout = \"0s\"\n", "storage.postgres.schema_lock_timeout", "found \"0s\""),
        (LOCK_LINE, "    schema_lock_timeout = \"601s\"\n", "storage.postgres.schema_lock_timeout", "found \"601s\""),
        (OWNER_PORT_LINE, "      port              = 0\n", "storage.postgres.owner.port", "found 0"),
        (OWNER_PORT_LINE, "      port              = 65536\n", "storage.postgres.owner.port", "found 65536"),
        (
            OWNER_TIMEOUT_LINE,
            "      statement_timeout = \"0s\"\n",
            "storage.postgres.owner.statement_timeout",
            "found \"0s\"",
        ),
        (
            OWNER_TIMEOUT_LINE,
            "      statement_timeout = \"3601s\"\n",
            "storage.postgres.owner.statement_timeout",
            "found \"3601s\"",
        ),
        (
            "      host              = \"hune-pg-rw\"\n",
            "      host              = \"\"\n",
            "storage.postgres.owner.host",
            "found \"\"",
        ),
        (
            OWNER_USER_LINE,
            "      user              = \"0123456789012345678901234567890123456789012345678901234567890123\"\n",
            "storage.postgres.owner.user",
            "a text of 1 to 63 bytes with no control character, found",
        ),
    ];
    for (from, to, key, found) in cases {
        let error = fx.one(&owner_with(&fx, from, to));
        assert!(error.starts_with(&format!("{key}: expected ")), "{error}");
        assert!(error.contains(found), "{error}");
        // No clamping: the error holds the range, and the value in the file is not changed.
        assert!(error.contains("from") || error.contains("bytes"), "{error}");
    }
}

#[test]
fn the_ends_of_the_ranges_of_the_new_keys_load() {
    let fx = Fx::new();
    // 1s .. 600s for the lock, and the owner statement timeout is more than the lock (C38).
    for (lock, statement) in [("1s", "2s"), ("600s", "3600s")] {
        let text = owner_with(&fx, LOCK_LINE, &format!("    schema_lock_timeout = \"{lock}\"\n"));
        let text = replace_once(
            &text,
            &fx.substitute(OWNER_TIMEOUT_LINE),
            &format!("      statement_timeout = \"{statement}\"\n"),
        );
        let pg = fx.load(&text).unwrap_or_else(|e| panic!("{lock}: {e:#?}")).config.storage.postgres.unwrap();
        assert_eq!(pg.connection.schema_lock_timeout, Duration::from_secs(lock.trim_end_matches('s').parse().unwrap()));
    }
    for port in ["1", "65535"] {
        let text = owner_with(&fx, OWNER_PORT_LINE, &format!("      port              = {port}\n"));
        assert_eq!(
            fx.load(&text).unwrap().config.storage.postgres.unwrap().connection.owner.port,
            port.parse::<u16>().unwrap()
        );
    }
}

#[test]
fn the_owner_password_in_clear_text_is_refused_and_never_shown() {
    let fx = Fx::new();
    let text = owner_with(&fx, OWNER_PASSWORD_LINE, "      password          = \"hunter2-owner\"\n");
    let error = fx.one(&text);
    assert!(
        error.starts_with("storage.postgres.owner.password: a secret accepts only `password_env` or `password_file`"),
        "{error}"
    );
    assert!(error.contains("clear text (value hidden)"), "{error}");
    assert!(!error.contains("hunter2-owner"));
}

#[test]
fn an_unknown_key_in_the_block_owner_is_refused() {
    let fx = Fx::new();
    // The database and the TLS settings are those of `storage.postgres`: the block `owner` has no key for them.
    for extra in ["      database          = \"hune\"\n", "      sslmode           = \"disable\"\n"] {
        let text = owner_with(&fx, OWNER_PORT_LINE, &format!("{OWNER_PORT_LINE}{extra}"));
        let error = fx.one(&text);
        let name = extra.split_whitespace().next().unwrap();
        assert!(error.starts_with(&format!("storage.postgres.owner.{name}: unknown attribute")), "{error}");
    }
    let text = owner_with(&fx, OWNER_PORT_LINE, &format!("{OWNER_PORT_LINE}      tls {{\n      }}\n"));
    assert!(has(&fx.errors(&text), "unknown block"), "{:#?}", fx.errors(&text));
}

#[test]
fn a_duplicate_key_in_the_block_owner_is_refused() {
    let fx = Fx::new();
    let text = owner_with(&fx, OWNER_PORT_LINE, &format!("{OWNER_PORT_LINE}      port              = 5433\n"));
    let error = fx.one(&text);
    assert!(error.starts_with("storage.postgres.owner.port: duplicate attribute; the first one is at line"), "{error}");
    let text = owner_with(&fx, LOCK_LINE, &format!("{LOCK_LINE}    schema_lock_timeout = \"61s\"\n"));
    let error = fx.one(&text);
    assert!(error.starts_with("storage.postgres.schema_lock_timeout: duplicate attribute"), "{error}");
}

#[test]
fn a_second_block_owner_is_refused() {
    let fx = Fx::new();
    let text = replace_once(
        &fx.distributed(),
        &fx.substitute(OWNER_BLOCK),
        &fx.substitute(&format!("{OWNER_BLOCK}{OWNER_BLOCK}")),
    );
    let error = fx.one(&text);
    assert!(error.starts_with("storage.postgres.owner: duplicate block; the first one is at line"), "{error}");
}

#[test]
fn the_owner_user_takes_the_value_the_variable_or_the_file() {
    let fx = Fx::new();
    // The value in the file.
    let text = owner_with(&fx, OWNER_USER_LINE, "      user              = \"hune_owner\"\n");
    let loaded = fx.load(&text).unwrap();
    assert_eq!(entry(&loaded, "storage.postgres.owner.user").source, "file");
    assert_eq!(loaded.config.storage.postgres.unwrap().connection.owner.user, "hune_owner");
    // The variable that the file names, and no other variable.
    let text = owner_with(&fx, OWNER_USER_LINE, "      user_env          = \"OWNER_ROLE\"\n");
    let loaded = fx.load_env(&text, &[("OWNER_ROLE", "role_from_env")]).unwrap();
    assert_eq!(entry(&loaded, "storage.postgres.owner.user").source, "env:OWNER_ROLE");
    assert_eq!(loaded.config.storage.postgres.unwrap().connection.owner.user, "role_from_env");
    // The file: the value is the content without the last line end.
    let loaded = fx.load(&fx.distributed()).unwrap();
    assert_eq!(
        entry(&loaded, "storage.postgres.owner.user").source,
        fx.substitute("file:/run/secrets/pg-owner/username")
    );
    // A variable that is not set, an empty variable and an empty file stop the start.
    let text = owner_with(&fx, OWNER_USER_LINE, "      user_env          = \"OWNER_ROLE\"\n");
    assert!(fx.one(&text).starts_with("storage.postgres.owner.user: the environment variable OWNER_ROLE is not set"));
    let error = fx.load_env(&text, &[("OWNER_ROLE", "")]).err().unwrap().join("\n");
    assert!(
        error.starts_with("storage.postgres.owner.user: the value of the environment variable OWNER_ROLE is empty"),
        "{error}"
    );
}

#[test]
fn two_forms_of_the_owner_user_or_of_the_owner_password_are_refused() {
    let fx = Fx::new();
    let text = owner_with(&fx, OWNER_USER_LINE, &format!("{OWNER_USER_LINE}      user              = \"x\"\n"));
    let error = fx.one(&text);
    assert!(error.starts_with("storage.postgres.owner.user: the file gives `user_file` at line"), "{error}");
    assert!(error.contains("`user`") && error.contains("give exactly one form"), "{error}");
    let text =
        owner_with(&fx, OWNER_PASSWORD_LINE, &format!("{OWNER_PASSWORD_LINE}      password_env      = \"OWNER_PW\"\n"));
    let error = fx.one(&text);
    assert!(error.starts_with("storage.postgres.owner.password: the file gives `password_file` at line"), "{error}");
}

#[test]
fn the_owner_password_takes_the_variable() {
    let fx = Fx::new();
    let text = owner_with(&fx, OWNER_PASSWORD_LINE, "      password_env      = \"OWNER_PW\"\n");
    let loaded = fx.load_env(&text, &[("OWNER_PW", "from-the-variable")]).unwrap();
    assert_eq!(entry(&loaded, "storage.postgres.owner.password").source, "env:OWNER_PW");
    assert_eq!(entry(&loaded, "storage.postgres.owner.password").value, "<hidden>");
    assert_eq!(loaded.config.storage.postgres.unwrap().connection.owner.password.expose(), "from-the-variable");
}

#[test]
fn c37_the_owner_user_differs_from_the_user_of_the_store() {
    let fx = Fx::new();
    // The same role in two forms: the file of the store holds `app`, and the owner names `app` in the file.
    let text = owner_with(&fx, OWNER_USER_LINE, "      user              = \"app\"\n");
    let error = fx.one(&text);
    assert_eq!(
        error,
        "storage.postgres.owner.user, storage.postgres.user: `storage.postgres.owner.user` (\"app\") equals `storage.postgres.user`; the role of `serve` must not own the schema and must not change it; give the owner its own role"
    );
    // The same role through the files: the effective values are compared.
    let same_file = fx.substitute("/run/secrets/pg/username");
    let text = fx.distributed().replace(&fx.substitute("/run/secrets/pg-owner/username"), &same_file);
    assert!(
        fx.one(&text)
            .starts_with("storage.postgres.owner.user, storage.postgres.user: `storage.postgres.owner.user` (\"app\")")
    );
    // A variable gives the same role too.
    let text = owner_with(&fx, OWNER_USER_LINE, "      user_env          = \"OWNER_ROLE\"\n");
    let errors = fx.load_env(&text, &[("OWNER_ROLE", "app")]).err().unwrap();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    // Two different roles pass.
    assert!(fx.load_env(&text, &[("OWNER_ROLE", "owner")]).is_ok());
    assert!(fx.load(&fx.distributed()).is_ok());
}

#[test]
fn c37_is_skipped_by_a_read_mode_that_does_not_read_the_users() {
    let fx = Fx::new();
    // Both users come from the same file, but the mode `Nothing` reads no file: no value is known, so C37 cannot run.
    let same_file = fx.substitute("/run/secrets/pg/username");
    let text = fx.distributed().replace(&fx.substitute("/run/secrets/pg-owner/username"), &same_file);
    assert!(fx.load_mode_of(&text, ReadMode::Nothing).is_ok());
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite] {
        // The block `storage` is read: C37 runs.
        assert!(has(
            &fx.load_mode_of(&text, mode).err().unwrap(),
            "storage.postgres.owner.user, storage.postgres.user:"
        ));
    }
    // With the value in the file, the mode `Nothing` compares the two values.
    let text = owner_with(&fx, OWNER_USER_LINE, "      user              = \"app\"\n");
    let text = text.replace(
        &fx.substitute("    user_file           = \"/run/secrets/pg/username\"\n"),
        "    user                = \"app\"\n",
    );
    assert!(has(&fx.load_mode_of(&text, ReadMode::Nothing).err().unwrap(), "storage.postgres.owner.user"));
}

#[test]
fn c38_the_owner_statement_timeout_is_more_than_the_schema_lock_timeout() {
    let fx = Fx::new();
    for (lock, statement, shown_lock, shown_statement) in
        [("60s", "60s", "\"1m\"", "\"1m\""), ("60s", "30s", "\"1m\"", "\"30s\"")]
    {
        let text = owner_with(&fx, LOCK_LINE, &format!("    schema_lock_timeout = \"{lock}\"\n"));
        let text = replace_once(
            &text,
            &fx.substitute(OWNER_TIMEOUT_LINE),
            &format!("      statement_timeout = \"{statement}\"\n"),
        );
        let error = fx.one(&text);
        assert_eq!(
            error,
            format!(
                "storage.postgres.owner.statement_timeout, storage.postgres.schema_lock_timeout: `storage.postgres.owner.statement_timeout` ({shown_statement}) is not more than `storage.postgres.schema_lock_timeout` ({shown_lock}): the wait for the schema lock is one statement, so a shorter statement timeout cuts the wait; give an owner statement timeout that is more than the lock timeout"
            ),
            "{lock} {statement}"
        );
    }
    // One second more is enough.
    let text =
        replace_once(&fx.distributed(), &fx.substitute(OWNER_TIMEOUT_LINE), "      statement_timeout = \"61s\"\n");
    assert!(fx.load(&text).is_ok());
    // C38 runs in each read mode: the two values are in the file.
    let bad =
        replace_once(&fx.distributed(), &fx.substitute(OWNER_TIMEOUT_LINE), "      statement_timeout = \"60s\"\n");
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite, ReadMode::Nothing] {
        assert!(
            has(&fx.load_mode_of(&bad, mode).err().unwrap(), "storage.postgres.owner.statement_timeout,"),
            "{mode:?}"
        );
    }
}

#[test]
fn print_config_shows_each_owner_key_with_its_source_and_hides_the_password() {
    let fx = Fx::new();
    let loaded = fx.load(&fx.distributed()).unwrap();
    let out = fx.back(&render_print_config(&loaded));
    for line in [
        "storage.postgres.schema_lock_timeout = \"1m\"  # file",
        "storage.postgres.owner.host = \"hune-pg-rw\"  # file",
        "storage.postgres.owner.port = 5432  # file",
        "storage.postgres.owner.user = \"hune_owner\"  # file:/run/secrets/pg-owner/username",
        "storage.postgres.owner.password = <hidden>  # file:/run/secrets/pg-owner/password",
        "storage.postgres.owner.statement_timeout = \"2m\"  # file",
    ] {
        assert!(out.lines().any(|l| l == line), "{line}\n{out}");
    }
    assert!(!out.contains("ownerpass"));
    // The derived line of the schema number of the binary, after the last key of the block `storage.postgres`.
    let schema = format!("storage.postgres.schema_version = {}  # derived", hune_store::SCHEMA_VERSION);
    let lines: Vec<&str> = out.lines().collect();
    let at = lines.iter().position(|l| *l == schema).unwrap_or_else(|| panic!("{schema}\n{out}"));
    assert!(lines[at - 1].starts_with("storage.postgres.owner.statement_timeout = "), "{out}");
    assert!(lines[at + 1].starts_with("access.mode = "), "{out}");
    // A file with volume stores only shows no schema line.
    let local = fx.load(&fx.local()).unwrap();
    assert!(!render_print_config(&local).contains("schema_version"));
}

#[test]
fn the_start_log_holds_the_owner_keys_with_the_secret_hidden() {
    let fx = Fx::new();
    let loaded = fx.load(&fx.distributed()).unwrap();
    let config: serde_json::Value = serde_json::from_str(&start_log_config_json(&loaded)).unwrap();
    assert_eq!(config["storage.postgres.owner.host"], "hune-pg-rw");
    assert_eq!(config["storage.postgres.owner.port"], 5432);
    assert_eq!(config["storage.postgres.owner.user"], "hune_owner");
    assert_eq!(config["storage.postgres.owner.password"], "<hidden>");
    assert_eq!(config["storage.postgres.owner.statement_timeout"], "2m");
    assert_eq!(config["storage.postgres.schema_lock_timeout"], "1m");
    assert_eq!(config["storage.postgres.schema_version"], hune_store::SCHEMA_VERSION);
    let sources: serde_json::Value = serde_json::from_str(&start_log_sources_json(&loaded)).unwrap();
    assert_eq!(sources["storage.postgres.owner.password"], fx.substitute("file:/run/secrets/pg-owner/password"));
    assert_eq!(sources["storage.postgres.schema_version"], "derived");
    assert!(!start_log_config_json(&loaded).contains("ownerpass"));
    assert!(!start_log_sources_json(&loaded).contains("ownerpass"));
}

impl Fx {
    /// Load with a read mode and no variable. The error texts have the example paths.
    fn load_mode_of(&self, text: &str, mode: ReadMode) -> Result<LoadedConfig, Vec<String>> {
        let file = self.dir.path().join("hune.hcl");
        crate::config::test_support::write_file(&file, text).unwrap();
        load_with(&file, &CapturedEnvironment::default(), mode)
            .map_err(|list| list.iter().map(|e| self.back(&e.to_string())).collect())
    }
}

#[test]
fn the_store_commands_read_the_owner_block_and_nothing_outside_the_block_storage() {
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let fx = Fx::new();
        // The files of the owner block are in the block `storage`: the mode reads them.
        let loaded = fx.load_mode_of(&fx.distributed(), mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        let pg = loaded.config.storage.postgres.unwrap();
        assert_eq!(pg.connection.owner.user, "hune_owner", "{mode:?}");
        assert_eq!(pg.connection.owner.password.expose(), "ownerpass", "{mode:?}");
        // A file of the owner block that does not exist stops the mode, with the key.
        let missing = fx.distributed().replace(&fx.path("pg-owner-pw"), &fx.path("missing/pg-owner-pw"));
        let errors = fx.load_mode_of(&missing, mode).err().unwrap();
        assert!(has(&errors, "storage.postgres.owner.password: cannot read the file"), "{mode:?}: {errors:#?}");
        let missing = fx.distributed().replace(&fx.path("pg-owner-user"), &fx.path("missing/pg-owner-user"));
        let errors = fx.load_mode_of(&missing, mode).err().unwrap();
        assert!(has(&errors, "storage.postgres.owner.user: cannot read the file"), "{mode:?}: {errors:#?}");
    }
}

#[test]
fn a_mode_that_reads_no_value_loads_the_file_without_the_owner_files() {
    let fx = Fx::new();
    // The files of the owner block do not exist. The mode `Nothing` (the mode of `health`) reads no value.
    let text = fx
        .distributed()
        .replace(&fx.path("pg-owner-user"), &fx.path("missing/pg-owner-user"))
        .replace(&fx.path("pg-owner-pw"), &fx.path("missing/pg-owner-pw"));
    let loaded = fx.load_mode_of(&text, ReadMode::Nothing).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        entry(&loaded, "storage.postgres.owner.user").source,
        format!("file:{}", fx.path("missing/pg-owner-user"))
    );
    assert_eq!(
        entry(&loaded, "storage.postgres.owner.password").source,
        format!("file:{}", fx.path("missing/pg-owner-pw"))
    );
    // The complete mode refuses the same text: it reads both files.
    let errors = fx.errors(&text);
    assert!(
        has(&errors, "storage.postgres.owner.user: cannot read the file /run/secrets/pg-owner/username")
            || has(&errors, "storage.postgres.owner.user: cannot read the file"),
        "{errors:#?}"
    );
    assert!(has(&errors, "storage.postgres.owner.password: cannot read the file"), "{errors:#?}");
}

#[test]
fn the_reference_document_and_the_key_table_hold_the_new_rows() {
    let rows = [
        "| `storage.postgres.schema_lock_timeout` | a duration from 1s to 10m | no | V | always | never | absent (local), `\"60s\"` (distributed) |",
        "| `storage.postgres.owner.host` | a DNS name of 1 to 253 bytes, or an IP address | no | V | always | never | absent (local), `\"hune-pg-rw\"` (distributed) |",
        "| `storage.postgres.owner.port` | an integer from 1 to 65535 | no | V | always | never | absent (local), `5432` (distributed) |",
        "| `storage.postgres.owner.user` | a text of 1 to 63 bytes with no control character | no | V, E, F | always | never | absent (local), `user_file = \"/run/secrets/pg-owner/username\"` (distributed) |",
        "| `storage.postgres.owner.password` | a text of 1 to 1024 bytes | yes | E, F | always | never | absent (local), `password_file = \"/run/secrets/pg-owner/password\"` (distributed) |",
        "| `storage.postgres.owner.statement_timeout` | a duration from 1s to 1h | no | V | always | never | absent (local), `\"120s\"` (distributed) |",
    ];
    for row in rows {
        assert!(REFERENCE_DOC.contains(row.split(" | absent").next().unwrap()), "{row}");
    }
    assert!(REFERENCE_DOC.contains("| `storage.postgres.owner` | 1 | the block `storage.postgres` exists | never |"));
}

/// The file DISTRIBUTED without TLS: no block `tls` in the block `postgres`, and `sslmode = "disable"`.
fn without_tls(fx: &Fx) -> String {
    let dist = fx.distributed();
    let (before, rest) = dist.split_once("\n    tls {").unwrap();
    let (_, after) = rest.split_once("    }\n").unwrap();
    let base = format!("{before}{after}");
    replace_once(&base, "sslmode             = \"verify-full\"", "sslmode             = \"disable\"")
}

#[test]
fn sslmode_disable_with_an_owner_host_that_is_not_a_loopback_address_gives_a_warning() {
    let fx = Fx::new();
    let base = without_tls(&fx);
    let message =
        "storage.postgres.sslmode is disable for storage.postgres.owner.host, which is not a loopback address.";
    let owner_warnings = |text: &str| -> Vec<String> {
        fx.load(text)
            .unwrap()
            .warnings
            .iter()
            .filter(|w| w.key == "storage.postgres.owner.host")
            .map(|w| w.message.clone())
            .collect()
    };
    assert_eq!(owner_warnings(&base), [message]);
    // The host of the pool is a loopback address and the host of the owner is not: the warning is about the host of the owner.
    let text = set(&base, "storage.postgres.host", "\"127.0.0.1\"");
    assert_eq!(owner_warnings(&text), [message]);
    // A loopback owner host gives no warning, whatever the pool host is.
    for host in ["127.0.0.1", "localhost", "::1"] {
        let text =
            replace_once(&base, "host              = \"hune-pg-rw\"", &format!("host              = {}", quoted(host)));
        assert!(owner_warnings(&text).is_empty(), "{host}");
    }
    // With TLS there is no warning.
    assert!(fx.load(&fx.distributed()).unwrap().warnings.iter().all(|w| w.key != "storage.postgres.owner.host"));
}
