// SPDX-License-Identifier: MIT OR Apache-2.0
//! LJ23: the key `server.lookup_max_keys` (13.8, 4.25b, 7.96). It is an optional integer with the default 1000 and the
//! range 1 to 10000. Only a value in the file is valid, and the loader never changes a value.

use super::*;

const KEY: &str = "server.lookup_max_keys";

fn with_line(fx: &Fx, line: &str) -> String {
    replace_once(
        &fx.local(),
        "  ops_listen              = \"0.0.0.0:9090\"\n",
        &format!("  ops_listen              = \"0.0.0.0:9090\"\n  {line}\n"),
    )
}

fn effective(loaded: &LoadedConfig) -> &EffectiveEntry {
    loaded.effective.iter().find(|e| e.key == KEY).unwrap()
}

#[test]
fn lj23_an_absent_key_is_1000_with_the_source_default() {
    let fx = Fx::new();
    let loaded = fx.load(&fx.local()).unwrap();
    assert_eq!(loaded.config.server.lookup_max_keys, 1000);
    assert_eq!(keys::LOOKUP_MAX_KEYS_DEFAULT, 1000);
    let entry = effective(&loaded);
    assert_eq!((entry.value.as_str(), entry.json.as_str(), entry.source.as_str()), ("1000", "1000", "default"));
    assert!(render_print_config(&loaded).contains("server.lookup_max_keys = 1000  # default\n"));
    let config: serde_json::Value = serde_json::from_str(&start_log_config_json(&loaded)).unwrap();
    assert_eq!(config[KEY], 1000);
    assert!(start_log_sources_json(&loaded).contains("\"server.lookup_max_keys\":\"default\""));
}

#[test]
fn lj23_the_values_1_and_10000_are_valid_and_apply_as_they_are() {
    let fx = Fx::new();
    for value in [1_u32, 3, 10_000] {
        let loaded = fx.load(&with_line(&fx, &format!("lookup_max_keys = {value}"))).unwrap();
        assert_eq!(loaded.config.server.lookup_max_keys, value);
        let entry = effective(&loaded);
        assert_eq!((entry.value.clone(), entry.source.as_str()), (value.to_string(), "file"));
        assert!(render_print_config(&loaded).contains(&format!("server.lookup_max_keys = {value}  # file\n")));
        let config: serde_json::Value = serde_json::from_str(&start_log_config_json(&loaded)).unwrap();
        assert_eq!(config[KEY], value);
        assert!(!start_log_sources_json(&loaded).contains("lookup_max_keys"));
    }
}

#[test]
fn lj23_0_and_10001_stop_the_start_with_the_key_the_range_and_the_value() {
    let fx = Fx::new();
    for value in ["0", "10001", "4294967296"] {
        let text = with_line(&fx, &format!("lookup_max_keys = {value}"));
        let line = line_of(&text, "lookup_max_keys = ");
        assert_eq!(
            fx.errors(&text),
            [format!("{KEY}: expected an integer from 1 to 10000, found {value} (line {line})")],
            "{value}"
        );
    }
}

#[test]
fn lj23_a_text_and_a_fraction_stop_the_start_with_no_coercion() {
    let fx = Fx::new();
    for rhs in ["\"1000\"", "1000.0", "1e3", "-1", "+5", "0100", "true", "[5]"] {
        let errors = fx.errors(&with_line(&fx, &format!("lookup_max_keys = {rhs}")));
        assert_eq!(errors.len(), 1, "{rhs}: {errors:?}");
        assert!(errors[0].starts_with(&format!("{KEY}: ")), "{}", errors[0]);
        assert!(errors[0].contains("expected an integer from 1 to 10000"), "{}", errors[0]);
    }
    let errors = fx.errors(&with_line(&fx, "lookup_max_keys = \"1000\""));
    assert!(errors[0].contains("found \"1000\""), "{}", errors[0]);
    let errors = fx.errors(&with_line(&fx, "lookup_max_keys = 1000.0"));
    assert!(errors[0].contains("found 1000.0"), "{}", errors[0]);
}

#[test]
fn lj23_the_forms_env_and_file_and_a_duplicate_stop_the_start() {
    let fx = Fx::new();
    for line in ["lookup_max_keys_env = \"HUNE_LOOKUP_KEYS\"", "lookup_max_keys_file = \"/etc/lookup_keys\""] {
        let errors = fx.errors(&with_line(&fx, line));
        assert_eq!(errors.len(), 1, "{line}: {errors:?}");
        assert!(errors[0].contains(KEY) && errors[0].contains("accepts only a value in the file"), "{}", errors[0]);
    }
    let twice = fx.errors(&with_line(&fx, "lookup_max_keys = 5\n  lookup_max_keys = 6"));
    assert!(!twice.is_empty() && twice.iter().all(|e| e.contains("lookup_max_keys")), "{twice:?}");
    // A variable with a likely name changes nothing (rule 5 of 13.1).
    let env = [("HUNE_LOOKUP_MAX_KEYS", "7"), ("LOOKUP_MAX_KEYS", "7"), (KEY, "7")];
    let loaded = fx.load_env(&fx.local(), &env).unwrap();
    assert_eq!(loaded.config.server.lookup_max_keys, 1000);
    assert_eq!(effective(&loaded).source, "default");
}

#[test]
fn lj23_print_config_has_the_line_after_list_filters_and_the_reference_has_the_row() {
    let key = SCHEMA.key(KEY).unwrap();
    assert!(matches!(key.kind, Kind::Integer { min: 1, max: 10_000 }));
    assert_eq!(u64::from(keys::LOOKUP_MAX_KEYS_BOUND), 10_000);
    assert!(!key.secret);
    assert_eq!(key.forms, hclconf::Forms::V);
    assert!(REFERENCE_DOC.contains(
        "| `server.lookup_max_keys` | an integer from 1 to 10000 | no | V | never (the key is optional) | never | `1000` |"
    ));
    assert!(REFERENCE_DOC.contains("`server.lookup_max_keys` (default 1000)"));
    let fx = Fx::new();
    let loaded = fx.load(&fx.local()).unwrap();
    let order: Vec<String> = loaded.effective.iter().map(|e| e.key.clone()).collect();
    let position = |name: &str| order.iter().position(|k| k == name).unwrap();
    assert_eq!(position(KEY), position("server.list_filters_min_dashboards") + 1);
    assert_eq!(position("server.max_connections"), position(KEY) + 1);
    let text = render_print_config(&loaded);
    let at = |line: &str| text.find(line).unwrap_or_else(|| panic!("{line}"));
    assert!(
        at("server.list_filters_min_dashboards = 6  # default\n") < at("server.lookup_max_keys = 1000  # default\n")
    );
    // The reference files do not hold the key: its default applies.
    for profile in [Profile::Local, Profile::Distributed] {
        let hcl = render_reference(ReferenceFormat::Hcl, profile);
        assert!(!hcl.contains("lookup_max_keys ="), "{profile:?}");
        assert!(hcl.contains("the eight keys that have a default") && hcl.contains("`server.lookup_max_keys`"));
    }
}
