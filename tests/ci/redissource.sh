#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `redissource` (16.9r, 16.17): the container tests of the Redis source on Redis, Valkey and KeyDB.
# Use: tests/ci/redissource.sh [--servers "redis valkey keydb"] [--dev DIR] [--down DIR]
#   The three servers run at the same time. Each one has its own container, ports, passwords and output. The job makes
#   no Docker network and uses no compose file: each server is a `docker run -d` on the default bridge network, with its
#   two ports published on 127.0.0.1 only. The build of the tests starts at once, in the background. For each server,
#   the script does these steps.
#   1. It makes the passwords (random, disposable) and one test CA with one server certificate under
#      target/redissource-<run>/. The certificate has the name `localhost` only.
#   2. It starts one disposable container on 127.0.0.1 only: the server with one port with TLS and one port with no
#      TLS, no save to disk, no append file, and the user `default` with a random password. KeyDB runs with 4 server
#      threads. Each port is a free port of 127.0.0.1, taken at start (ci_free_port). The container name is
#      hune-redis-ci-<process id>-<server>.
#   3. It applies the fixture (tests/fixtures/redis-source/apply.sh): the users, the data and the saved ACL file.
#   4. It runs the self check of the fixture (tests/fixtures/redis-source/selfcheck.sh): the counts, the data, the users,
#      the logins and the account alone of 8f.14 (the case RD13, with the client of the image and no code of Hune).
#   5. It runs the tests of the Redis source. The server tests run with `cargo test -- --include-ignored`. The
#      connection comes to the tests in the variables HUNE_TEST_RDS_* (listed below). Nothing else reads them: the
#      program has no such variable.
#   6. It removes the containers with `docker rm -f -v` (also in a trap, on exit or on a signal).
#
#   Where the tests are. Target `redissource*` of the crate hune-source (crates/hune-source/tests/redissource*.rs),
#   target `redissource*` of the crate hune (crates/hune/tests/redissource*.rs), the tests of the library hune-source
#   whose own name starts with `rd` (the filter is `::rd`), and the ignored tests of the binary crate hune whose name
#   starts with `rd` (the server with the real client). A test name starts with its case id, for example
#   `rd06_row_limit_is_exact` is the case RD06 (16.9r). The library tests run twice: the ignored tests need a server,
#   the others need none (the fake client of 8f.17).
#   The script reports each case RD01 to RD18 as PASS, FAIL or SKIP, and ends with a summary of each server:
#     PASS                 a test with the id ran against a server and passed.
#     PASS (no server)     only the tests with no server ran and passed (RD01, RD03, RD06, RD07, RD12 have a part of
#                          this kind). The part that needs a server is not covered.
#     PASS (self check)    the case RD13: the checks FR13* of the self check passed.
#     SKIP                 no test of that name exists: the case is skipped.
#   Option --dev DIR: start the first server of the list, apply the fixture, write DIR/env.sh (the variables for the
#   tests, to source with `.`), run no test and leave the container up. Option --down DIR removes it. A developer
#   uses these two to run one test at a time. The folder DIR holds the passwords: keep it under target/.
#   Exit code: 0 only when each fixture check passes, each existing case passes, and the merge gate of
#   tests/ci/gate-cases.txt is met. A skipped case fails the job only when the gate requires it (milestone MRD).
#
#   Variables for the tests (set for each server): HUNE_TEST_RDS_SERVER (redis, valkey or keydb), _HOST (localhost, the
#     name of the certificate), _IP (127.0.0.1), _TLS_PORT (the port with TLS), _PLAIN_PORT (the port with no TLS),
#     _ADMIN_USER (default), _ADMIN_PASSWORD, _RO_USER (hune_ro: the account of 8f.14 with acl|getuser), _RO_PASSWORD,
#     _BAD_USERS (a list "user:rule" of the deviant users, with the number of the first rule of R1 (8f.13) that the
#     user breaks: hune_bad_all, hune_bad_nopass, hune_bad_write, hune_bad_keys, hune_bad_glob, hune_bad_extra and
#     hune_bad_read on each server, with the rules 3 2 3 4 4 4 3 on Redis and Valkey and 2 2 3 2 4 4 3 on KeyDB; on
#     Redis and Valkey also hune_bad_wkeys:4 and hune_bad_sel:5), _BAD_PASSWORD (the password of each deviant user except hune_bad_nopass, which has none),
#     _BLIND_USERS (hune_blind_rw on Redis and Valkey, empty on KeyDB: the rule %RW~app:* that ACL GETUSER shows as
#     ~app:*, so check R1 cannot see it and the state is `up`, 8f.16), _CA_FILE, _WRONG_CA_FILE, _KEYS (the patterns
#     of the key `keys` of the tests: "app:* big:* bin:* secret:*"), _REDACT (secret:*), _OUTSIDE_PATTERN (outside:*:
#     in no list), _BIG_PATTERN (big:*), _BIG_KEYS (200000), _STR5M_KEY (app:str5m, a string of _STR5M_BYTES bytes),
#     _HASH5M_KEY (app:hash5m: the field f5m has _STR5M_BYTES bytes, the field small has 4), _STR5M_BYTES (5242880),
#     _COUNTS (the keys of each pattern, for example "app=20 bin=6 secret=3 outside=2 big=200000"), _DBSIZE (the
#     number of keys of the fixture), _CONTAINER (the container, for the stop and the start of RD11 and the commands of
#     the administrator), _DOCKER (the docker command), _CLI (the client of the image in the container: redis-cli,
#     valkey-cli or keydb-cli), _CONTAINER_PLAIN_PORT (6379) and _CONTAINER_TLS_PORT (6380), the ports inside the
#     container, and _CA_IN_CONTAINER (/tls/ca.pem). The password of the administrator goes to the client in the
#     variable REDISCLI_AUTH of `docker exec -e REDISCLI_AUTH`, never in an argument.
#     The users of the fixture are in the ACL file of the container, so a `docker stop` and `docker start` keeps
#     them. The data of the fixture is lost at a restart, because the server saves nothing to disk.
#     The certificate has the name `localhost` only: a connection to _IP fails the name check (RD10).
#   Variables of the script: DOCKER (default `docker`), HUNE_RD_SERVERS (default "redis valkey keydb"),
#     HUNE_RDS_NO_PULL=1 (never pull an image; when the image of tests/images.lock is not in the local cache, use the
#     local tag of the line without the digest and print a warning. For a run with no network.)
#   The script reads no registry unless an image is missing from the cache. It never pushes (16.18).
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init

DOCKER=${DOCKER:-docker}
SERVERS=${HUNE_RD_SERVERS:-"redis valkey keydb"}
DEV_DIR=""
DOWN_DIR=""
while [ $# -gt 0 ]; do
    case $1 in
    --servers) SERVERS=${2:?--servers needs a value}; shift 2 ;;
    --dev) DEV_DIR=${2:?--dev needs a folder}; shift 2 ;;
    --down) DOWN_DIR=${2:?--down needs a folder}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) ci_die "unknown option: $1" ;;
    esac
done
for s in $SERVERS; do
    case $s in redis | valkey | keydb) ;; *) ci_die "unsupported server '$s' (use redis, valkey or keydb)" ;; esac
done

RUN=$$
FIXTURE="$ROOT/tests/fixtures/redis-source"

# remove_containers FILE : remove each container that the file names (one name for each line), with its volumes.
remove_containers() {
    [ -r "$1" ] || return 0
    while read -r rc_name; do
        [ -n "$rc_name" ] || continue
        "$DOCKER" rm -f -v "$rc_name" >/dev/null 2>&1 || true
    done <"$1"
}

if [ -n "$DOWN_DIR" ]; then
    # The names of the containers are in the file that --dev wrote.
    [ -r "$DOWN_DIR/containers" ] || ci_die "$DOWN_DIR/containers is not readable"
    remove_containers "$DOWN_DIR/containers"
    rm -rf "$DOWN_DIR"
    echo "redissource: container of $DOWN_DIR removed"
    exit 0
fi

if [ -n "$DEV_DIR" ]; then
    mkdir -p "$DEV_DIR"
    BASE=$(cd "$DEV_DIR" && pwd)
else
    BASE="$ROOT/target/redissource-$RUN"
fi
LOG="$ROOT/target/ci-redissource.log"
mkdir -p "$ROOT/target"
umask 077
mkdir -p "$BASE"
: >"$LOG"
# The file of the container names: the cleanup and --down read it. A name goes in before its container starts.
CONTAINERS="$BASE/containers"
: >"$CONTAINERS"

cname_of() {
    printf 'hune-redis-ci-%s-%s\n' "$RUN" "$1"
}

cleanup() {
    for b in $SERVERS; do
        "$DOCKER" rm -f -v "$(cname_of "$b")" >/dev/null 2>&1 || true
    done
    remove_containers "$CONTAINERS"
    if [ -z "$DEV_DIR" ]; then
        rm -rf "$BASE"
    fi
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
    if [ "${HUNE_RDS_NO_PULL:-0}" != 1 ]; then
        printf '%s\n' "$ref"
        return 0
    fi
    tag=${ref%@*}
    if "$DOCKER" image inspect "$tag" >/dev/null 2>&1; then
        ci_warn "image $ref is not in the local cache and HUNE_RDS_NO_PULL=1: using $tag (not the pinned digest)"
        printf '%s\n' "$tag"
        return 0
    fi
    ci_die "no image for $1: $ref is not in the local cache and $tag is absent"
}

# integration_targets : print the crate and the target of each test file that is named redissource*.
integration_targets() {
    for f in "$ROOT"/crates/hune-source/tests/redissource*.rs; do
        [ -e "$f" ] && printf 'hune-source:%s\n' "$(basename "$f" .rs)"
    done
    for f in "$ROOT"/crates/hune/tests/redissource*.rs; do
        [ -e "$f" ] && printf 'hune:%s\n' "$(basename "$f" .rs)"
    done
    return 0
}

# run_tests SERVERLOG NOSERVERLOG : run every test that exists. The tests that need a server write to the first
# log, the library tests with no server write to the second one. Returns 0 when each run ended well.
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
        cargo test -p "$rt_crate" --locked ${RT_NORUN:-} --test "$rt_target" -- --include-ignored --test-threads=4 \
            >>"$rt_log" 2>&1 || rt_rc=1
    done
    # The filter `::rd` selects the tests whose own name starts with `rd`. The ignored ones need a server.
    echo "-- cargo test -p hune-source --lib (ignored tests named rd*)" >>"$rt_log"
    cargo test -p hune-source --locked ${RT_NORUN:-} --lib -- --ignored ::rd --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    # The tests of the server with the real client are in the binary crate `hune`.
    echo "-- cargo test -p hune --bin hune (ignored tests named rd*)" >>"$rt_log"
    cargo test -p hune --locked ${RT_NORUN:-} --bin hune -- --ignored ::rd --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    echo "-- cargo test -p hune-source --lib (tests named rd* with no server)" >>"$rt_nolog"
    cargo test -p hune-source --locked ${RT_NORUN:-} --lib -- ::rd --test-threads=4 >>"$rt_nolog" 2>&1 || rt_rc=1
    return "$rt_rc"
}

# case_report SERVERLOG NOSERVERLOG SELFCHECKOK : print the state of RD01 to RD18. Sets CASE_FAILED and CASE_PASSED.
# SELFCHECKOK is 1 when the checks FR13* of the self check passed, 0 when one failed, and "" when the check did not run.
case_report() {
    cr_log=$1
    cr_nolog=$2
    cr_self=$3
    cr_ok=$(ci_cases_in_log "$cr_log" ok | grep '^RD' || true)
    cr_fail=$( (ci_cases_in_log "$cr_log" FAILED; ci_cases_in_log "$cr_nolog" FAILED) | grep '^RD' || true)
    cr_nook=$(ci_cases_in_log "$cr_nolog" ok | grep '^RD' || true)
    cr_pass_n=0
    cr_fail_n=0
    cr_none_n=0
    cr_part_n=0
    cr_i=1
    while [ "$cr_i" -le 18 ]; do
        cr_id=$(printf 'RD%02d' "$cr_i")
        if [ "$cr_id" = RD13 ]; then
            # The case RD13 is the self check (8f.14): no code of Hune runs.
            if [ "$cr_self" = 1 ]; then
                echo "  $cr_id  PASS (self check: the client of the image)"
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
            echo "  $cr_id  PASS (no server: only the part with no server ran)"
            cr_part_n=$((cr_part_n + 1))
        else
            echo "  $cr_id  SKIP (no test with this case id exists)"
            cr_none_n=$((cr_none_n + 1))
        fi
        cr_i=$((cr_i + 1))
    done
    echo "  summary: $cr_pass_n PASS, $cr_part_n PASS (no server), $cr_fail_n FAIL, $cr_none_n SKIP of 18 cases"
    CASE_FAILED=$cr_fail_n
    CASE_PASSED=$cr_pass_n
}

status=0
tls="$BASE/tls"
make_certs "$tls"
for s in $SERVERS; do
    free_port
    eval "RDS_TLS_PORT_$s=$FP"
    free_port
    eval "RDS_PLAIN_PORT_$s=$FP"
done
for s in $SERVERS; do
    case $s in redis) lock=redis-8 ;; valkey) lock=valkey-9 ;; keydb) lock=keydb-6 ;; esac
    eval "IMAGE_$s=$(image_for "$lock")"
done
for f in apply.sh selfcheck.sh gen.py; do
    [ -x "$FIXTURE/$f" ] || ci_die "tests/fixtures/redis-source/$f is not executable"
done
KEYS_OF_TESTS="app:* big:* bin:* secret:*"
COUNTS=$(python3 -I "$FIXTURE/gen.py" --counts)
DBSIZE_OF_FIXTURE=0
for kv in $COUNTS; do DBSIZE_OF_FIXTURE=$((DBSIZE_OF_FIXTURE + ${kv#*=})); done

# one_server SERVER : the steps 2 to 5 for one server. The output goes to the standard output. The result is the
# exit code: 0 when the server passes.
one_server() {
    b=$1
    bstatus=0
    echo "== $b"
    t0=$(date +%s)
    cname=$(cname_of "$b")
    eval "tls_port=\$RDS_TLS_PORT_$b"
    eval "plain_port=\$RDS_PLAIN_PORT_$b"
    eval "image=\$IMAGE_$b"
    RDS_ADMIN_PASSWORD=$(secret)
    RDS_RO_PASSWORD=$(secret)
    RDS_BAD_PASSWORD=$(secret)
    export RDS_ADMIN_PASSWORD RDS_RO_PASSWORD RDS_BAD_PASSWORD
    extra=""
    bad_users="hune_bad_all:3 hune_bad_nopass:2 hune_bad_write:3 hune_bad_keys:4 hune_bad_glob:4 hune_bad_extra:4"
    bad_users="$bad_users hune_bad_read:3 hune_bad_wkeys:4 hune_bad_sel:5"
    blind_users="hune_blind_rw"
    if [ "$b" = keydb ]; then
        extra="--server-threads 4"
        bad_users="hune_bad_all:2 hune_bad_nopass:2 hune_bad_write:3 hune_bad_keys:2 hune_bad_glob:4"
        bad_users="$bad_users hune_bad_extra:4 hune_bad_read:3"
        blind_users=""
    fi
    # The password of `default` is not in an argument: the container writes the ACL file from its environment (the SHA-256
    # of the password). A server with an ACL file ignores `requirepass`. The file stays at a restart of the container
    # (apply.sh saves the other users in it with ACL SAVE), so a `docker stop` and a `docker start` keep the users.
    script="[ -e /tmp/users.acl ] || printf 'user default on #%s ~* &* +@all\\n' \"\$(printf %s \"\$RDS_ADMIN_PASSWORD\" | sha256sum | cut -d' ' -f1)\" >/tmp/users.acl; exec $b-server --aclfile /tmp/users.acl --port 6379 --tls-port 6380 --tls-cert-file /tls/server.crt --tls-key-file /tls/server.key --tls-ca-cert-file /tls/ca.pem --tls-auth-clients no --protected-mode no --save '' --appendonly no $extra"
    printf '%s\n' "$cname" >>"$CONTAINERS"
    if ! "$DOCKER" run -d --name "$cname" --label hune.ci=redissource -v "$tls:/tls:ro" -e RDS_ADMIN_PASSWORD \
        -p "127.0.0.1:$tls_port:6380" -p "127.0.0.1:$plain_port:6379" --entrypoint sh "$image" -c "$script" \
        >"$BASE/up-$b.log" 2>&1; then
        echo "error: the container of $b did not start" >&2
        tail -n 20 "$BASE/up-$b.log" >&2
        return 1
    fi
    t1=$(date +%s)

    echo "-- fixture of $b (start: $((t1 - t0)) s)"
    if ! "$FIXTURE/apply.sh" --server "$b" --container "$cname" >"$BASE/apply-$b.log" 2>&1; then
        echo "error: the fixture of $b failed" >&2
        tail -n 40 "$BASE/apply-$b.log" >&2
        "$DOCKER" logs --tail 30 "$cname" >&2 || true
        return 1
    fi
    t2=$(date +%s)
    echo "-- fixture check of $b (fixture: $((t2 - t1)) s)"
    selfcheck_rc=0
    "$FIXTURE/selfcheck.sh" --server "$b" --container "$cname" --plain-port "$plain_port" --tls-port "$tls_port" \
        --ca-file "$tls/ca.pem" --wrong-ca-file "$tls/wrong-ca.pem" >"$BASE/self-$b.log" 2>&1 || selfcheck_rc=1
    t3=$(date +%s)
    echo "   $b: $(grep -c '^ok' "$BASE/self-$b.log") ok, $(tail -n 1 "$BASE/self-$b.log") (self check: $((t3 - t2)) s)"
    grep -E '^FAIL' "$BASE/self-$b.log" || true
    [ "$selfcheck_rc" -eq 0 ] || bstatus=1
    # The case RD13: the checks FR13* of the self check.
    rd13=1
    if grep -E '^FAIL +FR13' "$BASE/self-$b.log" >/dev/null || ! grep -qE '^ok +FR13' "$BASE/self-$b.log"; then
        rd13=0
    fi

    # The tests.
    export HUNE_TEST_RDS_SERVER="$b"
    export HUNE_TEST_RDS_HOST=localhost
    export HUNE_TEST_RDS_IP=127.0.0.1
    export HUNE_TEST_RDS_TLS_PORT="$tls_port"
    export HUNE_TEST_RDS_PLAIN_PORT="$plain_port"
    export HUNE_TEST_RDS_ADMIN_USER=default
    export HUNE_TEST_RDS_ADMIN_PASSWORD="$RDS_ADMIN_PASSWORD"
    export HUNE_TEST_RDS_RO_USER=hune_ro
    export HUNE_TEST_RDS_RO_PASSWORD="$RDS_RO_PASSWORD"
    export HUNE_TEST_RDS_BAD_USERS="$bad_users"
    export HUNE_TEST_RDS_BAD_PASSWORD="$RDS_BAD_PASSWORD"
    export HUNE_TEST_RDS_BLIND_USERS="$blind_users"
    export HUNE_TEST_RDS_CA_FILE="$tls/ca.pem"
    export HUNE_TEST_RDS_WRONG_CA_FILE="$tls/wrong-ca.pem"
    export HUNE_TEST_RDS_KEYS="$KEYS_OF_TESTS"
    export HUNE_TEST_RDS_REDACT="secret:*"
    export HUNE_TEST_RDS_OUTSIDE_PATTERN="outside:*"
    export HUNE_TEST_RDS_BIG_PATTERN="big:*"
    export HUNE_TEST_RDS_BIG_KEYS=200000
    export HUNE_TEST_RDS_STR5M_KEY=app:str5m
    export HUNE_TEST_RDS_HASH5M_KEY=app:hash5m
    export HUNE_TEST_RDS_STR5M_BYTES=5242880
    export HUNE_TEST_RDS_COUNTS="$COUNTS"
    export HUNE_TEST_RDS_DBSIZE="$DBSIZE_OF_FIXTURE"
    export HUNE_TEST_RDS_CONTAINER="$cname"
    export HUNE_TEST_RDS_DOCKER="$DOCKER"
    export HUNE_TEST_RDS_CLI="$b-cli"
    export HUNE_TEST_RDS_CONTAINER_PLAIN_PORT=6379
    export HUNE_TEST_RDS_CONTAINER_TLS_PORT=6380
    export HUNE_TEST_RDS_CA_IN_CONTAINER=/tls/ca.pem

    if [ -n "$DEV_DIR" ]; then
        # The tests are the work of the developer: write the variables and leave the container up.
        {
            echo "# Variables of the tests of $b. Source this file with the shell command ."
            env | grep '^HUNE_TEST_RDS_' | awk '{
                k = $0; sub(/=.*/, "", k); v = substr($0, length(k) + 2); gsub("\047", "\047\\\047\047", v)
                print "export " k "=\047" v "\047"
            }'
        } >"$BASE/env.sh"
        echo "redissource: $b is up; the variables are in $BASE/env.sh; remove it with --down $BASE"
        trap - EXIT INT TERM
        exit "$bstatus"
    fi

    run_rc=0
    run_tests "$BASE/run-$b.log" "$BASE/run-$b-noserver.log" || run_rc=1
    echo "-- cases of $b"
    CASE_FAILED=0
    case_report "$BASE/run-$b.log" "$BASE/run-$b-noserver.log" "$rd13"
    [ "${CASE_FAILED:-0}" -eq 0 ] || ci_show_failures "$BASE/run-$b.log" "$BASE/run-$b-noserver.log"
    [ "$CASE_FAILED" -eq 0 ] || bstatus=1
    # The merge gate: a required case that failed or did not run fails the job. The case RD13 has no cargo test: the
    # self check gives its line.
    {
        cat "$BASE/run-$b.log" "$BASE/run-$b-noserver.log"
        if [ "$rd13" = 1 ]; then
            echo "test selfcheck::rd13_account_alone ... ok"
        else
            echo "test selfcheck::rd13_account_alone ... FAILED"
        fi
    } >"$BASE/run-$b-all.log"
    ci_gate_evaluate redissource "$BASE/run-$b-all.log" "$run_rc" || bstatus=1
    if [ "$run_rc" -ne 0 ] && [ "$CASE_FAILED" -eq 0 ]; then
        echo "error: a test run failed with no failed case (build error or a test that is not a case)" >&2
        tail -n 30 "$BASE/run-$b.log" >&2
        bstatus=1
    fi

    "$DOCKER" rm -f -v "$cname" >/dev/null 2>&1 || true
    return "$bstatus"
}

# The servers run at the same time, each one in its own container, with its own ports and its own output file.
# The build of the tests starts first, in the background, so the compile runs while the servers start.
if [ -n "$DEV_DIR" ]; then
    # --dev: the first server stays up. one_server exits after it wrote the file env.sh.
    set -- $SERVERS
    one_server "$1"
    exit "$?"
fi
# Install the toolchain of rust-toolchain.toml once, before the cargo runs start together:
# two installs of a rustup component at the same time conflict.
cargo --version >/dev/null || { echo "error: cargo does not start" >&2; exit 1; }
RT_NORUN=--no-run run_tests "$BASE/prebuild.log" "$BASE/prebuild-noserver.log" >/dev/null 2>&1 &
prebuild_pid=$!
pids=
for b in $SERVERS; do
    (one_server "$b") >"$BASE/out-$b.txt" 2>&1 &
    pids="$pids $!"
done
for p in $pids; do
    wait "$p" || status=1
done
wait "$prebuild_pid" || true
for b in $SERVERS; do
    cat "$BASE/out-$b.txt"
    [ ! -f "$BASE/run-$b.log" ] || cat "$BASE/run-$b.log" "$BASE/run-$b-noserver.log" >>"$LOG"
done

if [ "$status" -eq 0 ]; then
    echo "redissource: ok"
else
    echo "redissource: FAILED"
fi
exit "$status"
