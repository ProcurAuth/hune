// SPDX-License-Identifier: MIT OR Apache-2.0
//! The enable and disable toggles of an alert on a volume (3.4 of the design of 0.10.0, 22.15, 30.14).
//!
//! A PostgreSQL store keeps each version of an alert in `hune_alert_versions`, so the state queries read the toggles
//! in SQL. A volume keeps the versions in its history (`Store::history`, kind `enable` and `disable`). These pure
//! functions make the two shapes of the state queries from a list of versions. `OpenStore` reads the history and
//! calls them. When the history is off, or the window of the retained versions is empty, the list is empty and the
//! toggles are empty: a chart then draws the alert as it is now.
//!
//! # Same result as the SQL
//!
//! Each function gives the result of one SQL statement of `postgres::alert_api` for the same list of versions:
//!
//! | Function | Statement | Rule |
//! |---|---|---|
//! | [`span_toggles`] | `P_TOGGLES` | The kind and `saved_at` of each version of the kind `enable` or `disable`, in the order of the version number. |
//! | [`status_toggles`] | `A_TOGGLES` | The newest `saved_at` of the kind `disable` and of the kind `enable`. The order is `saved_at`, as `max(saved_at)` in the SQL. |
//!
//! The statements have no time window: they read each version that the store keeps. The functions do the same. The
//! window of a chart is the work of the code that draws the spans (`server/alerts/charts.rs`). It keeps a span that
//! ends at or after the start of the window and starts before the end of the window. So a version before the window
//! must stay in the list: the toggle that closes a span in the window can have an opener before the window.
//!
//! A version of another kind (`save`, `restore`, `create`, `external`, and others) gives no toggle, also when it
//! changes the member `enabled` (22.15, 30.14). The statements ignore these kinds, and the functions ignore them.
//!
//! # Limit of the precision
//!
//! The list is as long as the history that the store keeps: `server.history`, and `storage.postgres.history_keep` for
//! PostgreSQL. A volume keeps the versions that its history keeps (22.19). Where a version is gone, a toggle is gone.
//! A span `disabled` then loses its start, its end, or both. A lost start with a kept end gives no span. A lost end
//! gives a span that is open to the end of the range. This limit is the same for the SQL and for these functions. Both
//! work on the versions that remain. The tests of this module show each case.

use crate::types::{UtcMillis, VersionKind, VersionMeta};

/// The toggles of [`crate::state::SpanRows`]: the kind (`enable` or `disable`) and `saved_at` of each version of the
/// kind `enable` or `disable`, in the order of the version number. The order of the input does not matter.
pub fn span_toggles(versions: &[VersionMeta]) -> Vec<(String, UtcMillis)> {
    let mut toggles: Vec<&VersionMeta> =
        versions.iter().filter(|v| matches!(v.kind, VersionKind::Enable | VersionKind::Disable)).collect();
    toggles.sort_by_key(|v| v.version);
    toggles.into_iter().map(|v| (v.kind.as_str().to_owned(), v.saved_at)).collect()
}

/// The toggles of [`crate::state::StatusRows`] for one alert: the newest `saved_at` of the kind `disable` and the
/// newest `saved_at` of the kind `enable`, in this order (22.15). The order of the input does not matter.
///
/// The SQL gives no row for an alert with no version of these kinds. This function gives `(None, None)`: the reader
/// of the map (`status.rs`) treats a missing entry and `(None, None)` in the same way.
pub fn status_toggles(versions: &[VersionMeta]) -> (Option<UtcMillis>, Option<UtcMillis>) {
    let newest = |kind: VersionKind| versions.iter().filter(|v| v.kind == kind).map(|v| v.saved_at).max();
    (newest(VersionKind::Disable), newest(VersionKind::Enable))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Message, Subject};
    use hune_core::ids::{FolderId, Uid};

    const KINDS: [VersionKind; 10] = [
        VersionKind::Create,
        VersionKind::Save,
        VersionKind::Restore,
        VersionKind::Move,
        VersionKind::Delete,
        VersionKind::Import,
        VersionKind::External,
        VersionKind::Migrate,
        VersionKind::Enable,
        VersionKind::Disable,
    ];

    fn ms(t: i64) -> UtcMillis {
        UtcMillis::from_millis(1_794_000_000_000 + t)
    }

    fn ver(version: u64, kind: VersionKind, t: i64) -> VersionMeta {
        VersionMeta {
            uid: Uid::parse("cpu-high").expect("uid"),
            version,
            kind,
            folder: FolderId::parse("ops").expect("folder"),
            etag: None,
            saved_at: ms(t),
            saved_by: Subject::anonymous(),
            message: Message::default(),
            save_id: None,
            size: None,
        }
    }

    fn pair(kind: &str, t: i64) -> (String, UtcMillis) {
        (kind.to_owned(), ms(t))
    }

    // ---------------------------------------------------------------- model of the SQL

    /// `P_TOGGLES`: `SELECT kind, saved_at FROM hune_alert_versions WHERE uid = $1 AND kind IN ('enable', 'disable')
    /// ORDER BY version`. It is written from the text of the SQL, with the kind as text, and shares no code with the
    /// function under test.
    fn sql_p_toggles(rows: &[VersionMeta]) -> Vec<(String, UtcMillis)> {
        let mut selected: Vec<(u64, String, UtcMillis)> = rows
            .iter()
            .filter(|r| ["enable", "disable"].contains(&r.kind.as_str()))
            .map(|r| (r.version, r.kind.as_str().to_owned(), r.saved_at))
            .collect();
        selected.sort_by_key(|(version, _, _)| *version);
        selected.into_iter().map(|(_, kind, at)| (kind, at)).collect()
    }

    /// `A_TOGGLES` for one uid: `SELECT uid, max(saved_at) FILTER (WHERE kind = 'disable'), max(saved_at) FILTER
    /// (WHERE kind = 'enable') ... WHERE kind IN ('enable', 'disable') GROUP BY uid`. `GROUP BY` gives no row when no
    /// version matches, so the model gives `None` for no row.
    fn sql_a_toggles(rows: &[VersionMeta]) -> Option<(Option<UtcMillis>, Option<UtcMillis>)> {
        let selected: Vec<&VersionMeta> =
            rows.iter().filter(|r| ["enable", "disable"].contains(&r.kind.as_str())).collect();
        if selected.is_empty() {
            return None;
        }
        let max_of = |kind: &str| selected.iter().filter(|r| r.kind.as_str() == kind).map(|r| r.saved_at).max();
        Some((max_of("disable"), max_of("enable")))
    }

    /// The code of `server/alerts/charts.rs` that turns the toggles into the spans `disabled` of a range. It is a copy:
    /// a change of the original must change this copy. The spans are `(from_ms, to_ms)` with `None` for an open end.
    fn disabled_spans(toggles: &[(String, UtcMillis)], from: UtcMillis, to: UtcMillis) -> Vec<(i64, Option<i64>)> {
        let mut out = Vec::new();
        let mut open: Option<UtcMillis> = None;
        for (kind, at) in toggles {
            match (kind.as_str(), open) {
                ("disable", None) => open = Some(*at),
                ("enable", Some(start)) => {
                    if *at >= from && start < to {
                        out.push((start.as_millis(), Some(at.as_millis())));
                    }
                    open = None;
                }
                _ => {}
            }
        }
        if let Some(start) = open
            && start < to
        {
            out.push((start.as_millis(), None));
        }
        out
    }

    /// The code of `status.rs` that reads the toggles of one alert from the map: `since` of the state `disabled` and
    /// the `enabled_at` of the state `ok`.
    fn status_reader(
        map_entry: Option<(Option<UtcMillis>, Option<UtcMillis>)>,
    ) -> (Option<UtcMillis>, Option<UtcMillis>) {
        (map_entry.and_then(|(d, _)| d), map_entry.and_then(|(_, e)| e))
    }

    // ---------------------------------------------------------------- the span toggles

    #[test]
    fn span_empty_history_gives_no_toggle() {
        assert!(span_toggles(&[]).is_empty());
    }

    #[test]
    fn span_table() {
        use VersionKind::*;
        type Case = (&'static str, Vec<VersionMeta>, Vec<(String, UtcMillis)>);
        let cases: Vec<Case> = vec![
            ("only a create", vec![ver(1, Create, 0)], vec![]),
            ("create, disable", vec![ver(1, Create, 0), ver(2, Disable, 10)], vec![pair("disable", 10)]),
            (
                "create, disable, enable",
                vec![ver(1, Create, 0), ver(2, Disable, 10), ver(3, Enable, 20)],
                vec![pair("disable", 10), pair("enable", 20)],
            ),
            (
                "other kinds give no toggle",
                vec![
                    ver(1, Create, 0),
                    ver(2, Save, 5),
                    ver(3, Disable, 10),
                    ver(4, Restore, 12),
                    ver(5, Move, 14),
                    ver(6, Import, 16),
                    ver(7, External, 18),
                    ver(8, Migrate, 19),
                    ver(9, Enable, 20),
                    ver(10, Delete, 30),
                ],
                vec![pair("disable", 10), pair("enable", 20)],
            ),
            (
                "history newest first",
                vec![ver(4, Enable, 40), ver(3, Disable, 30), ver(2, Enable, 20), ver(1, Disable, 10)],
                vec![pair("disable", 10), pair("enable", 20), pair("disable", 30), pair("enable", 40)],
            ),
            (
                "the version number orders, not the time",
                vec![ver(1, Disable, 50), ver(2, Enable, 40), ver(3, Disable, 60)],
                vec![pair("disable", 50), pair("enable", 40), pair("disable", 60)],
            ),
            (
                "two disables in a row stay both",
                vec![ver(1, Disable, 10), ver(2, Disable, 20), ver(3, Enable, 30)],
                vec![pair("disable", 10), pair("disable", 20), pair("enable", 30)],
            ),
            (
                "same time stays",
                vec![ver(1, Disable, 10), ver(2, Enable, 10)],
                vec![pair("disable", 10), pair("enable", 10)],
            ),
            (
                "truncated: the oldest versions are gone",
                vec![ver(8, Enable, 80), ver(9, Save, 90)],
                vec![pair("enable", 80)],
            ),
            ("a history of saves only", vec![ver(1, Create, 0), ver(2, Save, 1), ver(3, Save, 2)], vec![]),
        ];
        for (name, history, want) in cases {
            assert_eq!(span_toggles(&history), want, "{name}");
            assert_eq!(sql_p_toggles(&history), want, "the model of P_TOGGLES: {name}");
        }
    }

    #[test]
    fn span_ignores_the_input_order() {
        use VersionKind::*;
        let ordered = vec![
            ver(1, Create, 0),
            ver(2, Disable, 10),
            ver(3, Enable, 20),
            ver(4, Save, 25),
            ver(5, Disable, 30),
            ver(6, Enable, 40),
        ];
        let want = span_toggles(&ordered);
        assert_eq!(want.len(), 4);
        let mut reversed = ordered.clone();
        reversed.reverse();
        assert_eq!(span_toggles(&reversed), want);
        let mut rotated = ordered.clone();
        rotated.rotate_left(2);
        assert_eq!(span_toggles(&rotated), want);
    }

    // ---------------------------------------------------------------- the status toggles

    #[test]
    fn status_table() {
        use VersionKind::*;
        type Case = (&'static str, Vec<VersionMeta>, (Option<UtcMillis>, Option<UtcMillis>));
        let cases: Vec<Case> = vec![
            ("no version", vec![], (None, None)),
            ("only a create", vec![ver(1, Create, 0)], (None, None)),
            ("only saves", vec![ver(1, Create, 0), ver(2, Save, 5), ver(3, Restore, 6)], (None, None)),
            ("one disable", vec![ver(1, Create, 0), ver(2, Disable, 10)], (Some(ms(10)), None)),
            ("one enable", vec![ver(1, Create, 0), ver(2, Enable, 10)], (None, Some(ms(10)))),
            (
                "disable then enable",
                vec![ver(1, Create, 0), ver(2, Disable, 10), ver(3, Enable, 20)],
                (Some(ms(10)), Some(ms(20))),
            ),
            (
                "the newest of each kind",
                vec![
                    ver(1, Disable, 10),
                    ver(2, Enable, 20),
                    ver(3, Disable, 30),
                    ver(4, Save, 35),
                    ver(5, Enable, 40),
                    ver(6, Disable, 50),
                ],
                (Some(ms(50)), Some(ms(40))),
            ),
            (
                "the time orders, as max(saved_at)",
                vec![ver(1, Disable, 50), ver(2, Disable, 10), ver(3, Enable, 30), ver(4, Enable, 20)],
                (Some(ms(50)), Some(ms(30))),
            ),
            ("equal times", vec![ver(1, Disable, 10), ver(2, Disable, 10)], (Some(ms(10)), None)),
            ("a delete is no toggle", vec![ver(1, Disable, 10), ver(2, Delete, 90)], (Some(ms(10)), None)),
        ];
        for (name, history, want) in cases {
            assert_eq!(status_toggles(&history), want, "{name}");
            let model = sql_a_toggles(&history);
            assert_eq!(status_reader(model), want, "the model of A_TOGGLES: {name}");
        }
    }

    #[test]
    fn status_ignores_the_input_order() {
        use VersionKind::*;
        let ordered = vec![ver(1, Disable, 10), ver(2, Enable, 20), ver(3, Disable, 30), ver(4, Enable, 40)];
        let want = status_toggles(&ordered);
        assert_eq!(want, (Some(ms(30)), Some(ms(40))));
        let mut reversed = ordered.clone();
        reversed.reverse();
        assert_eq!(status_toggles(&reversed), want);
    }

    /// The SQL gives no row for an alert with no toggle. The reader gives the same answer for no row and for the pair
    /// of two `None`.
    #[test]
    fn status_no_row_and_empty_pair_read_the_same() {
        use VersionKind::*;
        let history = vec![ver(1, Create, 0), ver(2, Save, 5)];
        assert_eq!(sql_a_toggles(&history), None);
        assert_eq!(status_toggles(&history), (None, None));
        assert_eq!(status_reader(None), status_reader(Some(status_toggles(&history))));
    }

    // ---------------------------------------------------------------- parity with the SQL

    /// A small generator with a fixed seed: the same sequence in each run.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// A synthetic history of one alert: versions 1..=n, a time that grows with a few steps back (a clock that is
    /// set back), and all the kinds.
    fn synthetic(rng: &mut Lcg) -> Vec<VersionMeta> {
        let n = rng.below(24);
        let mut t = 0_i64;
        let mut out = Vec::new();
        for version in 1..=n {
            t += i64::try_from(rng.below(60)).expect("small") - 5;
            let kind = KINDS[usize::try_from(rng.below(KINDS.len() as u64)).expect("small")];
            out.push(ver(version, kind, t));
        }
        out
    }

    fn shuffle(rng: &mut Lcg, v: &mut [VersionMeta]) {
        for i in (1..v.len()).rev() {
            let j = usize::try_from(rng.below(i as u64 + 1)).expect("small");
            v.swap(i, j);
        }
    }

    /// The same synthetic history goes to the functions and to the model of the SQL. The results agree for 2000
    /// histories, in any order of the input, and for each suffix of the history (the truncation of `history_keep`
    /// keeps the newest versions).
    #[test]
    fn parity_with_the_sql_on_synthetic_histories() {
        let mut rng = Lcg(0x9e37_79b9_7f4a_7c15);
        for case in 0..2000 {
            let mut history = synthetic(&mut rng);
            shuffle(&mut rng, &mut history);
            assert_eq!(span_toggles(&history), sql_p_toggles(&history), "span, case {case}");
            let model = sql_a_toggles(&history);
            assert_eq!(Some(status_toggles(&history)).filter(|p| *p != (None, None)), model, "status, case {case}");
            // A history_keep of k keeps the k newest versions.
            let mut by_version = history.clone();
            by_version.sort_by_key(|v| v.version);
            for keep in 0..=by_version.len() {
                let kept = &by_version[by_version.len() - keep..];
                assert_eq!(span_toggles(kept), sql_p_toggles(kept), "span, case {case}, keep {keep}");
                assert_eq!(
                    Some(status_toggles(kept)).filter(|p| *p != (None, None)),
                    sql_a_toggles(kept),
                    "status, case {case}, keep {keep}"
                );
            }
        }
    }

    // ---------------------------------------------------------------- the spans of a chart

    /// The window and the versions before it (30.14). The window is [100, 200).
    #[test]
    fn chart_window_boundaries() {
        use VersionKind::*;
        let (from, to) = (ms(100), ms(200));
        type Case = (&'static str, Vec<VersionMeta>, Vec<(i64, Option<i64>)>);
        let at = |t: i64| ms(t).as_millis();
        let cases: Vec<Case> = vec![
            ("no toggle", vec![ver(1, Create, 0)], vec![]),
            (
                "disable and enable inside",
                vec![ver(1, Disable, 120), ver(2, Enable, 150)],
                vec![(at(120), Some(at(150)))],
            ),
            (
                "disable before the window, enable inside",
                vec![ver(1, Disable, 50), ver(2, Enable, 150)],
                vec![(at(50), Some(at(150)))],
            ),
            ("both before the window", vec![ver(1, Disable, 50), ver(2, Enable, 90)], vec![]),
            (
                "enable on the start of the window",
                vec![ver(1, Disable, 50), ver(2, Enable, 100)],
                vec![(at(50), Some(at(100)))],
            ),
            ("enable one before the window", vec![ver(1, Disable, 50), ver(2, Enable, 99)], vec![]),
            ("disable before the window, never enabled", vec![ver(1, Disable, 10)], vec![(at(10), None)]),
            ("disable inside, never enabled", vec![ver(1, Disable, 150)], vec![(at(150), None)]),
            ("disable on the end of the window", vec![ver(1, Disable, 200)], vec![]),
            ("disable one before the end", vec![ver(1, Disable, 199)], vec![(at(199), None)]),
            ("disable after the window", vec![ver(1, Disable, 300), ver(2, Enable, 400)], vec![]),
            (
                "disable inside, enable after the window",
                vec![ver(1, Disable, 150), ver(2, Enable, 300)],
                vec![(at(150), Some(at(300)))],
            ),
            (
                "two spans",
                vec![ver(1, Disable, 110), ver(2, Enable, 120), ver(3, Disable, 130), ver(4, Enable, 140)],
                vec![(at(110), Some(at(120))), (at(130), Some(at(140)))],
            ),
            (
                "a save that changes enabled gives no span",
                vec![ver(1, Create, 0), ver(2, Save, 150), ver(3, Restore, 160)],
                vec![],
            ),
            (
                "two disables in a row open one span",
                vec![ver(1, Disable, 110), ver(2, Disable, 120)],
                vec![(at(110), None)],
            ),
            ("an enable with no disable gives no span", vec![ver(1, Enable, 150)], vec![]),
        ];
        for (name, history, want) in cases {
            let toggles = span_toggles(&history);
            assert_eq!(disabled_spans(&toggles, from, to), want, "{name}");
            // The same input to the model of the SQL gives the same spans.
            assert_eq!(disabled_spans(&sql_p_toggles(&history), from, to), want, "model: {name}");
        }
    }

    /// The limit of 3.4: `history_keep` removes the oldest versions, and the precision of the chart falls with them.
    /// The SQL and the functions work on the versions that remain, so both give the same degraded answer.
    #[test]
    fn truncation_lowers_the_precision_in_the_same_way_as_the_sql() {
        use VersionKind::*;
        let (from, to) = (ms(0), ms(1000));
        let full = vec![
            ver(1, Create, 0),
            ver(2, Disable, 100),
            ver(3, Enable, 200),
            ver(4, Save, 300),
            ver(5, Disable, 400),
            ver(6, Enable, 500),
        ];
        let at = |t: i64| ms(t).as_millis();
        let spans = |h: &[VersionMeta]| {
            let (functions, model) = (span_toggles(h), sql_p_toggles(h));
            assert_eq!(functions, model);
            disabled_spans(&functions, from, to)
        };
        let want_full = vec![(at(100), Some(at(200))), (at(400), Some(at(500)))];
        assert_eq!(spans(&full), want_full, "all versions");
        assert_eq!(spans(&full[1..]), want_full, "the create is gone");
        // The first disable is gone, and its enable stays: the first span is lost.
        assert_eq!(spans(&full[2..]), vec![(at(400), Some(at(500)))], "the first disable is gone");
        // The second span only.
        assert_eq!(spans(&full[4..]), vec![(at(400), Some(at(500)))], "the second pair");
        // The last enable is gone: the second span has no end.
        assert_eq!(spans(&full[..5]), vec![(at(100), Some(at(200))), (at(400), None)], "the newest version is gone");
        // Only the last enable stays: no span at all, and the status still has the time of this enable.
        assert_eq!(spans(&full[5..]), vec![], "only the last enable");
        assert_eq!(status_toggles(&full[5..]), (None, Some(ms(500))));
        // No toggle stays: the chart draws the alert as it is now.
        assert_eq!(spans(&full[..1]), vec![]);
        assert_eq!(status_toggles(&full[..1]), (None, None));
        assert!(spans(&[]).is_empty());
    }

    // ---------------------------------------------------------------- the status as the reader sees it

    /// The state `disabled` shows the newest `disable`, and the state `ok` shows the newest `enable` (30.4).
    #[test]
    fn status_values_for_the_states() {
        use VersionKind::*;
        let history = vec![ver(1, Create, 0), ver(2, Disable, 100), ver(3, Enable, 200), ver(4, Disable, 300)];
        let (disabled_since, enabled_at) = status_toggles(&history);
        assert_eq!(disabled_since, Some(ms(300)));
        assert_eq!(enabled_at, Some(ms(200)));
    }

    #[test]
    fn every_kind_is_covered_by_the_tests() {
        // A new kind of version must be added to KINDS, and the filter of the functions must be checked.
        for kind in KINDS {
            let is_toggle = matches!(kind, VersionKind::Enable | VersionKind::Disable);
            let h = vec![ver(1, kind, 10)];
            assert_eq!(!span_toggles(&h).is_empty(), is_toggle, "{}", kind.as_str());
            assert_eq!(status_toggles(&h) != (None, None), is_toggle, "{}", kind.as_str());
        }
        assert_eq!(KINDS.len(), 10);
        for kind in KINDS {
            assert_eq!(VersionKind::parse(kind.as_str()), Some(kind));
        }
    }
}
