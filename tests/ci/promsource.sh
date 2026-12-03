#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `promsource` (16.9p, 16.17): the container tests of the Prometheus source on Prometheus 3.x and on VictoriaMetrics.
# Use: tests/ci/promsource.sh [--fixture-only] [--dev DIR] [--down DIR]
#   The job uses `docker run` on the default bridge of Docker. It makes no Docker network and no compose project. The
#   build of the tests starts at once, in the background, while the servers start. The script does these steps.
#   1. It makes the password (random, disposable) and the certificates under target/promsource-<run>/.
#   2. It starts these disposable containers in parallel. Each port is a free port of 127.0.0.1 (ci_free_port).
#      prom      The first Prometheus. The fixture backfill.om goes into its data folder with `promtool tsdb
#                create-blocks-from openmetrics` in the same image, before the start. It has no write route on.
#                The retention is 10 years. It scrapes itself and the fake exporter every 5 s.
#      exporter  An nginx with the network of `prom`. It serves the static file `metrics` as /metrics on the port 18081.
#      proxy     An nginx with the network of `prom`: a plain listener with an access log (PQ12) and a TLS listener with
#                basic authentication (PQ09). The certificate holds the name `localhost` only.
#      flags     The second Prometheus, with the four flags of 8d.11 on (PQ01, PQ13). It has no backfill.
#      stop      A third Prometheus with no backfill. The case PQ11 stops it and starts it again.
#      vm        VictoriaMetrics. The job imports the samples of backfill.om with POST /api/v1/import/prometheus.
#   3. It waits for each server (/-/ready, /health) and for the first scrape of `prom`.
#   4. It runs the self check of the fixture (tests/fixtures/prometheus-source/selfcheck.sh): the data, the flags, the
#      logins and the part "the contract alone" of the case PQ13, with plain curl and no code of Hune.
#   5. It runs the tests. They read the variables HUNE_TEST_PQS_* (listed below). Nothing else reads them: the program
#      of Hune has no such variable.
#   6. It removes the containers with `docker rm -f -v` (also in a trap, on exit or on a signal), and it prints a
#      list of the containers of the job that are still there (an empty list is the right result).
#
#   Where the tests are. Target `promsource*` of the crate hune-source (crates/hune-source/tests/promsource*.rs) and of
#   the crate hune (crates/hune/tests/promsource*.rs), the tests of the libraries hune-source and hune-core whose own
#   name starts with `pq` (the filter is `::pq`), and the ignored tests of the binary crate hune whose name starts with
#   `pq` (the server with the real client). A test name starts with its case id, for example `pq06_row_limit_is_exact`
#   is the case PQ06 (16.9p). The ignored tests need the servers. The other tests need none (the fake client of 8d.15).
#   The script reports each case PQ01 to PQ16 as PASS, FAIL or SKIP, and ends with the merge gate:
#     PASS                 a test with the id ran against the servers and passed.
#     PASS (no server)     only the tests with no server ran and passed (PQ01, PQ05, PQ06, PQ07, PQ09, PQ11 and PQ14
#                          have a part of this kind). The part that needs a server is not covered.
#     SKIP                 no test of that name exists: the case is skipped.
#   The case PQ13 has two parts. The part "the contract alone" is in the self check, and its failure is a FAIL of PQ13.
#   The part of the probe of the second Prometheus is a test. PQ13 is PASS when both ran and passed.
#   Option --fixture-only: start the servers, run the self check, run no test, remove the containers. It takes the
#   time of the start and of the self check.
#   Option --dev DIR: start the servers, run the self check, write DIR/env.sh (the variables for the tests, to source
#   with `.`), run no test and leave the containers up. Option --down DIR removes them. A developer uses these two to
#   run one test at a time. The folder DIR holds the password: keep it under target/.
#   Exit code: 0 only when each fixture check passes, each existing case passes, and the merge gate of
#   tests/ci/gate-cases.txt is met. A skipped case fails the job only when the gate requires it (milestone MPQ).
#
#   Variables for the tests: HUNE_TEST_PQS_PROM_URL (the first Prometheus, http://127.0.0.1:<port>),
#     _PROM_CONTAINER (its container: the case PQ11 does not stop it, see _STOP_*), _PROM_FLAGS_URL (the second
#     Prometheus, the four flags on), _PROM_TLS_URL (the TLS listener of the proxy, https://localhost:<port>; it goes to
#     the first Prometheus), _PROM_TLS_CA (the file of the CA that signed the certificate), _PROM_TLS_WRONG_CA (a CA
#     that signed nothing), _PROM_TLS_USER, _PROM_TLS_PASSWORD, _PROXY_URL (the plain listener of the proxy, in front of
#     the first Prometheus), _PROXY_LOG (the file of its access log, the format is in nginx-proxy.conf), _VM_URL
#     (VictoriaMetrics), _STOP_URL and _STOP_CONTAINER (the Prometheus that PQ11 stops and starts again: no other test
#     uses it), _DOCKER (the docker command), _BACKFILL_START (1794211200, the time of the first sample of the
#     backfill, in seconds). The certificate has the name `localhost` only: a connection to 127.0.0.1 fails the name
#     check (PQ09). The backfill has no time after 1794213000 (README.md of the fixture lists the families).
#   Variables of the script: DOCKER (default `docker`), HUNE_PQS_NO_PULL=1 (never pull an image; when the image of
#     tests/images.lock is not in the local cache, use the local tag of the line without the digest and print a
#     warning. For a run with no network), HUNE_PQS_NAME_PREFIX (the prefix of the container names, default
#     hune-promsource-<pid>; a developer sets another one), HUNE_PQS_CARGO_ARGS (more arguments for each `cargo test`,
#     for example --offline).
#   The script reads no registry unless an image is missing from the cache. It never pushes (16.18).
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init

DOCKER=${DOCKER:-docker}
DEV_DIR=""
DOWN_DIR=""
FIXTURE_ONLY=0
while [ $# -gt 0 ]; do
    case $1 in
    --fixture-only) FIXTURE_ONLY=1; shift ;;
    --dev) DEV_DIR=${2:?--dev needs a folder}; shift 2 ;;
    --down) DOWN_DIR=${2:?--down needs a folder}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) ci_die "unknown option: $1" ;;
    esac
done

RUN=$$
FIXTURE="$ROOT/tests/fixtures/prometheus-source"
T0=1794211200

# remove_containers PREFIX : remove each container whose name starts with PREFIX-, with its volumes.
remove_containers() {
    rc_ids=$("$DOCKER" ps -aq --filter "name=^$1-" 2>/dev/null || true)
    if [ -n "$rc_ids" ]; then
        # shellcheck disable=SC2086
        "$DOCKER" rm -f -v $rc_ids >/dev/null 2>&1 || true
    fi
}

if [ -n "$DOWN_DIR" ]; then
    [ -r "$DOWN_DIR/prefix" ] || ci_die "$DOWN_DIR/prefix is not readable"
    remove_containers "$(cat "$DOWN_DIR/prefix")"
    rm -rf "$DOWN_DIR"
    echo "promsource: containers of $DOWN_DIR removed"
    exit 0
fi

PREFIX=${HUNE_PQS_NAME_PREFIX:-hune-promsource-$RUN}
if [ -n "$DEV_DIR" ]; then
    mkdir -p "$DEV_DIR"
    BASE=$(cd "$DEV_DIR" && pwd)
    printf '%s\n' "$PREFIX" >"$BASE/prefix.tmp"
    mv "$BASE/prefix.tmp" "$BASE/prefix"
else
    BASE="$ROOT/target/promsource-$RUN"
fi
LOG="$ROOT/target/ci-promsource.log"
mkdir -p "$ROOT/target"
umask 077
mkdir -p "$BASE"
: >"$LOG"

cleanup() {
    remove_containers "$PREFIX"
    left=$("$DOCKER" ps -a --format '{{.Names}}' --filter "name=^$PREFIX-" 2>/dev/null || true)
    if [ -n "$left" ]; then
        echo "promsource: containers still there: $left" >&2
    fi
    if [ -z "$DEV_DIR" ]; then
        rm -rf "$BASE"
    fi
}
trap cleanup EXIT INT TERM

# image_for NAME : print the image to run. The line NAME of tests/images.lock is the rule.
image_for() {
    ref=$(ci_lock_ref "$1" 2>/dev/null)
    if "$DOCKER" image inspect "$ref" >/dev/null 2>&1; then
        printf '%s\n' "$ref"
        return 0
    fi
    if [ "${HUNE_PQS_NO_PULL:-0}" != 1 ]; then
        printf '%s\n' "$ref"
        return 0
    fi
    tag=${ref%@*}
    if "$DOCKER" image inspect "$tag" >/dev/null 2>&1; then
        ci_warn "image $ref is not in the local cache and HUNE_PQS_NO_PULL=1: using $tag (not the pinned digest)"
        printf '%s\n' "$tag"
        return 0
    fi
    ci_die "no image for $1: $ref is not in the local cache and $tag is absent"
}

# free_port : set FP to a free port of 127.0.0.1 (ci_free_port reserves it, so no other job takes it).
free_port() {
    FP=$(ci_free_port)
}

secret() {
    openssl rand -hex 16
}

# One CA, one server certificate for the name `localhost` only (no IP address, so the name check fails for
# 127.0.0.1), and a second CA that signed nothing. The file htpasswd holds the login of the TLS listener: the scheme
# {SHA} is the base64 of the SHA-1 of the password. nginx reads it. The files hold test values only.
make_tls() {
    tls=$1
    mkdir -p "$tls"
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$tls/ca.key" -out "$tls/ca.pem" -days 2 \
        -subj "/CN=hune-test-ca" >/dev/null 2>&1
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$tls/wrong-ca.key" -out "$tls/wrong-ca.pem" -days 2 \
        -subj "/CN=hune-test-wrong-ca" >/dev/null 2>&1
    openssl req -newkey rsa:2048 -nodes -keyout "$tls/server.key" -out "$tls/server.csr" \
        -subj "/CN=localhost" >/dev/null 2>&1
    printf 'subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n' >"$tls/server.ext"
    openssl x509 -req -in "$tls/server.csr" -CA "$tls/ca.pem" -CAkey "$tls/ca.key" -CAcreateserial \
        -out "$tls/server.crt" -days 2 -extfile "$tls/server.ext" >/dev/null 2>&1
    sha=$(printf '%s' "$PQS_PASSWORD" | openssl dgst -sha1 -binary | openssl base64)
    printf '%s:{SHA}%s\n' "$PQS_USER" "$sha" >"$tls/htpasswd"
    # The containers read the files as another user. They hold test keys only.
    chmod 755 "$tls"
    chmod 644 "$tls"/*
}

# wait_http URL SECONDS : wait until the URL answers with a status 2xx.
wait_http() {
    wh_end=$(($(date +%s) + $2))
    while ! curl -fsS -o /dev/null --max-time 2 "$1" >/dev/null 2>&1; do
        if [ "$(date +%s)" -ge "$wh_end" ]; then
            return 1
        fi
        sleep 0.3
    done
}

U="$(id -u):$(id -g)"

# backfill IMAGE DATA : write the blocks of backfill.om to the data folder, with promtool of the same image.
backfill() {
    "$DOCKER" run --rm --name "$PREFIX-promtool-$(basename "$(dirname "$2")")" --user "$U" --entrypoint promtool \
        -v "$FIXTURE/backfill.om:/in/backfill.om:ro" -v "$2:/data" "$1" \
        tsdb create-blocks-from openmetrics /in/backfill.om /data
}

# start_prom : the first Prometheus with its exporter and its proxy.
start_prom() {
    mkdir -p "$BASE/prom/data" "$BASE/prom/logs"
    : >"$BASE/prom/logs/access.log"
    chmod 666 "$BASE/prom/logs/access.log"
    chmod 777 "$BASE/prom/logs"
    backfill "$IMAGE_PROM" "$BASE/prom/data"
    "$DOCKER" run -d --name "$PREFIX-prom" --user "$U" \
        -p "127.0.0.1:$PORT_PROM:9090" -p "127.0.0.1:$PORT_PROXY:8080" -p "127.0.0.1:$PORT_TLS:8443" \
        -v "$FIXTURE/prometheus.yml:/etc/prometheus/prometheus.yml:ro" -v "$BASE/prom/data:/data" \
        "$IMAGE_PROM" --config.file=/etc/prometheus/prometheus.yml --storage.tsdb.path=/data \
        --storage.tsdb.retention.time=10y
    "$DOCKER" run -d --name "$PREFIX-exporter" --network "container:$PREFIX-prom" \
        -v "$FIXTURE/nginx-exporter.conf:/etc/nginx/nginx.conf:ro" -v "$FIXTURE/metrics:/srv/metrics:ro" "$IMAGE_NGINX"
    "$DOCKER" run -d --name "$PREFIX-proxy" --network "container:$PREFIX-prom" \
        -v "$FIXTURE/nginx-proxy.conf:/etc/nginx/nginx.conf:ro" -v "$BASE/tls:/tls:ro" \
        -v "$BASE/prom/logs:/logs" "$IMAGE_NGINX"
    wait_http "http://127.0.0.1:$PORT_PROM/-/ready" 60
    wait_http "http://127.0.0.1:$PORT_PROXY/-/ready" 60
}

# start_plain NAME PORT [FLAG]... : a Prometheus with no backfill that scrapes itself only.
start_plain() {
    sp_name=$1
    sp_port=$2
    shift 2
    mkdir -p "$BASE/$sp_name/data"
    "$DOCKER" run -d --name "$PREFIX-$sp_name" --user "$U" -p "127.0.0.1:$sp_port:9090" \
        -v "$FIXTURE/prometheus-self.yml:/etc/prometheus/prometheus.yml:ro" -v "$BASE/$sp_name/data:/data" \
        "$IMAGE_PROM" --config.file=/etc/prometheus/prometheus.yml --storage.tsdb.path=/data \
        --storage.tsdb.retention.time=10y "$@"
    wait_http "http://127.0.0.1:$sp_port/-/ready" 60
}

# vm_lines : the samples of the backfill in the text format of Prometheus with the time in milliseconds (the format of
# the import of VictoriaMetrics), then 60 live samples of the series that the first Prometheus scrapes (5 s apart, the
# last one now), so that the labels `job` and `instance` exist on both servers.
vm_lines() {
    grep -v '^#' "$FIXTURE/backfill.om" | sed 's/ [0-9][0-9]*$/&000/'
    now=$(date +%s)
    i=0
    while [ "$i" -lt 60 ]; do
        ts=$(((now - 5 * i) * 1000))
        printf 'up{job="prometheus",instance="localhost:9090"} 1 %s\nup{job="fake",instance="localhost:18081"} 1 %s\n' "$ts" "$ts"
        grep -v '^#' "$FIXTURE/metrics" | sed "s/}\\(.*\\)\$/,job=\"fake\",instance=\"localhost:18081\"}\\1 $ts/"
        i=$((i + 1))
    done
}

# start_vm : VictoriaMetrics with the samples of the backfill.
start_vm() {
    mkdir -p "$BASE/vm/data"
    "$DOCKER" run -d --name "$PREFIX-vm" --user "$U" -p "127.0.0.1:$PORT_VM:8428" -v "$BASE/vm/data:/vmdata" \
        "$IMAGE_VM" -storageDataPath=/vmdata -retentionPeriod=10y
    wait_http "http://127.0.0.1:$PORT_VM/health" 60
    vm_lines >"$BASE/vm/import.txt"
    curl -fsS --max-time 60 --data-binary "@$BASE/vm/import.txt" \
        "http://127.0.0.1:$PORT_VM/api/v1/import/prometheus"
    curl -fsS --max-time 20 -o /dev/null "http://127.0.0.1:$PORT_VM/internal/force_flush"
}

# wait_scrape : wait until the first Prometheus has scraped itself and the exporter (the series `up` of both jobs).
wait_scrape() {
    ws_end=$(($(date +%s) + 60))
    while :; do
        ws_out=$(curl -sS --max-time 5 --data-urlencode 'query=count(up == 1)' "http://127.0.0.1:$PORT_PROM/api/v1/query" 2>/dev/null || true)
        case $ws_out in *'"value":['*',"2"]'*) return 0 ;; esac
        [ "$(date +%s)" -lt "$ws_end" ] || return 1
        sleep 0.5
    done
}

# --- The tests (step 5) ---

# integration_targets : print the crate and the target of each test file that is named promsource*.
integration_targets() {
    for f in "$ROOT"/crates/hune-source/tests/promsource*.rs; do
        [ -e "$f" ] && printf 'hune-source:%s\n' "$(basename "$f" .rs)"
    done
    for f in "$ROOT"/crates/hune/tests/promsource*.rs; do
        [ -e "$f" ] && printf 'hune:%s\n' "$(basename "$f" .rs)"
    done
    return 0
}

# run_tests SERVERLOG NOSERVERLOG : run every test that exists. The tests that need a server write to the first log,
# the tests with no server write to the second one. Returns 0 when each run ended well.
run_tests() {
    rt_log=$1
    rt_nolog=$2
    rt_rc=0
    : >"$rt_log"
    : >"$rt_nolog"
    for rt_pair in $(integration_targets); do
        rt_crate=${rt_pair%%:*}
        rt_target=${rt_pair#*:}
        echo "-- cargo test -p $rt_crate --test $rt_target" >>"$rt_log"
        # shellcheck disable=SC2086
        cargo test -p "$rt_crate" --locked ${HUNE_PQS_CARGO_ARGS:-} ${RT_NORUN:-} --test "$rt_target" -- --include-ignored --test-threads=4 \
            >>"$rt_log" 2>&1 || rt_rc=1
    done
    # The filter `::pq` selects the tests whose own name starts with `pq`. The ignored ones need the servers.
    echo "-- cargo test -p hune-source --lib (ignored tests named pq*)" >>"$rt_log"
    # shellcheck disable=SC2086
    cargo test -p hune-source --locked ${HUNE_PQS_CARGO_ARGS:-} ${RT_NORUN:-} --lib -- --ignored ::pq --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    # The tests of the server with the real client are in the binary crate `hune`.
    echo "-- cargo test -p hune --bin hune (ignored tests named pq*)" >>"$rt_log"
    # shellcheck disable=SC2086
    cargo test -p hune --locked ${HUNE_PQS_CARGO_ARGS:-} ${RT_NORUN:-} --bin hune -- --ignored ::pq --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    echo "-- cargo test -p hune-source --lib (tests named pq* with no server)" >>"$rt_nolog"
    # shellcheck disable=SC2086
    cargo test -p hune-source --locked ${HUNE_PQS_CARGO_ARGS:-} ${RT_NORUN:-} --lib -- ::pq --test-threads=4 >>"$rt_nolog" 2>&1 || rt_rc=1
    echo "-- cargo test -p hune-core --lib (tests named pq* with no server)" >>"$rt_nolog"
    # shellcheck disable=SC2086
    cargo test -p hune-core --locked ${HUNE_PQS_CARGO_ARGS:-} ${RT_NORUN:-} --lib -- ::pq --test-threads=4 >>"$rt_nolog" 2>&1 || rt_rc=1
    # The vectors of the engine and of the decoder: the files of the tests of hune-core whose names start with `pq`.
    echo "-- cargo test -p hune-core --test prom_expand --test prom_frames (tests named pq*)" >>"$rt_nolog"
    # shellcheck disable=SC2086
    cargo test -p hune-core --locked ${HUNE_PQS_CARGO_ARGS:-} ${RT_NORUN:-} --test prom_expand --test prom_frames -- pq \
        --test-threads=4 >>"$rt_nolog" 2>&1 || rt_rc=1
    return "$rt_rc"
}

# case_report SERVERLOG NOSERVERLOG SELF13 : print the state of PQ01 to PQ16. Sets CASE_FAILED and CASE_PASSED.
# SELF13 is 1 when the checks FP13* of the self check passed and 0 when one failed.
case_report() {
    cr_log=$1
    cr_nolog=$2
    cr_self=$3
    cr_ok=$(ci_cases_in_log "$cr_log" ok | grep '^PQ' || true)
    cr_fail=$( (ci_cases_in_log "$cr_log" FAILED; ci_cases_in_log "$cr_nolog" FAILED) | grep '^PQ' || true)
    cr_nook=$(ci_cases_in_log "$cr_nolog" ok | grep '^PQ' || true)
    cr_pass_n=0
    cr_fail_n=0
    cr_none_n=0
    cr_part_n=0
    cr_i=1
    while [ "$cr_i" -le 16 ]; do
        cr_id=$(printf 'PQ%02d' "$cr_i")
        if [ "$cr_id" = PQ13 ] && [ "$cr_self" != 1 ]; then
            echo "  $cr_id  FAIL (the contract alone: a check FP13 of the self check failed)"
            cr_fail_n=$((cr_fail_n + 1))
        elif printf '%s\n' "$cr_fail" | grep -qx "$cr_id"; then
            echo "  $cr_id  FAIL"
            cr_fail_n=$((cr_fail_n + 1))
        elif printf '%s\n' "$cr_ok" | grep -qx "$cr_id"; then
            echo "  $cr_id  PASS"
            cr_pass_n=$((cr_pass_n + 1))
        elif printf '%s\n' "$cr_nook" | grep -qx "$cr_id"; then
            echo "  $cr_id  PASS (no server: only the part with no server ran)"
            cr_part_n=$((cr_part_n + 1))
        elif [ "$cr_id" = PQ13 ]; then
            echo "  $cr_id  SKIP (the contract alone passed; no test of the probe part exists)"
            cr_none_n=$((cr_none_n + 1))
        else
            echo "  $cr_id  SKIP (no test with this case id exists)"
            cr_none_n=$((cr_none_n + 1))
        fi
        cr_i=$((cr_i + 1))
    done
    echo "  summary: $cr_pass_n PASS, $cr_part_n PASS (no server), $cr_fail_n FAIL, $cr_none_n SKIP of 16 cases"
    CASE_FAILED=$cr_fail_n
    CASE_PASSED=$cr_pass_n
}

status=0
t_start=$(date +%s)

PQS_USER=hune_ro
PQS_PASSWORD=$(secret)
free_port
PORT_PROM=$FP
free_port
PORT_PROXY=$FP
free_port
PORT_TLS=$FP
free_port
PORT_FLAGS=$FP
free_port
PORT_STOP=$FP
free_port
PORT_VM=$FP
IMAGE_PROM=$(image_for prometheus)
IMAGE_VM=$(image_for victoria-metrics)
IMAGE_NGINX=$(image_for nginx)
for f in selfcheck.sh; do
    [ -x "$FIXTURE/$f" ] || ci_die "tests/fixtures/prometheus-source/$f is not executable"
done
make_tls "$BASE/tls"

# The build of the tests starts first, in the background, so the compile runs while the servers start. A run with
# --dev or --fixture-only runs no test, so it builds nothing.
prebuild_pid=""
if [ -z "$DEV_DIR" ] && [ "$FIXTURE_ONLY" -eq 0 ]; then
    # Install the toolchain of rust-toolchain.toml once, before the cargo runs start together:
    # two installs of a rustup component at the same time conflict.
    cargo --version >/dev/null || { echo "error: cargo does not start" >&2; exit 1; }
    RT_NORUN=--no-run run_tests "$BASE/prebuild.log" "$BASE/prebuild-nosrv.log" >/dev/null 2>&1 &
    prebuild_pid=$!
fi

echo "== servers (prefix $PREFIX)"
pids=""
names=""
for what in prom flags stop vm; do
    case $what in
    prom) (start_prom) >"$BASE/start-prom.log" 2>&1 & ;;
    flags)
        (start_plain flags "$PORT_FLAGS" --web.enable-admin-api --web.enable-lifecycle \
            --web.enable-remote-write-receiver --web.enable-otlp-receiver) >"$BASE/start-flags.log" 2>&1 &
        ;;
    stop) (start_plain stop "$PORT_STOP") >"$BASE/start-stop.log" 2>&1 & ;;
    vm) (start_vm) >"$BASE/start-vm.log" 2>&1 & ;;
    esac
    pids="$pids $!"
    names="$names $what"
done
set -- $names
for p in $pids; do
    what=$1
    shift
    if ! wait "$p"; then
        echo "error: the start of $what failed" >&2
        tail -n 30 "$BASE/start-$what.log" >&2
        for c in $("$DOCKER" ps -a --format '{{.Names}}' --filter "name=^$PREFIX-"); do
            echo "-- logs of $c" >&2
            "$DOCKER" logs --tail 15 "$c" >&2 2>&1 || true
        done
        exit 1
    fi
done
if ! wait_scrape; then
    echo "error: the first Prometheus did not scrape its two targets in 60 s" >&2
    exit 1
fi
t_up=$(date +%s)
echo "-- servers are up ($((t_up - t_start)) s)"

echo "-- fixture check"
self_rc=0
PQS_TLS_PASSWORD=$PQS_PASSWORD PQS_GENERATE="$BASE/gen-check.om" "$FIXTURE/selfcheck.sh" \
    --prom "http://127.0.0.1:$PORT_PROM" --flags-prom "http://127.0.0.1:$PORT_FLAGS" \
    --stop-prom "http://127.0.0.1:$PORT_STOP" --vm "http://127.0.0.1:$PORT_VM" \
    --tls-url "https://localhost:$PORT_TLS" --tls-ca "$BASE/tls/ca.pem" --tls-wrong-ca "$BASE/tls/wrong-ca.pem" \
    --tls-user "$PQS_USER" --proxy-url "http://127.0.0.1:$PORT_PROXY" --proxy-log "$BASE/prom/logs/access.log" \
    >"$BASE/self.log" 2>&1 || self_rc=1
t_self=$(date +%s)
echo "   $(grep -c '^ok' "$BASE/self.log") ok, $(tail -n 1 "$BASE/self.log") (self check: $((t_self - t_up)) s)"
grep -E '^FAIL' "$BASE/self.log" || true
[ "$self_rc" -eq 0 ] || status=1
self13=1
if grep -E '^FAIL +FP13' "$BASE/self.log" >/dev/null || ! grep -qE '^ok +FP13' "$BASE/self.log"; then
    self13=0
fi

export HUNE_TEST_PQS_PROM_URL="http://127.0.0.1:$PORT_PROM"
export HUNE_TEST_PQS_PROM_CONTAINER="$PREFIX-prom"
export HUNE_TEST_PQS_PROM_FLAGS_URL="http://127.0.0.1:$PORT_FLAGS"
export HUNE_TEST_PQS_PROM_TLS_URL="https://localhost:$PORT_TLS"
export HUNE_TEST_PQS_PROM_TLS_CA="$BASE/tls/ca.pem"
export HUNE_TEST_PQS_PROM_TLS_WRONG_CA="$BASE/tls/wrong-ca.pem"
export HUNE_TEST_PQS_PROM_TLS_USER="$PQS_USER"
export HUNE_TEST_PQS_PROM_TLS_PASSWORD="$PQS_PASSWORD"
export HUNE_TEST_PQS_PROXY_URL="http://127.0.0.1:$PORT_PROXY"
export HUNE_TEST_PQS_PROXY_LOG="$BASE/prom/logs/access.log"
export HUNE_TEST_PQS_VM_URL="http://127.0.0.1:$PORT_VM"
export HUNE_TEST_PQS_STOP_URL="http://127.0.0.1:$PORT_STOP"
export HUNE_TEST_PQS_STOP_CONTAINER="$PREFIX-stop"
export HUNE_TEST_PQS_DOCKER="$DOCKER"
export HUNE_TEST_PQS_BACKFILL_START="$T0"

if [ -n "$DEV_DIR" ]; then
    # The tests are the work of the developer: write the variables and leave the containers up.
    {
        echo "# Variables of the tests of the job promsource. Source this file with the shell command ."
        env | grep '^HUNE_TEST_PQS_' | awk '{
            k = $0; sub(/=.*/, "", k); v = substr($0, length(k) + 2); gsub("\047", "\047\\\047\047", v)
            print "export " k "=\047" v "\047"
        }'
    } >"$BASE/env.sh"
    echo "promsource: the servers are up; the variables are in $BASE/env.sh; remove them with --down $BASE"
    trap - EXIT INT TERM
    exit "$status"
fi

if [ "$FIXTURE_ONLY" -eq 1 ]; then
    if [ "$status" -eq 0 ]; then echo "promsource: fixture ok"; else echo "promsource: fixture FAILED"; fi
    exit "$status"
fi

run_rc=0
run_tests "$BASE/run.log" "$BASE/run-nosrv.log" || run_rc=1
[ -z "$prebuild_pid" ] || wait "$prebuild_pid" || true
t_tests=$(date +%s)
echo "-- cases (tests: $((t_tests - t_self)) s)"
CASE_FAILED=0
case_report "$BASE/run.log" "$BASE/run-nosrv.log" "$self13"
[ "${CASE_FAILED:-0}" -eq 0 ] || ci_show_failures "$BASE/run.log" "$BASE/run-nosrv.log"
[ "$CASE_FAILED" -eq 0 ] || status=1
# The merge gate: a required case that failed or did not run fails the job. A failed part "the contract alone" of the
# case PQ13 has no cargo test: the self check gives its line.
{
    cat "$BASE/run.log" "$BASE/run-nosrv.log"
    if [ "$self13" != 1 ]; then
        echo "test selfcheck::pq13_contract_alone ... FAILED"
    fi
} >"$BASE/run-all.log"
ci_gate_evaluate promsource "$BASE/run-all.log" "$run_rc" || status=1
if [ "$run_rc" -ne 0 ] && [ "$CASE_FAILED" -eq 0 ]; then
    echo "error: a test run failed with no failed case (build error or a test that is not a case)" >&2
    tail -n 30 "$BASE/run.log" >&2
    status=1
fi
cat "$BASE/run.log" "$BASE/run-nosrv.log" >>"$LOG"

if [ "$status" -eq 0 ]; then
    echo "promsource: ok ($(($(date +%s) - t_start)) s)"
else
    echo "promsource: FAILED ($(($(date +%s) - t_start)) s)"
fi
exit "$status"
