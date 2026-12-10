#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `nightly` (16.17, 16.4, 16.16). The workflow nightly.yaml runs it. A maintainer can run it by hand:
# tests/ci/all.sh does not run it.
# 1,000 random seeds, the fuzz targets, the `source`, `pgsource`, `mongosource`, `kafkasource`, `promsource`, `mysqlsource` and `redissource` jobs again,
# the PostgreSQL tests of `serve` and of the alert module (`pgwire`), and the jobs that use the binary on the fat binary.
# Use: tests/ci/nightly.sh [--local]
#   (default) runs cargo in the builder image. It runs no fuzz target (step 2).
#   --local   runs the same commands on the host.
# 1. 1,000 seeds of the random tests of the lexer and the substitution, 20,000 cases each. The seeds
#    come from the date: <YYYYMMDD> * 1000 + n, n from 1 to 1000. A failure prints the seed.
# 2. The fuzz targets (from M7): each runs 10 minutes. The step runs only when fuzz/Cargo.toml exists.
#    The default mode prints a note and runs no target: tests/images.lock has no image with a nightly
#    toolchain (the tag rust:nightly-trixie does not exist, 2026-11-22). --local runs the targets with the
#    nightly toolchain of the host.
# 3. The `source` job on its ClickHouse versions: tests/ci/source.sh (it needs Docker).
# 4. The `pgsource` job on PostgreSQL 15 and 18: tests/ci/pgsource.sh (it needs Docker).
# 5. The `mongosource` job on MongoDB 7.0 and 8.0: tests/ci/mongosource.sh (it needs Docker).
# 6. The `kafkasource` job on Apache Kafka 4 and Redpanda: tests/ci/kafkasource.sh (it needs Docker).
# 7. The `promsource` job on Prometheus 3.x and VictoriaMetrics: tests/ci/promsource.sh (it needs Docker).
# 8. The `mysqlsource` job on MySQL 8.4 and 26.10 and on MariaDB 11.4 and 12.3: tests/ci/mysqlsource.sh (it needs Docker).
# 9. The `redissource` job on Redis, Valkey and KeyDB: tests/ci/redissource.sh (it needs Docker).
# 10. The PostgreSQL tests of `serve` and of the alert module on PostgreSQL 15 and 18: tests/ci/pgwire.sh (it needs Docker).
# 11. The jobs that use the binary (`store`, `image` and `procurauth`) on the fat binary of the profile `release`, the
#     binary that the release ships: HUNE_CI_PROFILE=release tests/ci/all.sh --only store,image,procurauth. The gate tests the
#     binary of the profile `ci`. The step runs in the default mode only (it needs Docker); --local prints a note.
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init "$@"

base=$(date -u +%Y%m%d)
echo "nightly: seeds $((base * 1000 + 1)) to $((base * 1000 + 1000)), 20000 cases each"
in_builder sh -c '
    set -eu
    cargo test -p hune-core --locked --no-run
    n=1
    while [ "$n" -le 1000 ]; do
        seed=$(('"$base"' * 1000 + n))
        if ! HUNE_TEST_SEED="$seed" HUNE_TEST_CASES=20000 cargo test -p hune-core --locked random_ >target/ci-nightly-seed.log 2>&1; then
            echo "random tests failed: seed $seed" >&2
            tail -n 50 target/ci-nightly-seed.log >&2
            exit 1
        fi
        n=$((n + 1))
    done
'

if [ -f fuzz/Cargo.toml ]; then
    targets="lexer lexer_pg lexer_my expand document_parse hcl_config grafana_import frame_decode mysql_wire_decode alert_math"
    if [ "$LOCAL" -eq 1 ]; then
        for t in $targets; do
            cargo +nightly fuzz run "$t" -- -max_total_time=600
        done
    else
        echo "nightly: skipped the fuzz targets (tests/images.lock has no image with a nightly toolchain; use --local)"
    fi
else
    echo "nightly: fuzz/Cargo.toml is absent; the fuzz targets start at M7"
fi

if [ -x tests/ci/source.sh ]; then
    tests/ci/source.sh
else
    echo "nightly: tests/ci/source.sh is absent"
fi
if [ -x tests/ci/pgsource.sh ]; then
    tests/ci/pgsource.sh
else
    echo "nightly: tests/ci/pgsource.sh is absent"
fi
if [ -x tests/ci/mongosource.sh ]; then
    tests/ci/mongosource.sh
else
    echo "nightly: tests/ci/mongosource.sh is absent"
fi
if [ -x tests/ci/kafkasource.sh ]; then
    tests/ci/kafkasource.sh
else
    echo "nightly: tests/ci/kafkasource.sh is absent"
fi
if [ -x tests/ci/promsource.sh ]; then
    tests/ci/promsource.sh
else
    echo "nightly: tests/ci/promsource.sh is absent"
fi
if [ -x tests/ci/mysqlsource.sh ]; then
    tests/ci/mysqlsource.sh
else
    echo "nightly: tests/ci/mysqlsource.sh is absent"
fi
if [ -x tests/ci/redissource.sh ]; then
    tests/ci/redissource.sh
else
    echo "nightly: tests/ci/redissource.sh is absent"
fi
if [ -x tests/ci/pgwire.sh ]; then
    tests/ci/pgwire.sh
else
    echo "nightly: tests/ci/pgwire.sh is absent"
fi
if [ "$LOCAL" -eq 1 ]; then
    echo "nightly: skipped the jobs on the fat binary (they need Docker; run without --local)"
elif [ -x tests/ci/all.sh ]; then
    HUNE_CI_PROFILE=release tests/ci/all.sh --only store,image,procurauth
else
    echo "nightly: tests/ci/all.sh is absent"
fi
echo "nightly: ok"
