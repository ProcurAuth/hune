// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests of the store of the block `storage` (13.10): one store, `storage.volume` or `storage.postgres` (C2), the key
//! `storage.read_only` with no default, the keys that a read-only store refuses, the key `storage.postgres.seed_path`
//! and the keys of the old model that stop the start by name.

use super::*;

const VOLUME_BLOCK: &str = "  volume {\n    path            = \"/var/lib/hune/dashboards\"\n    rescan_interval = \"5s\"\n    history_keep    = 100\n  }\n";
const HISTORY_KEEP: &str = "    history_keep    = 100\n";
const PG_HISTORY: &str = "    history_keep        = 100\n";
const SERVER_ANCHOR: &str = "  ops_listen              = \"0.0.0.0:9090\"\n";

/// The text of the file before the first line `needle`, and the line number of that line, from 1.
fn line_after(text: &str, needle: &str) -> usize {
    line_of(text, needle)
}

#[test]
fn the_local_file_has_a_volume_store_and_the_distributed_file_a_postgres_store() {
    let fx = Fx::new();
    let local = fx.load(&fx.local()).unwrap().config.storage;
    assert!(!local.read_only);
    assert!(local.volume().is_some() && local.postgres().is_none());
    let dist = fx.load(&fx.distributed()).unwrap().config.storage;
    assert!(!dist.read_only);
    assert!(dist.volume().is_none() && dist.postgres().is_some());
}

#[test]
fn c2_the_file_has_exactly_one_store() {
    let fx = Fx::new();
    let expected = |found: &str| {
        format!(
            "storage.volume, storage.postgres: expected exactly one of the blocks `storage.volume` and `storage.postgres`, found {found}"
        )
    };
    let none = replace_once(&fx.local(), VOLUME_BLOCK, "");
    assert_eq!(fx.one(&none), expected("none"));
    // A volume and a PostgreSQL store.
    let both = replace_once(
        &fx.distributed(),
        "storage {\n  read_only = false\n\n",
        &format!("storage {{\n  read_only = false\n\n{VOLUME_BLOCK}\n"),
    );
    assert_eq!(fx.one(&both), expected("both"));
}

#[test]
fn a_second_volume_block_stops_the_start() {
    let fx = Fx::new();
    let text = replace_once(&fx.local(), VOLUME_BLOCK, &format!("{VOLUME_BLOCK}\n{VOLUME_BLOCK}"));
    let second = text.lines().collect::<Vec<_>>().iter().rposition(|l| *l == "  volume {").unwrap() + 1;
    let first = line_of(&text, "  volume {");
    assert_eq!(
        fx.one(&text),
        format!("storage.volume: duplicate block; the first one is at line {first} (line {second})")
    );
}

#[test]
fn storage_read_only_is_mandatory_and_has_no_default() {
    let fx = Fx::new();
    for text in [fx.local(), fx.distributed(), fx.read_only()] {
        let missing = remove(&text, "storage.read_only");
        let line = line_of(&missing, "storage {");
        let e = fx.one(&missing);
        assert_eq!(e, format!("storage.read_only: missing attribute; expected a boolean (line {line})"), "{e}");
    }
}

#[test]
fn storage_read_only_takes_only_a_plain_boolean() {
    let fx = Fx::new();
    for bad in ["\"true\"", "1", "\"false\""] {
        let text = set(&fx.local(), "storage.read_only", bad);
        let line = line_of(&text, "read_only");
        assert_eq!(fx.one(&text), format!("storage.read_only: expected a boolean, found {bad} (line {line})"));
    }
    // `_env` and `_file` are not for the key: it takes only a value in the file.
    let text = rename(&fx.local(), "storage.read_only", "read_only_env");
    let line = line_of(&text, "read_only_env");
    assert_eq!(
        fx.one(&text),
        format!("storage.read_only: `read_only` accepts only a value in the file, not `_env` or `_file` (line {line})")
    );
}

#[test]
fn a_read_only_store_refuses_history_history_keep_and_query_inspect() {
    let fx = Fx::new();
    // `server.history`
    let with_history = stores_read_only_main(&fx.local());
    assert!(fx.errors(&with_history).is_empty(), "no history key is the valid form");
    let text =
        replace_once(&with_history, SERVER_ANCHOR, &format!("{SERVER_ANCHOR}  history                 = false\n"));
    let line = line_of(&text, "  history ");
    assert_eq!(
        fx.one(&text),
        format!(
            "server.history: not permitted when `storage.read_only` is true; the key is only for `storage.read_only` = false (line {line})"
        )
    );
    // `storage.volume.history_keep`
    let text = replace_once(
        &with_history,
        "    rescan_interval = \"5s\"\n",
        "    rescan_interval = \"5s\"\n    history_keep    = 100\n",
    );
    let line = line_of(&text, "history_keep");
    assert_eq!(
        fx.one(&text),
        format!(
            "storage.volume.history_keep: not permitted when `storage.read_only` is true; the key is only for `storage.read_only` = false (line {line})"
        )
    );
    // `server.query_inspect`
    let text =
        replace_once(&with_history, SERVER_ANCHOR, &format!("{SERVER_ANCHOR}  query_inspect           = false\n"));
    let line = line_of(&text, "  query_inspect ");
    assert_eq!(
        fx.one(&text),
        format!(
            "server.query_inspect: not permitted when `storage.read_only` is true; the key is only for `storage.read_only` = false (line {line})"
        )
    );
    // `storage.postgres.history_keep`
    let dist = stores_read_only_postgres(&fx.distributed());
    assert!(fx.errors(&dist).is_empty());
    let text = replace_once(
        &dist,
        "    poll_interval       = \"5s\"\n",
        "    poll_interval       = \"5s\"\n    history_keep        = 100\n",
    );
    let line = line_of(&text, "history_keep");
    assert_eq!(
        fx.one(&text),
        format!(
            "storage.postgres.history_keep: not permitted when `storage.read_only` is true; the key is only for `storage.read_only` = false (line {line})"
        )
    );
}

#[test]
fn a_writable_store_needs_server_history_and_history_keep_follows_it() {
    let fx = Fx::new();
    let no_history = remove(&fx.local(), "server.history");
    let e = fx.one(&no_history);
    assert!(e.starts_with("server.history: missing attribute"), "{e}");
    // `history = false` and a `history_keep`: the key has no meaning.
    let off = set(&fx.local(), "server.history", "false");
    let e = fx.one(&off);
    assert!(e.starts_with("storage.volume.history_keep: not permitted when `server.history` is false"), "{e}");
    let loaded = fx.load(&replace_once(&off, HISTORY_KEEP, "")).unwrap();
    assert!(!loaded.config.server.history);
    assert_eq!(loaded.config.storage.history_keep(), None);
    // `history = true` and no `history_keep`: the key is necessary.
    let e = fx.one(&replace_once(&fx.local(), HISTORY_KEEP, ""));
    assert!(e.starts_with("storage.volume.history_keep: missing attribute"), "{e}");
    let e = fx.one(&replace_once(&fx.distributed(), PG_HISTORY, ""));
    assert!(e.starts_with("storage.postgres.history_keep: missing attribute"), "{e}");
}

#[test]
fn a_read_only_store_loads_and_keeps_no_history() {
    let fx = Fx::new();
    let loaded = fx.load(&stores_read_only_main(&fx.local())).unwrap();
    assert!(loaded.config.storage.read_only);
    assert!(!loaded.config.server.history);
    assert!(!loaded.config.server.query_inspect);
    assert_eq!(loaded.config.storage.history_keep(), None);
    let loaded = fx.load(&stores_read_only_postgres(&fx.distributed())).unwrap();
    assert!(loaded.config.storage.read_only && loaded.config.storage.postgres().is_some());
    // The print shows no value of a key that a read-only store refuses.
    let out = render_print_config(&loaded);
    assert!(out.contains("storage.read_only = true  # file\n"), "{out}");
    assert!(!out.contains("server.history"), "{out}");
    assert!(!out.contains("history_keep"), "{out}");
}

#[test]
fn the_keys_of_the_old_model_stop_the_start_and_the_error_names_the_key() {
    let fx = Fx::new();
    let local = fx.local();
    // A label on the block `volume`.
    let text = replace_once(&local, "  volume {\n", "  volume \"main\" {\n");
    let line = line_of(&text, "volume \"main\"");
    let e = fx.one(&text);
    assert!(e.starts_with("storage.volume \"main\": "), "{e}");
    assert!(e.ends_with(&format!("(line {line})")), "{e}");
    // `primary` and `title` of the volume.
    for key in ["primary         = true", "title           = \"Main\""] {
        let name = key.split_whitespace().next().unwrap();
        let text = replace_once(
            &local,
            "    rescan_interval = \"5s\"\n",
            &format!("    rescan_interval = \"5s\"\n    {key}\n"),
        );
        let line = line_of(&text, key);
        assert_eq!(fx.one(&text), format!("storage.volume.{name}: unknown attribute (line {line})"));
    }
    // `primary` and `title` of the PostgreSQL store.
    let dist = fx.distributed();
    for key in ["primary             = true", "title               = \"Archive\""] {
        let name = key.split_whitespace().next().unwrap();
        let text = replace_once(
            &dist,
            "    port                = 5432\n    database            = \"hune\"\n",
            &format!("    port                = 5432\n    {key}\n    database            = \"hune\"\n"),
        );
        let line = line_of(&text, key);
        assert_eq!(fx.one(&text), format!("storage.postgres.{name}: unknown attribute (line {line})"));
    }
    // The old key `storage.backend`, and `read_only` in the block `volume`.
    let text = replace_once(&local, "storage {\n", "storage {\n  backend = \"volume\"\n");
    assert!(fx.one(&text).starts_with("storage.backend: unknown attribute (line "), "{}", fx.one(&text));
    let text = replace_once(
        &local,
        "    rescan_interval = \"5s\"\n",
        "    rescan_interval = \"5s\"\n    read_only       = false\n",
    );
    assert!(fx.one(&text).starts_with("storage.volume.read_only: unknown attribute (line "));
    // The key `server.editing` of an older model.
    let text = replace_once(&local, SERVER_ANCHOR, &format!("{SERVER_ANCHOR}  editing                 = true\n"));
    assert!(fx.one(&text).starts_with("server.editing: unknown attribute (line "));
}

#[test]
fn storage_postgres_seed_path_is_optional_typed_and_only_for_the_postgres_store() {
    let fx = Fx::new();
    let dist = fx.distributed();
    let loaded = fx.load(&dist).unwrap();
    assert!(loaded.config.storage.postgres().unwrap().seed_path.is_none());
    let out = render_print_config(&loaded);
    assert!(!out.contains("seed_path"), "{out}");
    // A value in the file.
    let text = replace_once(&dist, PG_HISTORY, &format!("{PG_HISTORY}    seed_path           = \"/srv/hune/seed\"\n"));
    let loaded = fx.load(&text).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        loaded.config.storage.postgres().unwrap().seed_path.as_deref(),
        Some(std::path::Path::new("/srv/hune/seed"))
    );
    let out = render_print_config(&loaded);
    assert!(out.contains("storage.postgres.seed_path = \"/srv/hune/seed\"  # file\n"), "{out}");
    // A path that is not canonical.
    for bad in ["/srv/hune/seed/", "/srv/../seed", "/srv//seed", "/srv/./seed"] {
        let text = replace_once(&dist, PG_HISTORY, &format!("{PG_HISTORY}    seed_path           = \"{bad}\"\n"));
        let line = line_of(&text, "seed_path");
        assert_eq!(
            fx.one(&text),
            format!(
                "storage.postgres.seed_path: expected an absolute canonical path with no \".\", \"..\" or empty segment and no last \"/\", found \"{bad}\" (line {line})"
            )
        );
    }
    let text = replace_once(&dist, PG_HISTORY, &format!("{PG_HISTORY}    seed_path           = \"seed\"\n"));
    let line = line_of(&text, "seed_path");
    assert_eq!(
        fx.one(&text),
        format!(
            "storage.postgres.seed_path: expected an absolute path of 1 to 4096 bytes, found \"seed\" (line {line})"
        )
    );
    // The key is for the PostgreSQL store only: a volume has no such key.
    let text = replace_once(
        &fx.local(),
        "    rescan_interval = \"5s\"\n",
        "    rescan_interval = \"5s\"\n    seed_path       = \"/srv/hune/seed\"\n",
    );
    assert!(fx.one(&text).starts_with("storage.volume.seed_path: unknown attribute (line "), "{}", fx.one(&text));
    // A read-only store never writes, so it has no seed.
    let read_only = stores_read_only_postgres(&dist);
    let text = replace_once(
        &read_only,
        "    poll_interval       = \"5s\"\n",
        "    poll_interval       = \"5s\"\n    seed_path           = \"/srv/hune/seed\"\n",
    );
    let line = line_of(&text, "seed_path");
    assert_eq!(
        fx.one(&text),
        format!(
            "storage.postgres.seed_path: not permitted when `storage.read_only` is true; the key is only for `storage.read_only` = false (line {line})"
        )
    );
}

#[test]
fn the_keys_of_the_volume_keep_their_ranges() {
    let fx = Fx::new();
    let text = replace_once(&fx.local(), "    rescan_interval = \"5s\"\n", "    rescan_interval = \"1s\"\n");
    assert!(fx.errors(&text).is_empty());
    let text = replace_once(&fx.local(), "    rescan_interval = \"5s\"\n", "    rescan_interval = \"10ms\"\n");
    let e = fx.one(&text);
    assert!(e.starts_with("storage.volume.rescan_interval: expected a duration from "), "{e}");
    let text = replace_once(
        &fx.local(),
        "    path            = \"/var/lib/hune/dashboards\"\n",
        "    path            = \"dashboards\"\n",
    );
    let line = line_after(&text, "path ");
    assert_eq!(
        fx.one(&text),
        format!(
            "storage.volume.path: expected an absolute path of 1 to 4096 bytes, found \"dashboards\" (line {line})"
        )
    );
}
