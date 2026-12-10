#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Load test of the alert module (32.13, AL-L01 to AL-L04, job `load`). It runs by hand: tests/ci/all.sh and
# tests/ci/nightly.sh do not run it. The script starts ONE ClickHouse container, ONE PostgreSQL container, the
# release binary of Hune and the driver `alerting.mjs`. It stops the server and removes both containers on every path.
#
# Use: tests/load/run.sh alerting [SCENARIO...]     (or tests/load/alerting.sh [SCENARIO...])
#   SCENARIO is `main` (default), `step250`, `step500`, `step1000`, `burst`, `series100`, `series1000`, `ref30` or `step` (the five before the last).
#   Each scenario gets a new database and a new server process.
# Environment (all optional):
#   DURATION=1800    steady state of `main`, in seconds (AL-L03 reads its last 20 minutes: use 1800 or more)
#   STEP_DURATION=300  steady state of each other scenario, in seconds
#   WARMUP=180       seconds after the creation of the alerts that the criteria skip
#   NOALERT=300      seconds of the reference run of the viewers with no alert (main only)
#   VIEWERS=52  REFRESH=30    the viewers of 16.16 that load the dashboard `load45` during `main`
#   PG_LOG=1         PostgreSQL logs each statement with its time, to find the time of the write of a run. 0 turns it off.
#   HUNE_BIN         the binary (default target/<triple>/release/hune, with the triple of ci_host_triple; build it with tests/ci/ci-lib.sh)
#   DOCKER, NODE     the docker command and the node command
#   CH_PORT=18423  PG_PORT=18432  HUNE_PORT=18480  OPS_PORT=18490  FAKE_PORT=18495   ports on 127.0.0.1
#   CH_TAG=26.8.34.13  PG_IMAGE   the images (tests/images.lock)
# Output: target/load/alerting/SCENARIO/ (configuration, logs, SCENARIO.json with the numbers, SCENARIO.txt).
# Exit code: 0 when all criteria of the scenarios pass, 1 when one fails, 2 for a set-up error.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
. "$root/tests/ci/ci-lib.sh"
docker=${DOCKER:-docker}
node=${NODE:-node}
duration=${DURATION:-1800}
step_duration=${STEP_DURATION:-300}
warmup=${WARMUP:-180}
noalert=${NOALERT:-300}
viewers=${VIEWERS:-52}
refresh=${REFRESH:-30}
pg_log=${PG_LOG:-1}
ch_port=${CH_PORT:-18423}
pg_port=${PG_PORT:-18432}
hune_port=${HUNE_PORT:-18480}
ops_port=${OPS_PORT:-18490}
fake_port=${FAKE_PORT:-18495}
tag=${CH_TAG:-26.8.34.13}
if [ -z "${PG_IMAGE:-}" ]; then
    PG_IMAGE=$(awk '$1 == "postgres-18" {print $2}' "$root/tests/images.lock")
fi
bin=${HUNE_BIN:-$root/$(ci_binary_path "$(ci_host_triple)" target release)}
work=$root/target/load/alerting
ch_name=hune-test-loadal-ch-$$
pg_name=hune-test-loadal-pg-$$
admin_user=hune_admin
admin_password=hune-test-admin-password
hune_pid=
status=0

[ "$#" -gt 0 ] || set -- main
scenarios=
for s in "$@"; do
    case $s in
    step) scenarios="$scenarios step250 step500 step1000 burst series100" ;;
    main | step250 | step500 | step1000 | burst | series100 | series1000 | ref30) scenarios="$scenarios $s" ;;
    *)
        echo "unknown scenario: $s" >&2
        exit 2
        ;;
    esac
done

stop_hune() {
    if [ -n "$hune_pid" ] && kill -0 "$hune_pid" 2>/dev/null; then
        kill -TERM "$hune_pid" 2>/dev/null || true
        i=0
        while kill -0 "$hune_pid" 2>/dev/null && [ "$i" -lt 60 ]; do
            sleep 1
            i=$((i + 1))
        done
        if kill -0 "$hune_pid" 2>/dev/null; then
            echo "hune did not stop after SIGTERM: SIGKILL" >&2
            kill -KILL "$hune_pid" 2>/dev/null || true
        fi
        stop_status=0
        wait "$hune_pid" 2>/dev/null || stop_status=$?
        echo "hune stopped with status $stop_status"
    fi
    hune_pid=
}

cleanup() {
    trap - EXIT INT TERM
    stop_hune
    "$docker" rm -f -v "$ch_name" "$pg_name" >/dev/null 2>&1 || true
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p "$work"
if [ ! -x "$bin" ]; then
    echo "the release binary is absent: $bin" >&2
    echo "build it with: . tests/ci/ci-lib.sh; ci_init; ci_build_binary \"\$(ci_host_triple)\" target release" >&2
    exit 2
fi

echo "== host: $(nproc) cores, load average before: $(cut -d' ' -f1-3 /proc/loadavg)"

echo "== ClickHouse $tag ($ch_name)"
"$docker" run -d --name "$ch_name" \
    -p "127.0.0.1:$ch_port:8123" \
    -e CLICKHOUSE_USER="$admin_user" -e CLICKHOUSE_PASSWORD="$admin_password" \
    -e CLICKHOUSE_DEFAULT_ACCESS_MANAGEMENT=1 \
    -v "$root/tests/fixtures/clickhouse/init.sql:/docker-entrypoint-initdb.d/init.sql:ro" \
    -v "$root/tests/fixtures/clickhouse/config.d/keepalive.xml:/etc/clickhouse-server/config.d/keepalive.xml:ro" \
    -v "$root/tests/load/config.d/limits.xml:/etc/clickhouse-server/config.d/limits.xml:ro" \
    "clickhouse/clickhouse-server:$tag" >/dev/null

echo "== PostgreSQL ($pg_name)"
pg_secret=$work/pg-admin.env
umask 077
printf 'POSTGRES_PASSWORD=%s\n' "$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')" >"$pg_secret"
pg_args=""
if [ "$pg_log" = 1 ]; then
    pg_args="-c log_min_duration_statement=0 -c log_parameter_max_length=0 -c log_line_prefix=%m_[%p]_%a_"
fi
# The data is on the disk of the host (no tmpfs, fsync on): the write rate of the state is the measure.
# shellcheck disable=SC2086
"$docker" run -d --name "$pg_name" -p "127.0.0.1:$pg_port:5432" --env-file "$pg_secret" \
    --log-opt max-size=4g "$PG_IMAGE" -c max_connections=100 $pg_args >/dev/null
umask 022

wait_for() {
    # wait_for SECONDS COMMAND...
    wf_max=$1
    shift
    wf_i=0
    while [ "$wf_i" -lt "$wf_max" ]; do
        if "$@" >/dev/null 2>&1; then return 0; fi
        wf_i=$((wf_i + 1))
        sleep 1
    done
    return 1
}

if ! wait_for 120 curl -fsS -u "$admin_user:$admin_password" "http://127.0.0.1:$ch_port/" -d 'SELECT count() FROM analytics.types_extra'; then
    echo "ClickHouse did not become ready" >&2
    "$docker" logs "$ch_name" 2>&1 | tail -20 >&2
    exit 2
fi
psql_admin() {
    "$docker" exec "$pg_name" psql -h 127.0.0.1 -U postgres -d "${2:-postgres}" -v ON_ERROR_STOP=1 -tAc "$1"
}
# The image starts a first temporary server for its init: wait for the final one on the TCP port.
if ! wait_for 120 psql_admin 'SELECT 1'; then
    echo "PostgreSQL did not become ready" >&2
    "$docker" logs "$pg_name" 2>&1 | tail -20 >&2
    exit 2
fi
sleep 3
wait_for 60 psql_admin 'SELECT 1' || exit 2

owner_pw=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
app_pw=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
psql_admin "CREATE ROLE hune_owner LOGIN PASSWORD '$owner_pw'" >/dev/null
psql_admin "CREATE ROLE hune_app LOGIN PASSWORD '$app_pw'" >/dev/null
secrets=$work/secrets
mkdir -p "$secrets"
chmod 700 "$secrets"
umask 077
printf '%s\n' hune_owner >"$secrets/owner-user"
printf '%s\n' "$owner_pw" >"$secrets/owner-password"
printf '%s\n' hune_app >"$secrets/app-user"
printf '%s\n' "$app_pw" >"$secrets/app-password"
printf '%s\n' hune-test-password >"$secrets/ch-password"
printf '%s\n' api_load-portal-key-0001 >"$secrets/portal-key"
printf '%s\n' load-webhook-secret-0001 >"$secrets/webhook-header"
umask 022

"$bin" print-reference --format hcl --profile local >"$work/reference.hcl"

for scenario in $scenarios; do
    dir=$work/$scenario
    rm -rf "$dir"
    mkdir -p "$dir/volume"
    db=load_$(printf '%s' "$scenario")
    psql_admin "CREATE DATABASE $db OWNER hune_owner" >/dev/null
    "$node" "$root/tests/load/gen.mjs" "$dir/volume" 45
    echo "== scenario $scenario: configuration"
    "$node" "$root/tests/load/alerting-config.mjs" \
        --reference "$work/reference.hcl" --out "$dir/hune.hcl" --secrets "$secrets" --seed "$dir/volume" \
        --listen "127.0.0.1:$hune_port" --ops "127.0.0.1:$ops_port" --ch-url "http://127.0.0.1:$ch_port" \
        --pg-port "$pg_port" --database "$db" --fake "http://127.0.0.1:$fake_port" \
        --max-concurrent $((viewers * 6 + 16))
    "$bin" print-config --config "$dir/hune.hcl" >"$dir/effective-config.txt" 2>&1 || {
        echo "the configuration is not valid:" >&2
        cat "$dir/effective-config.txt" >&2
        exit 2
    }
    "$bin" serve --config "$dir/hune.hcl" >"$dir/hune.log" 2>&1 &
    hune_pid=$!
    if ! wait_for 120 curl -fsS "http://127.0.0.1:$ops_port/readyz"; then
        echo "hune did not become ready" >&2
        tail -20 "$dir/hune.log" >&2
        exit 2
    fi
    case $scenario in
    main) sd=$duration ;;
    *) sd=$step_duration ;;
    esac
    rc=0
    "$node" "$root/tests/load/alerting.mjs" \
        --scenario "$scenario" --hune "http://127.0.0.1:$hune_port" --ops "http://127.0.0.1:$ops_port" \
        --clickhouse "http://127.0.0.1:$ch_port" --ch-admin-user "$admin_user" --ch-admin-password "$admin_password" \
        --ch-password-file "$secrets/ch-password" --pid "$hune_pid" --pg-container "$pg_name" --database "$db" \
        --fake-port "$fake_port" --out "$dir" --duration "$sd" --warmup "$warmup" --noalert "$noalert" \
        --viewers "$viewers" --refresh "$refresh" --pg-log "$pg_log" 2>&1 | tee "$dir/run.log" || true
    if ! grep -q "^result $scenario: PASS" "$dir/run.log"; then rc=1; fi
    [ "$rc" -eq 0 ] || status=1
    stop_hune
done

echo "== host: load average after: $(cut -d' ' -f1-3 /proc/loadavg)"
exit "$status"
