// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the place of the state of the alerts (26.1a, 26.1b): the key `alerting.state_path`, the SQLite default of a
//! writable volume, the contradictions C44 to C47 and the path check C48.

use super::*;
use crate::config::{SqlitePathSource, StateConfig};

const SERVER_ANCHOR: &str = "  ops_listen              = \"0.0.0.0:9090\"\n";
const PUBLIC_URL: &str = "  public_url                 = \"https://hune.example.org\"\n";
const VOLUME_PATH: &str = "/var/lib/hune/dashboards";

/// The read-only file (volume, block `alerting.postgres`) with no block `alerting.postgres`: a read-only volume with no
/// place for the state.
fn read_only_without_state(fx: &Fx) -> String {
    let text = fx.read_only();
    let start = text.find("\n  postgres {\n").unwrap();
    let end = start + text[start..].find("\n  }\n").unwrap() + "\n  }\n".len();
    format!("{}{}", &text[..start], &text[end..])
}

/// A writable volume with the alert module on and no block `alerting.postgres`.
fn writable_volume(fx: &Fx) -> String {
    let text = read_only_without_state(fx);
    let text = replace_once(&text, "  read_only = true\n", "  read_only = false\n");
    let text = replace_once(&text, SERVER_ANCHOR, &format!("{SERVER_ANCHOR}  history                 = true\n"));
    replace_once(&text, "    rescan_interval = \"5s\"\n", "    rescan_interval = \"5s\"\n    history_keep    = 100\n")
}

/// A writable volume with the alert module on and the block `alerting.postgres` of the read-only file.
fn writable_volume_with_block(fx: &Fx) -> String {
    let block = {
        let text = fx.read_only();
        let start = text.find("\n  postgres {\n").unwrap();
        text[start..start + text[start..].find("\n  }\n").unwrap() + "\n  }\n".len()].to_string()
    };
    let text = writable_volume(fx);
    replace_once(&text, PUBLIC_URL, &format!("{PUBLIC_URL}{block}"))
}

fn with_state_path(text: &str, path: &str) -> String {
    replace_once(text, PUBLIC_URL, &format!("{PUBLIC_URL}  state_path                 = \"{path}\"\n"))
}

fn load_mode(fx: &Fx, text: &str, mode: ReadMode) -> Result<LoadedConfig, Vec<String>> {
    let file = fx.dir.path().join("hune.hcl");
    crate::config::test_support::write_file(&file, text).unwrap();
    load_with(&file, &CapturedEnvironment::default(), mode)
        .map_err(|list| list.iter().map(|e| fx.back(&e.to_string())).collect())
}

fn state_of(loaded: &LoadedConfig) -> &StateConfig {
    loaded.config.state().expect("the alert module is on")
}

#[test]
fn a_writable_volume_with_no_state_key_keeps_the_state_in_a_sqlite_file_of_the_volume() {
    let fx = Fx::new();
    let loaded = fx.load(&writable_volume(&fx)).unwrap_or_else(|e| panic!("{e:#?}"));
    let StateConfig::Sqlite(sqlite) = state_of(&loaded) else { panic!("{:?}", state_of(&loaded)) };
    assert_eq!(sqlite.path, std::path::PathBuf::from(format!("{VOLUME_PATH}/.hune/state.sqlite3")));
    assert_eq!(sqlite.source, SqlitePathSource::VolumeDefault);
    assert!(loaded.config.state_database().is_none());
    // The effective configuration shows the path with the source `default`.
    let out = render_print_config(&loaded);
    assert!(
        out.contains(&format!("alerting.state_path = \"{VOLUME_PATH}/.hune/state.sqlite3\"  # default\n")),
        "{out}"
    );
}

#[test]
fn the_key_state_path_gives_the_sqlite_file() {
    let fx = Fx::new();
    let path = fx.path("state.sqlite3");
    for text in [with_state_path(&writable_volume(&fx), &path), with_state_path(&read_only_without_state(&fx), &path)] {
        let loaded = fx.load(&text).unwrap_or_else(|e| panic!("{e:#?}"));
        let StateConfig::Sqlite(sqlite) = state_of(&loaded) else { panic!("{:?}", state_of(&loaded)) };
        assert_eq!((sqlite.path.display().to_string(), sqlite.source), (path.clone(), SqlitePathSource::Key));
        let out = fx.back(&render_print_config(&loaded));
        assert!(out.contains(&format!("alerting.state_path = \"{}\"  # file\n", fx.back(&path))), "{out}");
    }
}

#[test]
fn the_block_alerting_postgres_gives_the_state_database_of_a_volume() {
    let fx = Fx::new();
    for text in [writable_volume_with_block(&fx), fx.read_only()] {
        let loaded = fx.load(&text).unwrap_or_else(|e| panic!("{e:#?}"));
        assert!(matches!(state_of(&loaded), StateConfig::AlertingPostgres(_)));
        assert_eq!(loaded.config.state_database().map(|d| d.database.as_str()), Some("hune_alerting"));
        let out = render_print_config(&loaded);
        assert!(!out.contains("alerting.state_path"), "{out}");
    }
}

#[test]
fn a_postgres_store_keeps_the_state_in_its_database() {
    let fx = Fx::new();
    let loaded = fx.load(&fx.distributed()).unwrap();
    assert!(matches!(state_of(&loaded), StateConfig::StorePostgres));
    assert_eq!(loaded.config.state_database().map(|d| d.database.as_str()), Some("hune"));
}

#[test]
fn c44_state_path_and_the_block_alerting_postgres_are_exclusive() {
    let fx = Fx::new();
    for text in [writable_volume_with_block(&fx), fx.read_only()] {
        let path = fx.path("state.sqlite3");
        let text = with_state_path(&text, &path);
        assert_eq!(
            fx.one(&text),
            format!(
                "alerting.state_path, alerting.postgres: `alerting.state_path` (\"{}\") and the block `alerting.postgres`: the state of the alerts is in one place; remove one of them",
                fx.back(&path)
            )
        );
    }
}

#[test]
fn c45_state_path_is_not_permitted_with_the_block_storage_postgres() {
    let fx = Fx::new();
    let path = fx.path("state.sqlite3");
    let text = with_state_path(&fx.distributed(), &path);
    assert_eq!(
        fx.one(&text),
        format!(
            "alerting.state_path, storage.postgres: `alerting.state_path` (\"{}\") is not permitted with the block `storage.postgres`: the state of the alerts is in the database of the store",
            fx.back(&path)
        )
    );
}

#[test]
fn c46_a_read_only_volume_needs_state_path_or_the_block_alerting_postgres() {
    let fx = Fx::new();
    assert_eq!(
        fx.one(&read_only_without_state(&fx)),
        "alerting.state_path, alerting.postgres: expected `alerting.state_path` or the block `alerting.postgres`: the volume is read-only, so Hune cannot keep the state of the alerts in it"
    );
    // The module off: no state, so no rule.
    let off = stores_read_only_main(&fx.local());
    assert!(fx.load(&off).unwrap().config.state().is_none());
}

#[test]
fn c47_with_a_read_only_volume_the_state_file_is_outside_the_volume() {
    let fx = Fx::new();
    for inside in
        [format!("{VOLUME_PATH}/state.sqlite3"), format!("{VOLUME_PATH}/.hune/state.sqlite3"), VOLUME_PATH.to_owned()]
    {
        let text = with_state_path(&read_only_without_state(&fx), &inside);
        // The directory of the volume is not on this disk, so the test uses a mode that reads no path (C48).
        let e = load_mode(&fx, &text, ReadMode::Nothing).unwrap_err();
        let expected = format!(
            "alerting.state_path, storage.volume.path: `alerting.state_path` (\"{inside}\") is inside `storage.volume.path` (\"{VOLUME_PATH}\") and `storage.read_only` is true: the volume can be a read-only mount; give a path outside the volume"
        );
        assert!(e.contains(&expected), "{e:#?}");
    }
    // A path outside the volume loads.
    let outside = with_state_path(&read_only_without_state(&fx), &fx.path("state.sqlite3"));
    assert!(fx.errors(&outside).is_empty());
    // A writable volume can hold the file: the volume is the directory of the test.
    let inside = format!("{}/state.sqlite3", fx.dir.path().display());
    let text = set(
        &with_state_path(&writable_volume(&fx), &inside),
        "storage.volume.path",
        &quoted(&fx.dir.path().display().to_string()),
    );
    assert!(fx.errors(&text).is_empty(), "{:?}", fx.errors(&text));
}

#[test]
fn c48_the_state_path_is_a_canonical_file_path_whose_parent_directory_exists() {
    let fx = Fx::new();
    let base = writable_volume(&fx);
    // A relative path and a path that is not canonical: the key table.
    let text = with_state_path(&base, "state.sqlite3");
    let line = line_of(&text, "state_path");
    assert_eq!(
        fx.one(&text),
        format!(
            "alerting.state_path: expected an absolute path of 1 to 4096 bytes, found \"state.sqlite3\" (line {line})"
        )
    );
    for bad in ["/var/lib//state.sqlite3", "/var/../state.sqlite3", "/var/lib/hune/"] {
        let text = with_state_path(&base, bad);
        let line = line_of(&text, "state_path");
        assert_eq!(
            fx.one(&text),
            format!(
                "alerting.state_path: expected an absolute canonical path with no \".\", \"..\" or empty segment and no last \"/\", found \"{bad}\" (line {line})"
            )
        );
    }
    // The parent directory does not exist.
    let missing = fx.path("missing/state.sqlite3");
    let text = with_state_path(&base, &missing);
    let line = line_of(&text, "state_path");
    let e = fx.one(&text);
    assert!(
        e.starts_with(&format!(
            "alerting.state_path: expected a file path whose parent directory exists, found \"{}\" (cannot read the directory",
            fx.back(&missing)
        )) && e.ends_with(&format!("(line {line})")),
        "{e}"
    );
    // The path is a directory.
    let directory = fx.dir.path().display().to_string();
    let e = fx.one(&with_state_path(&base, &directory));
    assert!(e.contains("(the path is a directory)"), "{e}");
    // The check reads the disk in the mode of `serve` only: the modes of the store commands run where the directory can
    // be absent.
    let text = with_state_path(&base, &missing);
    for mode in [ReadMode::StoreCommands, ReadMode::ImportWrite, ReadMode::Nothing, ReadMode::Files] {
        assert!(load_mode(&fx, &text, mode).is_ok(), "{mode:?}");
    }
}

#[test]
fn state_path_is_not_permitted_with_the_module_off() {
    let fx = Fx::new();
    let text = replace_once(
        &fx.local(),
        "alerting {\n  enabled = false\n}",
        &format!("alerting {{\n  enabled = false\n  state_path = \"{}\"\n}}", fx.path("state.sqlite3")),
    );
    let e = fx.one(&text);
    assert!(
        e.starts_with("alerting.state_path: not permitted when `alerting.enabled` is false; the key is only for `alerting.enabled` = true (line "),
        "{e}"
    );
}

#[test]
fn state_path_takes_only_a_value_in_the_file() {
    let fx = Fx::new();
    let text = with_state_path(&writable_volume(&fx), &fx.path("state.sqlite3"));
    for form in ["state_path_env", "state_path_file"] {
        let renamed = rename(&text, "alerting.state_path", form);
        let line = line_of(&renamed, form);
        assert_eq!(
            fx.one(&renamed),
            format!(
                "alerting.state_path: `state_path` accepts only a value in the file, not `_env` or `_file` (line {line})"
            )
        );
    }
}
