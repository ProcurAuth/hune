#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `kafkasource` (16.9c, 16.17): the container tests of the Kafka source on Apache Kafka 4 and on Redpanda.
# Use: tests/ci/kafkasource.sh [--brokers "kafka redpanda"]
#   The two brokers run at the same time, each one in its own compose project with its own ports and output. The
#   build of the tests starts at once, in the background. For each broker, the script does these steps.
#   1. It makes the passwords (random, disposable) and the certificates under target/kafkasource-<run>/.
#   2. It starts two disposable containers from tests/compose/kafkasource.yaml, on 127.0.0.1 only: the broker (one node,
#      a listener with SASL and TLS, a listener with SASL and no TLS, ACLs on, automatic topic creation off) and a
#      container with the tools of the other image. Each port is a free port of 127.0.0.1, taken at start (ci_free_port).
#   3. It applies the fixture (tests/fixtures/kafka-source/apply.sh): the users, the ACLs, the topics and the data.
#   4. It runs the self check of the fixture (tests/fixtures/kafka-source/selfcheck.sh): the counts, the logins and the
#      account alone of 8c.14 (the case KF13, with plain clients of the images and no code of Hune).
#   5. It runs the tests of the Kafka source. The server tests run with `cargo test -- --include-ignored`. The
#      connection comes to the tests in the variables HUNE_TEST_KFS_* (listed below). Nothing else reads them: the
#      program has no such variable.
#   6. It removes the containers with `docker rm -f -v` (also in a trap, on exit or on a signal).
#
#   Where the tests are. Target `kafkasource*` of the crate hune-source (crates/hune-source/tests/kafkasource*.rs),
#   target `kafkasource*` of the crate hune (crates/hune/tests/kafkasource*.rs), the tests of the library hune-source
#   whose own name starts with `kf` (the filter is `::kf`), and the ignored tests of the binary crate hune whose name
#   starts with `kf` (the server with the real client). A test name starts with its case id, for example
#   `kf06_row_limit_is_exact` is the case KF06 (16.9c). The library tests run twice: the ignored tests need a
#   broker, the others need none (the fake client of 8c.17).
#   The script reports each case KF01 to KF20 as PASS, FAIL or SKIP, and ends with a summary of each broker:
#     PASS                 a test with the id ran against a broker and passed.
#     PASS (no broker)     only the tests with no broker ran and passed (KF01, KF03, KF04, KF07, KF09, KF12, KF14, KF15
#                          have a part of this kind). The part that needs a broker is not covered.
#     PASS (self check)    the case KF13: the checks FK13* of the self check passed.
#     SKIP                 no test of that name exists: the case is skipped.
#   Option --dev DIR: start the first broker of the list, apply the fixture, write DIR/env.sh (the variables for the
#   tests, to source with `.`), run no test and leave the containers up. Option --down DIR removes them. A developer
#   uses these two to run one test at a time. The folder DIR holds the passwords: keep it under target/.
#   Exit code: 0 only when each fixture check passes, each existing case passes, and the merge gate of
#   tests/ci/gate-cases.txt is met. A skipped case fails the job only when the gate requires it (milestone MKF).
#
#   Variables for the tests (set for each broker): HUNE_TEST_KFS_BROKER (kafka or redpanda), _HOST (localhost, the
#     name of the certificate), _IP (127.0.0.1), _TLS_PORT (SASL and TLS), _PLAIN_PORT (SASL and no TLS), _ADMIN_USER
#     (admin, a super user), _ADMIN_PASSWORD, _RO_USER (hune_ro: SCRAM-SHA-512 and PLAIN), _RO_PASSWORD, _RO_MECHANISMS
#     (the mechanisms of hune_ro: Apache Kafka "scram-sha-512 scram-sha-256 plain", Redpanda "scram-sha-512 plain"),
#     _RO256_USER (hune_ro256: SCRAM-SHA-256 and PLAIN, the same ACLs), _RO256_PASSWORD, _BAD_USERS (a list
#     "user:check ..." of the deviant users, for example hune_bad_write:K2), _BAD_PASSWORD (the password of each deviant
#     user), _CA_FILE, _WRONG_CA_FILE, _TOPICS (the topics of the key `topics`: each topic except secret), _SECRET_TOPIC
#     (secret), _ORDERS_TOPIC (orders: 3 partitions, 3,000 records), _BYTES_TOPIC, _BIG_TOPIC (one record of
#     _BIG_BYTES), _LOGTIME_TOPIC, _TXN_TOPIC, _SCAN_TOPIC (scan3m: _SCAN_RECORDS records in 1 partition),
#     _CODEC_TOPICS (codec-none codec-gzip codec-snappy codec-lz4 codec-zstd), _GROUPS (g1 g2), _GROUP_COMMITTED (g1:
#     1,000 committed offsets on orders), _GROUP_EMPTY (g2: no commit), _DOCKER (the docker command), _CONTAINER (the
#     broker container, for the stop and start of KF11 and the commands of the administrator), _TOOLS_CONTAINER (the
#     container of the other image), _COMPOSE_PROJECT, _SERVICE (kafka or redpanda), _FIXTURE_DIR_IN_CONTAINER
#     (/fixtures: the scripts kt.sh and rp.sh run a Kafka tool or rpk with a login; see their headers).
#     The certificate has the name `localhost` only: a connection to _IP fails the name check (KF10).
#   Variables of the script: DOCKER (default `docker`), HUNE_KF_BROKERS (default "kafka redpanda"),
#     HUNE_KFS_NO_PULL=1 (never pull an image; when the image of tests/images.lock is not in the local cache, use the
#     local tag of the line without the digest and print a warning. For a run with no network.)
#   The script reads no registry unless an image is missing from the cache. It never pushes (16.18).
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init

DOCKER=${DOCKER:-docker}
BROKERS=${HUNE_KF_BROKERS:-"kafka redpanda"}
DEV_DIR=""
DOWN_DIR=""
while [ $# -gt 0 ]; do
    case $1 in
    --brokers) BROKERS=${2:?--brokers needs a value}; shift 2 ;;
    --dev) DEV_DIR=${2:?--dev needs a folder}; shift 2 ;;
    --down) DOWN_DIR=${2:?--down needs a folder}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) ci_die "unknown option: $1" ;;
    esac
done
for b in $BROKERS; do
    case $b in kafka | redpanda) ;; *) ci_die "unsupported broker '$b' (use kafka or redpanda)" ;; esac
done

RUN=$$
COMPOSE_FILE="$ROOT/tests/compose/kafkasource.yaml"
FIXTURE="$ROOT/tests/fixtures/kafka-source"

# remove_project PROJECT : remove the containers of a compose project, with their volumes.
remove_project() {
    "$DOCKER" compose -p "$1" -f "$COMPOSE_FILE" down -v --remove-orphans >/dev/null 2>&1 || true
    # The same by label, in case compose did not know a container.
    for c in $("$DOCKER" ps -aq --filter "label=com.docker.compose.project=$1" 2>/dev/null || true); do
        "$DOCKER" rm -f -v "$c" >/dev/null 2>&1 || true
    done
    # A run of --down has no variables for the compose file, so compose cannot remove the network. Do it by label.
    for n in $("$DOCKER" network ls -q --filter "label=com.docker.compose.project=$1" 2>/dev/null || true); do
        "$DOCKER" network rm "$n" >/dev/null 2>&1 || true
    done
}

if [ -n "$DOWN_DIR" ]; then
    # The project of the broker is in the file that --dev wrote.
    [ -r "$DOWN_DIR/project" ] || ci_die "$DOWN_DIR/project is not readable"
    remove_project "$(cat "$DOWN_DIR/project")"
    rm -rf "$DOWN_DIR"
    echo "kafkasource: containers of $DOWN_DIR removed"
    exit 0
fi

if [ -n "$DEV_DIR" ]; then
    mkdir -p "$DEV_DIR"
    BASE=$(cd "$DEV_DIR" && pwd)
    PROJECT="hune-kafkadev-$RUN"
    printf '%s\n' "$PROJECT" >"$BASE/project.tmp"
    mv "$BASE/project.tmp" "$BASE/project"
else
    BASE="$ROOT/target/kafkasource-$RUN"
    PROJECT="hune-kafkasource-$RUN"
fi
LOG="$ROOT/target/ci-kafkasource.log"
mkdir -p "$ROOT/target"
umask 077
mkdir -p "$BASE"
: >"$LOG"

# project_of BROKER : the compose project of a broker. A run with --dev has one project, the one that --down removes.
project_of() {
    if [ -n "$DEV_DIR" ]; then
        printf '%s\n' "$PROJECT"
    else
        printf '%s-%s\n' "$PROJECT" "$1"
    fi
}

cleanup() {
    remove_project "$PROJECT"
    for b in $BROKERS; do
        remove_project "$(project_of "$b")"
    done
    if [ -z "$DEV_DIR" ]; then
        rm -rf "$BASE"
    fi
    ci_net_release
}
trap cleanup EXIT INT TERM

# free_port : set FP to a free port of 127.0.0.1 (ci_free_port reserves it, so no other job takes it).
# The function does not run in a subshell: the callers read FP.
free_port() {
    FP=$(ci_free_port)
}

secret() {
    openssl rand -hex 16
}

# One CA, one server certificate for the name `localhost` only (no IP address, so the name check fails for
# 127.0.0.1), and a second CA that signed nothing.
make_certs() {
    tls=$1
    mkdir -p "$tls"
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$tls/ca.key" -out "$tls/ca.pem" -days 2 \
        -subj "/CN=hune-test-ca" >/dev/null 2>&1
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$tls/wrong-ca.key" -out "$tls/wrong-ca.pem" -days 2 \
        -subj "/CN=hune-test-wrong-ca" >/dev/null 2>&1
    openssl req -newkey rsa:2048 -nodes -keyout "$tls/server.key" -out "$tls/server.csr" \
        -subj "/CN=localhost" >/dev/null 2>&1
    printf 'subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth,clientAuth\n' \
        >"$tls/server.ext"
    openssl x509 -req -in "$tls/server.csr" -CA "$tls/ca.pem" -CAkey "$tls/ca.key" -CAcreateserial \
        -out "$tls/server.crt" -days 2 -extfile "$tls/server.ext" >/dev/null 2>&1
    cat "$tls/server.key" "$tls/server.crt" >"$tls/server.pem"
    # The containers read the files as another user. They hold test keys only.
    chmod 755 "$tls"
    chmod 644 "$tls"/*
}

# image_for NAME : print the image to run. The line NAME of tests/images.lock is the rule.
image_for() {
    ref=$(ci_lock_ref "$1" 2>/dev/null)
    if "$DOCKER" image inspect "$ref" >/dev/null 2>&1; then
        printf '%s\n' "$ref"
        return 0
    fi
    if [ "${HUNE_KFS_NO_PULL:-0}" != 1 ]; then
        printf '%s\n' "$ref"
        return 0
    fi
    tag=${ref%@*}
    if "$DOCKER" image inspect "$tag" >/dev/null 2>&1; then
        ci_warn "image $ref is not in the local cache and HUNE_KFS_NO_PULL=1: using $tag (not the pinned digest)"
        printf '%s\n' "$tag"
        return 0
    fi
    ci_die "no image for $1: $ref is not in the local cache and $tag is absent"
}

# The feature of the codecs. The crate has it as soon as its Cargo.toml declares it (8c.2).
FEATURES=""
if grep -qE '^kafka-codecs[[:space:]]*=' "$ROOT/crates/hune-source/Cargo.toml" 2>/dev/null; then
    FEATURES="--features kafka-codecs"
fi

# integration_targets : print the crate and the target of each test file that is named kafkasource*.
integration_targets() {
    for f in "$ROOT"/crates/hune-source/tests/kafkasource*.rs; do
        [ -e "$f" ] && printf 'hune-source:%s\n' "$(basename "$f" .rs)"
    done
    for f in "$ROOT"/crates/hune/tests/kafkasource*.rs; do
        [ -e "$f" ] && printf 'hune:%s\n' "$(basename "$f" .rs)"
    done
    return 0
}

# run_tests BROKERLOG NOBROKERLOG : run every test that exists. The tests that need a broker write to the first
# log, the library tests with no broker write to the second one. Returns 0 when each run ended well.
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
        feat=""
        [ "$rt_crate" != hune-source ] || feat=$FEATURES
        # shellcheck disable=SC2086
        cargo test -p "$rt_crate" --locked ${RT_NORUN:-} $feat --test "$rt_target" -- --include-ignored --test-threads=4 \
            >>"$rt_log" 2>&1 || rt_rc=1
    done
    # The filter `::kf` selects the tests whose own name starts with `kf`. The ignored ones need a broker.
    echo "-- cargo test -p hune-source --lib (ignored tests named kf*)" >>"$rt_log"
    # shellcheck disable=SC2086
    cargo test -p hune-source --locked ${RT_NORUN:-} $FEATURES --lib -- --ignored ::kf --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    # The tests of the server with the real client are in the binary crate `hune`.
    echo "-- cargo test -p hune --bin hune (ignored tests named kf*)" >>"$rt_log"
    cargo test -p hune --locked ${RT_NORUN:-} --bin hune -- --ignored ::kf --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    echo "-- cargo test -p hune-source --lib (tests named kf* with no broker)" >>"$rt_nolog"
    # shellcheck disable=SC2086
    cargo test -p hune-source --locked ${RT_NORUN:-} $FEATURES --lib -- ::kf --test-threads=4 >>"$rt_nolog" 2>&1 || rt_rc=1
    return "$rt_rc"
}

# case_report BROKERLOG NOBROKERLOG SELFCHECKOK : print the state of KF01 to KF20. Sets CASE_FAILED and CASE_PASSED.
# SELFCHECKOK is 1 when the checks FK13* of the self check passed, 0 when one failed, and "" when the check did not run.
case_report() {
    cr_log=$1
    cr_nolog=$2
    cr_self=$3
    cr_ok=$(ci_cases_in_log "$cr_log" ok | grep '^KF' || true)
    cr_fail=$( (ci_cases_in_log "$cr_log" FAILED; ci_cases_in_log "$cr_nolog" FAILED) | grep '^KF' || true)
    cr_nook=$(ci_cases_in_log "$cr_nolog" ok | grep '^KF' || true)
    cr_pass_n=0
    cr_fail_n=0
    cr_none_n=0
    cr_part_n=0
    cr_i=1
    while [ "$cr_i" -le 20 ]; do
        cr_id=$(printf 'KF%02d' "$cr_i")
        if [ "$cr_id" = KF13 ]; then
            # The case KF13 is the self check (8c.14): no code of Hune runs.
            if [ "$cr_self" = 1 ]; then
                echo "  $cr_id  PASS (self check: plain clients of the images)"
                cr_pass_n=$((cr_pass_n + 1))
            elif [ "$cr_self" = 0 ]; then
                echo "  $cr_id  FAIL (self check)"
                cr_fail_n=$((cr_fail_n + 1))
            else
                echo "  $cr_id  SKIP (the self check did not run)"
                cr_none_n=$((cr_none_n + 1))
            fi
        elif printf '%s\n' "$cr_fail" | grep -qx "$cr_id"; then
            echo "  $cr_id  FAIL"
            cr_fail_n=$((cr_fail_n + 1))
        elif printf '%s\n' "$cr_ok" | grep -qx "$cr_id"; then
            echo "  $cr_id  PASS"
            cr_pass_n=$((cr_pass_n + 1))
        elif printf '%s\n' "$cr_nook" | grep -qx "$cr_id"; then
            echo "  $cr_id  PASS (no broker: only the part with no broker ran)"
            cr_part_n=$((cr_part_n + 1))
        else
            echo "  $cr_id  SKIP (no test with this case id exists)"
            cr_none_n=$((cr_none_n + 1))
        fi
        cr_i=$((cr_i + 1))
    done
    echo "  summary: $cr_pass_n PASS, $cr_part_n PASS (no broker), $cr_fail_n FAIL, $cr_none_n SKIP of 20 cases"
    CASE_FAILED=$cr_fail_n
    CASE_PASSED=$cr_pass_n
}

status=0
tls="$BASE/tls"
make_certs "$tls"
KFS_ADMIN_PASSWORD=$(secret)
KFS_RO_PASSWORD=$(secret)
KFS_RO256_PASSWORD=$(secret)
KFS_BAD_PASSWORD=$(secret)
free_port
KFS_TLS_PORT_KAFKA=$FP
free_port
KFS_PLAIN_PORT_KAFKA=$FP
free_port
KFS_TLS_PORT_REDPANDA=$FP
free_port
KFS_PLAIN_PORT_REDPANDA=$FP
KFS_TLS_DIR=$tls
IMAGE_KAFKA_4=$(image_for kafka-4)
IMAGE_REDPANDA=$(image_for redpanda)
export KFS_ADMIN_PASSWORD KFS_RO_PASSWORD KFS_RO256_PASSWORD KFS_BAD_PASSWORD
export KFS_TLS_PORT_KAFKA KFS_PLAIN_PORT_KAFKA KFS_TLS_PORT_REDPANDA KFS_PLAIN_PORT_REDPANDA
export KFS_TLS_DIR IMAGE_KAFKA_4 IMAGE_REDPANDA
for f in apply.sh selfcheck.sh kt.sh rp.sh kafka-start.sh redpanda-start.sh; do
    [ -x "$FIXTURE/$f" ] || ci_die "tests/fixtures/kafka-source/$f is not executable"
done

# compose ARGS... : docker compose on the project of the broker that runs (VPROJECT).
compose() {
    "$DOCKER" compose -p "$VPROJECT" -f "$COMPOSE_FILE" "$@"
}

# one_broker BROKER : the steps 2 to 5 for one broker. The output goes to the standard output. The result is the
# exit code: 0 when the broker passes.
one_broker() {
    b=$1
    bstatus=0
    echo "== $b"
    t0=$(date +%s)
    VPROJECT=$(project_of "$b")
    # The own subnet of the compose project of this broker (16.17a). The claim ends with the script.
    CI_SUBNET=$(ci_net_subnet) || return 1
    export CI_SUBNET
    if [ "$b" = kafka ]; then
        tls_port=$KFS_TLS_PORT_KAFKA
        plain_port=$KFS_PLAIN_PORT_KAFKA
        services="kafka kafka-tools"
        ro_mechanisms="scram-sha-512 scram-sha-256 plain"
    else
        tls_port=$KFS_TLS_PORT_REDPANDA
        plain_port=$KFS_PLAIN_PORT_REDPANDA
        services="redpanda redpanda-tools"
        ro_mechanisms="scram-sha-512 plain"
    fi
    # shellcheck disable=SC2086
    if ! compose up -d --wait --wait-timeout 600 $services >"$BASE/up-$b.log" 2>&1; then
        echo "error: the services of $b did not become healthy" >&2
        tail -n 40 "$BASE/up-$b.log" >&2
        # shellcheck disable=SC2086
        compose logs --tail 60 $services >&2 || true
        compose down -v --remove-orphans >/dev/null 2>&1 || true
        return 1
    fi
    cname_of() {
        cid=$(compose ps -q "$1")
        "$DOCKER" inspect --format '{{.Name}}' "$cid" | sed 's|^/||'
    }
    cname=$(cname_of "$b")
    tname=$(cname_of "$b-tools")
    t1=$(date +%s)

    echo "-- fixture of $b (start: $((t1 - t0)) s)"
    if ! "$FIXTURE/apply.sh" --broker "$b" --container "$cname" --tools "$tname" --plain-port "$plain_port" \
        >"$BASE/apply-$b.log" 2>&1; then
        echo "error: the fixture of $b failed" >&2
        tail -n 40 "$BASE/apply-$b.log" >&2
        return 1
    fi
    t2=$(date +%s)
    echo "-- fixture check of $b (fixture: $((t2 - t1)) s)"
    selfcheck_rc=0
    "$FIXTURE/selfcheck.sh" --broker "$b" --container "$cname" --tools "$tname" --plain-port "$plain_port" \
        --tls-port "$tls_port" >"$BASE/self-$b.log" 2>&1 || selfcheck_rc=1
    t3=$(date +%s)
    echo "   $b: $(grep -c '^ok' "$BASE/self-$b.log") ok, $(tail -n 1 "$BASE/self-$b.log") (self check: $((t3 - t2)) s)"
    grep -E '^FAIL' "$BASE/self-$b.log" || true
    [ "$selfcheck_rc" -eq 0 ] || bstatus=1
    # The case KF13: the checks FK13* of the self check.
    kf13=1
    if grep -E '^FAIL +FK13' "$BASE/self-$b.log" >/dev/null || ! grep -qE '^ok +FK13' "$BASE/self-$b.log"; then
        kf13=0
    fi

    # The tests.
    export HUNE_TEST_KFS_BROKER="$b"
    export HUNE_TEST_KFS_HOST=localhost
    export HUNE_TEST_KFS_IP=127.0.0.1
    export HUNE_TEST_KFS_TLS_PORT="$tls_port"
    export HUNE_TEST_KFS_PLAIN_PORT="$plain_port"
    export HUNE_TEST_KFS_ADMIN_USER=admin
    export HUNE_TEST_KFS_ADMIN_PASSWORD="$KFS_ADMIN_PASSWORD"
    export HUNE_TEST_KFS_RO_USER=hune_ro
    export HUNE_TEST_KFS_RO_PASSWORD="$KFS_RO_PASSWORD"
    export HUNE_TEST_KFS_RO_MECHANISMS="$ro_mechanisms"
    export HUNE_TEST_KFS_RO256_USER=hune_ro256
    export HUNE_TEST_KFS_RO256_PASSWORD="$KFS_RO256_PASSWORD"
    export HUNE_TEST_KFS_BAD_USERS="hune_bad_write:K2 hune_bad_all:K2 hune_bad_group:K4 hune_bad_cluster:K3"
    export HUNE_TEST_KFS_BAD_PASSWORD="$KFS_BAD_PASSWORD"
    export HUNE_TEST_KFS_CA_FILE="$tls/ca.pem"
    export HUNE_TEST_KFS_WRONG_CA_FILE="$tls/wrong-ca.pem"
    export HUNE_TEST_KFS_TOPICS="orders bytes big logtime codec-none codec-gzip codec-snappy codec-lz4 codec-zstd txn scan3m"
    export HUNE_TEST_KFS_SECRET_TOPIC=secret
    export HUNE_TEST_KFS_ORDERS_TOPIC=orders
    export HUNE_TEST_KFS_BYTES_TOPIC=bytes
    export HUNE_TEST_KFS_BIG_TOPIC=big
    export HUNE_TEST_KFS_BIG_BYTES=5242880
    export HUNE_TEST_KFS_LOGTIME_TOPIC=logtime
    export HUNE_TEST_KFS_TXN_TOPIC=txn
    export HUNE_TEST_KFS_SCAN_TOPIC=scan3m
    export HUNE_TEST_KFS_SCAN_RECORDS=3000000
    export HUNE_TEST_KFS_CODEC_TOPICS="codec-none codec-gzip codec-snappy codec-lz4 codec-zstd"
    export HUNE_TEST_KFS_GROUPS="g1 g2"
    export HUNE_TEST_KFS_GROUP_COMMITTED=g1
    export HUNE_TEST_KFS_GROUP_EMPTY=g2
    export HUNE_TEST_KFS_DOCKER="$DOCKER"
    export HUNE_TEST_KFS_CONTAINER="$cname"
    export HUNE_TEST_KFS_TOOLS_CONTAINER="$tname"
    export HUNE_TEST_KFS_COMPOSE_PROJECT="$VPROJECT"
    export HUNE_TEST_KFS_SERVICE="$b"
    export HUNE_TEST_KFS_FIXTURE_DIR_IN_CONTAINER=/fixtures

    if [ -n "$DEV_DIR" ]; then
        # The tests are the work of the developer: write the variables and leave the containers up.
        {
            echo "# Variables of the tests of $b. Source this file with the shell command ."
            env | grep '^HUNE_TEST_KFS_' | awk '{
                k = $0; sub(/=.*/, "", k); v = substr($0, length(k) + 2); gsub("\047", "\047\\\047\047", v)
                print "export " k "=\047" v "\047"
            }'
        } >"$BASE/env.sh"
        echo "kafkasource: $b is up; the variables are in $BASE/env.sh; remove it with --down $BASE"
        trap - EXIT INT TERM
        exit "$bstatus"
    fi

    run_rc=0
    run_tests "$BASE/run-$b.log" "$BASE/run-$b-nobroker.log" || run_rc=1
    echo "-- cases of $b"
    CASE_FAILED=0
    case_report "$BASE/run-$b.log" "$BASE/run-$b-nobroker.log" "$kf13"
    [ "${CASE_FAILED:-0}" -eq 0 ] || ci_show_failures "$BASE/run-$b.log" "$BASE/run-$b-nobroker.log"
    [ "$CASE_FAILED" -eq 0 ] || bstatus=1
    # The merge gate: a required case that failed or did not run fails the job. The case KF13 has no cargo test: the
    # self check gives its line.
    {
        cat "$BASE/run-$b.log" "$BASE/run-$b-nobroker.log"
        if [ "$kf13" = 1 ]; then
            echo "test selfcheck::kf13_account_alone ... ok"
        else
            echo "test selfcheck::kf13_account_alone ... FAILED"
        fi
    } >"$BASE/run-$b-all.log"
    ci_gate_evaluate kafkasource "$BASE/run-$b-all.log" "$run_rc" || bstatus=1
    if [ "$run_rc" -ne 0 ] && [ "$CASE_FAILED" -eq 0 ]; then
        echo "error: a test run failed with no failed case (build error or a test that is not a case)" >&2
        tail -n 30 "$BASE/run-$b.log" >&2
        bstatus=1
    fi

    # shellcheck disable=SC2086
    compose rm -s -f -v $services >/dev/null 2>&1 || true
    return "$bstatus"
}

# The brokers run at the same time, each one in its own compose project, with its own ports and its own output file.
# The build of the tests starts first, in the background, so the compile runs while the brokers start.
if [ -n "$DEV_DIR" ]; then
    # --dev: the first broker stays up. one_broker exits after it wrote the file env.sh.
    set -- $BROKERS
    one_broker "$1"
    exit "$?"
fi
# Install the toolchain of rust-toolchain.toml once, before the cargo runs start together:
# two installs of a rustup component at the same time conflict.
cargo --version >/dev/null || { echo "error: cargo does not start" >&2; exit 1; }
RT_NORUN=--no-run run_tests "$BASE/prebuild.log" "$BASE/prebuild-nobroker.log" >/dev/null 2>&1 &
prebuild_pid=$!
pids=
for b in $BROKERS; do
    (one_broker "$b") >"$BASE/out-$b.txt" 2>&1 &
    pids="$pids $!"
done
for p in $pids; do
    wait "$p" || status=1
done
wait "$prebuild_pid" || true
for b in $BROKERS; do
    cat "$BASE/out-$b.txt"
    [ ! -f "$BASE/run-$b.log" ] || cat "$BASE/run-$b.log" "$BASE/run-$b-nobroker.log" >>"$LOG"
done

if [ "$status" -eq 0 ]; then
    echo "kafkasource: ok"
else
    echo "kafkasource: FAILED"
fi
exit "$status"
