#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `store-pg` (5.33 to 5.36, 16.6, 16.14): the PostgreSQL tests of the store on PostgreSQL 15 and 18.
# Use: tests/ci/store-pg.sh [--versions "15 18"] [--tests "pg_suite pg_transfer pg_sp pg_unit pg_schema pg_priv pg_alerts pg_alert_state"]
#   [--filter "TEST_NAME_PART"]
#   For each version, the script starts one primary container on 127.0.0.1 with TLS, creates the
#   two roles of the store (owner and application) and one role for replication, and starts a
#   second container as a hot standby of the primary (pg_basebackup -R). It runs the tests of the
#   crate hune-store that are ignored without a server, and removes the containers and the network.
#   The tests make their databases, with the owner role as database owner, and the schema.
#   The standby is a real standby: the test of the owner connection to a standby needs it.
#   Names of the containers start with `hune-test-pg`. The script reads the images from the
#   local cache and sends nothing to a registry.
#   Variables: DOCKER (the docker command, default `docker`), HUNE_PG_VERSIONS.
set -eu

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
. "$ROOT/tests/ci/ci-lib.sh"
if [ -d "$HOME/.cargo/bin" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi
DOCKER=${DOCKER:-docker}
VERSIONS=${HUNE_PG_VERSIONS:-"15 18"}
TESTS="pg_suite pg_transfer pg_sp pg_unit pg_schema pg_priv pg_alerts pg_alert_state"
FILTER=""
while [ $# -gt 0 ]; do
    case $1 in
    --versions) VERSIONS=$2; shift 2 ;;
    --tests) TESTS=$2; shift 2 ;;
    --filter) FILTER=$2; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) echo "error: unknown option: $1" >&2; exit 1 ;;
    esac
done

RUN=$$
TLS="$ROOT/target/store-pg-tls-$RUN"
LOG="$ROOT/target/store-pg.log"
mkdir -p "$ROOT/target" "$TLS"
chmod 755 "$TLS"
: >"$LOG"
CONTAINERS=""
NETWORKS=""

cleanup() {
    for c in $CONTAINERS; do
        $DOCKER rm -f -v "$c" >/dev/null 2>&1 || true
    done
    for n in $NETWORKS; do
        $DOCKER network rm "$n" >/dev/null 2>&1 || true
    done
    rm -rf "$TLS" "$LOG.run"
    ci_net_release
}
trap cleanup EXIT INT TERM

# One CA and one server certificate for `localhost` and 127.0.0.1, and a second CA that signed nothing.
make_certs() {
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$TLS/ca.key" -out "$TLS/ca.pem" -days 2 \
        -subj "/CN=hune-test-ca" >/dev/null 2>&1
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$TLS/wrong-ca.key" -out "$TLS/wrong-ca.pem" -days 2 \
        -subj "/CN=hune-test-wrong-ca" >/dev/null 2>&1
    openssl req -newkey rsa:2048 -nodes -keyout "$TLS/server.key" -out "$TLS/server.csr" \
        -subj "/CN=localhost" >/dev/null 2>&1
    printf 'subjectAltName=DNS:localhost,IP:127.0.0.1\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n' \
        >"$TLS/server.ext"
    openssl x509 -req -in "$TLS/server.csr" -CA "$TLS/ca.pem" -CAkey "$TLS/ca.key" -CAcreateserial \
        -out "$TLS/server.crt" -days 2 -extfile "$TLS/server.ext" >/dev/null 2>&1
    chmod 644 "$TLS"/*
}

# start_pg VERSION : start the primary and its standby, and wait until both take TCP connections.
start_pg() {
    v=$1
    name="hune-test-pg$v-$RUN"
    net="hune-test-pg-net$v-$RUN"
    CONTAINERS="$CONTAINERS $name $name-standby"
    NETWORKS="$NETWORKS $net"
    # An explicit subnet from the pool of the gate: the network never takes a default address pool of Docker (16.17a).
    subnet=$(ci_net_subnet) || return 1
    $DOCKER network create --subnet "$subnet" "$net" >/dev/null
    $DOCKER run -d --name "$name" --network "$net" -e POSTGRES_PASSWORD=adminpw -p 127.0.0.1::5432 -v "$TLS:/tls:ro" \
        --entrypoint sh "postgres:$v" -c '
        mkdir -p /var/tls && cp /tls/server.crt /tls/server.key /var/tls/ &&
        chown postgres:postgres /var/tls/* && chmod 600 /var/tls/server.key &&
        exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/var/tls/server.crt \
            -c ssl_key_file=/var/tls/server.key -c fsync=off -c full_page_writes=off -c max_connections=300' \
        >/dev/null
    i=0
    until $DOCKER exec "$name" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; do
        i=$((i + 1))
        [ $i -lt 90 ] || { echo "error: $name does not start" >&2; $DOCKER logs "$name" >&2; return 1; }
        sleep 1
    done
    # The first server of the image stops after its init: wait for the final one.
    sleep 2
    until $DOCKER exec "$name" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; do sleep 1; done
    # The two roles of the store, and one role for the replication of the standby. The tests make
    # their databases (owned by the owner role) and the schema. No grant is made here.
    $DOCKER exec "$name" psql -U postgres -v ON_ERROR_STOP=1 \
        -c "CREATE ROLE hune_owner LOGIN PASSWORD 'ownerpw'" \
        -c "CREATE ROLE hune_app LOGIN PASSWORD 'apppw'" \
        -c "CREATE ROLE hune_repl REPLICATION LOGIN PASSWORD 'replpw'" \
        -c "CREATE ROLE hune_cb_pw NOLOGIN" -c "CREATE ROLE hune_cb_trust NOLOGIN" >/dev/null
    # The tests of the channel binding make roles that are members of the two groups: a TLS connection of a member uses
    # the method `password` or `trust`, which have no channel binding. A connection without TLS keeps the default method.
    $DOCKER exec "$name" sh -c 'f="$PGDATA/pg_hba.conf" &&
        { echo "hostssl all +hune_cb_pw all password"; echo "hostssl all +hune_cb_trust all trust"; cat "$f"; } >"$f.new" &&
        cat "$f.new" >"$f" && rm "$f.new" &&
        echo "host replication hune_repl all scram-sha-256" >>"$f"'
    $DOCKER exec "$name" psql -U postgres -c "SELECT pg_reload_conf()" >/dev/null
    PORT=$($DOCKER port "$name" 5432/tcp | head -n 1 | sed 's/.*://')
    CURRENT=$name
    # The standby: a copy of the primary with pg_basebackup -R. It needs max_connections at least
    # as high as the primary.
    $DOCKER run -d --name "$name-standby" --network "$net" -p 127.0.0.1::5432 --entrypoint sh "postgres:$v" -c '
        mkdir -p "$PGDATA" && chown postgres:postgres "$PGDATA" && chmod 700 "$PGDATA" &&
        PGPASSWORD=replpw gosu postgres pg_basebackup -h '"$name"' -U hune_repl -D "$PGDATA" -R -X stream -w &&
        exec gosu postgres postgres -c hot_standby=on -c max_connections=300' >/dev/null
    i=0
    until $DOCKER exec "$name-standby" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; do
        i=$((i + 1))
        [ $i -lt 90 ] || { echo "error: $name-standby does not start" >&2; $DOCKER logs "$name-standby" >&2; return 1; }
        sleep 1
    done
    STANDBY_PORT=$($DOCKER port "$name-standby" 5432/tcp | head -n 1 | sed 's/.*://')
}

status=0
make_certs
for v in $VERSIONS; do
    echo "== PostgreSQL $v"
    start_pg "$v"
    export HUNE_TEST_PG_HOST=127.0.0.1
    export HUNE_TEST_PG_PORT="$PORT"
    export HUNE_TEST_PG_STANDBY_HOST=127.0.0.1
    export HUNE_TEST_PG_STANDBY_PORT="$STANDBY_PORT"
    export HUNE_TEST_PG_ADMIN_USER=postgres
    export HUNE_TEST_PG_ADMIN_PASSWORD=adminpw
    export HUNE_TEST_PG_OWNER_USER=hune_owner
    export HUNE_TEST_PG_OWNER_PASSWORD=ownerpw
    export HUNE_TEST_PG_APP_USER=hune_app
    export HUNE_TEST_PG_APP_PASSWORD=apppw
    export HUNE_TEST_PG_CA_FILE="$TLS/ca.pem"
    export HUNE_TEST_PG_WRONG_CA_FILE="$TLS/wrong-ca.pem"
    export HUNE_TEST_PG_SERVER_NAME=localhost
    set --
    for t in $TESTS; do set -- "$@" --test "$t"; done
    cargo test -p hune-store --features conformance --locked "$@" -- $FILTER --include-ignored --test-threads=8 \
        >"$LOG.run" 2>&1 || status=1
    cat "$LOG.run" | tee -a "$LOG"
    $DOCKER rm -f -v "$CURRENT" "$CURRENT-standby" >/dev/null 2>&1 || true
    $DOCKER network rm "hune-test-pg-net$v-$RUN" >/dev/null 2>&1 || true
    ci_net_release "$subnet"
done
exit $status
