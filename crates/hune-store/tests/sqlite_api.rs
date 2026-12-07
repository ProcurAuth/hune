// SPDX-License-Identifier: MIT OR Apache-2.0
//! The 21 reads and writes of the routes (section 30) on the SQLite backend. The seed is a small state that a test can
//! compute by hand, and each expected value is the value that the PostgreSQL statement gives for the same rows: the
//! order of the rows, the bounds, the buckets, the median of a bucket, the ranks and the counts.

mod sqlite_support;

use hune_core::alert::state::RowStatus;
use hune_store::StoreError;
use hune_store::state::types::{
    Buckets, ChannelTarget, FirstLevel, IncidentOrder, IncidentQuery, NewSilence, SilenceCreated, SilenceQuery,
    SilenceScope,
};
use sqlite_support::{Fixture, ms, open, raw, tid};

/// The microseconds of a time in milliseconds.
fn u(t: i64) -> i64 {
    t * 1000
}

fn inc(n: u32) -> String {
    tid("8000", n)
}

fn sil(n: u32) -> String {
    tid("b000", n)
}

fn seed(fx: &Fixture) {
    let sql = format!(
        "INSERT INTO hune_alert_runs VALUES
           ('a1', '{e}', {r1}, 12, 'decided', NULL, NULL, NULL, 'decided', {r1}, NULL, 3, 2, 1, 0, 'host=a', 25.0,
            'critical', {r2}, '{i7}');
         INSERT INTO hune_alert_series VALUES
           ('a1', 'firing', 'host=a', 'firing', 'critical', {t1}, NULL, 25.0, NULL, NULL, NULL),
           ('a1', 'firing', 'host=b', 'breach', 'warning', {t11}, NULL, 3.0, NULL, NULL, NULL),
           ('a1', 'firing', 'host=c', 'clearing', 'info', {t9}, {t12}, 1.0, NULL, NULL, NULL),
           ('a2', 'firing', 'h=1', 'firing', 'info', {t1}, NULL, 7.0, NULL, NULL, NULL);
         INSERT INTO hune_alert_incidents VALUES
           ('{i1}', 'a1', 'firing', 'critical', {t1}, NULL, 'a1|firing'),
           ('{i2}', 'a1', 'error', 'warning', {t5}, {t8}, NULL),
           ('{i3}', 'a2', 'firing', 'info', {t2m}, NULL, 'a2|firing');
         INSERT INTO hune_alert_members VALUES
           ('{i1}', 'host=a', 'critical', 25.0, NULL, NULL, NULL, {t1}, NULL, NULL),
           ('{i1}', 'host=b', 'warning', 3.0, NULL, NULL, NULL, {t11}, NULL, NULL),
           ('{i1}', 'host=z', 'warning', 2.0, NULL, NULL, NULL, {t1}, {t13}, 'recovered'),
           ('{i2}', 'run', 'warning', NULL, 'timeout', 'A', 'Query A failed: timeout', {t5}, {t8}, 'recovered'),
           ('{i3}', 'h=1', 'info', 7.0, NULL, NULL, NULL, {t2m}, NULL, NULL);
         INSERT INTO hune_alert_incident_channels VALUES
           ('{i1}', 'ops', 1, {t1}, NULL, 2), ('{i1}', 'chat', 2, {t1}, NULL, 1), ('{i3}', 'ops', 1, {t2m}, NULL, 1);
         INSERT INTO hune_alert_outbox (id, incident_id, channel, seq, kind, step, level, word, status, created_at, due_at,
           attempts, first_attempt_at, last_attempt_at, final_failure, detail, body, finished_at) VALUES
           ('{o1}', '{i1}', 'ops', 0, 'opened', 1, 'critical', NULL, 'pending', {t1}, {t1b}, 0, NULL, NULL, 0, NULL, NULL, NULL),
           ('{o2}', '{i1}', 'chat', 0, 'opened', 2, 'critical', NULL, 'pending', {t1}, {t1c}, 0, NULL, NULL, 0, NULL, NULL, NULL),
           ('{o3}', '{i1}', 'ops', 1, 'raised', 1, 'critical', 'RAISED', 'sent', {t11}, {t11}, 1, {t11}, {t11}, 0, NULL, 'body',
            {t11});
         INSERT INTO hune_alert_transitions VALUES
           ('{x1}', '{i1}', {t1}, 'incident_open', NULL, NULL, NULL, NULL),
           ('{x2}', '{i1}', {t1}, 'join', 'host=a', NULL, NULL, NULL),
           ('{x3}', '{i1}', {t11}, 'message_created', NULL, 'ops', '{o3}', 'raised'),
           ('{x4}', '{i1}', {t13}, 'leave', 'host=z', NULL, NULL, 'recovered');
         INSERT INTO hune_alert_silences VALUES
           ('{s1}', 'a1', NULL, NULL, {t1}, {t9m}, 'n', 'u', {t1}, NULL, NULL),
           ('{s2}', NULL, 'f1', NULL, {t14}, {t9m}, 'n', 'u', {t14}, NULL, NULL),
           ('{s3}', 'a1', NULL, NULL, {t1}, {t9m}, 'n', 'u', {t1}, {t11}, 'u'),
           ('{s4}', 'a1', NULL, NULL, {t1}, {t14}, 'n', 'u', {t1}, NULL, NULL),
           ('{s5}', 'a9', NULL, NULL, {t1}, {t9m}, 'n', 'u', {t1}, NULL, NULL);
         INSERT INTO hune_alert_run_log VALUES
           ('a1', {t1}, 10, 'decided', NULL, NULL, 'decided'),
           ('a1', {t1p20}, 50, 'error', 'timeout', 'A', 'error'),
           ('a1', {t1p40}, 30, 'decided', NULL, NULL, 'decided'),
           ('a1', {t1p70}, 5000, 'decided', NULL, NULL, 'decided'),
           ('a1', {t1p80}, 20, 'decided', NULL, NULL, 'decided'),
           ('a2', {t2m}, 99, 'decided', NULL, NULL, 'decided');
         INSERT INTO hune_alert_values VALUES
           ('a1', {t1}, 'host=a', 10.0, NULL),
           ('a1', {t1p30}, 'host=a', 20.0, 'warning'),
           ('a1', {t1p70}, 'host=a', 30.0, 'critical'),
           ('a1', {t1}, 'host=b', 1.0, NULL),
           ('a1', {t1p90}, 'host=b', 2.0, NULL),
           ('a2', {t1p10}, 'h=1', 7.0, NULL);",
        e = "a".repeat(64),
        i7 = tid("7000", 7),
        i1 = inc(1),
        i2 = inc(2),
        i3 = inc(3),
        o1 = tid("9000", 1),
        o2 = tid("9000", 2),
        o3 = tid("9000", 3),
        x1 = tid("a000", 1),
        x2 = tid("a000", 2),
        x3 = tid("a000", 3),
        x4 = tid("a000", 4),
        s1 = sil(1),
        s2 = sil(2),
        s3 = sil(3),
        s4 = sil(4),
        s5 = sil(5),
        r1 = u(1_000_000),
        r2 = u(1_060_000),
        t1 = u(1_000_000),
        t1b = u(1_030_000),
        t1c = u(2_800_000),
        t5 = u(500_000),
        t8 = u(800_000),
        t9 = u(900_000),
        t11 = u(1_100_000),
        t12 = u(1_200_000),
        t13 = u(1_300_000),
        t14 = u(1_400_000),
        t2m = u(2_000_000),
        t9m = u(9_000_000),
        t1p10 = u(1_010_000),
        t1p20 = u(1_020_000),
        t1p30 = u(1_030_000),
        t1p40 = u(1_040_000),
        t1p70 = u(1_070_000),
        t1p80 = u(1_080_000),
        t1p90 = u(1_090_000),
    );
    raw(&fx.path).execute_batch(&sql).unwrap_or_else(|e| panic!("{e}"));
}

fn q() -> IncidentQuery {
    IncidentQuery {
        uid: None,
        uids: None,
        kind: None,
        open: None,
        order: IncidentOrder::Opened,
        range: None,
        after: None,
        skip: 0,
        limit: 10,
        now: ms(1_500_000),
    }
}

fn ids(rows: &[hune_store::state::types::IncidentRow]) -> Vec<String> {
    rows.iter().map(|r| r.id.clone()).collect()
}

#[tokio::test]
async fn the_leader_facts_and_the_status_rows() {
    let fx = open().await;
    let empty = fx.state.alert_leader().await.unwrap();
    assert_eq!((empty.locked, empty.newest_run), (true, None));
    seed(&fx);
    let facts = fx.state.alert_leader().await.unwrap();
    assert_eq!(facts.newest_run, Some(ms(2_000_000)));
    let uids = ["a1".to_owned(), "a2".to_owned(), "none".to_owned()];
    let rows = fx.state.alert_status_rows(&uids, &["f1".to_owned()], ms(1_500_000), 2).await.unwrap();
    let run = &rows.runs["a1"];
    assert_eq!(
        (run.class.as_str(), run.duration_ms, run.items, run.in_breach, run.firing),
        ("decided", 12, Some(3), 2, 1)
    );
    assert_eq!(
        (run.worst_key.as_deref(), run.worst_value, run.worst_level.as_deref()),
        (Some("host=a"), Some(25.0), Some("critical"))
    );
    assert_eq!((run.last_run_at, run.next_run_at), (ms(1_000_000), ms(1_060_000)));
    assert_eq!(rows.runs.len(), 1);
    // The first series: breach or firing, the highest level first, then the key; the clearing row is not there.
    let keys: Vec<(&str, &str)> = rows.series["a1"].iter().map(|k| (k.key.as_str(), k.level.as_str())).collect();
    assert_eq!(keys, [("host=a", "critical"), ("host=b", "warning")]);
    assert_eq!(rows.series["a2"].len(), 1);
    let small = fx.state.alert_status_rows(&uids, &[], ms(1_500_000), 1).await.unwrap();
    assert_eq!(small.series["a1"].len(), 1, "the bound of the series");
    let c = &rows.counts["a1"];
    assert_eq!((c.breach_since, c.firing, c.clearing, c.clear_since), (Some(ms(1_100_000)), 1, 1, Some(ms(1_200_000))));
    // The open incidents with their members and their `opened` rows; the closed incident is not there.
    assert_eq!(rows.incidents["a1"].len(), 1);
    let i = &rows.incidents["a1"][0];
    assert_eq!(
        (i.id.as_str(), i.kind.as_str(), i.level.as_str(), i.opened_at),
        (inc(1).as_str(), "firing", "critical", ms(1_000_000))
    );
    assert_eq!(i.members_open, 2);
    assert_eq!(i.members.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["host=a", "host=b"]);
    assert_eq!(i.run_reason, None);
    let opened: Vec<(&str, i64, &str)> =
        i.opened.iter().map(|o| (o.channel.as_str(), o.step, o.status.as_str())).collect();
    assert_eq!(opened, [("ops", 1, "pending"), ("chat", 2, "pending")]);
    assert_eq!(i.opened[0].due_at, ms(1_030_000));
    assert_eq!(rows.incidents["a2"].len(), 1);
    assert!(!rows.incidents.contains_key("none"));
    // The silences of the alerts and of the folders, not cancelled, that end after `now`: by end time, then id.
    let silences: Vec<&str> = rows.silences.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(silences, [sil(1), sil(2)]);
    assert_eq!(rows.last_closed["a1"], ms(800_000));
    assert!(!rows.last_closed.contains_key("a2"));
    assert!(rows.toggles.is_empty(), "the toggles stay empty on the SQLite backend");
    // An empty list of uids gives an empty answer.
    let none = fx.state.alert_status_rows(&[], &[], ms(1), 5).await.unwrap();
    assert!(none.runs.is_empty() && none.incidents.is_empty() && none.silences.is_empty());
}

#[tokio::test]
async fn the_members_outside_a_set_of_keys() {
    let fx = open().await;
    seed(&fx);
    assert_eq!(fx.state.alert_members_outside(&inc(1), &["host=a".to_owned()]).await.unwrap(), 1);
    assert_eq!(fx.state.alert_members_outside(&inc(1), &[]).await.unwrap(), 2, "a member that left does not count");
    assert_eq!(fx.state.alert_members_outside(&inc(1), &["host=a".to_owned(), "host=b".to_owned()]).await.unwrap(), 0);
    assert_eq!(fx.state.alert_members_outside(&inc(9), &[]).await.unwrap(), 0);
}

#[tokio::test]
async fn the_pages_of_incidents_follow_the_order_the_filters_and_the_position() {
    let fx = open().await;
    seed(&fx);
    let all = fx.state.alert_incident_rows(&q()).await.unwrap();
    assert_eq!(ids(&all), [inc(3), inc(1), inc(2)], "the newest opened first");
    assert_eq!(all[2].closed_at, Some(ms(800_000)));
    let open = IncidentQuery { open: Some(true), ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&open).await.unwrap()), [inc(3), inc(1)]);
    let closed = IncidentQuery { open: Some(false), order: IncidentOrder::Closed, ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&closed).await.unwrap()), [inc(2)]);
    let kind = IncidentQuery { kind: Some("error".to_owned()), ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&kind).await.unwrap()), [inc(2)]);
    let uid = IncidentQuery { uid: Some("a1".to_owned()), ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&uid).await.unwrap()), [inc(1), inc(2)]);
    let uids = IncidentQuery { uids: Some(vec!["a2".to_owned(), "zz".to_owned()]), ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&uids).await.unwrap()), [inc(3)]);
    let empty_folder = IncidentQuery { uids: Some(vec![]), ..q() };
    assert!(fx.state.alert_incident_rows(&empty_folder).await.unwrap().is_empty());
    // The range: the incidents whose time overlaps it. An open incident reaches `now`.
    let range = IncidentQuery { range: Some((ms(700_000), ms(900_000))), ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&range).await.unwrap()), [inc(2)]);
    let range = IncidentQuery { range: Some((ms(1_400_000), ms(1_600_000))), ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&range).await.unwrap()), [inc(1)]);
    // The position: after the last visible item, with a skip and a limit.
    let after = IncidentQuery { after: Some((ms(1_000_000), inc(1))), ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&after).await.unwrap()), [inc(2)]);
    let page = IncidentQuery { skip: 1, limit: 1, ..q() };
    assert_eq!(ids(&fx.state.alert_incident_rows(&page).await.unwrap()), [inc(1)]);
    let found = fx.state.alert_incident(&inc(1)).await.unwrap().unwrap();
    assert_eq!((found.uid.as_str(), found.kind.as_str(), found.level.as_str()), ("a1", "firing", "critical"));
    assert!(fx.state.alert_incident(&inc(9)).await.unwrap().is_none());
}

#[tokio::test]
async fn the_listed_members_and_the_detail_of_one_incident() {
    let fx = open().await;
    seed(&fx);
    let listed = fx.state.alert_listed_members(&[inc(1), inc(2), inc(3), inc(9)], 2).await.unwrap();
    let a = &listed[&inc(1)];
    assert_eq!(
        (a.total, a.keys.as_slice(), a.run_reason.as_deref()),
        (3, &["host=a".to_owned(), "host=b".to_owned()][..], None)
    );
    // The member `run` is always in the answer, with its reason, also when it left.
    let b = &listed[&inc(2)];
    assert_eq!(
        (b.total, b.keys.as_slice(), b.run_reason.as_deref()),
        (1, &["run".to_owned()][..], Some("Query A failed: timeout"))
    );
    assert_eq!(listed[&inc(3)].keys, ["h=1"]);
    assert!(!listed.contains_key(&inc(9)));
    assert!(fx.state.alert_listed_members(&[], 2).await.unwrap().is_empty());
    // The detail: the members (open first, the highest level first), the kinds of 25.15 and the messages.
    let d = fx.state.alert_incident_detail(&inc(1), 2, 5, 5).await.unwrap();
    assert_eq!(d.members_total, 3);
    assert_eq!(d.members.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["host=a", "host=b"]);
    assert_eq!(
        (d.members[0].level.as_str(), d.members[0].value, d.members[0].joined_at),
        ("critical", Some(25.0), ms(1_000_000))
    );
    let all = fx.state.alert_incident_detail(&inc(1), 10, 5, 5).await.unwrap();
    assert_eq!(all.members.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["host=a", "host=b", "host=z"]);
    assert_eq!(all.members[2].left_at, Some(ms(1_300_000)));
    assert_eq!(all.members[2].leave_reason.as_deref(), Some("recovered"));
    assert_eq!(d.transitions_total, 3, "message_created is not a transition of the detail");
    let kinds: Vec<(&str, Option<&str>)> = d.transitions.iter().map(|t| (t.kind.as_str(), t.key.as_deref())).collect();
    assert_eq!(kinds, [("incident_open", None), ("join", Some("host=a")), ("leave", Some("host=z"))]);
    let few = fx.state.alert_incident_detail(&inc(1), 2, 2, 2).await.unwrap();
    assert_eq!(few.transitions.len(), 2);
    assert_eq!(few.transitions[1].kind, "leave", "the newest transitions, in time order");
    assert_eq!(d.messages_total, 3);
    assert_eq!(d.messages.len(), 3);
    assert_eq!(few.messages.len(), 2);
    let m = &d.messages[2];
    assert_eq!(
        (m.channel.as_str(), m.seq, m.status, m.body.as_deref(), m.word.as_deref()),
        ("ops", 1, RowStatus::Sent, Some("body"), Some("RAISED"))
    );
    let run = fx.state.alert_incident_detail(&inc(2), 5, 5, 5).await.unwrap();
    assert_eq!(run.run_reason.as_deref(), Some("Query A failed: timeout"));
    let none = fx.state.alert_incident_detail(&inc(9), 5, 5, 5).await.unwrap();
    assert_eq!((none.members_total, none.transitions_total, none.messages_total), (0, 0, 0));
}

fn new_silence(n: u32, scope: SilenceScope, at: i64) -> NewSilence {
    NewSilence {
        id: tid("c000", n),
        scope,
        starts_at: ms(at),
        ends_at: ms(at + 3_600_000),
        note: "maintenance".to_owned(),
        created_by: "user-1".to_owned(),
        created_at: ms(at),
    }
}

fn alert_scope(uid: &str) -> SilenceScope {
    SilenceScope::Alert { uid: uid.to_owned(), series: None }
}

#[tokio::test]
async fn silences_are_created_with_their_bounds_cancelled_once_and_listed_by_state() {
    let fx = open().await;
    let now = 10_000_000;
    // A silence of one series of an alert.
    let scoped = new_silence(1, SilenceScope::Alert { uid: "a1".to_owned(), series: Some("host=a".to_owned()) }, now);
    let SilenceCreated::Written(row) = fx.state.alert_silence_create(&scoped, 3, 10).await.unwrap() else { panic!() };
    assert_eq!(
        (row.id.as_str(), row.uid.as_deref(), row.series.as_deref(), row.folder.as_deref()),
        (tid("c000", 1).as_str(), Some("a1"), Some("host=a"), None)
    );
    assert_eq!(
        (row.starts_at, row.ends_at, row.created_at, row.cancelled_at),
        (ms(now), ms(now + 3_600_000), ms(now), None)
    );
    // A folder silence.
    let SilenceCreated::Written(f) = fx
        .state
        .alert_silence_create(&new_silence(2, SilenceScope::Folder("f1".to_owned()), now), 3, 10)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!((f.uid, f.folder.as_deref()), (None, Some("f1")));
    // The bound of the active silences of one scope: the third fits (the first, #3 and #4), the fourth does not.
    for n in 3..=4 {
        let r = fx.state.alert_silence_create(&new_silence(n, alert_scope("a1"), now + 1), 3, 10).await.unwrap();
        assert!(matches!(r, SilenceCreated::Written(_)), "{n}");
    }
    let refused = fx.state.alert_silence_create(&new_silence(9, alert_scope("a1"), now + 1), 3, 10).await.unwrap();
    assert_eq!(refused, SilenceCreated::TooMany);
    assert_eq!(fx.state.alert_silence(&tid("c000", 9)).await.unwrap(), None, "a refused silence leaves no row");
    // Another scope has its own count.
    assert!(matches!(
        fx.state.alert_silence_create(&new_silence(5, alert_scope("a2"), now), 3, 10).await.unwrap(),
        SilenceCreated::Written(_)
    ));
    // The bound of the silences made in the last hour.
    assert_eq!(
        fx.state.alert_silence_create(&new_silence(6, alert_scope("a2"), now + 10), 10, 1).await.unwrap(),
        SilenceCreated::TooMany
    );
    assert!(matches!(
        fx.state.alert_silence_create(&new_silence(7, alert_scope("a2"), now + 3_600_001), 10, 1).await.unwrap(),
        SilenceCreated::Written(_)
    ));
    // A bad row is an error of the store, not a panic: the note is empty.
    let bad = NewSilence { note: String::new(), ..new_silence(8, alert_scope("a3"), now) };
    assert!(matches!(fx.state.alert_silence_create(&bad, 10, 10).await, Err(StoreError::Unavailable(_))));
    // The read by id.
    let one = fx.state.alert_silence(&tid("c000", 1)).await.unwrap().unwrap();
    assert_eq!(one, *row);
    assert!(fx.state.alert_silence(&tid("c000", 99)).await.unwrap().is_none());
    // The cancel ends the silence at `now`, once.
    let cancelled = fx.state.alert_silence_cancel(&tid("c000", 1), "user-2", ms(now + 60_000)).await.unwrap().unwrap();
    assert_eq!((cancelled.cancelled_at, cancelled.cancelled_by.as_deref()), (Some(ms(now + 60_000)), Some("user-2")));
    assert_eq!(fx.state.alert_silence_cancel(&tid("c000", 1), "user-3", ms(now + 70_000)).await.unwrap(), None);
    assert_eq!(fx.state.alert_silence_cancel(&tid("c000", 99), "user-3", ms(now)).await.unwrap(), None);
    // A silence that ended cannot be cancelled.
    assert_eq!(fx.state.alert_silence_cancel(&tid("c000", 2), "u", ms(now + 4_000_000)).await.unwrap(), None);
    // The pages: the state, the scope, the position.
    let at = ms(now + 120_000);
    let page = |f: &dyn Fn(&mut SilenceQuery)| {
        let mut query = SilenceQuery {
            uid: None,
            uid_folder: None,
            folder: None,
            state: None,
            now: at,
            after: None,
            skip: 0,
            limit: 20,
        };
        f(&mut query);
        query
    };
    let ids_of = |rows: Vec<hune_store::state::types::SilenceRow>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
    let every = ids_of(fx.state.alert_silence_rows(&page(&|_| {})).await.unwrap());
    assert_eq!(every.len(), 6);
    // The order: the newest end first, then the id.
    assert_eq!(every[0], tid("c000", 7));
    let ended = ids_of(fx.state.alert_silence_rows(&page(&|q| q.state = Some("ended".to_owned()))).await.unwrap());
    assert_eq!(ended, [tid("c000", 1)], "a cancelled silence is ended");
    let active = ids_of(fx.state.alert_silence_rows(&page(&|q| q.state = Some("active".to_owned()))).await.unwrap());
    assert_eq!(active.len(), 4);
    let pending = ids_of(fx.state.alert_silence_rows(&page(&|q| q.state = Some("pending".to_owned()))).await.unwrap());
    assert_eq!(pending, [tid("c000", 7)]);
    let of_a1 = ids_of(fx.state.alert_silence_rows(&page(&|q| q.uid = Some("a1".to_owned()))).await.unwrap());
    assert_eq!(of_a1.len(), 3);
    let with_folder = ids_of(
        fx.state
            .alert_silence_rows(&page(&|q| {
                q.uid = Some("a1".to_owned());
                q.uid_folder = Some("f1".to_owned());
            }))
            .await
            .unwrap(),
    );
    assert_eq!(with_folder.len(), 4, "the silences of the alert and of its folder");
    let folder = ids_of(fx.state.alert_silence_rows(&page(&|q| q.folder = Some("f1".to_owned()))).await.unwrap());
    assert_eq!(folder, [tid("c000", 2)]);
    let skipped = ids_of(
        fx.state
            .alert_silence_rows(&page(&|q| {
                q.skip = 5;
                q.limit = 5;
            }))
            .await
            .unwrap(),
    );
    assert_eq!(skipped.len(), 1);
    let first = fx.state.alert_silence_rows(&page(&|_| {})).await.unwrap();
    let last = &first[1];
    let after =
        ids_of(fx.state.alert_silence_rows(&page(&|q| q.after = Some((last.ends_at, last.id.clone())))).await.unwrap());
    assert_eq!(after, every[2..]);
}

fn buckets(max_rows: i64) -> Buckets {
    Buckets { from: ms(1_000_000), to: ms(1_200_000), width_ms: 60_000, max_rows }
}

#[tokio::test]
async fn the_ranks_the_points_and_the_merged_points_of_the_charts() {
    let fx = open().await;
    seed(&fx);
    let (ranks, examined) = fx.state.alert_value_ranks("a1", &buckets(100)).await.unwrap();
    let got: Vec<(&str, i32, f64)> = ranks.iter().map(|r| (r.key.as_str(), r.top, r.newest_value)).collect();
    assert_eq!(got, [("host=a", 3, 30.0), ("host=b", 0, 2.0)]);
    assert!(!examined.truncated && examined.read_from.is_none());
    // The bound of the rows that a read examines: the newest rows only, and the oldest examined time.
    let (_, cut) = fx.state.alert_value_ranks("a1", &buckets(3)).await.unwrap();
    assert!(cut.truncated);
    assert_eq!(cut.read_from, Some(ms(1_030_000)));
    let keys = ["host=a".to_owned(), "host=b".to_owned()];
    let points = fx.state.alert_value_points("a1", &buckets(100), &keys).await.unwrap();
    // One point for each key and bucket: the highest level, then the latest.
    let p = |at: i64, value: f64, level: Option<&str>| hune_store::state::types::Point {
        at: ms(at),
        value,
        level: level.map(str::to_owned),
    };
    assert_eq!(points["host=a"], [p(1_030_000, 20.0, Some("warning")), p(1_070_000, 30.0, Some("critical"))]);
    assert_eq!(points["host=b"], [p(1_000_000, 1.0, None), p(1_090_000, 2.0, None)]);
    let only_b = fx.state.alert_value_points("a1", &buckets(100), &["host=b".to_owned()]).await.unwrap();
    assert_eq!(only_b.len(), 1);
    // The range is half open: the end time is outside.
    let early = Buckets { to: ms(1_030_000), ..buckets(100) };
    let (ranks, _) = fx.state.alert_value_ranks("a1", &early).await.unwrap();
    assert_eq!(ranks[0].newest_value, 10.0);
    // The merged chart: the point of each alert and bucket, the distance of the first level breaks a tie of the level.
    let level = Some(FirstLevel { is: "above".to_owned(), x0: 15.0, x1: 0.0 });
    let alerts = [("a1".to_owned(), level), ("a2".to_owned(), None)];
    let (merged, examined) = fx.state.alert_folder_points(&alerts, &buckets(100)).await.unwrap();
    assert!(!examined.truncated);
    assert_eq!(merged["a1"], [p(1_030_000, 20.0, Some("warning")), p(1_070_000, 30.0, Some("critical"))]);
    assert_eq!(merged["a2"], [p(1_010_000, 7.0, None)]);
    let (nothing, _) = fx.state.alert_folder_points(&[], &buckets(100)).await.unwrap();
    assert!(nothing.is_empty());
    // The distance: equal levels, the value that is farthest above 15 wins (host=b at 1 loses to host=a at 10? no:
    // 10 - 15 = -5 and 1 - 15 = -14, so host=a wins in the bucket 0 when the level ties).
    raw(&fx.path)
        .execute_batch("DELETE FROM hune_alert_values WHERE uid = 'a1' AND series_key = 'host=a' AND level IS NOT NULL")
        .unwrap();
    let (merged, _) = fx.state.alert_folder_points(&alerts[..1], &buckets(100)).await.unwrap();
    assert_eq!(merged["a1"][0], p(1_000_000, 10.0, None));
    let below = [("a1".to_owned(), Some(FirstLevel { is: "below".to_owned(), x0: 15.0, x1: 0.0 }))];
    let (merged, _) = fx.state.alert_folder_points(&below, &buckets(100)).await.unwrap();
    assert_eq!(merged["a1"][0], p(1_000_000, 1.0, None), "below: the smaller value is the farther");
}

#[tokio::test]
async fn the_buckets_of_the_run_log_and_the_spans_of_an_alert() {
    let fx = open().await;
    seed(&fx);
    let (runs, examined) = fx.state.alert_run_buckets("a1", &buckets(100), 1_000).await.unwrap();
    assert!(!examined.truncated);
    assert_eq!(runs.len(), 2);
    let b0 = &runs[0];
    assert_eq!((b0.index, b0.count, b0.first, b0.last), (0, 3, ms(1_000_000), ms(1_040_000)));
    assert_eq!(
        (b0.max_ms, b0.median_ms, b0.failed, b0.failed_code.as_deref(), b0.slow),
        (50, 30, 1, Some("timeout"), 0)
    );
    let b1 = &runs[1];
    assert_eq!((b1.index, b1.count, b1.first, b1.last), (1, 2, ms(1_070_000), ms(1_080_000)));
    // The median of two values is the lower one (`percentile_disc`), and a run over the slow bound counts.
    assert_eq!((b1.max_ms, b1.median_ms, b1.failed, b1.failed_code.as_deref(), b1.slow), (5_000, 20, 0, None, 1));
    let (_, cut) = fx.state.alert_run_buckets("a1", &buckets(2), 1_000).await.unwrap();
    assert!(cut.truncated);
    assert_eq!(cut.read_from, Some(ms(1_070_000)));
    assert!(fx.state.alert_run_buckets("none", &buckets(100), 1_000).await.unwrap().0.is_empty());
    // The spans: the incidents and the silences that overlap the range, the oldest run.
    let s = fx.state.alert_span_rows("a1", "f1", ms(900_000), ms(1_600_000), ms(1_500_000), 5).await.unwrap();
    assert_eq!(ids(&s.incidents), [inc(1)]);
    let sil_ids: Vec<&str> = s.silences.iter().map(|x| x.id.as_str()).collect();
    // `s1`, `s3` and `s4` of the alert, `s2` of the folder: the newest start first, then the id in descending order.
    // `s3` was cancelled at 1,100,000 and is inside the range.
    assert_eq!(sil_ids, [sil(2), sil(4), sil(3), sil(1)]);
    assert_eq!(s.oldest_run, Some(ms(1_000_000)));
    assert!(s.toggles.is_empty());
    // The bound: one more row than `max`, so the caller can tell that more exist.
    let s = fx.state.alert_span_rows("a1", "f1", ms(0), ms(3_000_000), ms(1_500_000), 1).await.unwrap();
    assert_eq!(s.incidents.len(), 2);
    assert_eq!(s.silences.len(), 2);
    // A silence that starts after `now` is not a span yet.
    let s = fx.state.alert_span_rows("a1", "f1", ms(0), ms(3_000_000), ms(1_050_000), 10).await.unwrap();
    assert!(s.silences.iter().all(|x| x.id != sil(2)));
}

#[tokio::test]
async fn the_last_sends_of_the_channels_and_the_discord_channel_of_the_page() {
    let fx = open().await;
    seed(&fx);
    let last = fx.state.alert_channel_last(&["ops".to_owned(), "chat".to_owned(), "none".to_owned()], 5).await.unwrap();
    assert_eq!(last.len(), 3);
    assert_eq!(last[0].channel, "ops");
    assert_eq!(last[0].last.as_ref().map(|r| (r.id.clone(), r.status)), Some((tid("9000", 3), RowStatus::Sent)));
    assert_eq!(last[0].recent, [RowStatus::Sent]);
    assert!(last[1].last.is_none() && last[1].recent.is_empty());
    assert!(last[2].last.is_none());
    let sends = fx.state.alert_channel_sends("ops", false, 10, 100).await.unwrap();
    assert_eq!(sends.len(), 1);
    assert_eq!((sends[0].uid.as_str(), sends[0].row.body.as_deref(), sends[0].row.targets), ("a1", Some("body"), None));
    assert!(fx.state.alert_channel_sends("ops", true, 10, 100).await.unwrap().is_empty());
    // The choice of the Discord channel.
    assert!(fx.state.alert_channel_target("ops").await.unwrap().is_none());
    let one = ChannelTarget {
        channel: "ops".to_owned(),
        target_id: "123456789012345678".to_owned(),
        target_label: "Acme \u{203a} #alerts".to_owned(),
        changed_by: "user-1".to_owned(),
        changed_at: ms(1_700_000_000_123),
    };
    assert_eq!(fx.state.alert_channel_target_set(&one).await.unwrap(), one);
    assert_eq!(fx.state.alert_channel_target("ops").await.unwrap(), Some(one.clone()));
    // The last write wins.
    let two = ChannelTarget {
        target_id: "42".to_owned(),
        changed_by: "user-2".to_owned(),
        changed_at: ms(1_700_000_001_000),
        ..one.clone()
    };
    assert_eq!(fx.state.alert_channel_target_set(&two).await.unwrap(), two);
    assert_eq!(fx.state.alert_channel_target("ops").await.unwrap(), Some(two.clone()));
    let other = ChannelTarget { channel: "chat".to_owned(), ..one.clone() };
    fx.state.alert_channel_target_set(&other).await.unwrap();
    let both = fx.state.alert_channel_targets(&["ops".to_owned(), "chat".to_owned(), "none".to_owned()]).await.unwrap();
    assert_eq!(both, [other, two], "the order of the channel names, and no row for a channel with no choice");
    assert!(fx.state.alert_channel_targets(&[]).await.unwrap().is_empty());
    // A value that the table refuses is an error of the store.
    let bad = ChannelTarget { target_id: "12a".to_owned(), ..one };
    assert!(matches!(fx.state.alert_channel_target_set(&bad).await, Err(StoreError::Unavailable(_))));
}
