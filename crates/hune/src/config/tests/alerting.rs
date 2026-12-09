// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests AL-K of 32.11: the block `alerting` and the blocks `channel "<name>"` (section 29). The ranges of each key
//! (AL-K01) are in the loops K01 of the parent module, which take each key of the table.

use super::*;

/// The keys of 29.4 that `alerting.enabled = true` needs, in the order of the table. `alerting.ca_file` follows C40.
const NECESSARY_KEYS: [&str; 14] = [
    "min_interval",
    "max_evaluation_time",
    "max_concurrent_evaluations",
    "max_series",
    "max_cells",
    "max_silence",
    "quick_silence",
    "value_retention",
    "incident_retention",
    "transition_retention",
    "repeat_interval",
    "group_window",
    "max_series_listed",
    "public_url",
];

/// A block `channel "<name>"` of the type `kind`, with the reference values of 29.5 and the secret paths of the test
/// table `FILES`. A `portal` block names its recipient with `group`, or with `user` when `portal_user` is true.
pub(super) fn channel_block(name: &str, kind: &str, portal_user: bool) -> String {
    let keys = match kind {
        "telegram" => {
            "  base_url       = \"https://api.telegram.org\"\n  bot_token_file = \"/run/secrets/telegram/token\"\n  chat_id        = \"-1001234567890\"\n"
        }
        "portal" if portal_user => {
            "  base_url     = \"https://portal.example.org\"\n  api_key_file = \"/run/secrets/portal-oncall/api-key\"\n  user         = \"oncall-lead\"\n"
        }
        "portal" => {
            "  base_url     = \"https://portal.example.org\"\n  api_key_file = \"/run/secrets/portal-oncall/api-key\"\n  group        = \"oncall\"\n"
        }
        "webhook" => {
            "  url               = \"https://hooks.example.org/v1/alerts\"\n  header_name       = \"X-Api-Key\"\n  header_value_file = \"/run/secrets/billing-webhook/api-key\"\n"
        }
        "discord" => "  webhook_url_file = \"/run/secrets/discord/webhook\"\n",
        "discord_bot" => {
            "  base_url       = \"https://discord.com/api/v10\"\n  bot_token_file = \"/run/secrets/discord/bot-token\"\n  channel_id     = \"123456789012345678\"\n"
        }
        "email" => {
            "  smtp_host     = \"smtp.example.org\"\n  smtp_port     = 465\n  tls_mode      = \"implicit\"\n  user          = \"alerts@example.org\"\n  password_file = \"/run/secrets/smtp/password\"\n  from          = \"alerts@example.org\"\n  to            = [\"oncall@example.org\"]\n"
        }
        other => panic!("{other}"),
    };
    let kind = if kind == "discord_bot" { "discord" } else { kind };
    format!(
        "channel \"{name}\" {{\n  type    = \"{kind}\"\n  label   = \"Label of {name}\"\n  timeout = \"10s\"\n{keys}}}\n"
    )
}

/// The text with its `channel` blocks removed and the block `block` (with the test paths) at its end. The block
/// `alerting` of the text stays.
pub(super) fn with_one_channel(fx: &Fx, text: &str, block: &str) -> String {
    format!("{}\n{}", without_channels(text).trim_end(), fx.substitute(&format!("\n{block}")))
}

/// The text with no block `channel "ops-telegram"`.
fn without_telegram(text: &str) -> String {
    let (head, rest) = text.split_once("channel \"ops-telegram\" {\n").unwrap();
    let (_, tail) = rest.split_once("}\n").unwrap();
    format!("{head}{}", tail.trim_start_matches('\n'))
}

/// The text with no `channel` block.
fn without_channels(text: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for line in text.split_inclusive('\n') {
        if line.starts_with("channel \"") {
            skip = true;
        }
        if !skip {
            out.push_str(line);
        }
        if skip && line == "}\n" {
            skip = false;
        }
    }
    out
}

/// The distributed file with one more `channel` block of each other type: `discord` and `email`.
fn five_types(fx: &Fx) -> String {
    format!(
        "{}{}{}",
        fx.distributed(),
        fx.substitute(&format!("\n{}", channel_block("chat-discord", "discord", false))),
        fx.substitute(&format!("\n{}", channel_block("mail-oncall", "email", false)))
    )
}

fn has(errors: &[String], needle: &str) -> bool {
    errors.iter().any(|e| e.contains(needle))
}

/// The line of the `portal` block of the distributed file that holds its URL.
const PORTAL_LINES: &str = "  base_url     = \"https://portal.example.org\"\n";
/// The line of the `webhook` block of the distributed file that holds its URL.
const WEBHOOK_LINES: &str = "  url               = \"https://hooks.example.org/v1/alerts\"\n";

/// The text with the `portal` block of the distributed file on the URL `url` (the scheme is the choice, B3).
fn plain_portal(text: &str, url: &str) -> String {
    replace_once(text, PORTAL_LINES, &format!("  base_url     = {}\n", quoted(url)))
}

/// The text with the `webhook` block of the distributed file on the URL `url` (the scheme is the choice, B3).
fn plain_webhook(text: &str, url: &str) -> String {
    replace_once(text, WEBHOOK_LINES, &format!("  url               = {}\n", quoted(url)))
}

// ---------------------------------------------------------------------------------------
// AL-K01 and AL-K12: the ranges, the types and the parse limits.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k01_each_key_of_29_4_has_its_range_and_no_coercion() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let cases: [(&str, &str, &str); 8] = [
        ("alerting.max_series", "\"1000\"", "expected an integer from 1 to 10000, found \"1000\""),
        ("alerting.max_series", "0", "expected an integer from 1 to 10000, found 0"),
        ("alerting.max_cells", "999", "expected an integer from 1000 to 100000000, found 999"),
        ("alerting.min_interval", "\"30\"", "expected a duration from 1s to 1h, found \"30\""),
        ("alerting.value_retention", "\"90d\"", "expected a duration from 1h to 2160h, found \"90d\""),
        ("alerting.group_window", "\"0s\"", "expected a duration from 1s to 1h, found \"0s\""),
        ("alerting.enabled", "\"true\"", "expected a boolean, found \"true\""),
        ("alerting.public_url", "1", "expected a text of 1 to 512 bytes with no control character, found 1"),
    ];
    for (key, value, message) in cases {
        let text = set(&dist, key, value);
        let attr = key.rsplit('.').next().unwrap();
        let line = locate(&text, "alerting", attr).unwrap() + 1;
        let errors = fx.errors(&text);
        assert!(errors.contains(&format!("{key}: {message} (line {line})")), "{key} = {value}: {errors:#?}");
    }
    // The upper bounds of 29.4.
    for (key, max) in [
        ("alerting.max_silence", "\"720h\""),
        ("alerting.incident_retention", "\"8760h\""),
        ("alerting.repeat_interval", "\"168h\""),
        ("alerting.max_evaluation_time", "\"10m\""),
    ] {
        assert!(stage1(&set(&dist, key, max)).is_empty(), "{key}");
    }
    // Each key of the block is in the loops K01: a range for the numbers and the durations, a length for the texts.
    // The keys of `alerting.postgres` have their own test (AL-K14).
    for key in
        SCHEMA.keys.iter().filter(|k| k.path.starts_with("alerting.") && !k.path.starts_with("alerting.postgres."))
    {
        assert!(
            matches!(
                key.kind,
                Kind::Integer { .. } | Kind::Duration { .. } | Kind::Text { .. } | Kind::Bool | Kind::Path
            ),
            "{}",
            key.path
        );
    }
}

#[test]
fn al_k12_the_parse_limits_are_constants_and_not_keys() {
    let fx = Fx::new();
    for key in ["max_queries", "max_expressions", "max_levels", "max_alert_bytes", "egress_allow"] {
        let text = replace_once(
            &fx.distributed(),
            "  max_series_listed          = 20\n",
            &format!("  max_series_listed          = 20\n  {key} = 8\n"),
        );
        assert_eq!(
            fx.one(&text),
            format!("alerting.{key}: unknown attribute (line {})", line_of(&text, &format!("  {key} = 8")))
        );
    }
}

// ---------------------------------------------------------------------------------------
// AL-K02: the block `alerting` (29.1) and C37.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k02_the_block_alerting_is_always_necessary() {
    let fx = Fx::new();
    let without = replace_once(&fx.local(), "\nalerting {\n  enabled = false\n}\n", "");
    assert_eq!(fx.one(&without), "alerting: missing block");
    let empty = replace_once(&fx.local(), "alerting {\n  enabled = false\n}", "alerting {\n}");
    assert_eq!(
        fx.one(&empty),
        format!("alerting.enabled: missing attribute; expected a boolean (line {})", line_of(&empty, "alerting {"))
    );
    // A second block is a duplicate block.
    let twice = append(&fx.local(), "alerting {\n  enabled = false\n}");
    assert!(fx.one(&twice).starts_with("alerting: duplicate block; the first one is at line "), "{}", fx.one(&twice));
}

#[test]
fn al_k02_c37_with_enabled_false_each_other_key_and_each_channel_block_stop_the_start() {
    let fx = Fx::new();
    // Each key of 29.4 with `enabled = false`.
    for line in fx.distributed().lines().skip_while(|l| *l != "alerting {").skip(2).take_while(|l| *l != "}") {
        let text = replace_once(
            &fx.local(),
            "alerting {\n  enabled = false\n}",
            &format!("alerting {{\n  enabled = false\n{line}\n}}"),
        );
        let name = line.split('=').next().unwrap().trim();
        assert_eq!(
            fx.one(&text),
            format!(
                "alerting.{name}: not permitted when `alerting.enabled` is false; the key is only for `alerting.enabled` = true (line {})",
                line_of(&text, line)
            )
        );
    }
    // Each `channel` block with `enabled = false`, one error for each block.
    let text = format!(
        "{}{}{}",
        fx.local(),
        fx.substitute(&format!("\n{}", channel_block("a", "telegram", false))),
        fx.substitute(&format!("\n{}", channel_block("b", "discord", false)))
    );
    assert_eq!(
        fx.errors(&text),
        [
            format!(
                "channel \"a\": not permitted when `alerting.enabled` is false; the key is only for `alerting.enabled` = true (line {})",
                line_of(&text, "channel \"a\"")
            ),
            format!(
                "channel \"b\": not permitted when `alerting.enabled` is false; the key is only for `alerting.enabled` = true (line {})",
                line_of(&text, "channel \"b\"")
            ),
        ]
    );
}

#[test]
fn al_k02_with_enabled_true_each_key_of_29_4_is_necessary() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let block_line = line_of(&dist, "alerting {");
    for name in NECESSARY_KEYS {
        let text = remove(&dist, &format!("alerting.{name}"));
        let key = SCHEMA.key(&format!("alerting.{name}")).unwrap();
        assert_eq!(
            fx.one(&text),
            format!("alerting.{name}: missing attribute; expected {} (line {block_line})", key.kind.expected())
        );
    }
    let only_enabled = replace_once(&fx.local(), "alerting {\n  enabled = false\n", "alerting {\n  enabled = true\n");
    let errors = fx.errors(&only_enabled);
    assert_eq!(errors.len(), NECESSARY_KEYS.len(), "{errors:#?}");
}

// ---------------------------------------------------------------------------------------
// AL-K03: the contradictions C32 to C40, with the messages of 29.8. C41 and C42 are in the module `alerting_postgres`. C44 to C48 are
// in the module `state`.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k03_the_state_is_in_the_database_of_the_store_or_in_the_block_alerting_postgres() {
    let fx = Fx::new();
    // `storage.read_only = true` with a read-only PostgreSQL store is valid: the state database is the database of
    // `storage.postgres` (26.1a rule 1).
    let read_only = stores_read_only_postgres(&fx.distributed());
    let loaded = fx.load(&read_only).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(loaded.config.storage.read_only);
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    assert!(matches!(a.state, crate::config::StateConfig::StorePostgres));
    assert_eq!(loaded.config.state_database().map(|d| d.database.as_str()), Some("hune"));
    // `storage.read_only = true` with a volume and the block `alerting.postgres` is valid (29.11).
    let loaded = fx.load(&fx.read_only()).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(loaded.config.state_database().map(|d| d.database.as_str()), Some("hune_alerting"));
}

#[test]
fn al_k03_c32_to_c36_compare_two_keys_of_the_block() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let cases: [(&str, &str, &str, &str, &str); 5] = [
        (
            "alerting.min_interval",
            "\"10s\"",
            "alerting.max_evaluation_time",
            "\"30s\"",
            "alerting.min_interval, alerting.max_evaluation_time: `alerting.min_interval` (\"10s\") is less than `alerting.max_evaluation_time` (\"30s\"): a run must end before the next run of the fastest alert",
        ),
        (
            "alerting.group_window",
            "\"1h\"",
            "alerting.repeat_interval",
            "\"30m\"",
            "alerting.group_window, alerting.repeat_interval: `alerting.group_window` (\"1h\") is not less than `alerting.repeat_interval` (\"30m\"): a repeat message must come after the window of its row",
        ),
        (
            "alerting.transition_retention",
            "\"2160h\"",
            "alerting.incident_retention",
            "\"720h\"",
            "alerting.transition_retention, alerting.incident_retention: `alerting.transition_retention` (\"2160h\") is more than `alerting.incident_retention` (\"720h\"): a transition has no meaning without its incident",
        ),
        (
            "alerting.quick_silence",
            "\"336h\"",
            "alerting.max_silence",
            "\"168h\"",
            "alerting.quick_silence, alerting.max_silence: `alerting.quick_silence` (\"336h\") is more than `alerting.max_silence` (\"168h\"): the Silence button of a card would make a silence that the route refuses",
        ),
        (
            "alerting.max_series",
            "5000",
            "alerting.max_cells",
            "1000",
            "alerting.max_series, alerting.max_cells: `alerting.max_series` (5000) is more than `alerting.max_cells` (1000): a series holds one cell at least",
        ),
    ];
    for (a, va, b, vb, message) in cases {
        let text = set(&set(&dist, a, va), b, vb);
        assert_eq!(fx.one(&text), message);
    }
    // The limits of each rule: equal values are valid, except for C33.
    assert!(
        fx.errors(&set(&set(&dist, "alerting.min_interval", "\"30s\""), "alerting.max_evaluation_time", "\"30s\""))
            .is_empty()
    );
    assert!(
        fx.errors(&set(
            &set(&dist, "alerting.transition_retention", "\"2h\""),
            "alerting.incident_retention",
            "\"2h\""
        ))
        .is_empty()
    );
    assert!(
        fx.errors(&set(&set(&dist, "alerting.quick_silence", "\"2h\""), "alerting.max_silence", "\"2h\"")).is_empty()
    );
    assert!(fx.errors(&set(&set(&dist, "alerting.max_series", "1000"), "alerting.max_cells", "1000")).is_empty());
    let equal = set(&set(&dist, "alerting.group_window", "\"30m\""), "alerting.repeat_interval", "\"30m\"");
    assert!(fx.one(&equal).starts_with("alerting.group_window, alerting.repeat_interval:"));
}

/// K28 (6.1, 29.4): `alerting.public_url` with a path passes with no other key, because no key sets a path prefix.
#[test]
fn k28_the_public_url_with_a_path_needs_no_other_key() {
    let fx = Fx::new();
    let dist = fx.distributed();
    for url in ["https://hune.example.org/hune", "https://h.example:8443/a/b"] {
        let text = set(&dist, "alerting.public_url", &format!("\"{url}\""));
        assert!(fx.errors(&text).is_empty(), "{url}: {:#?}", fx.errors(&text));
    }
}

#[test]
fn al_k03_c38_a_key_of_another_type_is_a_mode_error() {
    let fx = Fx::new();
    let dist = fx.distributed();
    // `chat_id` in the `portal` block.
    let text =
        replace_once(&dist, "  group        = \"oncall\"\n", "  group        = \"oncall\"\n  chat_id = \"-1\"\n");
    assert_eq!(
        fx.one(&text),
        format!(
            "channel \"portal-oncall\".chat_id: not permitted when `channel \"portal-oncall\".type` is \"portal\"; the key is only for `channel \"portal-oncall\".type` = \"telegram\" (line {})",
            line_of(&text, "chat_id = ")
        )
    );
    // A secret of another type, and the key `user` of the type `telegram`: the key has two variants.
    let text = replace_once(
        &dist,
        "  chat_id        = \"-1001234567890\"\n",
        "  chat_id        = \"-1001234567890\"\n  user = \"x\"\n  password_env = \"X\"\n",
    );
    assert_eq!(
        fx.errors(&text),
        [
            format!(
                "channel \"ops-telegram\".user: not permitted when `channel \"ops-telegram\".type` is \"telegram\"; the key is only for `channel \"ops-telegram\".type` = \"portal\" or \"email\" (line {})",
                line_of(&text, "user = \"x\"")
            ),
            format!(
                "channel \"ops-telegram\".password: not permitted when `channel \"ops-telegram\".type` is \"telegram\"; the key is only for `channel \"ops-telegram\".type` = \"email\" (line {})",
                line_of(&text, "password_env")
            ),
        ]
    );
    // A key that the type needs is missing, with the line of the block. `chat_id` is optional (AL-K20), so the token is
    // the key that the block needs.
    let text = remove(&dist, "channel.bot_token_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "channel \"ops-telegram\".bot_token: missing secret; give `bot_token_env` or `bot_token_file` (line {})",
            line_of(&text, "channel \"ops-telegram\"")
        )
    );
}

#[test]
fn al_k03_c39_a_portal_channel_has_exactly_one_of_group_and_user() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let both = replace_once(
        &dist,
        "  group        = \"oncall\"\n",
        "  group        = \"oncall\"\n  user         = \"oncall-lead\"\n",
    );
    assert_eq!(
        fx.one(&both),
        "channel \"portal-oncall\".group, channel \"portal-oncall\".user: `channel \"portal-oncall\".group` (\"oncall\") and `channel \"portal-oncall\".user` (\"oncall-lead\"): give exactly one of group and user"
    );
    let none = replace_once(&dist, "  group        = \"oncall\"\n", "");
    assert_eq!(
        fx.one(&none),
        format!(
            "channel \"portal-oncall\": missing attribute; give exactly one of `group` and `user` (line {})",
            line_of(&none, "channel \"portal-oncall\"")
        )
    );
    // `user` alone is valid, and the typed configuration holds it.
    let user = replace_once(&dist, "  group        = \"oncall\"\n", "  user         = \"oncall-lead\"\n");
    let loaded = fx.load(&user).unwrap();
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let ChannelKind::Portal { recipient, .. } = &a.channels[1].kind else { panic!("portal expected") };
    assert_eq!(recipient, &PortalRecipient::User("oncall-lead".into()));
    // The portal `user` accepts the value form only, and 128 bytes at most.
    let env = replace_once(&dist, "  group        = \"oncall\"\n", "  user_env     = \"PORTAL_USER\"\n");
    assert_eq!(
        fx.load_env(&env, &[("PORTAL_USER", "x")]).unwrap_err(),
        [format!(
            "channel \"portal-oncall\".user: `user` accepts only a value in the file, not `_env` or `_file` (line {})",
            line_of(&env, "user_env")
        )]
    );
    let long = set(&user, "channel.user", &quoted(&"u".repeat(129)));
    assert!(has(&fx.errors(&long), "expected a text of 1 to 128 bytes with no control character"));
}

#[test]
fn al_k03_c40_the_ca_file_exists_exactly_when_a_channel_with_tls_exists() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let text = remove(&dist, "alerting.ca_file");
    assert_eq!(
        fx.one(&text),
        format!(
            "alerting.ca_file: missing attribute; expected an absolute path of a PEM file, because the file has 3 blocks `channel` with TLS (line {})",
            line_of(&text, "alerting {")
        )
    );
    let one = with_one_channel(&fx, &text, &channel_block("ops", "telegram", false));
    assert!(fx.one(&one).contains("because the file has 1 block `channel` with TLS (line "), "{}", fx.one(&one));
    // The count is the number of channels with TLS (28.2 rule 2): a channel with an `http` URL is not one.
    let plain = plain_portal(&text, "http://portal.internal:4181");
    assert!(fx.one(&plain).contains("because the file has 2 blocks `channel` with TLS (line "), "{}", fx.one(&plain));
    let no_channel = without_channels(&dist);
    let errors = fx.load(&no_channel).unwrap_err();
    assert_eq!(
        errors,
        [format!(
            "alerting.ca_file: not permitted: the file has no block `channel`, so no link needs it (line {})",
            line_of(&no_channel, "alerting-ca")
        )]
    );
    // No channel and no CA file: valid, with W19.
    let loaded = fx.load(&remove(&no_channel, "alerting.ca_file")).unwrap();
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    assert!(a.channels.is_empty() && a.ca_file.is_none() && a.ca_pem.is_none());
}

// ---------------------------------------------------------------------------------------
// AL-K16: the scheme of the URL of the types `portal` and `webhook` (28.2 rules 11 and 12, 29.5, C40, W20, B3).
// ---------------------------------------------------------------------------------------

#[test]
fn al_k16_plain_http_is_not_a_key_of_any_type() {
    let fx = Fx::new();
    let five = five_types(&fx);
    // B3: the scheme of the URL is the choice. The old key `plain_http` stops the start, with its name, for each type.
    for (name, anchor) in [
        ("portal-oncall", PORTAL_LINES),
        ("billing-webhook", WEBHOOK_LINES),
        ("ops-telegram", "  chat_id        = \"-1001234567890\"\n"),
        ("chat-discord", "  label   = \"Label of chat-discord\"\n"),
        ("mail-oncall", "  smtp_port     = 465\n"),
    ] {
        for value in ["true", "false"] {
            let text = replace_once(&five, anchor, &format!("{anchor}  plain_http = {value}\n"));
            let e = fx.one(&text);
            assert_eq!(
                e,
                format!(
                    "channel \"{name}\".plain_http: unknown attribute (line {})",
                    line_of(&text, &format!("plain_http = {value}"))
                ),
                "{name} {value}"
            );
        }
    }
    // The typed configuration holds the choice that the scheme made (L7 reads it).
    let text = plain_webhook(&plain_portal(&five, "http://portal.internal:4181"), "http://hooks.internal/v1");
    let loaded = fx.load(&text).unwrap_or_else(|e| panic!("{e:#?}"));
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let ChannelKind::Portal { base_url, plain_http, .. } = &a.channels[1].kind else { panic!("portal") };
    assert_eq!((base_url.as_str(), *plain_http), ("http://portal.internal:4181", true));
    let ChannelKind::Webhook { url, plain_http, .. } = &a.channels[2].kind else { panic!("webhook") };
    assert_eq!((url.expose(), *plain_http), ("http://hooks.internal/v1", true));
    let loaded = fx.load(&five).unwrap();
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let ChannelKind::Portal { plain_http, .. } = &a.channels[1].kind else { panic!("portal") };
    assert!(!*plain_http);
}

#[test]
fn a3_the_old_email_key_tls_stops_the_start_and_the_error_names_the_key() {
    let fx = Fx::new();
    let five = five_types(&fx);
    let old = replace_once(&five, "  tls_mode      = \"implicit\"\n", "  tls           = \"implicit\"\n");
    let errors = fx.errors(&old);
    assert!(
        errors.contains(&format!(
            "channel \"mail-oncall\".tls: unknown attribute (line {})",
            line_of(&old, "  tls           =")
        )),
        "{errors:#?}"
    );
    // The new key is necessary: the old key sets no value for it.
    assert!(has(&errors, "channel \"mail-oncall\".tls_mode: missing attribute"), "{errors:#?}");
    // The new key takes the closed set of the old key.
    for mode in ["implicit", "starttls"] {
        let text = replace_once(&five, "  tls_mode      = \"implicit\"\n", &format!("  tls_mode      = \"{mode}\"\n"));
        assert!(fx.load(&text).is_ok(), "{mode}");
    }
    let bad = replace_once(&five, "  tls_mode      = \"implicit\"\n", "  tls_mode      = \"none\"\n");
    assert!(fx.one(&bad).starts_with("channel \"mail-oncall\".tls_mode: expected"), "{}", fx.one(&bad));
}

#[test]
fn al_k16_the_scheme_of_the_url_is_the_choice() {
    let fx = Fx::new();
    let dist = fx.distributed();
    // `http` and `https` both load for each of the two types, with no second key to agree with.
    for url in ["http://portal.internal:4181", "https://portal.internal:4181"] {
        assert!(fx.load(&plain_portal(&dist, url)).is_ok(), "{url}");
    }
    for url in ["http://hooks.internal/v1", "https://hooks.internal/v1"] {
        assert!(fx.load(&plain_webhook(&dist, url)).is_ok(), "{url}");
    }
}

#[test]
fn al_k16_the_url_check_of_29_7_accepts_http_for_portal_and_webhook_only() {
    let fx = Fx::new();
    let five = five_types(&fx);
    // `base_url` of `portal` and `url` of `webhook`: `http` passes 29.7 (B3: the scheme is the choice).
    let text = plain_webhook(&plain_portal(&five, "http://10.0.0.7:4181"), "http://[fd00::7]:8080/hook");
    assert!(fx.errors(&text).is_empty(), "{:#?}", fx.errors(&text));
    // Their rule text names the two schemes; the other parts of the rule stay.
    let e = fx.one(&plain_portal(&five, "http://portal.internal/"));
    assert!(
        e.starts_with("channel \"portal-oncall\".base_url: expected an absolute URL in canonical form with the scheme https or http, a host and an optional port, and with no path, query, fragment or user info, found \"http://portal.internal/\""),
        "{e}"
    );
    let e = fx.one(&plain_webhook(&five, "ftp://hooks.internal/v1"));
    assert!(
        e.starts_with("channel \"billing-webhook\".url: expected an absolute URL in canonical form with the scheme https or http, a host, an optional port and an optional path, and with no query, fragment or user info, found \"ftp://hooks.internal/v1\""),
        "{e}"
    );
    // `telegram` and `discord` keep `https` only.
    let e = fx.one(&set(&five, "channel.base_url", "\"http://api.telegram.org\""));
    assert!(e.contains("with the scheme https, a host and an optional port"), "{e}");
    let discord = fx.dir.path().join("discord-url");
    std::fs::write(&discord, "http://discord.com/api/webhooks/1/token\n").unwrap();
    let e = fx.one(&five);
    assert!(
        e.starts_with("channel \"chat-discord\".webhook_url: expected an absolute URL in canonical form with the scheme https, a host, an optional port and a path"),
        "{e}"
    );
    assert!(!e.contains("discord.com"), "{e}");
    std::fs::write(&discord, "https://discord.com/api/webhooks/1/token\n").unwrap();
}

#[test]
fn al_k16_c40_a_file_whose_channels_all_use_plain_http_has_no_ca_file() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let only_plain = without_telegram(&plain_webhook(
        &plain_portal(&dist, "http://portal.example.svc.cluster.local:4181"),
        "http://hooks.internal:8080/v1",
    ));
    // The third message of C40.
    assert_eq!(
        fx.load(&only_plain).unwrap_err(),
        [format!(
            "alerting.ca_file: not permitted: each block `channel` has an `http` URL, so no link needs it (line {})",
            line_of(&only_plain, "alerting-ca")
        )]
    );
    // Without the key the file is valid: no CA file, and the typed value is `None`.
    let loaded = fx.load(&remove(&only_plain, "alerting.ca_file")).unwrap_or_else(|e| panic!("{e:#?}"));
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    assert_eq!(a.channels.len(), 2);
    assert!(a.ca_file.is_none() && a.ca_pem.is_none());
    // One more channel with TLS makes the key necessary again: the count is 1.
    let one_more = format!(
        "{}{}",
        remove(&only_plain, "alerting.ca_file"),
        fx.substitute(&format!("\n{}", channel_block("mail-oncall", "email", false)))
    );
    assert_eq!(
        fx.one(&one_more),
        format!(
            "alerting.ca_file: missing attribute; expected an absolute path of a PEM file, because the file has 1 block `channel` with TLS (line {})",
            line_of(&one_more, "alerting {")
        )
    );
    let with_ca =
        format!("{only_plain}{}", fx.substitute(&format!("\n{}", channel_block("mail-oncall", "email", false))));
    assert!(fx.errors(&with_ca).is_empty(), "{:#?}", fx.errors(&with_ca));
}

#[test]
fn al_k16_w20_warns_for_a_plain_channel_to_a_host_that_is_not_a_loopback_address() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let text =
        plain_webhook(&plain_portal(&dist, "http://portal.example.svc.cluster.local:4181"), "http://10.0.0.7:8080/v1");
    let loaded = fx.load(&text).unwrap_or_else(|e| panic!("{e:#?}"));
    let w36: Vec<(&str, &str)> = loaded
        .warnings
        .iter()
        .filter(|w| w.key.starts_with("channel "))
        .map(|w| (w.key.as_str(), w.message.as_str()))
        .collect();
    assert_eq!(
        w36,
        [
            (
                "channel \"portal-oncall\".base_url",
                "channel \"portal-oncall\".base_url has the scheme http for a host that is not a loopback address: the credential of the channel and each message cross the network in clear text."
            ),
            (
                "channel \"billing-webhook\".url",
                "channel \"billing-webhook\".url has the scheme http for a host that is not a loopback address: the credential of the channel and each message cross the network in clear text."
            ),
        ]
    );
    // W20 comes after W2 of the distributed file, and in the order of 29.9.
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["server.listen", "channel \"portal-oncall\".base_url", "channel \"billing-webhook\".url"]);
    // A loopback host gives no W20.
    for host in ["http://localhost:4181", "http://127.0.0.1:4181", "http://[::1]:4181"] {
        let loaded = fx.load(&plain_portal(&dist, host)).unwrap_or_else(|e| panic!("{host}: {e:#?}"));
        assert!(loaded.warnings.iter().all(|w| !w.key.starts_with("channel ")), "{host}: {:#?}", loaded.warnings);
    }
    // An `https` URL gives no W20.
    let loaded = fx.load(&dist).unwrap();
    assert!(loaded.warnings.iter().all(|w| !w.key.starts_with("channel ")));
}

#[test]
fn al_k16_print_config_gives_no_line_of_plain_http() {
    let fx = Fx::new();
    let out = fx.back(&render_print_config(&fx.load(&fx.distributed()).unwrap()));
    assert!(!out.contains("plain_http"), "{out}");
    // The URL is the line that shows the choice.
    assert!(out.lines().any(|l| l == "channel \"portal-oncall\".base_url = \"https://portal.example.org\"  # file"));
    let plain = fx.load(&plain_portal(&fx.distributed(), "http://portal.internal:4181")).unwrap();
    let out = render_print_config(&plain);
    assert!(out.contains("channel \"portal-oncall\".base_url = \"http://portal.internal:4181\"  # file\n"), "{out}");
}

// ---------------------------------------------------------------------------------------
// AL-K04: the warnings W16 to W19. The second message of W16, W5 and W6 are in the module `alerting_postgres`.
// ---------------------------------------------------------------------------------------

/// The local file with the block `alerting` of the distributed file and the PostgreSQL store of the distributed file:
/// the mode `open` with the alert module on.
fn open_with_alerting(fx: &Fx) -> String {
    let dist = fx.distributed();
    let (head, rest) = dist.split_once("access {\n").unwrap();
    let (_, tail) = rest.split_once("\n}\n\nclickhouse").unwrap();
    replace_once(
        &format!("{head}access {{\n  mode = \"open\"\n}}\n\nclickhouse{tail}"),
        "  max_concurrent_per_subject = 6\n",
        "",
    )
}

#[test]
fn al_k04_the_warnings_come_in_the_order_of_29_9_and_never_stop_the_start() {
    let fx = Fx::new();
    let text = open_with_alerting(&fx);
    let text = set(&text, "alerting.max_cells", "100000000");
    let text = set(&text, "alerting.public_url", "\"http://hune.example.org\"");
    let text = without_channels(&remove(&text, "alerting.ca_file"));
    let loaded = fx.load(&text).unwrap();
    let keys: Vec<&str> = loaded.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(
        keys,
        ["access.mode", "alerting.enabled", "alerting.max_cells", "alerting.public_url", "alerting.enabled"]
    );
    let messages: Vec<&str> = loaded.warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(
        messages[1],
        "alerting.enabled is true and access.mode is open: each request that reaches server.listen can save an alert. The alert runs its queries on each source with the account of Hune, and sends messages through each channel."
    );
    assert_eq!(
        messages[2],
        "alerting.max_cells: the cells of alerting.max_concurrent_evaluations runs can take 12800000000 bytes, more than server.max_result_memory_bytes (536870912). Make sure that the pod has this memory."
    );
    assert_eq!(
        messages[3],
        "alerting.public_url has no TLS to a host that is not a loopback address: the link of each message opens the page in clear text."
    );
    assert_eq!(
        messages[4],
        "alerting.enabled is true and the file has no channel block: Hune records the incidents and sends no message."
    );
    // A loopback host gives no W18, and the budget of the reference values gives no W17.
    for host in ["http://127.0.0.1:8080", "http://localhost", "http://[::1]:8080"] {
        let text = set(&open_with_alerting(&fx), "alerting.public_url", &quoted(host));
        let loaded = fx.load(&text).unwrap();
        assert!(loaded.warnings.iter().all(|w| w.key != "alerting.public_url"), "{host}");
        assert!(loaded.warnings.iter().all(|w| w.key != "alerting.max_cells"), "{host}");
    }
    // The distributed file gives W2 only (29.11).
    let keys: Vec<String> = fx.load(&fx.distributed()).unwrap().warnings.into_iter().map(|w| w.key).collect();
    assert_eq!(keys, ["server.listen"]);
}

// ---------------------------------------------------------------------------------------
// AL-K20: the bot form of the type `telegram` (28.1, 28.6, 29.5).
// ---------------------------------------------------------------------------------------

/// The line of the block `ops-telegram` of the distributed file that holds its lock.
const TELEGRAM_LOCK: &str = "  chat_id        = \"-1001234567890\"\n";

/// The text of `five_types` with `lines` in place of the lock line of the block `ops-telegram`.
fn telegram_lines(fx: &Fx, lines: &str) -> String {
    replace_once(&five_types(fx), TELEGRAM_LOCK, lines)
}

fn telegram_kind(loaded: &LoadedConfig) -> (&str, &str, Option<&str>) {
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let ChannelKind::Telegram { base_url, bot_token, chat_id } = &a.channels[0].kind else { panic!("telegram") };
    (base_url.as_str(), bot_token.expose(), chat_id.as_deref())
}

#[test]
fn al_k20_a_telegram_channel_with_no_chat_id_is_a_bot_and_one_with_it_is_locked() {
    let fx = Fx::new();
    // With the lock.
    let loaded = fx.load(&five_types(&fx)).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(telegram_kind(&loaded), ("https://api.telegram.org", "123456:tg-token", Some("-1001234567890")));
    let out = fx.back(&render_print_config(&loaded));
    assert!(out.contains("channel \"ops-telegram\".chat_id = \"-1001234567890\"  # file\n"), "{out}");
    // With no lock, the block is a bot: the value is `None` and `print-config` has no line for the key.
    let loaded = fx.load(&telegram_lines(&fx, "")).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(telegram_kind(&loaded), ("https://api.telegram.org", "123456:tg-token", None));
    let out = fx.back(&render_print_config(&loaded));
    assert!(!out.contains("ops-telegram\".chat_id"), "{out}");
    assert!(out.contains("channel \"ops-telegram\".bot_token = <hidden>  # file:"), "{out}");
    assert!(!out.contains("123456:tg-token"), "{out}");
    // The lock stays valid with the two patterns of its row.
    for ok in ["-1001234567890", "42", "@ops_channel"] {
        let text = telegram_lines(&fx, &format!("  chat_id = {}\n", quoted(ok)));
        assert!(fx.errors(&text).is_empty(), "{ok}");
    }
    for bad in ["", "@ops", "12a", "--1", &"1".repeat(21)] {
        let text = telegram_lines(&fx, &format!("  chat_id = {}\n", quoted(bad)));
        assert!(!fx.errors(&text).is_empty(), "{bad:?}");
    }
    // A duplicate key stops the start, and the lock of another type stays a mode error (C38).
    let e = fx.errors(&telegram_lines(&fx, &format!("{TELEGRAM_LOCK}{TELEGRAM_LOCK}")));
    assert!(has(&e, "chat_id"), "{e:#?}");
}

/// The line of the token of the block `ops-telegram`: the first `bot_token_file` line of the file.
fn telegram_token_line(text: &str) -> String {
    text.lines().find(|l| l.contains("bot_token_file")).unwrap().to_owned() + "\n"
}

#[test]
fn al_k20_the_token_of_a_telegram_bot_accepts_env_and_file_only() {
    let fx = Fx::new();
    let base = telegram_lines(&fx, "");
    let line = telegram_token_line(&base);
    // `bot_token` is a secret: a clear text, two forms and no form each stop the start.
    let e = fx.errors(&replace_once(&base, &line, "  bot_token = \"123456:clear\"\n"));
    assert!(has(&e, "a secret accepts only `bot_token_env` or `bot_token_file`"), "{e:#?}");
    assert!(!e.iter().any(|m| m.contains("123456:clear")), "{e:#?}");
    let both = replace_once(&base, &line, &format!("{line}  bot_token_env = \"HUNE_TEST_TG\"\n"));
    let e = fx.load_env(&both, &[("HUNE_TEST_TG", "1:x")]).unwrap_err();
    assert!(has(&e, "ops-telegram\".bot_token"), "{e:#?}");
    // The token from the environment shows its source and hides its value.
    let env_form = replace_once(&base, &line, "  bot_token_env = \"HUNE_TEST_TG\"\n");
    let loaded = fx.load_env(&env_form, &[("HUNE_TEST_TG", "777:env-token")]).unwrap_or_else(|e| panic!("{e:#?}"));
    let out = fx.back(&render_print_config(&loaded));
    assert!(out.contains("channel \"ops-telegram\".bot_token = <hidden>  # env:HUNE_TEST_TG\n"), "{out}");
    assert!(!out.contains("777:env-token"), "{out}");
    // An absent variable and an empty value stop the start.
    let e = fx.load_env(&env_form, &[]).unwrap_err();
    assert!(has(&e, "HUNE_TEST_TG is not set"), "{e:#?}");
    let e = fx.load_env(&env_form, &[("HUNE_TEST_TG", "")]).unwrap_err();
    assert!(has(&e, "HUNE_TEST_TG"), "{e:#?}");
}

// ---------------------------------------------------------------------------------------
// AL-K05: the `channel` blocks (29.3, 29.5, 29.7).
// ---------------------------------------------------------------------------------------

#[test]
fn al_k05_a_block_of_each_type_loads_into_the_typed_configuration() {
    let fx = Fx::new();
    let loaded = fx.load(&five_types(&fx)).unwrap_or_else(|e| panic!("{e:#?}"));
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let names: Vec<&str> = a.channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["ops-telegram", "portal-oncall", "billing-webhook", "chat-discord", "mail-oncall"]);
    assert_eq!(a.min_interval, Duration::from_secs(30));
    assert_eq!(a.max_cells, 1_000_000);
    assert_eq!(a.value_retention, Duration::from_secs(720 * 3600));
    assert_eq!(a.public_url, "https://hune.example.org");
    assert_eq!(a.ca_pem.as_deref(), Some(CA_B.as_bytes()));
    let ChannelKind::Telegram { base_url, bot_token, chat_id } = &a.channels[0].kind else { panic!("telegram") };
    assert_eq!(
        (base_url.as_str(), bot_token.expose(), chat_id.as_deref().unwrap_or("")),
        ("https://api.telegram.org", "123456:tg-token", "-1001234567890")
    );
    assert_eq!((a.channels[0].label.as_str(), a.channels[0].timeout), ("Ops Telegram", Duration::from_secs(10)));
    let ChannelKind::Portal { base_url, plain_http, api_key, recipient } = &a.channels[1].kind else {
        panic!("portal")
    };
    assert_eq!(
        (base_url.as_str(), *plain_http, api_key.expose(), recipient),
        ("https://portal.example.org", false, "api_portal-key", &PortalRecipient::Group("oncall".into()))
    );
    let ChannelKind::Webhook { url, plain_http, header_name, header_value } = &a.channels[2].kind else {
        panic!("webhook")
    };
    assert_eq!(
        (url.expose(), *plain_http, header_name.as_str(), header_value.expose()),
        ("https://hooks.example.org/v1/alerts", false, "X-Api-Key", "webhook key")
    );
    let ChannelKind::Discord { target: DiscordTarget::Webhook { url } } = &a.channels[3].kind else {
        panic!("discord")
    };
    assert_eq!(url.expose(), "https://discord.com/api/webhooks/1/token");
    let ChannelKind::Email { smtp_host, smtp_port, tls, user, password, from, to } = &a.channels[4].kind else {
        panic!("email")
    };
    assert_eq!((smtp_host.as_str(), *smtp_port, *tls), ("smtp.example.org", 465, SmtpTls::Implicit));
    assert_eq!(
        (user.as_str(), password.expose(), from.as_str()),
        ("alerts@example.org", "smtppass", "alerts@example.org")
    );
    assert_eq!(to, &["oncall@example.org".to_string()]);
    // The local file holds the module off.
    assert!(matches!(fx.load(&fx.local()).unwrap().config.alerting, AlertingConfig::Disabled));
}

#[test]
fn al_k05_the_label_grammar_and_64_blocks() {
    let fx = Fx::new();
    let dist = fx.distributed();
    for bad in ["Ops", "-ops", "ops_1", "o p", &"a".repeat(41)] {
        let text = replace_once(&dist, "channel \"ops-telegram\" {", &format!("channel \"{bad}\" {{"));
        assert_eq!(
            fx.one(&text),
            format!(
                "channel {}: expected a label that matches ^[a-z0-9][a-z0-9-]{{0,39}}$, found {} (line {})",
                quoted(bad),
                quoted(bad),
                line_of(&text, &format!("channel \"{bad}\""))
            )
        );
    }
    for ok in ["0", "a-b", &"a".repeat(40)] {
        let text = replace_once(&dist, "channel \"ops-telegram\" {", &format!("channel \"{ok}\" {{"));
        assert!(fx.errors(&text).is_empty(), "{ok}");
    }
    // A label is unique among the `channel` blocks, and the name spaces of the sources and of the channels differ.
    let twice = format!("{dist}{}", fx.substitute(&format!("\n{}", channel_block("ops-telegram", "discord", false))));
    assert!(
        fx.one(&twice)
            .starts_with("channel \"ops-telegram\": duplicate label; the first block with this label is at line ")
    );
    let same_as_source = replace_once(&dist, "channel \"ops-telegram\" {", "channel \"prod\" {");
    assert!(fx.errors(&same_as_source).is_empty());
    // 64 blocks, and 65.
    let many = |n: usize| {
        let mut text = without_channels(&dist);
        for i in 0..n {
            text.push_str(&fx.substitute(&format!("\n{}", channel_block(&format!("c{i}"), "discord", false))));
        }
        text
    };
    let loaded = fx.load(&many(64)).unwrap();
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    assert_eq!(a.channels.len(), 64);
    assert_eq!(fx.one(&many(65)), "channel: expected 0 to 64 blocks `channel \"<label>\"`, found 65");
}

#[test]
fn al_k05_each_check_of_29_7_gives_its_message() {
    let fx = Fx::new();
    let five = five_types(&fx);
    let message = |text: &str, needle: &str| {
        let e = fx.one(text);
        assert!(e.contains(needle), "{needle}\n{e}");
        e
    };
    // alerting.public_url
    for bad in
        ["https://hune.example.org/", "https://hune.example.org?x=1", "ftp://hune.example.org", "https://u@h.example"]
    {
        let e = message(
            &set(&five, "alerting.public_url", &quoted(bad)),
            "alerting.public_url: expected an absolute URL with the scheme https or http, a host, an optional port and a path with no \"/\" at its end, found ",
        );
        assert!(e.contains(&quoted(bad)), "{e}");
    }
    // The URLs of a channel. The secret URL never shows.
    message(
        &set(&five, "channel.base_url", "\"http://api.telegram.org\""),
        "channel \"ops-telegram\".base_url: expected an absolute URL in canonical form with the scheme https, a host and an optional port, and with no path, query, fragment or user info, found \"http://api.telegram.org\"",
    );
    message(
        &set(&five, "channel.url", "\"https://hooks.example.org/v1?x=1\""),
        "channel \"billing-webhook\".url: expected an absolute URL in canonical form with the scheme https or http, a host, an optional port and an optional path, and with no query, fragment or user info",
    );
    let bad_discord = fx.dir.path().join("discord-url");
    std::fs::write(&bad_discord, "https://discord.com\n").unwrap();
    let e = message(
        &five,
        "channel \"chat-discord\".webhook_url: expected an absolute URL in canonical form with the scheme https, a host, an optional port and a path, and with no query, fragment or user info, found (value hidden)",
    );
    assert!(!e.contains("discord.com"), "{e}");
    std::fs::write(&bad_discord, "https://discord.com/api/webhooks/1/token\n").unwrap();
    // chat_id
    for ok in ["-1001234567890", "42", "@ops_channel"] {
        assert!(fx.errors(&set(&five, "channel.chat_id", &quoted(ok))).is_empty(), "{ok}");
    }
    for bad in ["@ops", "12a", "--1", &"1".repeat(21)] {
        message(
            &set(&five, "channel.chat_id", &quoted(bad)),
            "expected a chat id that matches ^-?[0-9]{1,20}$ or ^@[A-Za-z0-9_]{5,32}$",
        );
    }
    // api_key: the effective value starts with `api_`.
    let key = fx.dir.path().join("portal-key");
    std::fs::write(&key, "key_portal\n").unwrap();
    let e =
        message(&five, "channel \"portal-oncall\".api_key: expected a key that starts with api_, found (value hidden)");
    assert!(!e.contains("key_portal"));
    std::fs::write(&key, "api_portal-key\n").unwrap();
    // group
    message(
        &set(&five, "channel.group", "\"On-call\""),
        "expected a text that matches ^[a-z0-9_-]{1,64}$, found \"On-call\"",
    );
    // header_name
    for bad in ["Host", "Content-Type", "Idempotency-Key", "content-length", "X-Forwarded-For", "Proxy-Foo", "X:Key"] {
        let e = fx.one(&set(&five, "channel.header_name", &quoted(bad)));
        assert!(e.starts_with("channel \"billing-webhook\".header_name: expected a header name"), "{bad}: {e}");
    }
    assert_eq!(
        fx.one(&set(&five, "channel.header_name", "\"Host\"")),
        format!(
            "channel \"billing-webhook\".header_name: expected a header name that Hune does not set, found \"Host\" (line {})",
            line_of(&five, "header_name ")
        )
    );
    for ok in ["Authorization", "X-Api-Key"] {
        assert!(fx.errors(&set(&five, "channel.header_name", &quoted(ok))).is_empty(), "{ok}");
    }
    // header_value: the effective value.
    let value = fx.dir.path().join("webhook-key");
    std::fs::write(&value, " padded\n").unwrap();
    message(
        &five,
        "channel \"billing-webhook\".header_value: expected 1 to 4096 bytes of visible ASCII characters and spaces, with no space at either end, found (value hidden)",
    );
    std::fs::write(&value, "webhook key\n").unwrap();
    // smtp_host
    message(
        &set(&five, "channel.smtp_host", "\"10.0.0.7\""),
        "channel \"mail-oncall\".smtp_host: expected a DNS name, not an IP address, found \"10.0.0.7\"",
    );
    message(&set(&five, "channel.smtp_host", "\"::1\""), "expected a DNS name, not an IP address, found \"::1\"");
    message(
        &set(&five, "channel.smtp_host", "\"smtp.123\""),
        "a last label that is not all digits, found \"smtp.123\"",
    );
    message(&set(&five, "channel.smtp_host", "\"-smtp.example\""), "expected a DNS name of labels");
    // from and to
    for bad in ["alerts.example.org", "a@b@c.example", "<a@b.example>", "a,b@c.example", "@c.example", "a@10.0.0.1"] {
        message(
            &set(&five, "channel.from", &quoted(bad)),
            "channel \"mail-oncall\".from: expected an address with one \"@\"",
        );
    }
    message(
        &set(&five, "channel.to", "[\"a@b.example\", \"x y@b.example\"]"),
        "expected a list of 1 to 16 texts, each of 3 to 254 bytes with no space and no control character",
    );
    message(&set(&five, "channel.to", "[\"a@b.example\", \"c:d@b.example\"]"), "expected an address with one \"@\"");
    message(
        &set(&five, "channel.to", "[\"a@b.example\", \"c@b.example\", \"a@b.example\"]"),
        "channel \"mail-oncall\".to: expected a list with no repeated item, found \"a@b.example\" more than once",
    );
    let sixteen: Vec<String> = (0..16).map(|i| quoted(&format!("u{i}@b.example"))).collect();
    assert!(fx.errors(&set(&five, "channel.to", &format!("[{}]", sixteen.join(", ")))).is_empty());
    // label: 1 to 60 characters.
    assert!(fx.errors(&set(&five, "channel.label", &quoted(&"é".repeat(60)))).is_empty());
    message(&set(&five, "channel.label", &quoted(&"é".repeat(61))), "expected a text of 1 to 60 characters");
}

// ---------------------------------------------------------------------------------------
// AL-K06: the forms of 29.6.
// ---------------------------------------------------------------------------------------

#[test]
fn al_k06_each_secret_accepts_only_env_and_file() {
    let fx = Fx::new();
    let five = five_types(&fx);
    // The name of the secret, the test file of the form F, and a clear value that passes the checks of 29.7.
    let secrets: [(&str, &str, &str); 5] = [
        ("bot_token", "tg-token", "123:clear-tg"),
        ("api_key", "portal-key", "api_clear-portal"),
        ("header_value", "webhook-key", "clear-header"),
        ("webhook_url", "discord-url", "https://discord.com/api/webhooks/1/clear"),
        ("password", "smtp-pw", "clear-smtp"),
    ];
    for (name, file, value) in secrets {
        let line = five.lines().find(|l| l.contains(&format!("{name}_file")) && l.contains(&fx.path(file))).unwrap();
        let text = replace_once(&five, line, &format!("  {name} = \"{value}\""));
        let e = fx.one(&text);
        assert!(e.contains(&format!("a secret accepts only `{name}_env` or `{name}_file`")), "{name}: {e}");
        assert!(!e.contains(value), "{e}");
        // The form `_env` works.
        let env_text = replace_once(&five, line, &format!("  {name}_env = \"HUNE_TEST_SECRET\""));
        let loaded =
            fx.load_env(&env_text, &[("HUNE_TEST_SECRET", value)]).unwrap_or_else(|e| panic!("{name}: {e:#?}"));
        let shown = loaded
            .effective
            .iter()
            .find(|e| e.key.starts_with("channel ") && e.key.ends_with(&format!(".{name}")))
            .unwrap();
        assert_eq!((shown.value.as_str(), shown.source.as_str()), ("<hidden>", "env:HUNE_TEST_SECRET"), "{name}");
        // Two forms, an absent variable, an empty value and a file that Hune cannot read.
        let two = replace_once(&five, line, &format!("{line}\n  {name}_env = \"HUNE_TEST_SECRET\""));
        assert!(fx.one(&two).contains("give exactly one form"), "{name}");
        let absent = fx.load_env(&env_text, &[]).unwrap_err();
        assert!(has(&absent, "the environment variable HUNE_TEST_SECRET is not set"), "{name}: {absent:#?}");
        let empty = fx.load_env(&env_text, &[("HUNE_TEST_SECRET", "")]).unwrap_err();
        assert!(has(&empty, "the value of the environment variable HUNE_TEST_SECRET is empty"), "{name}");
        let missing = replace_once(&five, line, &format!("  {name}_file = \"{}\"", fx.path("no-such-file")));
        let e = fx.one(&missing);
        assert!(e.contains("cannot read the file") && e.contains("no-such-file"), "{name}: {e}");
    }
}

#[test]
fn the_smtp_password_has_no_control_character() {
    // I-4 of the security review C: `AUTH PLAIN` puts a NUL between the user and the password, so a NUL in the
    // password makes the message ambiguous (RFC 4616). A CR or a LF in the password is a fault too.
    let fx = Fx::new();
    let five = five_types(&fx);
    let line = five.lines().find(|l| l.contains("password_file") && l.contains(&fx.path("smtp-pw"))).unwrap();
    let text = replace_once(&five, line, "  password_env = \"SMTP_PW\"");
    for value in ["pw\0x", "pw\rx", "pw\nx", "pw\tx", "pw\u{85}x"] {
        let e = fx.load_env(&text, &[("SMTP_PW", value)]).unwrap_err();
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(
            e[0].starts_with(
                "channel \"mail-oncall\".password: expected a text of 1 to 1024 bytes with no control character, found (value hidden)"
            ),
            "{e:?}"
        );
    }
    assert!(fx.load_env(&text, &[("SMTP_PW", "pw with spaces and é")]).is_ok());
}

#[test]
fn al_k06_the_email_user_accepts_the_three_forms() {
    let fx = Fx::new();
    let five = five_types(&fx);
    let line = "  user          = \"alerts@example.org\"";
    let env = replace_once(&five, line, "  user_env      = \"SMTP_USER\"");
    let loaded = fx.load_env(&env, &[("SMTP_USER", "bot@example.org")]).unwrap();
    let shown = loaded.effective.iter().find(|e| e.key == "channel \"mail-oncall\".user").unwrap();
    assert_eq!((shown.value.as_str(), shown.source.as_str()), ("\"bot@example.org\"", "env:SMTP_USER"));
    std::fs::write(fx.dir.path().join("smtp-user"), "file@example.org\n").unwrap();
    let file = replace_once(&five, line, &format!("  user_file     = \"{}\"", fx.path("smtp-user")));
    let loaded = fx.load(&file).unwrap();
    let shown = loaded.effective.iter().find(|e| e.key == "channel \"mail-oncall\".user").unwrap();
    assert_eq!(shown.value, "\"file@example.org\"");
    assert_eq!(shown.source, format!("file:{}", fx.path("smtp-user")));
    // The keys that accept the forms E and F are the rows of 29.6.
    let forms: Vec<String> = SCHEMA
        .keys
        .iter()
        .filter(|k| k.path.starts_with("alerting.") || k.path.starts_with("channel."))
        .filter(|k| k.forms != hclconf::Forms::V)
        .map(|k| format!("{} {:?} {}", k.path, k.forms, k.secret))
        .collect();
    assert_eq!(
        forms,
        [
            "alerting.postgres.user Vef false",
            "alerting.postgres.password Ef true",
            "alerting.postgres.owner.user Vef false",
            "alerting.postgres.owner.password Ef true",
            "channel.bot_token Ef true",
            "channel.webhook_url Ef true",
            "channel.bot_token Ef true",
            "channel.api_key Ef true",
            "channel.url Vef false",
            "channel.header_value Ef true",
            "channel.user Vef false",
            "channel.password Ef true",
        ]
    );
    // `public_url` accepts the form V only.
    let text = rename(&fx.distributed(), "alerting.public_url", "public_url_env");
    assert!(fx.one(&text).contains("`public_url` accepts only a value in the file, not `_env` or `_file`"));
}

// ---------------------------------------------------------------------------------------
// AL-K07 and AL-K08: print-config and the start log (29.10).
// ---------------------------------------------------------------------------------------

#[test]
fn al_k07_print_config_gives_the_lines_of_29_10() {
    let fx = Fx::new();
    let out = fx.back(&render_print_config(&fx.load(&fx.distributed()).unwrap()));
    let lines: Vec<&str> = out.lines().collect();
    for line in [
        "alerting.max_series = 1000  # file",
        "alerting.value_retention = \"720h\"  # file",
        "channel \"ops-telegram\".bot_token = <hidden>  # file:/run/secrets/telegram/token",
        "channel \"ops-telegram\".chat_id = \"-1001234567890\"  # file",
    ] {
        assert!(lines.contains(&line), "{line}\n{out}");
    }
    // The block `alerting` comes after each other block, then the `channel` blocks in the order of the file, each with
    // the keys of its type only (29.2).
    let first = lines.iter().position(|l| l.starts_with("alerting.")).unwrap();
    assert!(lines[..first].iter().all(|l| !l.starts_with("channel ")));
    let tail: Vec<&str> = lines[first..].to_vec();
    assert_eq!(
        tail,
        [
            "alerting.enabled = true  # file",
            "alerting.min_interval = \"30s\"  # file",
            "alerting.max_evaluation_time = \"30s\"  # file",
            "alerting.max_concurrent_evaluations = 8  # file",
            "alerting.max_series = 1000  # file",
            "alerting.max_cells = 1000000  # file",
            "alerting.max_silence = \"168h\"  # file",
            "alerting.quick_silence = \"1h\"  # file",
            "alerting.value_retention = \"720h\"  # file",
            "alerting.incident_retention = \"2160h\"  # file",
            "alerting.transition_retention = \"720h\"  # file",
            "alerting.repeat_interval = \"4h\"  # file",
            "alerting.group_window = \"30s\"  # file",
            "alerting.max_series_listed = 20  # file",
            "alerting.public_url = \"https://hune.example.org\"  # file",
            "alerting.ca_file = \"/run/secrets/alerting-ca/ca.pem\"  # file",
            "channel \"ops-telegram\".type = \"telegram\"  # file",
            "channel \"ops-telegram\".label = \"Ops Telegram\"  # file",
            "channel \"ops-telegram\".timeout = \"10s\"  # file",
            "channel \"ops-telegram\".base_url = \"https://api.telegram.org\"  # file",
            "channel \"ops-telegram\".bot_token = <hidden>  # file:/run/secrets/telegram/token",
            "channel \"ops-telegram\".chat_id = \"-1001234567890\"  # file",
            "channel \"portal-oncall\".type = \"portal\"  # file",
            "channel \"portal-oncall\".label = \"Portal on-call\"  # file",
            "channel \"portal-oncall\".timeout = \"10s\"  # file",
            "channel \"portal-oncall\".base_url = \"https://portal.example.org\"  # file",
            "channel \"portal-oncall\".api_key = <hidden>  # file:/run/secrets/portal-oncall/api-key",
            "channel \"portal-oncall\".group = \"oncall\"  # file",
            "channel \"billing-webhook\".type = \"webhook\"  # file",
            "channel \"billing-webhook\".label = \"Billing webhook\"  # file",
            "channel \"billing-webhook\".timeout = \"10s\"  # file",
            "channel \"billing-webhook\".url = \"https://hooks.example.org/v1/alerts\"  # file",
            "channel \"billing-webhook\".header_name = \"X-Api-Key\"  # file",
            "channel \"billing-webhook\".header_value = <hidden>  # file:/run/secrets/billing-webhook/api-key",
        ]
    );
    // The email block: a list in brackets, and the password hidden.
    let out = fx.back(&render_print_config(&fx.load(&five_types(&fx)).unwrap()));
    assert!(out.contains("channel \"mail-oncall\".to = [\"oncall@example.org\"]  # file\n"));
    assert!(out.contains("channel \"mail-oncall\".password = <hidden>  # file:/run/secrets/smtp/password\n"));
    assert!(out.contains("channel \"chat-discord\".webhook_url = <hidden>  # file:/run/secrets/discord/webhook\n"));
    for secret in ["tg-token", "api_portal", "webhook key", "discord.com", "smtppass"] {
        assert!(!out.contains(secret), "{secret}");
    }
    // The local file: the last line.
    let local = fx.back(&render_print_config(&fx.load(&fx.local()).unwrap()));
    assert_eq!(local.lines().last(), Some("alerting.enabled = false  # file"));
}

#[test]
fn al_k08_the_start_log_holds_the_values_the_sources_and_no_secret() {
    let fx = Fx::new();
    let loaded = fx.load(&five_types(&fx)).unwrap();
    let config: serde_json::Value = serde_json::from_str(&start_log_config_json(&loaded)).unwrap();
    assert_eq!(config["alerting.enabled"], true);
    assert_eq!(config["alerting.max_cells"], 1_000_000);
    assert_eq!(config["alerting.quick_silence"], "1h");
    assert_eq!(config["channel \"ops-telegram\".bot_token"], "<hidden>");
    assert_eq!(config["channel \"mail-oncall\".to"][0], "oncall@example.org");
    assert_eq!(config.as_object().unwrap().len(), loaded.effective.len());
    let sources: serde_json::Value = serde_json::from_str(&fx.back(&start_log_sources_json(&loaded))).unwrap();
    assert_eq!(sources["channel \"ops-telegram\".bot_token"], "file:/run/secrets/telegram/token");
    assert_eq!(sources["channel \"mail-oncall\".password"], "file:/run/secrets/smtp/password");
    assert!(sources.get("alerting.max_cells").is_none());
    let both = format!("{} {}", start_log_config_json(&loaded), start_log_sources_json(&loaded));
    for secret in ["123456:tg-token", "api_portal-key", "webhook key", "discord.com", "smtppass"] {
        assert!(!both.contains(secret), "{secret}");
    }
    assert!(!format!("{loaded:?}").contains("smtppass"));
}

// ---------------------------------------------------------------------------------------
// AL-K11: the read modes of the subcommands (29.12).
// ---------------------------------------------------------------------------------------

#[test]
fn al_k11_health_and_the_store_commands_read_no_value_of_a_channel_and_no_ca_file() {
    let fx = Fx::new();
    // The secret files of the channels and the CA file of the channels do not exist.
    let mut text = five_types(&fx);
    for name in ["tg-token", "portal-key", "webhook-key", "discord-url", "smtp-pw", "alerting-ca.pem"] {
        text = text.replace(&fx.path(name), &fx.path(&format!("missing/{name}")));
    }
    let text = text.replace("  user          = \"alerts@example.org\"", "  user_env      = \"HUNE_TEST_NOT_SET\"");
    for mode in [ReadMode::Nothing, ReadMode::StoreCommands, ReadMode::ImportWrite] {
        let loaded = load_mode(&fx, &text, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        let shown = |key: &str| loaded.effective.iter().find(|e| e.key == key).unwrap().clone();
        assert_eq!(shown("channel \"ops-telegram\".bot_token").value, "<not read>", "{mode:?}");
        assert_eq!(
            shown("channel \"ops-telegram\".bot_token").source,
            format!("file:{}", fx.path("missing/tg-token")),
            "{mode:?}"
        );
        assert_eq!(shown("channel \"mail-oncall\".user").value, "<not read>", "{mode:?}");
        assert_eq!(shown("channel \"mail-oncall\".user").source, "env:HUNE_TEST_NOT_SET", "{mode:?}");
        let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
        assert!(a.ca_pem.is_none(), "{mode:?}");
        // The contradictions and the checks of the values of the file still run.
        let bad = set(&text, "alerting.min_interval", "\"10s\"");
        assert!(has(&mode_errors(&fx, &bad, mode), "alerting.min_interval, alerting.max_evaluation_time"), "{mode:?}");
        let bad = set(&text, "channel.chat_id", "\"x\"");
        assert!(has(&mode_errors(&fx, &bad, mode), "expected a chat id"), "{mode:?}");
        let bad = set(&set(&text, "alerting.max_series", "5000"), "alerting.max_cells", "1000");
        assert!(has(&mode_errors(&fx, &bad, mode), "alerting.max_series, alerting.max_cells"), "{mode:?}");
        let bad = replace_once(&text, "channel \"ops-telegram\" {", "channel \"Ops\" {");
        assert!(has(&mode_errors(&fx, &bad, mode), "expected a label that matches"), "{mode:?}");
    }
    // `serve`, `check-config` and `print-config` read each value and the CA file.
    let errors = fx.errors(&text);
    assert!(has(&errors, "channel \"ops-telegram\".bot_token: cannot read the file"), "{errors:#?}");
    let no_ca = five_types(&fx).replace(&fx.path("alerting-ca.pem"), &fx.path("missing/alerting-ca.pem"));
    assert!(fx.one(&no_ca).starts_with("alerting.ca_file: "), "{}", fx.one(&no_ca));
    assert!(load_mode(&fx, &no_ca, ReadMode::Nothing).is_ok());
}

fn load_mode(fx: &Fx, text: &str, mode: ReadMode) -> Result<LoadedConfig, Vec<String>> {
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, text).unwrap();
    load_with(&file, &CapturedEnvironment::default(), mode)
        .map_err(|list| list.iter().map(|e| fx.back(&e.to_string())).collect())
}

fn mode_errors(fx: &Fx, text: &str, mode: ReadMode) -> Vec<String> {
    load_mode(fx, text, mode).err().unwrap_or_default()
}

// ---------------------------------------------------------------------------------------
// AL-K13: each configuration file of the repository holds the block `alerting`.
// ---------------------------------------------------------------------------------------

/// The configuration files of the repository (29.1 rule 2), relative to the root. The manifest of 17.8 holds its file
/// in the key `config.hcl`.
const REPOSITORY_FILES: [&str; 13] = [
    "deploy/compose/volume/config.hcl",
    "deploy/compose/postgres/config.hcl",
    "deploy/kubernetes/10-config.yaml",
    "examples/demo/hune.hcl",
    "tests/api/authzen.hcl",
    "tests/conformance/config.hcl",
    "tests/fixtures/config/local.hcl",
    "tests/fixtures/config/distributed.hcl",
    "tests/fixtures/config/read-only.hcl",
    "fuzz/corpus/hcl_config/seed-deploy_compose_volume_config.hcl",
    "fuzz/corpus/hcl_config/seed-deploy_compose_postgres_config.hcl",
    "fuzz/corpus/hcl_config/seed-tests_fixtures_config_local.hcl",
    "fuzz/corpus/hcl_config/seed-tests_fixtures_config_read-only.hcl",
];

/// The text of a configuration file of the repository: the block scalar `config.hcl` of a manifest, or the file.
fn repository_config(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    if !path.ends_with(".yaml") {
        return text;
    }
    let mut out = String::new();
    let mut on = false;
    for line in text.lines() {
        if line.starts_with("  config.hcl: |") {
            on = true;
            continue;
        }
        if on && !line.is_empty() && !line.starts_with("    ") {
            break;
        }
        if on {
            out.push_str(line.strip_prefix("    ").unwrap_or(""));
            out.push('\n');
        }
    }
    out
}

#[test]
fn al_k13_each_configuration_file_of_the_repository_holds_the_block_alerting_and_passes_the_checks() {
    let fx = Fx::new();
    // Each seed of the fuzz target `hcl_config` is a copy of its file (fuzz/seed_corpus.py).
    for source in [
        "tests/fixtures/config/local.hcl",
        "tests/fixtures/config/distributed.hcl",
        "tests/fixtures/config/read-only.hcl",
        "deploy/compose/volume/config.hcl",
        "deploy/compose/postgres/config.hcl",
    ] {
        let seed = format!("fuzz/corpus/hcl_config/seed-{}", source.replace('/', "_"));
        assert_eq!(repository_config(&seed), repository_config(source), "{seed}");
    }
    for path in REPOSITORY_FILES {
        let mut text = repository_config(path);
        assert!(text.contains("\nalerting {\n"), "{path}");
        // Each absolute path of a `_file` or `ca_file` attribute gets a test file of its kind.
        let paths: Vec<(String, String)> = text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| {
                let (name, value) = l.split_once('=')?;
                let name = name.trim();
                let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
                (name.ends_with("_file") && value.starts_with('/')).then(|| (name.to_string(), value.to_string()))
            })
            .collect();
        for (i, (name, original)) in paths.iter().enumerate() {
            let content = match name.as_str() {
                "ca_file" => CA_A.to_string(),
                "public_keys_file" => JWKS.to_string(),
                "api_key_file" => "api_key\n".to_string(),
                "webhook_url_file" => "https://discord.com/api/webhooks/1/t\n".to_string(),
                // Two roles of one file differ.
                n if n.starts_with("user") => format!("hune_user_{i}\n"),
                _ => "secret\n".to_string(),
            };
            let local = fx.path(&format!("repo-{i}"));
            std::fs::write(&local, content).unwrap();
            text = text.replace(&format!("\"{original}\""), &format!("\"{local}\""));
        }
        // A volume store needs its directory only at start: the checks do not open it.
        let loaded = fx.load_env(&text, &[("HUNE_DEMO_CH_PASSWORD", "demo")]);
        assert!(loaded.is_ok(), "{path}: {loaded:#?}");
    }
}

// ---------------------------------------------------------------------------------------
// The key `url` of a `webhook` channel takes the three forms (28.2 rule 3, 29.5, 29.6).
// ---------------------------------------------------------------------------------------

/// The URL line of the `webhook` block of the distributed file.
const WEBHOOK_URL_LINE: &str = "  url               = \"https://hooks.example.org/v1/alerts\"\n";
/// The key of the URL of the `webhook` block of the distributed file.
const WEBHOOK_URL_KEY: &str = "channel \"billing-webhook\".url";
/// A URL with a token in its path, for the tests of the hidden value.
const TOKEN_URL: &str = "https://hooks.example.org/v1/tok-9f8e7d6c5b4a";

/// The distributed file with the URL line of the `webhook` block replaced by `line` (with its line end).
fn webhook_url_line(fx: &Fx, line: &str) -> String {
    replace_once(&fx.distributed(), WEBHOOK_URL_LINE, line)
}

fn effective_of<'a>(loaded: &'a LoadedConfig, key: &str) -> &'a EffectiveEntry {
    loaded.effective.iter().find(|e| e.key == key).unwrap_or_else(|| panic!("{key}"))
}

fn webhook_url_of(loaded: &LoadedConfig) -> String {
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let ChannelKind::Webhook { url, .. } = &a.channels[2].kind else { panic!("webhook") };
    url.expose().to_owned()
}

#[test]
fn wh_url_takes_the_three_forms_and_a_value_of_env_or_file_is_hidden() {
    let fx = Fx::new();
    // The form `url`: the value shows, as before.
    let loaded = fx.load(&fx.distributed()).unwrap_or_else(|e| panic!("{e:#?}"));
    let shown = effective_of(&loaded, WEBHOOK_URL_KEY);
    assert_eq!((shown.value.as_str(), shown.source.as_str()), ("\"https://hooks.example.org/v1/alerts\"", "file"));
    assert_eq!(webhook_url_of(&loaded), "https://hooks.example.org/v1/alerts");
    // The form `url_env`.
    let text = webhook_url_line(&fx, "  url_env           = \"HOOK_URL\"\n");
    let loaded = fx.load_env(&text, &[("HOOK_URL", TOKEN_URL)]).unwrap_or_else(|e| panic!("{e:#?}"));
    let shown = effective_of(&loaded, WEBHOOK_URL_KEY);
    assert_eq!(
        (shown.value.as_str(), shown.json.as_str(), shown.source.as_str()),
        ("<hidden>", "\"<hidden>\"", "env:HOOK_URL")
    );
    assert_eq!(webhook_url_of(&loaded), TOKEN_URL);
    // The form `url_file`: the last line end is not part of the value (13.5).
    std::fs::write(fx.dir.path().join("hook-url"), format!("{TOKEN_URL}\n")).unwrap();
    let text = webhook_url_line(&fx, &format!("  url_file          = \"{}\"\n", fx.path("hook-url")));
    let loaded = fx.load(&text).unwrap_or_else(|e| panic!("{e:#?}"));
    let shown = effective_of(&loaded, WEBHOOK_URL_KEY);
    assert_eq!(
        (shown.value.as_str(), shown.source.as_str()),
        ("<hidden>", format!("file:{}", fx.path("hook-url")).as_str())
    );
    assert_eq!(webhook_url_of(&loaded), TOKEN_URL);
}

#[test]
fn wh_url_with_two_forms_or_no_form_stops_the_start() {
    let fx = Fx::new();
    let both = webhook_url_line(&fx, &format!("{WEBHOOK_URL_LINE}  url_env           = \"HOOK_URL\"\n"));
    let e = fx.load_env(&both, &[("HOOK_URL", TOKEN_URL)]).unwrap_err();
    assert!(e.iter().any(|m| m.contains(WEBHOOK_URL_KEY) && m.contains("give exactly one form")), "{e:#?}");
    let env_and_file = webhook_url_line(
        &fx,
        &format!("  url_env           = \"HOOK_URL\"\n  url_file          = \"{}\"\n", fx.path("hook-url")),
    );
    let e = fx.load_env(&env_and_file, &[("HOOK_URL", TOKEN_URL)]).unwrap_err();
    assert!(e.iter().any(|m| m.contains(WEBHOOK_URL_KEY) && m.contains("give exactly one form")), "{e:#?}");
    // No form: the key is necessary for the type `webhook` (29.5).
    let none = webhook_url_line(&fx, "");
    let e = fx.errors(&none);
    assert!(e.iter().any(|m| m.contains(WEBHOOK_URL_KEY) && m.contains("missing attribute")), "{e:#?}");
}

#[test]
fn wh_url_env_and_file_sources_that_fail_name_the_key_and_the_source() {
    let fx = Fx::new();
    let env_text = webhook_url_line(&fx, "  url_env           = \"HOOK_URL\"\n");
    // A variable that does not exist.
    let e = fx.load_env(&env_text, &[]).unwrap_err();
    assert!(e.iter().any(|m| m.contains(WEBHOOK_URL_KEY) && m.contains("HOOK_URL is not set")), "{e:#?}");
    // An empty variable.
    let e = fx.load_env(&env_text, &[("HOOK_URL", "")]).unwrap_err();
    assert!(e.iter().any(|m| m.contains(WEBHOOK_URL_KEY) && m.contains("HOOK_URL is empty")), "{e:#?}");
    // A file that the program cannot read, and an empty file.
    let missing = fx.path("missing/hook-url");
    let file_text = webhook_url_line(&fx, &format!("  url_file          = \"{missing}\"\n"));
    let e = fx.load(&file_text).unwrap_err();
    assert!(
        e.iter().any(|m| m.contains(WEBHOOK_URL_KEY) && m.contains(&format!("cannot read the file {missing}"))),
        "{e:#?}"
    );
    std::fs::write(fx.dir.path().join("hook-empty"), "").unwrap();
    let empty = fx.path("hook-empty");
    let file_text = webhook_url_line(&fx, &format!("  url_file          = \"{empty}\"\n"));
    let e = fx.load(&file_text).unwrap_err();
    assert!(
        e.iter().any(|m| m.contains(WEBHOOK_URL_KEY) && m.contains(&format!("the file {empty} is empty"))),
        "{e:#?}"
    );
}

#[test]
fn wh_url_checks_of_29_7_apply_to_a_value_of_env_and_file_and_hide_it() {
    let fx = Fx::new();
    let env_text = webhook_url_line(&fx, "  url_env           = \"HOOK_URL\"\n");
    let bad = [
        // The scheme, the host, the user info, the query and the fragment.
        "ftp://hooks.example.org/tok-9f8e7d6c5b4a",
        "https:///tok-9f8e7d6c5b4a",
        "https://user:tok-9f8e7d6c5b4a@hooks.example.org/v1",
        "https://hooks.example.org/v1?key=tok-9f8e7d6c5b4a",
        "https://hooks.example.org/v1#tok-9f8e7d6c5b4a",
    ];
    for url in bad {
        let e = fx.load_env(&env_text, &[("HOOK_URL", url)]).unwrap_err();
        let joined = e.join("\n");
        assert_eq!(e.len(), 1, "{url}: {e:#?}");
        assert!(
            e[0].starts_with(&format!("{WEBHOOK_URL_KEY}: expected an absolute URL"))
                && e[0].contains("found (value hidden) from env:HOOK_URL"),
            "{url}: {joined}"
        );
        assert!(!joined.contains("tok-9f8e7d6c5b4a"), "{url}: {joined}");
        // The same value in a file.
        std::fs::write(fx.dir.path().join("hook-url"), format!("{url}\n")).unwrap();
        let file_text = webhook_url_line(&fx, &format!("  url_file          = \"{}\"\n", fx.path("hook-url")));
        let e = fx.load(&file_text).unwrap_err();
        let joined = e.join("\n");
        assert_eq!(e.len(), 1, "{url}: {e:#?}");
        assert!(e[0].contains(&format!("found (value hidden) from file:{}", fx.path("hook-url"))), "{url}: {joined}");
        assert!(!joined.contains("tok-9f8e7d6c5b4a"), "{url}: {joined}");
    }
    // A value in the file keeps the message with the value, as before.
    let e = fx.one(&webhook_url_line(&fx, "  url               = \"ftp://hooks.example.org/v1\"\n"));
    assert!(e.contains("found \"ftp://hooks.example.org/v1\""), "{e}");
    // A value of the right form loads.
    assert!(fx.load_env(&env_text, &[("HOOK_URL", "https://hooks.example.org")]).is_ok());
}

#[test]
fn wh_url_of_env_gives_w20_and_c40_as_a_value_of_the_file_does() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let env_text = webhook_url_line(&fx, "  url_env           = \"HOOK_URL\"\n");
    // B3: the scheme of the value is the choice. Both schemes load, and nothing about the scheme is an error.
    assert!(fx.load_env(&env_text, &[("HOOK_URL", "https://hooks.example.org/v1")]).is_ok());
    // W20: a plain channel to a host that is not a loopback address, and no W20 for a loopback host.
    let loaded = fx
        .load_env(&env_text, &[("HOOK_URL", "http://10.0.0.7:8080/tok-9f8e7d6c5b4a")])
        .unwrap_or_else(|e| panic!("{e:#?}"));
    let w36: Vec<&str> =
        loaded.warnings.iter().filter(|w| w.key.starts_with("channel ")).map(|w| w.key.as_str()).collect();
    assert_eq!(w36, ["channel \"billing-webhook\".url"]);
    assert!(loaded.warnings.iter().all(|w| !w.message.contains("tok-9f8e7d6c5b4a")));
    let loaded = fx.load_env(&env_text, &[("HOOK_URL", "http://127.0.0.1:8080/v1")]).unwrap();
    assert!(loaded.warnings.iter().all(|w| !w.key.starts_with("channel ")));
    // C40: when each channel is plain, `alerting.ca_file` is refused, with a URL from the environment too.
    let only_plain = without_telegram(&plain_portal(&env_text, "http://portal.example.svc.cluster.local:4181"));
    let e = fx.load_env(&only_plain, &[("HOOK_URL", "http://hooks.internal:8080/v1")]).unwrap_err();
    assert_eq!(
        e,
        [format!(
            "alerting.ca_file: not permitted: each block `channel` has an `http` URL, so no link needs it (line {})",
            line_of(&only_plain, "alerting-ca")
        )]
    );
    assert!(
        fx.load_env(&remove(&only_plain, "alerting.ca_file"), &[("HOOK_URL", "http://hooks.internal:8080/v1")]).is_ok()
    );
    // The distributed file has an `https` URL: no warning for a channel.
    assert!(fx.load(&dist).unwrap().warnings.iter().all(|w| !w.key.starts_with("channel ")));
}

#[test]
fn wh_url_of_env_never_shows_in_print_config_the_start_log_and_debug() {
    let fx = Fx::new();
    let text = webhook_url_line(&fx, "  url_env           = \"HOOK_URL\"\n");
    let loaded = fx.load_env(&text, &[("HOOK_URL", TOKEN_URL)]).unwrap_or_else(|e| panic!("{e:#?}"));
    let printed = render_print_config(&loaded);
    assert!(printed.contains(&format!("{WEBHOOK_URL_KEY} = <hidden>  # env:HOOK_URL\n")), "{printed}");
    let log = format!("{} {}", start_log_config_json(&loaded), start_log_sources_json(&loaded));
    let config: serde_json::Value = serde_json::from_str(&start_log_config_json(&loaded)).unwrap();
    assert_eq!(config[WEBHOOK_URL_KEY], "<hidden>");
    let sources: serde_json::Value = serde_json::from_str(&start_log_sources_json(&loaded)).unwrap();
    assert_eq!(sources[WEBHOOK_URL_KEY], "env:HOOK_URL");
    for out in [printed, log, format!("{loaded:?}")] {
        assert!(!out.contains("tok-9f8e7d6c5b4a"), "{out}");
    }
    // A value in the file shows as before (it is in the file already).
    let printed = render_print_config(&fx.load(&fx.distributed()).unwrap());
    assert!(printed.contains(&format!("{WEBHOOK_URL_KEY} = \"https://hooks.example.org/v1/alerts\"  # file\n")));
}

#[test]
fn wh_url_of_env_and_file_is_not_read_by_the_modes_that_read_no_channel() {
    let fx = Fx::new();
    let text = webhook_url_line(&fx, "  url_env           = \"HOOK_URL_NOT_SET\"\n");
    for mode in [ReadMode::Nothing, ReadMode::StoreCommands, ReadMode::ImportWrite, ReadMode::Files] {
        let loaded = load_mode(&fx, &text, mode).unwrap_or_else(|e| panic!("{mode:?}: {e:#?}"));
        let shown = effective_of(&loaded, WEBHOOK_URL_KEY);
        assert_eq!((shown.value.as_str(), shown.source.as_str()), ("<not read>", "env:HOOK_URL_NOT_SET"), "{mode:?}");
    }
    let e = fx.load_env(&text, &[]).unwrap_err();
    assert!(e.iter().any(|m| m.contains("HOOK_URL_NOT_SET is not set")), "{e:#?}");
}

// ---------------------------------------------------------------------------------------
// AL-K18: the bot form of the type `discord` (28.7, 29.5, C43).
// ---------------------------------------------------------------------------------------

/// The lines of the bot form of the block `chat-discord`, with a fixed channel. The token comes from `HUNE_TEST_BOT`.
const DISCORD_BOT_LINES: &str = "  base_url        = \"https://discord.com/api/v10\"\n  bot_token_env   = \"HUNE_TEST_BOT\"\n  channel_id      = \"123456789012345678\"\n";
/// The same lines with no `channel_id`: the page chooses the channel (30.17).
const DISCORD_BOT_NO_CHANNEL: &str =
    "  base_url        = \"https://discord.com/api/v10\"\n  bot_token_env   = \"HUNE_TEST_BOT\"\n";

/// The text of `five_types` with `lines` in place of the webhook line of the block `chat-discord`.
fn discord_lines(fx: &Fx, lines: &str) -> String {
    let five = five_types(fx);
    let webhook = five.lines().find(|l| l.contains("webhook_url_file")).unwrap().to_owned() + "\n";
    replace_once(&five, &webhook, lines)
}

fn load_bot(fx: &Fx, text: &str) -> Result<LoadedConfig, Vec<String>> {
    fx.load_env(text, &[("HUNE_TEST_BOT", "bot-secret-token")])
}

#[test]
fn al_k18_a_discord_channel_with_a_bot_has_the_three_keys_and_hides_the_token() {
    let fx = Fx::new();
    let loaded = load_bot(&fx, &discord_lines(&fx, DISCORD_BOT_LINES)).unwrap_or_else(|e| panic!("{e:#?}"));
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let ChannelKind::Discord { target: DiscordTarget::Bot { base_url, bot_token, channel_id } } = &a.channels[3].kind
    else {
        panic!("discord bot")
    };
    assert_eq!(
        (base_url.as_str(), bot_token.expose(), channel_id.as_deref()),
        ("https://discord.com/api/v10", "bot-secret-token", Some("123456789012345678"))
    );
    let out = fx.back(&render_print_config(&loaded));
    assert!(out.contains("channel \"chat-discord\".base_url = \"https://discord.com/api/v10\"  # file\n"), "{out}");
    assert!(out.contains("channel \"chat-discord\".bot_token = <hidden>  # env:HUNE_TEST_BOT\n"), "{out}");
    assert!(out.contains("channel \"chat-discord\".channel_id = \"123456789012345678\"  # file\n"), "{out}");
    assert!(!out.contains("channel \"chat-discord\".webhook_url"), "{out}");
    assert!(!out.contains("bot-secret-token"), "{out}");
    // With no `channel_id`, the page chooses the channel: the value is `None` and the key is not printed.
    let loaded = load_bot(&fx, &discord_lines(&fx, DISCORD_BOT_NO_CHANNEL)).unwrap_or_else(|e| panic!("{e:#?}"));
    let AlertingConfig::Enabled(a) = &loaded.config.alerting else { panic!("enabled expected") };
    let ChannelKind::Discord { target: DiscordTarget::Bot { channel_id, .. } } = &a.channels[3].kind else {
        panic!("discord bot")
    };
    assert_eq!(channel_id, &None);
    assert!(!fx.back(&render_print_config(&loaded)).contains("chat-discord\".channel_id"));
}

#[test]
fn al_k18_c43_a_discord_channel_has_the_webhook_or_the_bot_keys_and_never_both() {
    let fx = Fx::new();
    let five = five_types(&fx);
    let webhook = five.lines().find(|l| l.contains("webhook_url_file")).unwrap().to_owned() + "\n";
    // Both forms.
    let e = load_bot(&fx, &discord_lines(&fx, &format!("{webhook}{DISCORD_BOT_LINES}"))).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(
        e[0].starts_with(
            "channel \"chat-discord\".webhook_url, channel \"chat-discord\".base_url, channel \"chat-discord\".bot_token, channel \"chat-discord\".channel_id: "
        ),
        "{e:#?}"
    );
    assert!(e[0].contains("give `webhook_url`, or the bot keys `base_url` and `bot_token`, not both"), "{e:#?}");
    // One bot key and the webhook.
    let e = load_bot(&fx, &discord_lines(&fx, &format!("{webhook}  channel_id = \"1\"\n"))).unwrap_err();
    assert!(has(&e, "channel \"chat-discord\".webhook_url, channel \"chat-discord\".channel_id: "), "{e:#?}");
    // No key.
    let e = load_bot(&fx, &discord_lines(&fx, "")).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(
        e[0].contains("channel \"chat-discord\"")
            && e[0].contains("missing attribute; give `webhook_url`, or `base_url` and `bot_token`"),
        "{e:#?}"
    );
    // A bot form with a key missing. `channel_id` is optional.
    for (lines, missing) in [
        ("  bot_token_env = \"HUNE_TEST_BOT\"\n  channel_id = \"1\"\n", "`base_url`"),
        ("  base_url = \"https://discord.com/api/v10\"\n  channel_id = \"1\"\n", "`bot_token`"),
        ("  channel_id = \"1\"\n", "`base_url`, `bot_token`"),
    ] {
        let e = load_bot(&fx, &discord_lines(&fx, lines)).unwrap_err();
        assert_eq!(e.len(), 1, "{e:#?}");
        assert!(
            e[0].contains(&format!(
                "missing attribute {missing}; the bot form of the type discord needs `base_url` and `bot_token`"
            )),
            "{e:#?}"
        );
    }
}

#[test]
fn al_k18_the_bot_keys_follow_the_rules_of_29_7() {
    let fx = Fx::new();
    let bad = |lines: &str| match load_bot(&fx, &discord_lines(&fx, lines)) {
        Ok(_) => panic!("accepted: {lines}"),
        Err(e) => e,
    };
    // `channel_id`: 1 to 20 digits.
    for value in ["", "abc", "12 3", "123456789012345678901", "-1", "@name"] {
        let e = bad(&DISCORD_BOT_LINES.replace("123456789012345678", value));
        assert!(!e.is_empty() && has(&e, "channel \"chat-discord\".channel_id"), "{value}: {e:#?}");
    }
    // `base_url`: `https`, a host and a path. No path, `http`, a query or a trailing `/`.
    for value in [
        "https://discord.com",
        "http://discord.com/api/v10",
        "https://discord.com/api/v10?x=1",
        "https://discord.com/api/v10/",
        "https://user@discord.com/api/v10",
    ] {
        let e = bad(&DISCORD_BOT_LINES.replace("https://discord.com/api/v10", value));
        assert_eq!(e.len(), 1, "{value}: {e:#?}");
        assert!(
            e[0].starts_with("channel \"chat-discord\".base_url: expected an absolute URL in canonical form with the scheme https, a host, an optional port and a path"),
            "{value}: {e:#?}"
        );
    }
    // `bot_token`: only `_env` or `_file`.
    let e = bad(&DISCORD_BOT_LINES.replace("bot_token_env   = \"HUNE_TEST_BOT\"", "bot_token = \"clear-token\""));
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(e[0].contains("a secret accepts only `bot_token_env` or `bot_token_file`"), "{e:#?}");
    assert!(!e[0].contains("clear-token"), "{e:#?}");
    // A token with a space or a control character.
    let fx_env =
        |token: &str| fx.load_env(&discord_lines(&fx, DISCORD_BOT_LINES), &[("HUNE_TEST_BOT", token)]).unwrap_err();
    assert!(!fx_env("two words").is_empty());
    assert!(!fx_env("tab\there").is_empty());
}
