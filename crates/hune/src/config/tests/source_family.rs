// SPDX-License-Identifier: MIT OR Apache-2.0
//! The checks that the seven kinds of source share: the memory budget (C7), the value for each subject (C8 and
//! C9), the whole seconds of `max_execution_time`, and the count of blocks (C10). One body runs for each kind. A macro
//! makes one test of each body for each kind, so a failure names the kind.

use super::*;

/// What the shared checks need to know about one kind of source.
struct Source {
    /// The name of the block.
    kind: &'static str,
    /// The label of the example block.
    label: &'static str,
    /// The value of `max_concurrent` in the example block.
    pool: u64,
    /// The highest value of `max_concurrent`: the upper bound of the key `max_concurrent_per_subject` too.
    pool_max: u64,
    /// The example block of the kind with 13.12 to 13.12f. `None` for `clickhouse`, which is in the example files.
    block: Option<fn(bool) -> String>,
    /// The place of the kind in the array of counts of `seven_kinds_file`.
    index: usize,
    /// The count of typed sources of the kind.
    count: fn(&LoadedConfig) -> usize,
}

const CLICKHOUSE: Source = Source {
    kind: "clickhouse",
    label: "prod",
    pool: 16,
    pool_max: 1024,
    block: None,
    index: 0,
    count: |l| l.config.clickhouse.len(),
};
const POSTGRES: Source = Source {
    kind: "postgres",
    label: "metrics",
    pool: 16,
    pool_max: 256,
    block: Some(postgres::block),
    index: 1,
    count: |l| l.config.postgres_sources.len(),
};
const MONGODB: Source = Source {
    kind: "mongodb",
    label: "events",
    pool: 16,
    pool_max: 256,
    block: Some(mongodb::block),
    index: 2,
    count: |l| l.config.mongo_sources.len(),
};
const KAFKA: Source = Source {
    kind: "kafka",
    label: "events",
    pool: 16,
    pool_max: 256,
    block: Some(kafka::block),
    index: 3,
    count: |l| l.config.kafka_sources.len(),
};
const PROMETHEUS: Source = Source {
    kind: "prometheus",
    label: "metrics",
    pool: 16,
    pool_max: 256,
    block: Some(prometheus::block),
    index: 4,
    count: |l| l.config.prom_sources.len(),
};
const MYSQL: Source = Source {
    kind: "mysql",
    label: "shop",
    pool: 16,
    pool_max: 256,
    block: Some(mysql::block),
    index: 5,
    count: |l| l.config.mysql_sources.len(),
};
const REDIS: Source = Source {
    kind: "redis",
    label: "cache",
    pool: 4,
    pool_max: 256,
    block: Some(redis::block),
    index: 6,
    count: |l| l.config.redis_sources.len(),
};

impl Source {
    /// The name of a key as an error shows it: `kind "label".key`.
    fn name(&self, key: &str) -> String {
        format!("{} \"{}\".{key}", self.kind, self.label)
    }

    /// The path of a key in the key table: `kind.key`.
    fn path(&self, key: &str) -> String {
        format!("{}.{key}", self.kind)
    }

    /// The file LOCAL (mode `open`) with the example block.
    fn open_file(&self, fx: &Fx) -> String {
        match self.block {
            Some(block) => append(&fx.local(), &fx.substitute(&block(false))),
            None => fx.local(),
        }
    }

    /// The file DISTRIBUTED (mode `authzen`) with the example block.
    fn authzen_file(&self, fx: &Fx) -> String {
        match self.block {
            Some(block) => append(&fx.distributed(), &fx.substitute(&block(true))),
            None => fx.distributed(),
        }
    }

    /// The file LOCAL (mode `open`) with the block that has the key `max_concurrent_per_subject`.
    fn open_file_with_subject(&self, fx: &Fx) -> String {
        match self.block {
            Some(block) => append(&fx.local(), &fx.substitute(&block(true))),
            None => replace_once(
                &fx.local(),
                "  queue_wait         = \"5s\"\n",
                "  queue_wait         = \"5s\"\n  max_concurrent_per_subject = 4\n",
            ),
        }
    }
}

/// C7: the memory budget is at least 2 times the result bytes of each source.
fn memory_budget(s: &Source) {
    let fx = Fx::new();
    let base = s.open_file(&fx);
    let bytes = s.name("max_result_bytes");
    // The block `redis` has 16777216 bytes in its example: the test gives the same limit to each kind.
    let text = set(&base, &s.path("max_result_bytes"), "33554432");
    let text = set(&text, "server.max_result_memory_bytes", "33554432");
    let errors = fx.errors(&text);
    let message = format!(
        "server.max_result_memory_bytes, {bytes}: `server.max_result_memory_bytes` (33554432) is less than 2 x `{bytes}` (33554432)"
    );
    assert!(errors.contains(&message), "{errors:#?}");
    // The ClickHouse block has the same limit: C7 also finds it. A `clickhouse` source is alone.
    assert_eq!(errors.len(), if s.kind == "clickhouse" { 1 } else { 2 }, "{errors:#?}");
    // The exact limit (2 x) is valid.
    let text = set(&text, &s.path("max_result_bytes"), "16777216");
    let text = set(&text, "clickhouse.max_result_bytes", "16777216");
    assert!(fx.errors(&text).is_empty());
    // One byte more is an error, and it is the only one.
    let text = set(&text, &s.path("max_result_bytes"), "16777217");
    let errors = fx.errors(&text);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains(&format!("(33554432) is less than 2 x `{bytes}` (16777217)")), "{errors:?}");
}

/// C8: the value for each subject is at most `max_concurrent`.
fn subject_at_most_pool(s: &Source) {
    let fx = Fx::new();
    let base = s.authzen_file(&fx);
    let (per, all) = (s.name("max_concurrent_per_subject"), s.name("max_concurrent"));
    let text = set(&base, &s.path("max_concurrent_per_subject"), "20");
    let pool = s.pool;
    assert_eq!(fx.one(&text), format!("{per}, {all}: `{per}` (20) is more than `{all}` ({pool})"));
    assert!(fx.errors(&set(&base, &s.path("max_concurrent_per_subject"), &pool.to_string())).is_empty());
    // The two keys at the upper bound of the range are valid.
    let top = s.pool_max.to_string();
    let text = set(&set(&base, &s.path("max_concurrent_per_subject"), &top), &s.path("max_concurrent"), &top);
    assert!(fx.errors(&text).is_empty());
}

/// C9: the key `max_concurrent_per_subject` exists only in the mode `authzen`.
fn subject_only_in_authzen(s: &Source) {
    let fx = Fx::new();
    let per = s.name("max_concurrent_per_subject");
    let text = s.open_file_with_subject(&fx);
    assert_eq!(
        fx.one(&text),
        format!(
            "{per}: not permitted when `access.mode` is \"open\"; the key is only for `access.mode` = \"authzen\" (line {})",
            line_of(&text, "max_concurrent_per_subject")
        )
    );
    let text = remove(&s.authzen_file(&fx), &s.path("max_concurrent_per_subject"));
    assert_eq!(
        fx.one(&text),
        format!(
            "{per}: missing attribute; expected an integer from 1 to {} (line {})",
            s.pool_max,
            line_of(&text, &format!("{} \"{}\" {{", s.kind, s.label))
        )
    );
}

/// A whole number of seconds is necessary for `max_execution_time`.
fn whole_seconds(s: &Source) {
    let fx = Fx::new();
    let base = s.open_file(&fx);
    let key = s.name("max_execution_time");
    let e = fx.one(&set(&base, &s.path("max_execution_time"), "\"1500ms\""));
    assert!(e.starts_with(&format!("{key}: expected a whole number of seconds, found \"1500ms\"")), "{e}");
    assert!(fx.errors(&set(&base, &s.path("max_execution_time"), "\"2000ms\"")).is_empty());
}

/// C10: the file has 1 to 64 source blocks in all, of the seven kinds, and 0 to 64 of one kind.
fn block_count(s: &Source) {
    let fx = Fx::new();
    let many = |counts: [usize; 7]| seven_kinds_file(&fx, counts);
    let only = |n: usize| {
        let mut counts = [0; 7];
        counts[s.index] = n;
        many(counts)
    };
    let all = "expected 1 to 64 blocks `clickhouse \"<label>\"`, `postgres \"<label>\"`, `mongodb \"<label>\"`, `kafka \"<label>\"`, `prometheus \"<label>\"`, `mysql \"<label>\"` or `redis \"<label>\"` in all";
    let names = "clickhouse, postgres, mongodb, kafka, prometheus, mysql, redis";
    // 64 in all, of the seven kinds.
    let loaded = fx.load(&many([10, 9, 9, 9, 9, 9, 9])).unwrap();
    assert_eq!((loaded.config.clickhouse.len(), (s.count)(&loaded)), (10, 9));
    // Only blocks of this kind: one is enough, and 64 are enough.
    assert_eq!((s.count)(&fx.load(&only(1)).unwrap()), 1);
    assert_eq!((s.count)(&fx.load(&only(64)).unwrap()), 64);
    // 65 in all is a contradiction; 65 of one kind is an error of the engine.
    assert_eq!(fx.one(&many([10, 10, 9, 9, 9, 9, 9])), format!("{names}: {all}, found 65"));
    assert_eq!(
        fx.one(&only(65)),
        format!("{kind}: expected 0 to 64 blocks `{kind} \"<label>\"`, found 65", kind = s.kind)
    );
    assert_eq!(fx.one(&many([0; 7])), format!("{names}: {all}, found 0"));
}

/// Make one module with the tests of the shared checks for one kind of source.
macro_rules! shared_checks {
    ($($module:ident: $source:expr),+ $(,)?) => {
        $(
            mod $module {
                use super::*;

                #[test]
                fn c7_the_memory_budget_is_at_least_two_times_the_result_bytes_of_each_source() {
                    memory_budget(&$source);
                }

                #[test]
                fn c8_the_value_for_each_subject_is_at_most_max_concurrent() {
                    subject_at_most_pool(&$source);
                }

                #[test]
                fn c9_max_concurrent_per_subject_exists_only_in_the_mode_authzen() {
                    subject_only_in_authzen(&$source);
                }

                #[test]
                fn a_whole_number_of_seconds_is_necessary_for_max_execution_time() {
                    whole_seconds(&$source);
                }
            }
        )+
    };
}

shared_checks! {
    clickhouse: CLICKHOUSE,
    postgres_block: POSTGRES,
    mongodb_block: MONGODB,
    kafka_block: KAFKA,
    prometheus_block: PROMETHEUS,
    mysql_block: MYSQL,
    redis_block: REDIS,
}

/// Make one test of C10 for each kind that had its own copy of the test (the kinds `clickhouse` and `postgres` keep a
/// test with their own method).
macro_rules! count_checks {
    ($($module:ident: $source:expr),+ $(,)?) => {
        $(
            mod $module {
                use super::*;

                #[test]
                fn c10_the_file_has_one_to_sixty_four_source_blocks_in_all_of_the_seven_kinds() {
                    block_count(&$source);
                }
            }
        )+
    };
}

count_checks! {
    count_mongodb: MONGODB,
    count_kafka: KAFKA,
    count_prometheus: PROMETHEUS,
    count_mysql: MYSQL,
    count_redis: REDIS,
}
