// SPDX-License-Identifier: MIT OR Apache-2.0
//! The bounds of the routes of the alert module that are not keys (30.21), and `TEST_MIN_SPACING` of 26.2.
//!
//! This module owns these constants. The retention of 26.9 reads `MAX_SILENCES_PER_HOUR` from here.

use std::time::Duration;

/// The most bytes of the answer of a dry run (30.12). Past it, the data of a ref is left out with `omitted`.
pub const MAX_DRY_RUN_BYTES: usize = 33_554_432;
/// The most rows that the answer of the route "run query" holds (30.12a). The page shows 50 of them in the table and
/// draws the others in the chart. `row_count` and `truncated` tell about the rows that the answer leaves out.
pub const MAX_RUN_QUERY_ROWS: usize = 1_000;
/// The most dry runs in flight on one instance (30.21). The route "run query" takes a permit of the same pool.
pub const MAX_INFLIGHT_DRY_RUNS: usize = 4;
/// The most dry runs of one subject in flight, in the mode `authzen` (30.21).
pub const MAX_INFLIGHT_DRY_RUNS_PER_SUBJECT: usize = 1;
/// The most reads of values, runs or folder values in flight on one instance (30.21).
pub const MAX_INFLIGHT_CHART_READS: usize = 8;
/// The most channel tests in flight on one instance (30.21).
pub const MAX_INFLIGHT_CHANNEL_TESTS: usize = 4;
/// The most reads of the targets of a bot, and finds of a chat, in flight on one instance (30.21).
pub const MAX_INFLIGHT_CHANNEL_DISCOVERIES: usize = 2;
/// The most items of `used_by` for one channel in the list of channels (26.2, 30.17).
pub const MAX_USED_BY: usize = 50;
/// The most series of the member `series` of a status, and of `members` of an open incident (30.4).
pub const MAX_STATUS_SERIES: usize = 5;
/// The largest `max_series` of the values route (30.14).
pub const MAX_VALUE_SERIES: u64 = 50;
/// The largest `max_points` of the values route and of the runs route (30.14).
pub const MAX_CHART_POINTS: u64 = 10_000;
/// The most alerts of the merged chart of one folder (30.14).
pub const MAX_GROUP_CHART_ALERTS: usize = 64;
/// The largest `max_points` of the folder values route, and the most spans of one alert in it (30.14).
pub const MAX_GROUP_CHART_POINTS: u64 = 1_000;
/// The most rows that one read of values or runs examines (30.14).
pub const MAX_VALUE_ROWS_EXAMINED: i64 = 1_000_000;
/// The most spans of the values route (30.14).
pub const MAX_VALUE_SPANS: usize = 1_000;
/// The most member keys of an item of the incident list (30.15).
pub const MAX_LISTED_MEMBERS: usize = 5;
/// The most members of the read of one incident (30.15).
pub const MAX_INCIDENT_MEMBERS: usize = 100;
/// The most transitions of the read of one incident (30.15).
pub const MAX_INCIDENT_TRANSITIONS: usize = 200;
/// The most messages of the read of one incident (30.15).
pub const MAX_INCIDENT_MESSAGES: usize = 200;
/// The largest `limit` of the sends of a channel, and the bound of `failed_in_a_row` (30.17).
pub const MAX_CHANNEL_SENDS: u64 = 100;
/// The most silences of one alert or of one folder in the state `pending` or `active` (30.16).
pub const MAX_ACTIVE_SILENCES: i64 = 16;
/// The most silences of one alert or of one folder made in the last hour (30.16, 26.9).
pub const MAX_SILENCES_PER_HOUR: i64 = 60;
/// The most rows that one page of incidents, of silences or of alerts with the filter `state` examines (30.13).
pub const MAX_ROWS_EXAMINED: usize = 5_000;
/// The length of the search text `q` of the list, in bytes (30.21).
pub const MAX_Q_BYTES: usize = 100;
/// The least time between two accepted tests of one channel on one instance (26.2, 28.10).
pub const TEST_MIN_SPACING: Duration = Duration::from_secs(10);

#[cfg(test)]
mod tests {
    use super::*;

    /// 30.12 rule 1: the condition rows of the largest `alerting.max_series` take less than half of the cap.
    #[test]
    fn the_condition_rows_take_less_than_half_of_the_cap() {
        const ROW_BYTES: usize = 1_200;
        const MAX_SERIES_KEY: usize = 10_000;
        const { assert!(ROW_BYTES * MAX_SERIES_KEY < MAX_DRY_RUN_BYTES / 2) };
    }

    /// The values of the table of 30.21, against the text of the specification.
    #[test]
    fn the_table_of_30_21() {
        let spec = include_str!("../../../../../docs/09-alerting.md");
        let rows = [
            ("MAX_DRY_RUN_BYTES", "33,554,432 bytes"),
            ("MAX_RUN_QUERY_ROWS", "1,000 rows"),
            ("MAX_INFLIGHT_DRY_RUNS", "4 for each instance; 1 for each subject"),
            ("MAX_INFLIGHT_CHART_READS", "8 for each instance"),
            ("MAX_INFLIGHT_CHANNEL_TESTS", "4 for each instance; 1 for each channel"),
            ("MAX_INFLIGHT_CHANNEL_DISCOVERIES", "2 for each instance; 1 for each channel"),
            ("MAX_STATUS_SERIES", "5"),
            ("MAX_VALUE_SERIES", "50"),
            ("MAX_CHART_POINTS", "10,000"),
            ("MAX_GROUP_CHART_ALERTS", "64"),
            ("MAX_GROUP_CHART_POINTS", "1,000"),
            ("MAX_VALUE_ROWS_EXAMINED", "1,000,000 rows"),
            ("MAX_VALUE_SPANS", "1,000"),
            ("MAX_LISTED_MEMBERS", "5"),
            ("MAX_INCIDENT_MEMBERS", "100"),
            ("MAX_INCIDENT_TRANSITIONS", "200"),
            ("MAX_INCIDENT_MESSAGES", "200"),
            ("MAX_CHANNEL_SENDS", "100"),
            ("MAX_ACTIVE_SILENCES", "16 for each alert and 16 for each folder"),
            ("MAX_SILENCES_PER_HOUR", "60 for each alert and 60 for each folder"),
            ("MAX_ROWS_EXAMINED", "5,000 rows"),
        ];
        for (name, value) in rows {
            let row = format!("| `{name}` | {value}");
            assert!(spec.contains(&row), "30.21 has no row {row}");
        }
        let n = |text: &str| text.replace(',', "").split(' ').next().unwrap_or("").parse::<u64>().unwrap();
        assert_eq!(MAX_DRY_RUN_BYTES as u64, n("33,554,432"));
        assert_eq!(MAX_RUN_QUERY_ROWS as u64, n("1,000"));
        assert_eq!(MAX_INFLIGHT_DRY_RUNS, 4);
        assert_eq!(MAX_INFLIGHT_DRY_RUNS_PER_SUBJECT, 1);
        assert_eq!(MAX_INFLIGHT_CHART_READS, 8);
        assert_eq!(MAX_INFLIGHT_CHANNEL_TESTS, 4);
        assert_eq!(MAX_INFLIGHT_CHANNEL_DISCOVERIES, 2);
        assert_eq!(MAX_STATUS_SERIES, 5);
        assert_eq!(MAX_VALUE_SERIES, 50);
        assert_eq!(MAX_CHART_POINTS, n("10,000"));
        assert_eq!(MAX_GROUP_CHART_ALERTS, 64);
        assert_eq!(MAX_GROUP_CHART_POINTS, n("1,000"));
        assert_eq!(MAX_VALUE_ROWS_EXAMINED as u64, n("1,000,000"));
        assert_eq!(MAX_VALUE_SPANS, 1_000);
        assert_eq!((MAX_LISTED_MEMBERS, MAX_INCIDENT_MEMBERS), (5, 100));
        assert_eq!((MAX_INCIDENT_TRANSITIONS, MAX_INCIDENT_MESSAGES), (200, 200));
        assert_eq!(MAX_CHANNEL_SENDS, 100);
        assert_eq!((MAX_ACTIVE_SILENCES, MAX_SILENCES_PER_HOUR), (16, 60));
        assert_eq!(MAX_ROWS_EXAMINED as u64, n("5,000"));
        assert_eq!(MAX_Q_BYTES, 100);
        assert!(spec.contains("| `TEST_MIN_SPACING` | 10 s |"));
        assert_eq!(TEST_MIN_SPACING, Duration::from_secs(10));
        // The constants of the discovery (26.2) against the module that holds them.
        use crate::alerting::channels::discovery as d;
        for (name, value) in [
            ("DISCOVERY_MAX_GUILDS", "100 guilds"),
            ("DISCOVERY_MAX_CHANNELS", "1,000 channels"),
            ("DISCOVERY_RESPONSE_MAX", "2,097,152 bytes"),
            ("DISCOVERY_BUDGET", "30 s"),
            ("DISCOVERY_RETRY_AFTER_MAX", "60 s"),
            ("DISCOVERY_MIN_SPACING", "5 s"),
            ("DISCOVERY_MAX_CHATS", "200 chats"),
            ("UPDATES_WINDOW", "24 h"),
            ("FIND_MIN_SPACING", "2 s"),
            ("FIND_QUERY_MAX", "64 characters"),
        ] {
            let row = format!("| `{name}` | {value} |");
            assert!(spec.contains(&row), "26.2 has no row {row}");
        }
        assert_eq!((d::DISCOVERY_MAX_GUILDS, d::DISCOVERY_MAX_CHANNELS), (100, 1_000));
        assert_eq!(d::DISCOVERY_RESPONSE_MAX, 2_097_152);
        assert_eq!(d::DISCOVERY_BUDGET, Duration::from_secs(30));
        assert_eq!(d::DISCOVERY_RETRY_AFTER_MAX, 60);
        assert_eq!(d::DISCOVERY_MIN_SPACING, Duration::from_secs(5));
        assert_eq!(d::DISCOVERY_MAX_CHATS, 200);
        assert_eq!(d::UPDATES_WINDOW, Duration::from_secs(24 * 3_600));
        assert_eq!(d::FIND_MIN_SPACING, Duration::from_secs(2));
        assert_eq!(d::FIND_QUERY_MAX, 64);
    }
}
