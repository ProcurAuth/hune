// SPDX-License-Identifier: MIT OR Apache-2.0
//! The common tests of 5.34 on PostgreSQL (5.33, item 4). SC-44 and SC-47 are in `pg_transfer.rs`.
//!
//! The tests are ignored without a server: run `tests/ci/store-pg.sh`.
#![cfg(feature = "conformance")]

mod pg_support;

use hune_store::conformance::{alerts, common, formats};

macro_rules! sc_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
            #[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
            async fn $name() {
                common::$name(pg_support::backend()).await;
            }
        )*
    };
}

sc_tests!(
    sc_01, sc_02, sc_03, sc_04, sc_05, sc_06, sc_07, sc_08, sc_09, sc_10, sc_11, sc_12, sc_13, sc_14, sc_15, sc_16,
    sc_17, sc_18, sc_19, sc_20, sc_21, sc_22, sc_23, sc_24, sc_25, sc_26, sc_27, sc_28, sc_29, sc_30, sc_31, sc_32,
    sc_33, sc_34, sc_35, sc_36, sc_37, sc_38, sc_39, sc_40, sc_41, sc_42, sc_43, sc_45, sc_46, sc_48, sc_49, sc_50,
    sc_51, sc_52, sc_53,
);

macro_rules! sf_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
            #[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
            async fn $name() {
                formats::$name(pg_support::backend()).await;
            }
        )*
    };
}

sf_tests!(sf_01, sf_02, sf_03, sf_04, sf_05, sf_07, sf_09_postgres);

macro_rules! al_tests {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
            #[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
            async fn $name() {
                alerts::$name(pg_support::backend()).await;
            }
        )*
    };
}

// AL-T07 and AL-T10: the common tests of 5.34 for an alert (32.8).
al_tests!(
    al_t07_the_worked_example,
    al_t07_create_and_save,
    al_t07_create_refusals,
    al_t07_move_delete_restore,
    al_t07_save_ids,
    al_t07_concurrent_saves,
    al_t07_max_alerts,
    al_t07_poll_and_catalog,
    al_t07_invalid_stored_alert,
    al_t10_history,
);

/// AL-T08: the folder rule of 26.6, with 1,000 rounds of a folder delete and an alert create at the same time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: tests/ci/store-pg.sh"]
async fn al_t08_the_folder_rule() {
    alerts::al_t08_the_folder_rule(pg_support::backend(), 1000).await;
}
