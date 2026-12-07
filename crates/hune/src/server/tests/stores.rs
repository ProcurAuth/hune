// SPDX-License-Identifier: MIT OR Apache-2.0
//! The one store and `storage.read_only` (5.42 to 5.44, 6.10, 6.8, 11.35): the fields of the page, the refusal of a
//! write, the start rules and the warning of a file that is not valid after the start. An instance has one store, a
//! volume here. It has no store id, no title and no list of stores.

use super::api::{JSON, doc_text, fill, post_body, put_body};
use super::authzen_pdp::*;
use super::harness::*;
use super::same_refusal::PAIRS;
use crate::server::lifecycle;
use crate::server::startup;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub(super) const LAB_UID: &str = "lab-one";
pub(super) const LAB_FOLDER: &str = "labops";

/// The content of a read-only store: the folder `labops` and the dashboard `lab-one`.
pub(super) fn lab_fill(root: &Path) {
    std::fs::create_dir_all(root.join(LAB_FOLDER)).unwrap();
    std::fs::write(
        root.join(LAB_FOLDER).join("_folder.json"),
        hune_core::document::folder_file_bytes("Lab operations"),
    )
    .unwrap();
    std::fs::write(root.join(LAB_FOLDER).join(format!("{LAB_UID}.json")), doc_text(LAB_UID, "Lab one")).unwrap();
}

/// A server with `storage.read_only = true` on the volume of `lab_fill`.
pub(super) async fn start_ro() -> Harness {
    Harness::start_with(test_timing(), lab_fill, make_read_only).await
}

fn root_of(h: &Harness) -> std::path::PathBuf {
    std::fs::canonicalize(h.dir.path()).unwrap()
}

async fn get_json(h: &Harness, path: &str) -> Value {
    let r = super::harness::get(h.addr, path).await;
    assert_eq!(r.status, 200, "{path}: {}", r.text());
    r.json()
}

fn item<'a>(list: &'a Value, uid: &str) -> &'a Value {
    list["items"].as_array().unwrap().iter().find(|i| i["uid"] == uid).unwrap_or_else(|| panic!("{uid}"))
}

#[tokio::test]
async fn the_session_names_the_backend_and_the_read_only_flag_and_has_no_list_of_stores() {
    let h = Harness::start_with(test_timing(), fill, |_| {}).await;
    let j = get_json(&h, "/api/session").await;
    assert_eq!(
        (j["editing"].as_bool(), j["read_only"].as_bool(), j["backend"].as_str()),
        (Some(true), Some(false), Some("volume"))
    );
    assert!(j.get("stores").is_none() && j.get("store").is_none(), "{j}");
    let h = start_ro().await;
    let j = get_json(&h, "/api/session").await;
    assert_eq!(
        (j["editing"].as_bool(), j["read_only"].as_bool(), j["backend"].as_str()),
        (Some(false), Some(true), Some("volume"))
    );
    assert!(j.get("stores").is_none() && j.get("store").is_none(), "{j}");
}

#[tokio::test]
async fn a_writable_store_gives_the_right_to_write_and_the_answers_have_no_store_member() {
    let h = Harness::start_with(test_timing(), fill, |_| {}).await;
    let list = get_json(&h, "/api/dashboards").await;
    let nodes = item(&list, "nodes");
    assert_eq!((nodes["read_only"].as_bool(), nodes["access"]["write"].as_bool()), (Some(false), Some(true)));
    assert_eq!(nodes["access"], json!({"write": true, "history": true, "export": true}));
    assert!(nodes.get("store").is_none(), "{nodes}");
    let folders = get_json(&h, "/api/folders").await;
    assert_eq!(folders["access"]["create"], true);
    assert_eq!(folders["root"], json!({"access": {"write": true}, "read_only": false}));
    let f = |id: &str| folders["items"].as_array().unwrap().iter().find(|i| i["id"] == id).cloned().unwrap();
    assert_eq!(
        f("transit"),
        json!({"id": "transit", "title": "Transit desk", "access": {"write": true}, "read_only": false})
    );
    let one = get_json(&h, "/api/dashboards/nodes").await;
    assert_eq!((one["read_only"].as_bool(), one["access"]["write"].as_bool()), (Some(false), Some(true)));
    assert!(one.get("store").is_none(), "{one}");
}

#[tokio::test]
async fn a_read_only_store_shows_read_only_and_no_right_to_write_and_the_download_works() {
    let h = start_ro().await;
    let list = get_json(&h, "/api/dashboards").await;
    let lab = item(&list, LAB_UID);
    assert_eq!((lab["read_only"].as_bool(), lab["access"]["write"].as_bool()), (Some(true), Some(false)));
    assert_eq!(lab["folder"], LAB_FOLDER);
    assert!(lab.get("stale").is_none() && lab.get("store").is_none(), "{lab}");
    // No history in a read-only store, and the export is the same.
    assert_eq!(lab["access"], json!({"write": false, "history": false, "export": true}));
    let folders = get_json(&h, "/api/folders").await;
    assert_eq!(folders["access"]["create"], false);
    assert_eq!(folders["root"], json!({"access": {"write": false}, "read_only": true}));
    let f = folders["items"].as_array().unwrap().iter().find(|i| i["id"] == LAB_FOLDER).cloned().unwrap();
    assert_eq!(f, json!({"id": LAB_FOLDER, "title": "Lab operations", "access": {"write": false}, "read_only": true}));
    let one = get_json(&h, &format!("/api/dashboards/{LAB_UID}")).await;
    assert_eq!((one["read_only"].as_bool(), one["access"]["write"].as_bool()), (Some(true), Some(false)));
    assert!(one.get("store").is_none(), "{one}");
    assert_eq!(one["document"]["uid"], LAB_UID);
    let dl = super::harness::get(h.addr, &format!("/api/dashboards/{LAB_UID}?download=true")).await;
    assert_eq!(dl.status, 200);
    assert_eq!(dl.body, doc_text(LAB_UID, "Lab one").as_bytes());
    // The history is off for the file: the routes answer 403 `history_disabled`, and the read works.
    for path in [format!("/api/dashboards/{LAB_UID}/history"), format!("/api/dashboards/{LAB_UID}/history/1")] {
        let r = super::harness::get(h.addr, &path).await;
        assert_eq!((r.status, r.code().as_str()), (403, "history_disabled"), "{path}");
    }
}

/// A26: each write into a read-only store (`storage.read_only = true`) gives `403 read_only_store` and changes nothing.
#[tokio::test]
async fn a26_each_write_into_a_read_only_store_gives_403_read_only_store_and_changes_nothing() {
    let h = start_ro().await;
    let root = root_of(&h);
    let before = get_json(&h, "/api/dashboards").await;
    let etag = item(&before, LAB_UID)["etag"].as_str().unwrap().to_owned();
    let ifm = format!("\"{etag}\"");
    let key = |n: u32| format!("0194b3c6-6f1e-7d2a-9b4c-00000000b{n:03}");
    let refused = |r: super::harness::Resp, what: &str| {
        assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{what}: {}", r.text());
    };
    let changed = put_body(&doc_text(LAB_UID, "Changed"), "m");
    // Save and the validation of a save.
    for path in [format!("/api/dashboards/{LAB_UID}"), format!("/api/dashboards/{LAB_UID}?validate_only=true")] {
        let k = key(1);
        let r = call(h.addr, "PUT", &path, &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &k)], &changed).await;
        refused(r, &path);
    }
    // Delete, restore and move.
    let k = key(2);
    let delete = &[("If-Match", ifm.as_str()), ("Idempotency-Key", k.as_str())];
    refused(call(h.addr, "DELETE", &format!("/api/dashboards/{LAB_UID}"), delete, b"").await, "delete");
    // The history is off in a read-only store (C17): a restore gives `history_disabled`, as the other history routes do.
    let k = key(3);
    let r = call(
        h.addr,
        "POST",
        &format!("/api/dashboards/{LAB_UID}/restore"),
        &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &k)],
        br#"{"version":1}"#,
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (403, "history_disabled"), "{}", r.text());
    let k = key(4);
    refused(
        call(
            h.addr,
            "POST",
            &format!("/api/dashboards/{LAB_UID}/move"),
            &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &k)],
            br#"{"folder":"labops"}"#,
        )
        .await,
        "move",
    );
    // Create, and the validation of a create.
    for path in ["/api/dashboards", "/api/dashboards?validate_only=true"] {
        let k = key(6);
        let body = post_body(LAB_FOLDER, &doc_text("lab-new", "New"));
        refused(call(h.addr, "POST", path, &[JSON, ("Idempotency-Key", &k)], &body).await, path);
    }
    // The routes of the folders.
    refused(call(h.addr, "POST", "/api/folders", &[JSON], br#"{"id":"research","title":"R"}"#).await, "create folder");
    refused(
        call(h.addr, "PUT", &format!("/api/folders/{LAB_FOLDER}"), &[JSON], br#"{"title":"Other"}"#).await,
        "rename folder",
    );
    refused(call(h.addr, "DELETE", &format!("/api/folders/{LAB_FOLDER}"), &[], b"").await, "delete folder");
    // The preview of a draft of a dashboard, or in a folder.
    let draft = |member: &str, value: &str| {
        let doc: Value = serde_json::from_str(&doc_text("nodes", "Nodes")).unwrap();
        let panel = doc["sections"][0]["panels"][0].clone();
        serde_json::to_vec(&json!({member: value, "from_ms": 1_794_211_200_000_i64, "to_ms": 1_794_232_800_000_i64,
            "max_data_points": 1200, "dashboard_variables": [], "variables": {}, "panel": panel}))
        .unwrap()
    };
    refused(call(h.addr, "POST", "/api/sources/prod/preview", &[JSON], &draft("uid", LAB_UID)).await, "preview uid");
    refused(
        call(h.addr, "POST", "/api/sources/prod/preview", &[JSON], &draft("folder", LAB_FOLDER)).await,
        "preview folder",
    );
    // The files and the catalog did not change, and the store made no file of its own.
    assert_eq!(get_json(&h, "/api/dashboards").await, before);
    let mut names: Vec<String> = std::fs::read_dir(root.join(LAB_FOLDER))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["_folder.json", "lab-one.json"]);
    assert!(!root.join(".history").exists(), "a read-only store writes no history");
}

// ---- The start rules (5.43) ----

async fn try_start(
    fill_root: impl FnOnce(&Path),
    edit: impl FnOnce(&mut crate::config::Config),
) -> lifecycle::StartError {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    fill_root(&root);
    let mut config = test_config(&root);
    edit(&mut config);
    let logger = crate::log::Logger::memory(crate::config::LogLevel::Debug);
    match lifecycle::start(Arc::new(config), logger, test_timing(), startup::open_store).await {
        Ok(_) => panic!("the start must stop"),
        Err(e) => e,
    }
}

#[tokio::test]
async fn the_start_stops_for_each_broken_start_rule_and_names_the_block_the_file_and_the_reason() {
    // A read-only store with no dashboard.
    let e = try_start(|_| {}, make_read_only).await;
    assert_eq!(
        (e.step, e.error.as_str()),
        ("store.open", "storage.volume is a read-only store and has no dashboard and no alert")
    );
    // A file that is not valid in a read-only store.
    let mut bad = None;
    let e = try_start(
        |root| {
            lab_fill(root);
            std::fs::write(root.join(LAB_FOLDER).join("bad.json"), b"{ not json").unwrap();
            bad = Some(root.join(LAB_FOLDER).join("bad.json"));
        },
        make_read_only,
    )
    .await;
    assert_eq!(e.step, "store.open");
    // The text names the block, the file and the reason.
    assert!(e.error.starts_with("storage.volume: the file "), "{}", e.error);
    assert!(e.error.contains("/labops/bad.json is not valid: "), "{}", e.error);
    // The same fault stops a writable volume too.
    let e = try_start(
        |root| {
            fill(root);
            std::fs::write(root.join("transit/broken.json"), b"{ not json").unwrap();
        },
        |_| {},
    )
    .await;
    assert_eq!(e.step, "store.open");
    assert!(
        e.error.starts_with("storage.volume: the file ") && e.error.contains("/transit/broken.json is not valid: "),
        "{}",
        e.error
    );
}

#[tokio::test]
async fn a_writable_store_can_be_empty_and_the_first_dashboard_can_be_created() {
    let h = Harness::start(|_| {}).await;
    assert_eq!(get_json(&h, "/api/dashboards").await["items"], json!([]));
    let r = call(h.addr, "POST", "/api/folders", &[JSON], br#"{"id":"first","title":"First"}"#).await;
    assert_eq!(r.status, 201);
    let k = "0194b3c6-6f1e-7d2a-9b4c-00000000b200";
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards",
        &[JSON, ("Idempotency-Key", k)],
        &post_body("first", &doc_text("one", "One")),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.text());
}

#[tokio::test]
async fn the_store_loaded_line_comes_once_with_the_name_of_the_backend() {
    let h = start_ro().await;
    let lines: Vec<Value> = h.logger.memory_lines().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let loaded: Vec<&Value> = lines.iter().filter(|l| l["event"] == "store.loaded").collect();
    assert_eq!(loaded.len(), 1, "{loaded:?}");
    let l = loaded[0];
    assert_eq!(
        (
            l["store"].as_str(),
            l["backend"].as_str(),
            l["folders"].as_u64(),
            l["dashboards"].as_u64(),
            l["alerts"].as_u64()
        ),
        (Some("volume"), Some("volume"), Some(1), Some(1), Some(0))
    );
}

// ---- A file that is not valid after the start (5.44) ----

async fn wait_for(h: &Harness, what: &str, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..100 {
        let list = get_json(h, "/api/dashboards").await;
        if check(&list) {
            return list;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{what}");
}

#[tokio::test]
async fn a_file_that_becomes_not_valid_keeps_its_last_valid_state_and_shows_a_warning() {
    let h = start_ro().await;
    let root = root_of(&h);
    let file = root.join(LAB_FOLDER).join(format!("{LAB_UID}.json"));
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, b"{ not json").unwrap();
    let list = wait_for(&h, "the warning", |l| item(l, LAB_UID).get("stale").is_some()).await;
    let lab = item(&list, LAB_UID);
    assert_eq!(
        (lab["state"].as_str(), lab["stale"].as_str(), lab["title"].as_str()),
        (Some("valid"), Some("file_invalid"), Some("Lab one"))
    );
    // The page reads the last valid state, with the warning, and never the path or the parser message.
    let r = super::harness::get(h.addr, &format!("/api/dashboards/{LAB_UID}")).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["stale"], "file_invalid");
    assert_eq!(r.json()["document"]["title"], "Lab one");
    assert!(!r.text().contains(&root.display().to_string()) && !r.text().contains("not json"));
    let dl = super::harness::get(h.addr, &format!("/api/dashboards/{LAB_UID}?download=true")).await;
    assert_eq!(dl.body, good, "the download is the last valid state");
    // The log line and the metric.
    let rejected = h.logger.memory_lines().into_iter().filter(|l| l.contains("\"store.rescan_rejected\"")).count();
    assert_eq!(rejected, 1, "one line for one change of the file");
    let line: Value = h
        .logger
        .memory_lines()
        .iter()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|l| l["event"] == "store.rescan_rejected")
        .unwrap();
    assert_eq!(line["store"], "volume");
    let metrics = super::harness::get(h.ops, "/metrics").await.text();
    assert!(metrics.lines().any(|l| l == "hune_store_invalid_files 1"), "{metrics}");
    // The file becomes valid again: the warning goes.
    std::fs::write(&file, &good).unwrap();
    let list = wait_for(&h, "the end of the warning", |l| item(l, LAB_UID).get("stale").is_none()).await;
    assert_eq!(item(&list, LAB_UID)["state"], "valid");
    let metrics = super::harness::get(h.ops, "/metrics").await.text();
    assert!(metrics.lines().any(|l| l == "hune_store_invalid_files 0"), "{metrics}");
}

#[tokio::test]
async fn a_new_file_that_is_not_valid_after_the_start_has_no_entry() {
    let h = start_ro().await;
    std::fs::write(root_of(&h).join(LAB_FOLDER).join("fresh-bad.json"), b"nope").unwrap();
    for _ in 0..100 {
        let metrics = super::harness::get(h.ops, "/metrics").await.text();
        if metrics.lines().any(|l| l == "hune_store_invalid_files 1") {
            let list = get_json(&h, "/api/dashboards").await;
            assert!(list["items"].as_array().unwrap().iter().all(|i| i["uid"] != "fresh-bad"));
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the metric");
}

// ---- The mode authzen (11.35) ----

fn lab_uid_questions(pdp: &Pdp, action: &str) -> usize {
    pdp.asked().iter().filter(|q| q.action == action && q.resource.contains(LAB_UID)).count()
}

/// A subject that reads and writes everything, `user:alice`. A subject `user:bob` reads and cannot write. No other subject has a right.
fn rules(q: &Q) -> Ans {
    match (q.sub.as_str(), q.action.as_str()) {
        ("user:alice", _) => Ans::yes(),
        ("user:bob", "dashboard.read") => Ans::yes(),
        _ => Ans::No(None),
    }
}

async fn start_authzen_ro(pdp: &Pdp) -> Harness {
    let url = pdp.url();
    Harness::start_with(test_timing(), lab_fill, move |c| {
        authzen(c, &url, Duration::ZERO);
        make_read_only(c);
    })
    .await
}

#[tokio::test]
async fn in_the_mode_authzen_a_write_into_a_read_only_store_gives_read_only_store_and_hune_never_asks_to_write() {
    let _pairs = PAIRS.lock().await;
    let pdp = Pdp::start(rules).await;
    let h = start_authzen_ro(&pdp).await;
    // Alice can write, bob can read, eve has no right: the refusal is the same, and it comes before any question.
    for sub in ["user:alice", "user:bob", "user:eve"] {
        pdp.clear();
        let save = put_body(&doc_text(LAB_UID, "Changed"), "m");
        let r = super::same_refusal::ask(&h, sub, "PUT", &format!("/api/dashboards/{LAB_UID}"), &save).await;
        assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{sub}: {}", r.text());
        let r = super::same_refusal::ask(&h, sub, "DELETE", &format!("/api/dashboards/{LAB_UID}"), b"").await;
        assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{sub}");
        let r =
            super::same_refusal::ask(&h, sub, "PUT", &format!("/api/folders/{LAB_FOLDER}"), br#"{"title":"T"}"#).await;
        assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{sub}");
        let r =
            super::same_refusal::ask(&h, sub, "POST", "/api/dashboards", &post_body(LAB_FOLDER, &doc_text("n", "N")))
                .await;
        assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{sub}");
        // A grant of `dashboard.write` changes nothing: Hune never asked for it.
        assert_eq!(lab_uid_questions(&pdp, "dashboard.write"), 0, "{sub}");
        assert!(
            pdp.asked().iter().all(|q| q.action != "dashboard.write" && q.action != "source.query"),
            "{sub}: {:?}",
            pdp.asked()
        );
    }
}

#[tokio::test]
async fn in_the_mode_authzen_a_read_only_store_has_no_editing_and_the_read_routes_work() {
    let _pairs = PAIRS.lock().await;
    let pdp = Pdp::start(rules).await;
    let h = start_authzen_ro(&pdp).await;
    for sub in ["user:alice", "user:bob"] {
        pdp.clear();
        let t = token(sub);
        let get = |path: String| {
            let t = t.clone();
            let addr = h.addr;
            async move { call(addr, "GET", &path, &[(HEADER, t.as_str())], b"").await }
        };
        let r = get("/api/session".to_owned()).await;
        assert_eq!(
            (r.status, r.json()["editing"].clone(), r.json()["read_only"].clone()),
            (200, json!(false), json!(true)),
            "{sub}: {}",
            r.text()
        );
        let r = get("/api/folders".to_owned()).await;
        assert_eq!(r.status, 200, "{sub}: {}", r.text());
        let folders = r.json();
        assert_eq!(folders["access"]["create"], false, "{sub}");
        assert_eq!(folders["root"]["access"]["write"], false, "{sub}");
        let lab = folders["items"].as_array().unwrap().iter().find(|i| i["id"] == LAB_FOLDER).unwrap();
        assert_eq!((lab["access"]["write"].as_bool(), lab["read_only"].as_bool()), (Some(false), Some(true)), "{sub}");
        assert!(lab.get("store").is_none(), "{lab}");
        let r = get("/api/dashboards".to_owned()).await;
        assert_eq!(r.status, 200, "{sub}: {}", r.text());
        let list = r.json();
        assert_eq!(item(&list, LAB_UID)["access"]["write"], false, "{sub}");
        let r = get(format!("/api/dashboards/{LAB_UID}")).await;
        assert_eq!(r.status, 200, "{sub}: {}", r.text());
        assert_eq!(r.json()["access"]["write"], false, "{sub}");
        // The list of the sources is for the editor: with a read-only store it is empty and asks no question.
        let r = get("/api/sources".to_owned()).await;
        assert_eq!(r.status, 200, "{sub}: {}", r.text());
        assert_eq!(r.json()["items"].as_array().map(Vec::len), Some(0), "{sub}: {}", r.text());
        for page in ["/".to_owned(), format!("/d/{LAB_UID}")] {
            assert_eq!(get(page.clone()).await.status, 200, "{sub} {page}");
        }
        // Hune never asks for the actions that it does not publish.
        let asked = pdp.asked();
        assert!(asked.iter().all(|q| q.action != "dashboard.write" && q.action != "source.query"), "{sub}: {asked:?}");
        let r = call(h.addr, "POST", "/api/folders", &[JSON, (HEADER, t.as_str())], br#"{"id":"x","title":"X"}"#).await;
        assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{sub}: {}", r.text());
    }
}

// A dashboard without a folder in a read-only store (5.9, 5.42): it shows with a null folder, it is read-only, and each
// write to it gives `read_only_store`.
#[tokio::test]
async fn a_dashboard_without_a_folder_in_a_read_only_store_is_read_only_and_every_write_is_refused() {
    let h = Harness::start_with(
        test_timing(),
        |root| {
            lab_fill(root);
            std::fs::write(root.join("lab-root.json"), doc_text("lab-root", "Lab root")).unwrap();
        },
        make_read_only,
    )
    .await;
    let root = root_of(&h);
    let list = get_json(&h, "/api/dashboards").await;
    let lab = item(&list, "lab-root");
    assert!(lab["folder"].is_null(), "{lab}");
    assert_eq!((lab["read_only"].as_bool(), lab["access"]["write"].as_bool()), (Some(true), Some(false)));
    let one = get_json(&h, "/api/dashboards/lab-root").await;
    assert!(one["folder"].is_null());
    assert_eq!(one["read_only"], true);
    // The root dashboards come first in the list.
    let order: Vec<String> =
        list["items"].as_array().unwrap().iter().map(|i| i["uid"].as_str().unwrap().to_owned()).collect();
    assert_eq!(order[0], "lab-root", "{order:?}");
    let etag = one["etag"].as_str().unwrap().to_owned();
    let ifm = format!("\"{etag}\"");
    let doc = doc_text("lab-root", "Changed");
    let r = call(
        h.addr,
        "PUT",
        "/api/dashboards/lab-root",
        &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &super::api::key())],
        &put_body(&doc, ""),
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{}", r.text());
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/lab-root/move",
        &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &super::api::key())],
        b"{\"folder\":\"labops\"}",
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{}", r.text());
    let body = format!("{{\"folder\":null,\"document\":{}}}", doc_text("fresh-root", "Fresh")).into_bytes();
    let r = call(h.addr, "POST", "/api/dashboards", &[JSON, ("Idempotency-Key", &super::api::key())], &body).await;
    assert_eq!((r.status, r.code().as_str()), (403, "read_only_store"), "{}", r.text());
    assert!(root.join("lab-root.json").is_file() && !root.join("fresh-root.json").exists());
}

// A file at the root of a volume that is no valid dashboard stops the start and names the file (5.10, rule 5); a name that
// is no uid is ignored.
#[tokio::test]
async fn a_file_at_the_root_of_a_volume_that_is_no_dashboard_stops_the_start_and_another_name_is_ignored() {
    let e = try_start(
        |root| {
            fill(root);
            std::fs::write(root.join("package.json"), b"{\"name\": \"x\"}").unwrap();
        },
        |_| {},
    )
    .await;
    assert_eq!(e.step, "store.open");
    assert!(
        e.error.starts_with("storage.volume: the file ") && e.error.contains("/package.json is not valid: "),
        "{}",
        e.error
    );
    // The same volume with names that are no uid: the start works.
    let h = Harness::start_with(
        test_timing(),
        |root| {
            fill(root);
            std::fs::write(root.join("Notes.json"), b"{}").unwrap();
            std::fs::write(root.join("README.md"), b"text").unwrap();
        },
        |_| {},
    )
    .await;
    let list = get_json(&h, "/api/dashboards").await;
    let uids: Vec<String> =
        list["items"].as_array().unwrap().iter().map(|i| i["uid"].as_str().unwrap().to_owned()).collect();
    assert_eq!(uids, vec!["nodes".to_owned()]);
}
