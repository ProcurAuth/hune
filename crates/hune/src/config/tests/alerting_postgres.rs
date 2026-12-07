// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests AL-K14 and AL-K15 of 32.11: the block `alerting.postgres` (29.3, 29.4a), the state database of a file with no
//! block `storage.postgres` (26.1a), and the read modes of the subcommands with this block (29.12). The parts of AL-K03
//! and AL-K04 for C41 and C42, the second message of W16, W5 and W6 are here too. The ranges of each key are also in
//! the loops K01 of the parent module, which take each key of the table.

use super::*;

/// The keys of `storage.postgres` that are keys of a store, and not connection keys (26.1a rule 3).
const STORE_KEYS: [&str; 3] = ["poll_interval", "history_keep", "seed_path"];

fn has(errors: &[String], needle: &str) -> bool {
    errors.iter().any(|e| e.contains(needle))
}

/// The block `alerting.postgres` of the read-only file, from its first line to its last line.
fn state_block(fx: &Fx) -> String {
    let text = fx.read_only();
    let start = text.find("  postgres {\n").unwrap();
    let end = start + text[start..].find("\n  }\n").unwrap() + "\n  }\n".len();
    text[start..end].to_string()
}

/// The read-only file with no block `alerting.postgres`.
fn without_state_block(fx: &Fx) -> String {
    replace_once(&fx.read_only(), &format!("\n{}", state_block(fx)), "")
}

/// The read-only file with `tls_mode = "disable"`, no `ca_file`, and the access mode `open`.
fn open_without_tls(fx: &Fx) -> String {
    let text = set(&remove(&fx.read_only(), "alerting.postgres.ca_file"), "alerting.postgres.tls_mode", "\"disable\"");
    let (head, rest) = text.split_once("access {\n").unwrap();
    let (_, tail) = rest.split_once("\n}\n\nclickhouse").unwrap();
    replace_once(
        &format!("{head}access {{\n  mode = \"open\"\n}}\n\nclickhouse{tail}"),
        "  max_concurrent_per_subject = 6\n",
        "",
    )
}

fn connection(loaded: &LoadedConfig) -> &PostgresConnection {
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    match &a.state {
        crate::config::StateConfig::AlertingPostgres(c) => c,
        other => panic!("the block alerting.postgres expected, found {other:?}"),
    }
}

fn load_mode(fx: &Fx, text: &str, mode: ReadMode) -> Result<LoadedConfig, Vec<String>> {
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, text).unwrap();
    load_with(&file, &CapturedEnvironment::default(), mode)
        .map_err(|list| list.iter().map(|e| fx.back(&e.to_string())).collect())
}

// ---------------------------------------------------------------------------------------
// AL-K14: the block, its keys, the read-only example of 29.11.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k14_the_read_only_example_of_29_11_passes_the_checks_and_fills_the_typed_configuration() {
    let fx = Fx::new();
    let loaded = fx.load(&fx.read_only()).unwrap_or_else(|e| panic!("{e:#?}"));
    // The file gives one warning: W2 (the mode authzen with a wildcard host).
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["server.listen"]);
    let storage = &loaded.config.storage;
    assert!(storage.read_only && storage.postgres().is_none() && storage.volume().is_some());
    let c = connection(&loaded);
    assert_eq!(
        (c.host.as_str(), c.port, c.database.as_str(), c.user.as_str()),
        ("hune-alerting-rw", 5432, "hune_alerting", "hune_alerting")
    );
    assert_eq!(c.password.expose(), "apgpass");
    assert_eq!(c.sslmode, SslMode::VerifyFull);
    let tls = c.tls.as_ref().unwrap();
    assert_eq!((tls.ca_pem.as_slice(), tls.server_name.as_str()), (CA_A.as_bytes(), "hune-alerting-rw"));
    assert_eq!(tls.ca_file, std::path::PathBuf::from(fx.path("apg-ca.crt")));
    assert_eq!(c.max_connections, 4);
    assert_eq!(
        (c.connect_timeout, c.statement_timeout, c.schema_lock_timeout),
        (Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(60))
    );
    assert_eq!((c.owner.host.as_str(), c.owner.port), ("hune-alerting-rw", 5432));
    assert_eq!((c.owner.user.as_str(), c.owner.password.expose()), ("hune_alerting_owner", "apgownerpass"));
    assert_eq!(c.owner.statement_timeout, Duration::from_secs(120));
    // The state database of the file is the database of the block (26.1a rule 2).
    assert!(std::ptr::eq(loaded.config.state_database().unwrap(), c));
    // No debug text shows a secret.
    let debug = format!("{loaded:?}");
    assert!(!debug.contains("apgpass") && !debug.contains("apgownerpass"));
    // A file with the module off has no state database.
    assert!(fx.load(&fx.local()).unwrap().config.state_database().is_none());
}

#[test]
fn al_k14_the_keys_are_the_connection_keys_of_storage_postgres_with_the_same_kinds_and_forms() {
    let ours: Vec<&hclconf::KeyDesc> =
        SCHEMA.keys.iter().filter(|k| k.path.starts_with("alerting.postgres.")).collect();
    let theirs: Vec<&hclconf::KeyDesc> = SCHEMA
        .keys
        .iter()
        .filter(|k| k.path.starts_with("storage.postgres.") && !STORE_KEYS.contains(&k.name()))
        .collect();
    let names = |list: &[&hclconf::KeyDesc], block: &str| -> Vec<String> {
        list.iter().map(|k| k.path.strip_prefix(block).unwrap().to_string()).collect()
    };
    // The same keys, in the same order (29.2, 29.4a).
    assert_eq!(names(&ours, "alerting.postgres."), names(&theirs, "storage.postgres."));
    for (a, b) in ours.iter().zip(&theirs) {
        assert_eq!(a.kind.expected(), b.kind.expected(), "{}", a.path);
        assert_eq!((a.forms, a.secret), (b.forms, b.secret), "{}", a.path);
        // No reference file holds the block (29.4a): the values are values of the reference document only.
        assert_eq!(a.refs, [hclconf::Ref::Absent, hclconf::Ref::Absent], "{}", a.path);
        assert_ne!(a.doc_ref, hclconf::Ref::Absent, "{}", a.path);
    }
    // The blocks of 29.3.
    for (path, count, necessary, forbidden) in [
        (
            "alerting.postgres",
            "0 or 1",
            "never (the block is optional); a read-only volume store needs this block or `alerting.state_path` (C46)",
            "`alerting.enabled = false` (C37), the block `storage.postgres` exists (C41), or the key `alerting.state_path` exists (C44)",
        ),
        ("alerting.postgres.owner", "0 or 1", "never (the block is optional)", "never"),
    ] {
        let row = format!("| `{path}` | {count} | {necessary} | {forbidden} |");
        assert!(REFERENCE_DOC.contains(&row), "{row}");
    }
}

#[test]
fn al_k14_a_wrong_type_or_a_value_out_of_range_stops_the_start() {
    let fx = Fx::new();
    let text = fx.read_only();
    let cases: [(&str, &str, &str); 6] = [
        ("alerting.postgres.port", "\"5432\"", "expected an integer from 1 to 65535, found \"5432\""),
        ("alerting.postgres.max_connections", "1", "expected an integer from 2 to 64, found 1"),
        ("alerting.postgres.max_connections", "65", "expected an integer from 2 to 64, found 65"),
        ("alerting.postgres.schema_lock_timeout", "\"11m\"", "expected a duration from 1s to 10m, found \"11m\""),
        ("alerting.postgres.statement_timeout", "\"99ms\"", "expected a duration from 100ms to 1m, found \"99ms\""),
        ("alerting.postgres.tls_mode", "\"require\"", "expected \"verify-full\" or \"disable\", found \"require\""),
    ];
    for (key, value, message) in cases {
        let changed = set(&text, key, value);
        let (block, attr) = key.rsplit_once('.').unwrap();
        let line = locate(&changed, block, attr).unwrap() + 1;
        assert_eq!(fx.one(&changed), format!("{key}: {message} (line {line})"), "{key} = {value}");
    }
    // A key that the block does not have: a key of a store, or an unknown key.
    for name in STORE_KEYS.iter().chain(&["schema_version", "min_reader"]) {
        let changed = replace_once(
            &text,
            "    max_connections     = 4\n",
            &format!("    max_connections     = 4\n    {name} = 1\n"),
        );
        assert_eq!(
            fx.one(&changed),
            format!(
                "alerting.postgres.{name}: unknown attribute (line {})",
                line_of(&changed, &format!("    {name} = 1"))
            )
        );
    }
    // Each key of the block is necessary when the block exists.
    let block_line = line_of(&text, "  postgres {");
    let changed = remove(&text, "alerting.postgres.database");
    let kind = SCHEMA.key("alerting.postgres.database").unwrap().kind.expected();
    assert_eq!(
        fx.one(&changed),
        format!("alerting.postgres.database: missing attribute; expected {kind} (line {block_line})")
    );
    // The block `owner` is optional (B6): without it, the application role is the owner.
    let changed = remove_block(&text, "    owner {");
    let loaded = fx.load(&changed).unwrap();
    let c = connection(&loaded);
    assert_eq!(
        (c.owner.host.as_str(), c.owner.port, c.owner.user.as_str()),
        ("hune-alerting-rw", 5432, "hune_alerting")
    );
}

#[test]
fn al_k14_the_values_have_the_checks_of_the_same_keys_of_storage_postgres() {
    let fx = Fx::new();
    std::fs::write(fx.dir.path().join("not-a-ca.pem"), "no certificate\n").unwrap();
    let not_a_ca = quoted(&fx.path("not-a-ca.pem"));
    // A value of a key gives the result of the same key of `storage.postgres` (29.7). The last member tells that the
    // value is refused.
    let long_name = quoted(&"d".repeat(64));
    let cases: [(&str, &str, bool); 7] = [
        ("host", "\"bad host\"", true),
        ("host", "\"hune-pg-rw.\"", true),
        ("owner.host", "\"a..b\"", true),
        ("owner.host", "\"[::1]\"", true),
        ("ca_file", not_a_ca.as_str(), true),
        ("ca_file", "\"relative/ca.pem\"", true),
        ("database", long_name.as_str(), true),
    ];
    for (attr, value, refused) in cases {
        let ours = fx.errors(&set(&fx.read_only(), &format!("alerting.postgres.{attr}"), value));
        let theirs = fx.errors(&set(&owner::dist(&fx), &format!("storage.postgres.{attr}"), value));
        let messages = |errors: &[String], block: &str| -> Vec<String> {
            errors
                .iter()
                .map(|e| {
                    let rest = e.strip_prefix(&format!("{block}.{attr}: ")).unwrap_or_else(|| panic!("{e}"));
                    rest.rsplit_once(" (line ").map_or(rest, |(m, _)| m).to_string()
                })
                .collect()
        };
        assert_eq!(messages(&ours, "alerting.postgres"), messages(&theirs, "storage.postgres"), "{attr} = {value}");
        assert_eq!(ours.len(), usize::from(refused), "{attr} = {value}: {ours:#?}");
    }
}

#[test]
fn al_k14_c41_the_block_is_not_permitted_with_the_block_storage_postgres() {
    let fx = Fx::new();
    // A read-only volume and no block `alerting.postgres`, and no `alerting.state_path`: C46.
    let text = without_state_block(&fx);
    assert_eq!(
        fx.one(&text),
        "alerting.state_path, alerting.postgres: expected `alerting.state_path` or the block `alerting.postgres`: the volume is read-only, so Hune cannot keep the state of the alerts in it"
    );
    // The block `storage.postgres` as the store, and the block `alerting.postgres`.
    let block = state_block(&fx);
    let (head, tail) = fx
        .distributed()
        .rsplit_once("\n}\n\nchannel \"ops-telegram\"")
        .map(|(h, t)| (h.to_string(), t.to_string()))
        .unwrap();
    let with_both = format!("{head}\n\n{block}}}\n\nchannel \"ops-telegram\"{tail}");
    let not_permitted = format!(
        "alerting.postgres: not permitted: the state of the alerts is in the database of `storage.postgres`; a file names one Hune database (line {})",
        with_both.lines().collect::<Vec<_>>().iter().rposition(|l| *l == "  postgres {").unwrap() + 1
    );
    assert_eq!(fx.one(&with_both), not_permitted);
    // The block `storage.postgres` as a read-only store (26.1a rule 1): the same message.
    let read_only = stores_read_only_postgres(&with_both);
    assert!(fx.one(&read_only).starts_with("alerting.postgres: not permitted: the state of the alerts"));
    // The mode error of C37: the block with `alerting.enabled = false`.
    let off = replace_once(
        &fx.local(),
        "alerting {\n  enabled = false\n}",
        &format!("alerting {{\n  enabled = false\n\n{block}}}"),
    );
    assert_eq!(
        fx.one(&off),
        format!(
            "alerting.postgres: not permitted when `alerting.enabled` is false; the key is only for `alerting.enabled` = true (line {})",
            line_of(&off, "  postgres {")
        )
    );
}

#[test]
fn al_k14_ca_file_and_server_name_follow_tls_mode() {
    let fx = Fx::new();
    let text = fx.read_only();
    // `disable` with `ca_file`.
    let disable = set(&text, "alerting.postgres.tls_mode", "\"disable\"");
    assert_eq!(
        fx.one(&disable),
        format!(
            "alerting.postgres.ca_file: not permitted when `alerting.postgres.tls_mode` is \"disable\"; the key is only for `alerting.postgres.tls_mode` = \"verify-full\" (line {})",
            disable.lines().collect::<Vec<_>>().iter().rposition(|l| l.starts_with("    ca_file ")).unwrap() + 1
        )
    );
    // `verify-full` without `ca_file`.
    let no_ca = remove(&text, "alerting.postgres.ca_file");
    assert_eq!(
        fx.one(&no_ca),
        format!(
            "alerting.postgres.ca_file: missing attribute; expected an absolute path of 1 to 4096 bytes (line {})",
            line_of(&no_ca, "  postgres {")
        )
    );
    // `disable` without `ca_file` is valid.
    let loaded = fx.load(&set(&no_ca, "alerting.postgres.tls_mode", "\"disable\"")).unwrap();
    let c = connection(&loaded);
    assert!(c.sslmode == SslMode::Disable && c.tls.is_none());
    // A2: the name of the certificate is the host. An IP host needs `server_name` (C49).
    let tls = connection(&fx.load(&text).unwrap()).tls.clone().unwrap();
    assert_eq!(tls.server_name, "hune-alerting-rw");
    let ip = set(&text, "alerting.postgres.host", "\"10.0.0.7\"");
    assert_eq!(
        fx.one(&ip),
        format!(
            "alerting.postgres.server_name: missing attribute; expected a DNS name that the certificate holds, because the host of `alerting.postgres.host` (\"10.0.0.7\") is an IP address (line {})",
            line_of(&ip, "  postgres {")
        )
    );
    let named = replace_once(&ip, "    tls_mode ", "    server_name = \"hune-alerting-rw\"\n    tls_mode ");
    let tls = connection(&fx.load(&named).unwrap()).tls.clone().unwrap();
    assert_eq!(tls.server_name, "hune-alerting-rw");
    // `server_name` with `disable` is not permitted.
    let both = replace_once(
        &remove(&disable, "alerting.postgres.ca_file"),
        "    tls_mode ",
        "    server_name = \"x\"\n    tls_mode ",
    );
    assert!(
        fx.errors(&both).iter().any(|e| e.starts_with("alerting.postgres.server_name: not permitted when")),
        "{both}"
    );
}

#[test]
fn al_k14_the_forms_of_29_6() {
    let fx = Fx::new();
    let text = fx.read_only();
    // A secret in clear text, also of the owner block. The value never shows.
    for key in ["alerting.postgres.password", "alerting.postgres.owner.password"] {
        let clear = set(&text, key, "\"clear-state-secret\"");
        let error = fx.one(&clear);
        assert!(
            error.starts_with(&format!(
                "{key}: a secret accepts only `password_env` or `password_file`, but the file gives it in clear text (value hidden)"
            )),
            "{error}"
        );
        assert!(!error.contains("clear-state-secret"));
    }
    // The three forms of the users, with the source in the effective configuration.
    for key in ["alerting.postgres.user", "alerting.postgres.owner.user"] {
        let value = set(&text, key, "\"role_in_file\"");
        let loaded = fx.load(&value).unwrap();
        let entry = loaded.effective.iter().find(|e| e.key == key).unwrap();
        assert_eq!((entry.value.as_str(), entry.source.as_str()), ("\"role_in_file\"", "file"), "{key}");
        let env = rename(&text, &format!("{key}_file"), "user_env");
        let env = set(&env, &format!("{key}_env"), "\"STATE_ROLE\"");
        let loaded = fx.load_env(&env, &[("STATE_ROLE", "role_from_env")]).unwrap();
        let entry = loaded.effective.iter().find(|e| e.key == key).unwrap();
        assert_eq!((entry.value.as_str(), entry.source.as_str()), ("\"role_from_env\"", "env:STATE_ROLE"), "{key}");
        let loaded = fx.load(&text).unwrap();
        let entry = loaded.effective.iter().find(|e| e.key == key).unwrap();
        assert!(entry.source.starts_with("file:") && !entry.value.contains("<"), "{key}: {entry:?}");
    }
    // The secret from a variable: hidden, with its source.
    let env = set(
        &rename(&text, "alerting.postgres.password_file", "password_env"),
        "alerting.postgres.password_env",
        "\"STATE_PW\"",
    );
    let loaded = fx.load_env(&env, &[("STATE_PW", "pw-from-env")]).unwrap();
    let entry = loaded.effective.iter().find(|e| e.key == "alerting.postgres.password").unwrap();
    assert_eq!((entry.value.as_str(), entry.source.as_str()), ("<hidden>", "env:STATE_PW"));
    assert_eq!(connection(&loaded).password.expose(), "pw-from-env");
    // An absent variable, an empty value, a file that Hune cannot read and two forms each stop the start.
    let absent = fx.load_env(&env, &[]).unwrap_err();
    assert!(has(&absent, "alerting.postgres.password: the environment variable STATE_PW is not set"), "{absent:#?}");
    let empty = fx.load_env(&env, &[("STATE_PW", "")]).unwrap_err();
    assert!(has(&empty, "alerting.postgres.password: the value of the environment variable STATE_PW is empty"));
    let missing = text.replace(&fx.path("apg-owner-pw"), &fx.path("missing/apg-owner-pw"));
    let error = fx.one(&missing);
    assert!(
        error.starts_with("alerting.postgres.owner.password: cannot read the file")
            && error.contains("missing/apg-owner-pw"),
        "{error}"
    );
    let two = replace_once(&env, "    password_env", "    password_file = \"/x\"\n    password_env");
    assert!(fx.one(&two).contains("give exactly one form"));
    // A key with the form V only.
    let host_env = rename(&text, "alerting.postgres.host", "host_env");
    assert!(
        fx.one(&host_env)
            .starts_with("alerting.postgres.host: `host` accepts only a value in the file, not `_env` or `_file`")
    );
}

// ---------------------------------------------------------------------------------------
// AL-K03: C42.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k14_the_owner_role_can_be_the_role_of_serve_with_two_forms_that_give_one_user() {
    let fx = Fx::new();
    let text = fx.read_only();
    // One role for both (5.25, item 2): the owner role can be the role of `serve`. A value in the file and a variable.
    let one = set(&text, "alerting.postgres.user", "\"app_role\"");
    let one = set(
        &rename(&one, "alerting.postgres.owner.user_file", "user_env"),
        "alerting.postgres.owner.user_env",
        "\"OWNER_ROLE\"",
    );
    assert!(fx.load_env(&one, &[("OWNER_ROLE", "app_role")]).is_ok());
    assert!(fx.load_env(&one, &[("OWNER_ROLE", "owner_role")]).is_ok());
    // Two files with the same content.
    std::fs::write(fx.dir.path().join("same-role"), "app_role\n").unwrap();
    let files = text
        .replace(&fx.path("apg-user"), &fx.path("same-role"))
        .replace(&fx.path("apg-owner-user"), &fx.path("same-role"));
    assert_eq!(fx.errors(&files), Vec::<String>::new());
}

#[test]
fn al_k14_c42_the_owner_statement_timeout_is_more_than_the_schema_lock_timeout() {
    let fx = Fx::new();
    let text = fx.read_only();
    let short = set(&text, "alerting.postgres.owner.statement_timeout", "\"30s\"");
    assert_eq!(
        fx.one(&short),
        "alerting.postgres.owner.statement_timeout, alerting.postgres.schema_lock_timeout: `alerting.postgres.owner.statement_timeout` (\"30s\") is not more than `alerting.postgres.schema_lock_timeout` (\"1m\"): the wait for the schema lock is one statement, so a shorter statement timeout cuts the wait; give an owner statement timeout that is more than the lock timeout"
    );
    // Equal values are a contradiction; one second more is valid.
    let equal = set(&text, "alerting.postgres.owner.statement_timeout", "\"60s\"");
    assert!(
        fx.one(&equal).starts_with("alerting.postgres.owner.statement_timeout, alerting.postgres.schema_lock_timeout:")
    );
    assert!(fx.errors(&set(&text, "alerting.postgres.owner.statement_timeout", "\"61s\"")).is_empty());
}

// ---------------------------------------------------------------------------------------
// AL-K04: the second message of W16, W5, W6 and the order of W20.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k04_w16_follows_the_stores_and_w5_w6_follow_the_hosts() {
    let fx = Fx::new();
    let text = open_without_tls(&fx);
    let loaded = fx.load(&text).unwrap_or_else(|e| panic!("{e:#?}"));
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["access.mode", "alerting.enabled", "alerting.postgres.tls_mode", "alerting.postgres.owner.host"]);
    let messages: Vec<&str> = loaded.warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(
        messages[1],
        "alerting.enabled is true and access.mode is open: each request that reaches server.listen can read each alert, silence it and send a test through each channel."
    );
    assert_eq!(messages[2], "alerting.postgres.tls_mode is disable for a host that is not a loopback address.");
    assert_eq!(
        messages[3],
        "alerting.postgres.tls_mode is disable for alerting.postgres.owner.host, which is not a loopback address."
    );
    // A loopback host gives no W5, and a loopback owner host gives no W6.
    for (host, owner, expected) in [
        ("127.0.0.1", "localhost", vec![]),
        ("::1", "hune-alerting-rw", vec!["alerting.postgres.owner.host"]),
        ("hune-alerting-rw", "127.0.0.2", vec!["alerting.postgres.tls_mode"]),
    ] {
        let changed =
            set(&set(&text, "alerting.postgres.host", &quoted(host)), "alerting.postgres.owner.host", &quoted(owner));
        let loaded = fx.load(&changed).unwrap();
        let keys: Vec<&str> =
            loaded.warnings.iter().map(|w| w.key.as_str()).filter(|k| k.starts_with("alerting.postgres.")).collect();
        assert_eq!(keys, expected, "{host} {owner}");
    }
    // `verify-full` gives no W5 and no W6.
    let tls = fx.load(&fx.read_only()).unwrap();
    assert!(tls.warnings.iter().all(|w| !w.key.starts_with("alerting.postgres.")));
    // W20 comes after W6 (29.9). The only channel uses plain HTTP, so the file has no `alerting.ca_file` (C40).
    let plain = remove(
        &replace_once(
            &text,
            "  base_url     = \"https://portal.example.org\"\n",
            "  base_url     = \"http://portal.example.svc.cluster.local:4181\"\n",
        ),
        "alerting.ca_file",
    );
    let loaded = fx.load(&plain).unwrap_or_else(|e| panic!("{e:#?}"));
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "access.mode",
            "alerting.enabled",
            "alerting.postgres.tls_mode",
            "alerting.postgres.owner.host",
            "channel \"portal-oncall\".base_url"
        ]
    );
}

// ---------------------------------------------------------------------------------------
// AL-K14: print-config and the start log (29.10).
// ---------------------------------------------------------------------------------------

#[test]
fn al_k14_print_config_gives_the_lines_of_the_block_and_the_derived_line() {
    let fx = Fx::new();
    let loaded = fx.load(&fx.read_only()).unwrap();
    let out = fx.back(&render_print_config(&loaded));
    let lines: Vec<&str> = out.lines().collect();
    let first = lines.iter().position(|l| l.starts_with("alerting.postgres.")).unwrap();
    assert_eq!(lines[first - 1], "alerting.ca_file = \"/run/secrets/alerting-ca/ca.pem\"  # file");
    let schema = format!("alerting.postgres.schema_version = {}  # derived", hune_store::SCHEMA_VERSION);
    assert_eq!(
        lines[first..first + 19],
        [
            "alerting.postgres.host = \"hune-alerting-rw\"  # file",
            "alerting.postgres.port = 5432  # file",
            "alerting.postgres.database = \"hune_alerting\"  # file",
            "alerting.postgres.user = \"hune_alerting\"  # file:/run/secrets/alerting-pg/username",
            "alerting.postgres.password = <hidden>  # file:/run/secrets/alerting-pg/password",
            "alerting.postgres.tls_mode = \"verify-full\"  # file",
            "alerting.postgres.ca_file = \"/run/secrets/alerting-pg-ca/ca.crt\"  # file",
            "alerting.postgres.server_name = \"hune-alerting-rw\"  # default",
            "alerting.postgres.max_connections = 4  # file",
            "alerting.postgres.connect_timeout = \"5s\"  # file",
            "alerting.postgres.statement_timeout = \"10s\"  # file",
            "alerting.postgres.schema_lock_timeout = \"1m\"  # file",
            "alerting.postgres.owner.host = \"hune-alerting-rw\"  # file",
            "alerting.postgres.owner.port = 5432  # file",
            "alerting.postgres.owner.user = \"hune_alerting_owner\"  # file:/run/secrets/alerting-pg-owner/username",
            "alerting.postgres.owner.password = <hidden>  # file:/run/secrets/alerting-pg-owner/password",
            "alerting.postgres.owner.statement_timeout = \"2m\"  # file",
            schema.as_str(),
            "channel \"portal-oncall\".type = \"portal\"  # file",
        ]
    );
    // The schema number of the spec (29.10).
    assert_eq!(hune_store::SCHEMA_VERSION, 5);
    // One derived line for each Hune database of the file.
    assert!(!out.contains("storage.postgres."));
    let dist = fx.back(&render_print_config(&fx.load(&fx.distributed()).unwrap()));
    assert!(!dist.contains("alerting.postgres.") && dist.contains("storage.postgres.schema_version = "));
    for secret in ["apgpass", "apgownerpass"] {
        assert!(!out.contains(secret), "{secret}");
    }
    // The start log: one member for each line, the sources, and no secret (13.22).
    let config: serde_json::Value = serde_json::from_str(&start_log_config_json(&loaded)).unwrap();
    assert_eq!(config["alerting.postgres.password"], "<hidden>");
    assert_eq!(config["alerting.postgres.schema_version"], hune_store::SCHEMA_VERSION);
    assert_eq!(config["alerting.postgres.schema_lock_timeout"], "1m");
    assert_eq!(config.as_object().unwrap().len(), loaded.effective.len());
    let sources: serde_json::Value = serde_json::from_str(&fx.back(&start_log_sources_json(&loaded))).unwrap();
    assert_eq!(sources["alerting.postgres.password"], "file:/run/secrets/alerting-pg/password");
    assert_eq!(sources["alerting.postgres.schema_version"], "derived");
    let both = format!("{} {}", start_log_config_json(&loaded), start_log_sources_json(&loaded));
    assert!(!both.contains("apgpass") && !both.contains("apgownerpass"));
}

// ---------------------------------------------------------------------------------------
// AL-K15: the read modes of the subcommands with the block (29.12).
// ---------------------------------------------------------------------------------------

#[test]
fn al_k15_health_the_store_commands_and_import_grafana_read_no_value_of_the_block_and_no_ca_file() {
    let fx = Fx::new();
    // The secret files and the CA file of the block do not exist, and the user comes from a variable that is not set.
    let mut text = fx.read_only();
    for name in ["apg-pw", "apg-owner-user", "apg-owner-pw", "apg-ca.crt"] {
        text = text.replace(&fx.path(name), &fx.path(&format!("missing/{name}")));
    }
    let text = rename(&text, "alerting.postgres.user_file", "user_env");
    let text = set(&text, "alerting.postgres.user_env", "\"HUNE_TEST_NOT_SET\"");
    for mode in [ReadMode::Nothing, ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let loaded = load_mode(&fx, &text, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        let shown = |key: &str| loaded.effective.iter().find(|e| e.key == key).unwrap().clone();
        for (key, source) in [
            ("alerting.postgres.user", "env:HUNE_TEST_NOT_SET".to_string()),
            ("alerting.postgres.password", format!("file:{}", fx.path("missing/apg-pw"))),
            ("alerting.postgres.owner.user", format!("file:{}", fx.path("missing/apg-owner-user"))),
            ("alerting.postgres.owner.password", format!("file:{}", fx.path("missing/apg-owner-pw"))),
        ] {
            assert_eq!((shown(key).value, shown(key).source), ("<not read>".to_string(), source), "{mode:?} {key}");
        }
        // The values of the file show, and the CA file is not read.
        assert_eq!(shown("alerting.postgres.host").value, "\"hune-alerting-rw\"", "{mode:?}");
        let c = connection(&loaded);
        assert!(c.user.is_empty() && c.password.expose().is_empty() && c.owner.password.expose().is_empty());
        assert!(c.tls.as_ref().unwrap().ca_pem.is_empty(), "{mode:?}");
        // The key table, C41 and C42 still apply: they use the values of the file only.
        let errors = load_mode(&fx, &set(&text, "alerting.postgres.port", "0"), mode).unwrap_err();
        assert!(has(&errors, "alerting.postgres.port: expected an integer from 1 to 65535"), "{mode:?}");
        let errors =
            load_mode(&fx, &set(&text, "alerting.postgres.owner.statement_timeout", "\"30s\""), mode).unwrap_err();
        assert!(
            has(&errors, "alerting.postgres.owner.statement_timeout, alerting.postgres.schema_lock_timeout"),
            "{mode:?}"
        );
        let errors = load_mode(&fx, &without_state_block(&fx), mode).unwrap_err();
        assert!(has(&errors, "expected `alerting.state_path` or the block `alerting.postgres`"), "{mode:?}");
        // The forms still apply to a value that the mode does not read.
        let errors = load_mode(&fx, &set(&text, "alerting.postgres.password_file", "\"relative\""), mode).unwrap_err();
        assert!(has(&errors, "alerting.postgres.password: expected an absolute path"), "{mode:?}");
        // The same user for the owner and for `serve` loads in each mode.
        let owner_same = rename(
            &set(&text, "alerting.postgres.owner.user_file", "\"same\""),
            "alerting.postgres.owner.user_file",
            "user",
        );
        assert!(load_mode(&fx, &owner_same, mode).is_ok(), "{mode:?}");
        let both_same =
            rename(&set(&owner_same, "alerting.postgres.user_env", "\"same\""), "alerting.postgres.user_env", "user");
        assert!(load_mode(&fx, &both_same, mode).is_ok(), "{mode:?}");
    }
    // `serve`, `check-config` and `print-config` read each value and the CA file.
    let errors = fx.errors(&text);
    assert!(
        has(&errors, "alerting.postgres.user: the environment variable HUNE_TEST_NOT_SET is not set"),
        "{errors:#?}"
    );
    for key in ["password", "owner.user", "owner.password"] {
        assert!(has(&errors, &format!("alerting.postgres.{key}: cannot read the file")), "{key}: {errors:#?}");
    }
    let no_ca = fx.read_only().replace(&fx.path("apg-ca.crt"), &fx.path("missing/apg-ca.crt"));
    assert!(fx.one(&no_ca).starts_with("alerting.postgres.ca_file: "), "{}", fx.one(&no_ca));
    assert!(load_mode(&fx, &no_ca, ReadMode::Nothing).is_ok());
}
