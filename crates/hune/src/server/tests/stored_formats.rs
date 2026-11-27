// SPDX-License-Identifier: MIT OR Apache-2.0
//! The server reads every released document format (4.42, 6.14, 6.17, 6.18).
//!
//! A volume that holds a document of format 1 or 2 is served: the answers show the document upgraded in memory, and
//! the etag is the etag of the stored bytes. Nothing is written until a save, which writes the current format.
//! The 0.3.4 binary lists such a file as not valid and answers `422 stored_document_invalid`.

use super::api::{JSON, NODES, doc_text, etag_of, key, put_body};
use super::harness::*;
use hune_core::document::folder_file_bytes;
use hune_core::etag::Etag;
use serde_json::Value;
use std::path::Path;

const FORMAT_1: &str = include_str!("../../../../../tests/fixtures/dashboards/format1/nodes.json");
const FORMAT_2: &str = include_str!("../../../../../tests/fixtures/dashboards/format2/nodes.json");

fn with_uid(text: &str, uid: &str) -> String {
    text.replace("\"uid\": \"nodes\"", &format!("\"uid\": \"{uid}\""))
}

/// The folders, a document of format 2 (`nodes`) and a document of format 1 (`legacy`).
fn fill_old(root: &Path) {
    for (folder, title) in [("transit", "Transit desk"), ("ops", "Operations")] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::write(root.join(folder).join("_folder.json"), folder_file_bytes(title)).unwrap();
    }
    std::fs::write(root.join("transit/nodes.json"), FORMAT_2).unwrap();
    std::fs::write(root.join("ops/legacy.json"), with_uid(FORMAT_1, "legacy")).unwrap();
}

async fn start() -> Harness {
    Harness::start_with(test_timing(), fill_old, |_| {}).await
}

fn stored(text: &str) -> String {
    Etag::of(text.as_bytes()).to_hex()
}

fn read_file(h: &Harness, path: &str) -> String {
    std::fs::read_to_string(h.dir.path().join(path)).unwrap()
}

/// GET of a dashboard of an older format gives 200, the document upgraded in memory and the stored etag. Before the
/// change, the answer is `422 stored_document_invalid`, and the list shows the state `invalid`.
#[tokio::test]
async fn an_old_format_dashboard_is_served_with_its_stored_etag() {
    let h = start().await;
    for (uid, raw, upgraded_title) in
        [("nodes", FORMAT_2.to_owned(), "Nodes"), ("legacy", with_uid(FORMAT_1, "legacy"), "Nodes")]
    {
        let r = get(h.addr, &format!("/api/dashboards/{uid}")).await;
        assert_eq!(r.status, 200, "{uid}: {}", r.text());
        assert_eq!(etag_of(&r), stored(&raw), "{uid}: the ETag is the etag of the stored bytes");
        let body = r.json();
        assert_eq!(body["etag"], stored(&raw).as_str(), "{uid}");
        // The document is the document of format 3: the members of the new formats are there.
        let want: Value = serde_json::from_str(&with_uid(NODES, uid)).unwrap();
        assert_eq!(body["document"]["format_version"], 3, "{uid}");
        assert_eq!(body["document"]["title"], upgraded_title, "{uid}");
        assert_eq!(body["document"]["links"], want["links"], "{uid}");
        assert_eq!(body["document"]["sections"], want["sections"], "{uid}");
        // `If-None-Match` with the stored etag gives 304.
        let hdr = format!("\"{}\"", stored(&raw));
        let r = call(h.addr, "GET", &format!("/api/dashboards/{uid}"), &[("If-None-Match", &hdr)], b"").await;
        assert_eq!(r.status, 304, "{uid}");
        // The download gives the stored bytes with the stored etag: the bytes and the etag match.
        let r = get(h.addr, &format!("/api/dashboards/{uid}?download=true")).await;
        assert_eq!(r.status, 200, "{uid}");
        assert_eq!(etag_of(&r), stored(&raw), "{uid}");
        assert_eq!(r.text(), raw, "{uid}: the download gives the stored bytes");
        assert_eq!(etag_of(&r), stored(&r.text()), "{uid}: the etag is the etag of the downloaded bytes");
    }
    // The list has both dashboards as valid, with their stored etags.
    let list = get(h.addr, "/api/dashboards").await.json();
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{list}");
    for item in items {
        assert_eq!(item["state"], "valid", "{item}");
    }
    // A read writes nothing: the files and the history stay as they were.
    assert_eq!(read_file(&h, "transit/nodes.json"), FORMAT_2);
    assert_eq!(read_file(&h, "ops/legacy.json"), with_uid(FORMAT_1, "legacy"));
    for uid in ["nodes", "legacy"] {
        assert!(!h.dir.path().join(".history").join(uid).exists(), "a read wrote a version of {uid}");
    }
}

/// A save with `If-Match` equal to the stored etag writes format 3. The etag of the upgraded document is not the
/// current etag: `If-Match` with it gives `409 conflict` that names the stored etag.
#[tokio::test]
async fn a_save_with_the_stored_etag_writes_the_current_format() {
    let h = start().await;
    let old = stored(FORMAT_2);
    let upgraded = Etag::of(NODES.as_bytes()).to_hex();
    let doc = doc_text("nodes", "Edited");
    let wrong = format!("\"{upgraded}\"");
    let r = call(
        h.addr,
        "PUT",
        "/api/dashboards/nodes",
        &[JSON, ("If-Match", &wrong), ("Idempotency-Key", &key())],
        &put_body(&doc, "m"),
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (409, "conflict"), "{}", r.text());
    assert_eq!(r.json()["error"]["current_etag"], old.as_str());
    assert_eq!(read_file(&h, "transit/nodes.json"), FORMAT_2, "a refused save wrote nothing");
    let ifm = format!("\"{old}\"");
    let r = call(
        h.addr,
        "PUT",
        "/api/dashboards/nodes",
        &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &key())],
        &put_body(&doc, "m"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(etag_of(&r), Etag::of(doc.as_bytes()).to_hex());
    // The file holds the current format, and the history holds two versions: the stored bytes and the save.
    let file = read_file(&h, "transit/nodes.json");
    assert!(file.starts_with("{\n  \"format_version\": 3,"), "{file}");
    let history = get(h.addr, "/api/dashboards/nodes/history").await.json();
    assert_eq!(history["items"].as_array().unwrap().len(), 2, "{history}");
    let get_new = get(h.addr, "/api/dashboards/nodes").await;
    assert_eq!(etag_of(&get_new), Etag::of(doc.as_bytes()).to_hex());
}

/// A version of format 2 in the history is readable (200 with the upgraded document, the stored etag, and the stored
/// bytes for `download=true`) and restorable (the restore writes the current format). Before the change: 422 and
/// `not_restorable`.
#[tokio::test]
async fn a_history_version_of_format_2_is_readable_and_restorable() {
    let h = start().await;
    let old = stored(FORMAT_2);
    let ifm = format!("\"{old}\"");
    let r = call(
        h.addr,
        "PUT",
        "/api/dashboards/nodes",
        &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &key())],
        &put_body(&doc_text("nodes", "Edited"), "m"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let current = format!("\"{}\"", etag_of(&r));
    // Version 1 is the outside change that the save recorded: the stored bytes of format 2.
    let v = get(h.addr, "/api/dashboards/nodes/history/1").await;
    assert_eq!(v.status, 200, "{}", v.text());
    assert_eq!(etag_of(&v), old);
    let body = v.json();
    assert_eq!(body["etag"], old.as_str());
    assert_eq!(body["document"]["format_version"], 3);
    assert_eq!(body["document"]["title"], "Nodes");
    let d = get(h.addr, "/api/dashboards/nodes/history/1?download=true").await;
    assert_eq!(d.status, 200);
    assert_eq!(d.text(), FORMAT_2, "the download gives the stored bytes");
    assert_eq!(etag_of(&d), old);
    // A restore writes the current format.
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/nodes/restore",
        &[JSON, ("If-Match", &current), ("Idempotency-Key", &key())],
        b"{\"version\":1}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(etag_of(&r), Etag::of(NODES.as_bytes()).to_hex());
    assert_eq!(read_file(&h, "transit/nodes.json"), NODES);
    assert_eq!(read_file(&h, ".history/nodes/1.json"), FORMAT_2, "the version keeps its bytes");
}

/// The routes that take the etag of the page accept the stored etag of a document of an older format, and refuse the
/// etag of the upgraded bytes with `409 dashboard_changed` that names the stored etag.
#[tokio::test]
async fn a_query_route_checks_the_stored_etag() {
    let h = start().await;
    let old = stored(FORMAT_2);
    let upgraded = Etag::of(NODES.as_bytes()).to_hex();
    let post = |etag: String| {
        let body =
            format!("{{\"etag\":\"{etag}\",\"from_ms\":0,\"to_ms\":1,\"max_data_points\":10,\"variables\":{{}}}}");
        let addr = h.addr;
        async move { call(addr, "POST", "/api/dashboards/nodes/panels/999/query", &[JSON], body.as_bytes()).await }
    };
    // The stored etag passes the check of the document: the panel 999 does not exist.
    let r = post(old.clone()).await;
    assert_eq!((r.status, r.code().as_str()), (404, "not_found"), "{}", r.text());
    let r = post(upgraded).await;
    assert_eq!((r.status, r.code().as_str()), (409, "dashboard_changed"), "{}", r.text());
    assert_eq!(r.json()["error"]["current_etag"], old.as_str());
}

/// A move of a dashboard of an older format changes the folder and writes no byte of the document. The answer keeps
/// the stored etag, and the document is still served.
#[tokio::test]
async fn a_move_keeps_the_stored_bytes_and_the_stored_etag() {
    let h = start().await;
    let old = stored(FORMAT_2);
    let ifm = format!("\"{old}\"");
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/nodes/move",
        &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &key())],
        b"{\"folder\":\"ops\"}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(etag_of(&r), old);
    assert_eq!(read_file(&h, "ops/nodes.json"), FORMAT_2);
    let r = get(h.addr, "/api/dashboards/nodes").await;
    assert_eq!((r.status, etag_of(&r)), (200, old.clone()));
    let history = get(h.addr, "/api/dashboards/nodes/history").await.json();
    let items = history["items"].as_array().unwrap();
    assert_eq!(items[0]["kind"], "move", "{history}");
    assert_eq!(items[0]["etag"], old.as_str());
    let v = get(h.addr, &format!("/api/dashboards/nodes/history/{}", items[0]["version"])).await;
    assert_eq!(v.status, 200, "{}", v.text());
}

/// A history version of a format that no release wrote stays not readable: `422 stored_document_invalid` for the
/// version (6.17), `422 not_restorable` for the restore (6.18). The download gives its bytes. The version of format
/// 2 next to it is readable.
#[tokio::test]
async fn a_version_of_a_format_that_no_release_wrote_is_still_refused() {
    let future = with_uid(NODES, "nodes").replacen("\"format_version\": 3", "\"format_version\": 4", 1);
    let h = Harness::start_with(
        test_timing(),
        |root| {
            fill_old(root);
            let hist = root.join(".history/nodes");
            std::fs::create_dir_all(&hist).unwrap();
            std::fs::write(hist.join("1.json"), &future).unwrap();
            let etag = Etag::of(future.as_bytes()).to_hex();
            std::fs::write(
                hist.join("1.meta.json"),
                format!(
                    "{{\n  \"format_version\": 1,\n  \"uid\": \"nodes\",\n  \"version\": 1,\n  \"kind\": \"save\",\n  \"folder\": \"transit\",\n  \"etag\": \"{etag}\",\n  \"saved_at\": \"2026-11-02T09:00:00.000Z\",\n  \"saved_by\": \"user:bob\",\n  \"message\": \"future\",\n  \"save_id\": null\n}}\n"
                ),
            )
            .unwrap();
        },
        |_| {},
    )
    .await;
    let r = get(h.addr, "/api/dashboards/nodes/history/1").await;
    assert_eq!((r.status, r.code().as_str()), (422, "stored_document_invalid"), "{}", r.text());
    assert!(r.text().contains("not loadable: format 4"), "{}", r.text());
    let d = get(h.addr, "/api/dashboards/nodes/history/1?download=true").await;
    assert_eq!((d.status, d.text()), (200, future));
    let ifm = format!("\"{}\"", stored(FORMAT_2));
    let r = call(
        h.addr,
        "POST",
        "/api/dashboards/nodes/restore",
        &[JSON, ("If-Match", &ifm), ("Idempotency-Key", &key())],
        b"{\"version\":1}",
    )
    .await;
    assert_eq!((r.status, r.code().as_str()), (422, "not_restorable"), "{}", r.text());
    assert_eq!(get(h.addr, "/api/dashboards/nodes").await.status, 200);
}
