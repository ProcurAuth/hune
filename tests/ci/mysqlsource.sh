#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `mysqlsource` (16.9d, 16.17): the container tests of the MySQL and MariaDB source on MySQL 8.4 and 26.10 and on
# MariaDB 11.4 and 12.3.
# Use: tests/ci/mysqlsource.sh [--versions "8.4 26.10 11.4 12.3"] [--dev DIR] [--down DIR]
#   The job makes no Docker network and uses no compose project. Each server is one container that `docker run`
#   starts on the default bridge network. The servers run at the same time, each one with its own port and output.
#   The build of the tests starts at once, in the background. For each version, the script does these steps.
#   1. It makes the passwords (random, disposable) and the certificates under target/mysqlsource-<run>/: one CA,
#      one server certificate for the name `localhost` only, and one second CA that signed nothing.
#   2. It starts one disposable container on 127.0.0.1 only: `docker run -d --name hune-mysql-<run id>-<short>
#      -p 127.0.0.1:<port>:3306`. The server has TLS (--ssl-ca, --ssl-cert, --ssl-key) and no rule that forces TLS
#      (--require-secure-transport=OFF), so MY10 can test `tls_mode = "disable"` on the loopback interface. The
#      certificates and the fixture are mounted read only. Each port is a free port of 127.0.0.1, taken at start
#      (ci_free_port). The container has a label, so the cleanup finds it.
#   3. At its first start, the container runs tests/fixtures/mysql-source/apply.sh (the data of the database `shop`
#      and the accounts). The passwords come in the environment of the container, so no file holds one.
#   4. It waits for the server, then it runs the self check of the fixture (tests/fixtures/mysql-source/selfcheck.sh):
#      the data, the types, the account alone of 8e.14 (the case MY15, with the command line client of the image and
#      no code of Hune) and the grant line of each account. This check needs no code of Hune.
#   5. It runs the tests of the MySQL source. The server tests run with `cargo test --include-ignored`. The
#      connection comes to the tests in the variables HUNE_TEST_MYS_* (listed below). Nothing else reads them: the
#      program has no such variable.
#   6. It removes the containers with `docker rm -f -v` (also in a trap, on exit or on a signal).
#
#   Where the tests are. Target `mysqlsource*` of the crate hune-source (crates/hune-source/tests/mysqlsource*.rs),
#   target `mysqlsource*` of the crate hune (crates/hune/tests/mysqlsource*.rs), the tests of the library hune-source
#   whose own name starts with `my` and two digits (the filters are `::my0`, `::my1` and `::my2`), and the ignored
#   tests of the binary crate hune with such a name (the server with the real client). A test name starts with its
#   case id, for example `my06_row_limit_is_exact` is the case MY06 (16.9d). The library tests run twice: the
#   ignored tests need a server, the others need none (the fake server of 8e.17).
#   The script reports each case MY01 to MY25 as PASS, FAIL or SKIP, and ends with a summary of each version:
#     PASS                 a test with the id ran against a server and passed.
#     PASS (no server)     only the tests with no server ran and passed (MY01, MY09, MY13 and MY16 have a part
#                          of this kind). The part that needs a server is not covered.
#     PASS (self check)    the case MY15: the checks MY15 of the self check passed.
#     SKIP                 no test of that name exists: the case is skipped. MY21 to MY25 run in the job `rust`.
#   Option --dev DIR: start the first version of the list, run the fixture, write DIR/env.sh (the variables for the
#   tests, to source with `.`), run no test and leave the container up. Option --down DIR removes it. A developer
#   uses these two to run one test at a time. The folder DIR holds the passwords: keep it under target/.
#   Exit code: 0 only when each fixture check passes, each existing case passes, and the merge gate of
#   tests/ci/gate-cases.txt is met. A skipped case fails the job only when the gate requires it (milestone MMY).
#
#   Variables for the tests (set for each version): HUNE_TEST_MYS_VERSION (8.4, 26.10, 11.4 or 12.3), _PRODUCT
#     (mysql or mariadb), _HOST (localhost, the name of the certificate), _IP (127.0.0.1), _PORT, _DATABASE (shop),
#     _OTHER_DATABASE (other: no grant for the accounts of the tests), _ADMIN_USER (root), _ADMIN_PASSWORD,
#     _RO_USER (hune_ro: the plugin caching_sha2_password on MySQL and mysql_native_password on MariaDB),
#     _RO_PASSWORD, _GOOD_USERS (hune_tbl hune_col: grants that M1 accepts, same password as _RO_USER),
#     _BAD_USERS (a list "user:check ..." of the deviant users, for example hune_bad_insert:M1), _BAD_PASSWORD (the
#     password of each deviant user), _ROLE (r_write: a role with INSERT on shop; MySQL only: with the global
#     `mandatory_roles` set to it by the administrator, hune_ro fails M2), _SHA2_USER (hune_sha2, MariaDB only: the
#     plugin caching_sha2_password), _ED_USER (hune_ed, MariaDB only: ed25519), _SHA256_USER (hune_sha256, MySQL
#     only: sha256_password), _NOSSL_USER (hune_nossl, MariaDB only: mysql_native_password, no REQUIRE SSL), _PLUGIN_PASSWORD (the
#     password of these four accounts), _CA_FILE, _WRONG_CA_FILE, _ORDERS_ROWS (10000), _DOCKER (the docker command),
#     _CONTAINER (the name of the container, for the stop, the start and the restart of MY09 and MY11),
#     _CLIENT (mysql or mariadb: the command line client in the image, for MY15 and for the administrator).
#     An account that the product does not have gives an empty variable.
#     The certificate has the name `localhost` only: a connection to _IP fails the name check (MY10).
#     The server has TLS and no rule that forces it. MySQL 8.4 has `mysql_native_password` off, and the later
#     MySQL releases have no such plugin: MY10 with `tls_mode = "disable"` uses _NOSSL_USER on MariaDB only.
#   Variables of the script: DOCKER (default `docker`), HUNE_MYS_VERSIONS (default "8.4 26.10 11.4 12.3"; the extra
#     versions 9.7 and 11.8 are for a manual run), HUNE_MYS_NO_PULL=1 (never pull an image; when the image of
#     tests/images.lock is not in the local cache, use the local tag `<product>:<version>` and print a warning.
#     For a run with no network.)
#   The script reads no registry unless an image is missing from the cache. It never pushes (16.18).
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init

DOCKER=${DOCKER:-docker}
VERSIONS=${HUNE_MYS_VERSIONS:-"8.4 26.10 11.4 12.3"}
DEV_DIR=""
DOWN_DIR=""
while [ $# -gt 0 ]; do
    case $1 in
    --versions) VERSIONS=${2:?--versions needs a value}; shift 2 ;;
    --dev) DEV_DIR=${2:?--dev needs a folder}; shift 2 ;;
    --down) DOWN_DIR=${2:?--down needs a folder}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) ci_die "unknown option: $1" ;;
    esac
done
for v in $VERSIONS; do
    case $v in
    8.4 | 9.7 | 26.10 | 11.4 | 11.8 | 12.3) ;;
    *) ci_die "unsupported version '$v' (use 8.4, 26.10, 11.4 or 12.3; 9.7 and 11.8 for a manual run)" ;;
    esac
done

RUN=$RUN_ID
FIXTURE="$ROOT/tests/fixtures/mysql-source"

# remove_label LABEL : remove each container with the label, with its volumes.
remove_label() {
    for c in $("$DOCKER" ps -aq --filter "label=hune.job=$1" 2>/dev/null || true); do
        "$DOCKER" rm -f -v "$c" >/dev/null 2>&1 || true
    done
}

if [ -n "$DOWN_DIR" ]; then
    # The label of the containers is in the file that --dev wrote.
    [ -r "$DOWN_DIR/label" ] || ci_die "$DOWN_DIR/label is not readable"
    remove_label "$(cat "$DOWN_DIR/label")"
    rm -rf "$DOWN_DIR"
    echo "mysqlsource: servers of $DOWN_DIR removed"
    exit 0
fi

if [ -n "$DEV_DIR" ]; then
    mkdir -p "$DEV_DIR"
    BASE=$(cd "$DEV_DIR" && pwd)
    LABEL="mysqlsource-dev-$$"
    printf '%s\n' "$LABEL" >"$BASE/label.tmp"
    mv "$BASE/label.tmp" "$BASE/label"
else
    BASE="$ROOT/target/mysqlsource-$$"
    LABEL="mysqlsource-$RUN"
fi
LOG="$ROOT/target/ci-mysqlsource.log"
mkdir -p "$ROOT/target"
umask 077
mkdir -p "$BASE"
: >"$LOG"

cleanup() {
    remove_label "$LABEL"
    if [ -z "$DEV_DIR" ]; then
        rm -rf "$BASE"
    fi
}
trap cleanup EXIT INT TERM
# A signal ends the script with the usual code, and the trap on EXIT removes the containers.
trap 'exit 143' TERM
trap 'exit 130' INT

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
        -out "$tls/server.pem" -days 2 -extfile "$tls/server.ext" >/dev/null 2>&1
    # The server runs as another user in the container. The files hold test keys only.
    chmod 755 "$tls"
    chmod 644 "$tls"/*
}

# product_of VERSION : print mysql or mariadb.
product_of() {
    case $1 in
    8.4 | 9.7 | 26.10) echo mysql ;;
    *) echo mariadb ;;
    esac
}

# short_of VERSION : print the short name of a version, for example my84 or ma114.
short_of() {
    case $(product_of "$1") in
    mysql) printf 'my%s\n' "$(printf '%s' "$1" | tr -d .)" ;;
    *) printf 'ma%s\n' "$(printf '%s' "$1" | tr -d .)" ;;
    esac
}

# image_for VERSION : print the image to run. The line <product>-<version> of tests/images.lock is the rule.
image_for() {
    ref=$(ci_lock_ref "$(product_of "$1")-$1" 2>/dev/null)
    if "$DOCKER" image inspect "$ref" >/dev/null 2>&1; then
        printf '%s\n' "$ref"
        return 0
    fi
    if [ "${HUNE_MYS_NO_PULL:-0}" != 1 ]; then
        printf '%s\n' "$ref"
        return 0
    fi
    if "$DOCKER" image inspect "$(product_of "$1"):$1" >/dev/null 2>&1; then
        ci_warn "image $ref is not in the local cache and HUNE_MYS_NO_PULL=1: using $(product_of "$1"):$1 (not the pinned tag)"
        printf '%s:%s\n' "$(product_of "$1")" "$1"
        return 0
    fi
    ci_die "no image for $(product_of "$1") $1: $ref is not in the local cache and $(product_of "$1"):$1 is absent"
}

# The tests of this crate need no feature: the client of the protocol is part of hune-source.
FEATURES=""

# integration_targets : print the crate and the target of each test file that is named mysqlsource*.
integration_targets() {
    for f in "$ROOT"/crates/hune-source/tests/mysqlsource*.rs; do
        [ -e "$f" ] && printf 'hune-source:%s\n' "$(basename "$f" .rs)"
    done
    for f in "$ROOT"/crates/hune/tests/mysqlsource*.rs; do
        [ -e "$f" ] && printf 'hune:%s\n' "$(basename "$f" .rs)"
    done
    return 0
}

# The filters of the tests whose own name is a case id: my, two digits.
CASE_FILTERS="::my0 ::my1 ::my2"

# run_tests SERVERLOG NOSERVERLOG : run every test that exists. The tests that need a server write to the
# first log, the library tests with no server write to the second one. Returns 0 when each run ended well.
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
        cargo test -p "$rt_crate" --locked --offline ${RT_NORUN:-} $FEATURES --test "$rt_target" -- --include-ignored --test-threads=4 \
            >>"$rt_log" 2>&1 || rt_rc=1
    done
    # The filters select the tests whose own name starts with `my` and two digits. The ignored ones need a server.
    echo "-- cargo test -p hune-source --lib (ignored tests named my<nn>*)" >>"$rt_log"
    # shellcheck disable=SC2086
    cargo test -p hune-source --locked --offline ${RT_NORUN:-} $FEATURES --lib -- --ignored $CASE_FILTERS --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    # The tests of the server with the real client are in the binary crate `hune`.
    echo "-- cargo test -p hune --bin hune (ignored tests named my<nn>*)" >>"$rt_log"
    # shellcheck disable=SC2086
    cargo test -p hune --locked --offline ${RT_NORUN:-} --bin hune -- --ignored $CASE_FILTERS --test-threads=4 >>"$rt_log" 2>&1 || rt_rc=1
    echo "-- cargo test -p hune-source --lib (tests named my<nn>* with no server)" >>"$rt_nolog"
    # shellcheck disable=SC2086
    cargo test -p hune-source --locked --offline ${RT_NORUN:-} $FEATURES --lib -- $CASE_FILTERS --test-threads=4 >>"$rt_nolog" 2>&1 || rt_rc=1
    return "$rt_rc"
}

# case_report SERVERLOG NOSERVERLOG SELFLOG : print the state of MY01 to MY25. Sets CASE_FAILED and CASE_PASSED.
case_report() {
    cr_log=$1
    cr_nolog=$2
    cr_self=$3
    cr_ok=$(ci_cases_in_log "$cr_log" ok | grep '^MY' || true)
    cr_fail=$( (ci_cases_in_log "$cr_log" FAILED; ci_cases_in_log "$cr_nolog" FAILED) | grep '^MY' || true)
    cr_nook=$(ci_cases_in_log "$cr_nolog" ok | grep '^MY' || true)
    cr_pass_n=0
    cr_fail_n=0
    cr_none_n=0
    cr_part_n=0
    cr_self_n=0
    cr_i=1
    while [ "$cr_i" -le 25 ]; do
        cr_id=$(printf 'MY%02d' "$cr_i")
        if [ "$cr_i" -ge 21 ]; then
            cr_why="no test with this case id exists; the cases MY21 to MY25 run in the job rust"
        else
            cr_why="no test with this case id exists"
        fi
        if printf '%s\n' "$cr_fail" | grep -qx "$cr_id"; then
            echo "  $cr_id  FAIL"
            cr_fail_n=$((cr_fail_n + 1))
        elif printf '%s\n' "$cr_ok" | grep -qx "$cr_id"; then
            echo "  $cr_id  PASS"
            cr_pass_n=$((cr_pass_n + 1))
        elif printf '%s\n' "$cr_nook" | grep -qx "$cr_id"; then
            echo "  $cr_id  PASS (no server: only the part with no server ran)"
            cr_part_n=$((cr_part_n + 1))
        elif [ "$cr_id" = MY15 ] && grep -q '^ok      MY15 ' "$cr_self" && ! grep -q '^FAIL    MY15 ' "$cr_self"; then
            echo "  $cr_id  PASS (self check: the account alone, with the client of the image)"
            cr_self_n=$((cr_self_n + 1))
        else
            echo "  $cr_id  SKIP ($cr_why)"
            cr_none_n=$((cr_none_n + 1))
        fi
        cr_i=$((cr_i + 1))
    done
    echo "  summary: $cr_pass_n PASS, $cr_part_n PASS (no server), $cr_self_n PASS (self check), $cr_fail_n FAIL, $cr_none_n SKIP of 25 cases"
    CASE_FAILED=$cr_fail_n
    CASE_PASSED=$cr_pass_n
}

# wait_ready CONTAINER CLIENT : wait until the server of the container answers on TCP as root. The entrypoint opens
# TCP only after the fixture ran. Returns 1 when the container ends or when 300 seconds pass.
wait_ready() {
    wr_c=$1
    wr_client=$2
    wr_n=0
    while [ "$wr_n" -lt 300 ]; do
        if [ "$("$DOCKER" inspect -f '{{.State.Running}}' "$wr_c" 2>/dev/null || echo false)" != true ]; then
            return 1
        fi
        if MYSQL_PWD=$HUNE_MYS_ADMIN_PASSWORD "$DOCKER" exec -e MYSQL_PWD "$wr_c" "$wr_client" \
            --user=root --host=127.0.0.1 --protocol=tcp -e 'SELECT 1' >/dev/null 2>&1; then
            return 0
        fi
        wr_n=$((wr_n + 1))
        sleep 1
    done
    return 1
}

status=0
tls="$BASE/tls"
make_certs "$tls"
HUNE_MYS_ADMIN_PASSWORD=$(secret)
HUNE_MYS_RO_PASSWORD=$(secret)
HUNE_MYS_BAD_PASSWORD=$(secret)
HUNE_MYS_PLUGIN_PASSWORD=$(secret)
export HUNE_MYS_ADMIN_PASSWORD HUNE_MYS_RO_PASSWORD HUNE_MYS_BAD_PASSWORD HUNE_MYS_PLUGIN_PASSWORD
# The port and the image of each version.
for v in $VERSIONS; do
    free_port
    eval "PORT_$(printf '%s' "$v" | tr . _)=$FP"
    img=$(image_for "$v")
    eval "IMAGE_$(printf '%s' "$v" | tr . _)=$img"
done
[ -x "$FIXTURE/apply.sh" ] || ci_die "tests/fixtures/mysql-source/apply.sh is not executable"
[ -x "$FIXTURE/selfcheck.sh" ] || ci_die "tests/fixtures/mysql-source/selfcheck.sh is not executable"

# The deviant accounts of the fixture and the check of each one (8e.13). A role grant is a line of M1, so it is
# found by the check M1 before M2 runs. M2 finds a role only through the global variable `mandatory_roles` of MySQL.
BAD_USERS="hune_bad_selectall:M1 hune_bad_insert:M1 hune_bad_exec:M1 hune_bad_file:M1 hune_bad_grantopt:M1 hune_bad_role:M1 hune_bad_role_nodef:M1 hune_bad_mysqldb:M1 hune_bad_proxy:M1 hune_bad_process:M1 hune_bad_dynamic:M1 hune_bad_tmp:M1 hune_bad_wild:M1"

# one_version VERSION : the steps 2 to 5 for one version. The output goes to the standard output. The result is the
# exit code: 0 when the version passes.
one_version() {
    v=$1
    vstatus=0
    product=$(product_of "$v")
    short=$(short_of "$v")
    vv=$(printf '%s' "$v" | tr . _)
    eval "port=\$PORT_$vv; image=\$IMAGE_$vv"
    cname="hune-mysql-$RUN-$short"
    if [ "$product" = mysql ]; then
        client=mysql
        root_var=MYSQL_ROOT_PASSWORD
    else
        client=mariadb
        root_var=MARIADB_ROOT_PASSWORD
    fi
    echo "== $product $v ($image)"
    pull=""
    [ "${HUNE_MYS_NO_PULL:-0}" != 1 ] || pull="--pull=never"
    # The environment of the container: the passwords come from the environment of this script, so no argument of
    # a command line holds one. The names with no value are copied from the environment.
    HUNE_MYS_PRODUCT=$product
    export HUNE_MYS_PRODUCT
    eval "$root_var=\$HUNE_MYS_ADMIN_PASSWORD; export $root_var"
    # shellcheck disable=SC2086
    if ! "$DOCKER" run -d $pull --name "$cname" --label "hune.job=$LABEL" \
        -p "127.0.0.1:$port:3306" \
        -e "$root_var" -e HUNE_MYS_PRODUCT -e HUNE_MYS_ADMIN_PASSWORD -e HUNE_MYS_RO_PASSWORD \
        -e HUNE_MYS_BAD_PASSWORD -e HUNE_MYS_PLUGIN_PASSWORD \
        -v "$tls:/certs:ro" -v "$FIXTURE:/fixtures:ro" \
        -v "$FIXTURE/apply.sh:/docker-entrypoint-initdb.d/10-hune-apply.sh:ro" \
        "$image" --ssl-ca=/certs/ca.pem --ssl-cert=/certs/server.pem --ssl-key=/certs/server.key \
        --require-secure-transport=OFF >"$BASE/run-$v.id" 2>"$BASE/run-$v.err"; then
        echo "error: the container of $product $v did not start" >&2
        cat "$BASE/run-$v.err" >&2
        return 1
    fi
    if ! wait_ready "$cname" "$client"; then
        echo "error: the server of $product $v did not become ready" >&2
        "$DOCKER" logs --tail 60 "$cname" >&2 || true
        return 1
    fi

    # The self check of the fixture.
    export DOCKER
    echo "-- fixture check of $product $v"
    "$FIXTURE/selfcheck.sh" "$cname" >"$BASE/self-$v.log" 2>&1 || vstatus=1
    echo "   $(grep -c '^ok' "$BASE/self-$v.log") ok, $(tail -n 1 "$BASE/self-$v.log")"
    grep -E '^FAIL' "$BASE/self-$v.log" || true
    grep -E '^info' "$BASE/self-$v.log" || true

    # The tests.
    export HUNE_TEST_MYS_VERSION="$v"
    export HUNE_TEST_MYS_PRODUCT="$product"
    export HUNE_TEST_MYS_HOST=localhost
    export HUNE_TEST_MYS_IP=127.0.0.1
    export HUNE_TEST_MYS_PORT="$port"
    export HUNE_TEST_MYS_DATABASE=shop
    export HUNE_TEST_MYS_OTHER_DATABASE=other
    export HUNE_TEST_MYS_ADMIN_USER=root
    export HUNE_TEST_MYS_ADMIN_PASSWORD="$HUNE_MYS_ADMIN_PASSWORD"
    export HUNE_TEST_MYS_RO_USER=hune_ro
    export HUNE_TEST_MYS_RO_PASSWORD="$HUNE_MYS_RO_PASSWORD"
    export HUNE_TEST_MYS_GOOD_USERS="hune_tbl hune_col"
    export HUNE_TEST_MYS_BAD_USERS="$BAD_USERS"
    export HUNE_TEST_MYS_BAD_PASSWORD="$HUNE_MYS_BAD_PASSWORD"
    export HUNE_TEST_MYS_ROLE=r_write
    if [ "$product" = mariadb ]; then
        export HUNE_TEST_MYS_SHA2_USER=hune_sha2
        export HUNE_TEST_MYS_ED_USER=hune_ed
        export HUNE_TEST_MYS_SHA256_USER=
        export HUNE_TEST_MYS_NOSSL_USER=hune_nossl
    else
        export HUNE_TEST_MYS_SHA2_USER=
        export HUNE_TEST_MYS_ED_USER=
        export HUNE_TEST_MYS_SHA256_USER=hune_sha256
        export HUNE_TEST_MYS_NOSSL_USER=
    fi
    export HUNE_TEST_MYS_PLUGIN_PASSWORD="$HUNE_MYS_PLUGIN_PASSWORD"
    export HUNE_TEST_MYS_CA_FILE="$tls/ca.pem"
    export HUNE_TEST_MYS_WRONG_CA_FILE="$tls/wrong-ca.pem"
    export HUNE_TEST_MYS_ORDERS_ROWS=10000
    export HUNE_TEST_MYS_DOCKER="$DOCKER"
    export HUNE_TEST_MYS_CONTAINER="$cname"
    export HUNE_TEST_MYS_CLIENT="$client"

    if [ -n "$DEV_DIR" ]; then
        # The tests are the work of the developer: write the variables and leave the server up.
        {
            echo "# Variables of the tests of $product $v. Source this file with the shell command ."
            env | grep '^HUNE_TEST_MYS_' | awk '{
                k = $0; sub(/=.*/, "", k); v = substr($0, length(k) + 2); gsub("\047", "\047\\\047\047", v)
                print "export " k "=\047" v "\047"
            }'
        } >"$BASE/env.sh"
        echo "mysqlsource: the server of $product $v is up; the variables are in $BASE/env.sh; remove it with --down $BASE"
        trap - EXIT INT TERM
        exit "$vstatus"
    fi

    run_rc=0
    run_tests "$BASE/run-$v.log" "$BASE/run-$v-noserver.log" || run_rc=1
    echo "-- cases of $product $v"
    CASE_FAILED=0
    case_report "$BASE/run-$v.log" "$BASE/run-$v-noserver.log" "$BASE/self-$v.log"
    [ "${CASE_FAILED:-0}" -eq 0 ] || ci_show_failures "$BASE/run-$v.log" "$BASE/run-$v-noserver.log"
    [ "$CASE_FAILED" -eq 0 ] || vstatus=1
    # The merge gate: a required case that failed or did not run fails the job. The case MY15 has no cargo test: the
    # self check gives it, so one line in the form of a cargo test line joins the log of the gate.
    cat "$BASE/run-$v.log" "$BASE/run-$v-noserver.log" >"$BASE/run-$v-all.log"
    if grep -q '^FAIL    MY15 ' "$BASE/self-$v.log"; then
        echo "test mysql_selfcheck::my15_the_account_alone ... FAILED" >>"$BASE/run-$v-all.log"
    elif grep -q '^ok      MY15 ' "$BASE/self-$v.log"; then
        echo "test mysql_selfcheck::my15_the_account_alone ... ok" >>"$BASE/run-$v-all.log"
    fi
    ci_gate_evaluate mysqlsource "$BASE/run-$v-all.log" "$run_rc" || vstatus=1
    if [ "$run_rc" -ne 0 ] && [ "$CASE_FAILED" -eq 0 ]; then
        echo "error: a test run failed with no failed case (build error or a test that is not a case)" >&2
        tail -n 30 "$BASE/run-$v.log" >&2
        vstatus=1
    fi
    "$DOCKER" rm -f -v "$cname" >/dev/null 2>&1 || true
    return "$vstatus"
}

# The versions run at the same time, each one with its own port and its own output file.
# The build of the tests starts first, in the background, so the compile runs while the servers start.
# The step `cargo fetch` needs the network only for a crate that is not in the cache; the tests run offline.
if [ -n "$DEV_DIR" ]; then
    # --dev: the server of the first version stays up. one_version exits after it wrote the file env.sh.
    set -- $VERSIONS
    one_version "$1"
    exit "$?"
fi
(
    cargo fetch --locked >/dev/null 2>&1 || ci_warn "cargo fetch failed: the tests build from the cache only"
    RT_NORUN=--no-run run_tests "$BASE/prebuild.log" "$BASE/prebuild-noserver.log" >/dev/null 2>&1
) &
prebuild_pid=$!
pids=
for v in $VERSIONS; do
    (one_version "$v") >"$BASE/out-$v.txt" 2>&1 &
    pids="$pids $!"
done
for p in $pids; do
    wait "$p" || status=1
done
wait "$prebuild_pid" || true
for v in $VERSIONS; do
    cat "$BASE/out-$v.txt"
    [ ! -f "$BASE/run-$v.log" ] || cat "$BASE/run-$v.log" "$BASE/run-$v-noserver.log" >>"$LOG"
done

if [ "$status" -eq 0 ]; then
    echo "mysqlsource: ok"
else
    echo "mysqlsource: FAILED"
fi
exit "$status"
