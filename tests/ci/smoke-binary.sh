#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Smoke test of one Hune binary (16.17, 17.3). It needs no Docker and no network, and it ends in less than 30 s.
# Use: tests/ci/smoke-binary.sh BINARY
#   BINARY is the path of a `hune` binary that runs on this machine.
# Checks:
#   1. `hune version` prints the name, a version and a commit.
#   2. `hune check-config` accepts the volume example of deploy/compose/volume, with the paths of a work folder.
#   3. `hune serve` starts on free ports of 127.0.0.1, and GET /livez on the ops listener gives 200.
#   4. GET /api/dashboards on the main listener gives 200.
#   5. SIGTERM stops the server with the exit code 0.
# The release script tests/ci/release-build.sh runs this script on the fat binary. The jobs of the gate test the binary of
# the profile `ci` in full: this script is the quick check that a binary of any profile starts and stops.
set -eu
. "$(dirname "$0")/ci-lib.sh"
[ "$#" -eq 1 ] || ci_die "use: tests/ci/smoke-binary.sh BINARY"
bin=$1
[ -x "$bin" ] || ci_die "the binary $bin does not exist or is not executable"
# Make the path absolute before ci_init moves to the root.
case $bin in /*) ;; *) bin=$PWD/$bin ;; esac
ci_init

mkdir -p "$ROOT/target"
work=$(mktemp -d "$ROOT/target/ci-smoke.XXXXXX")
pid=
cleanup() {
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
        kill -KILL "$pid" 2>/dev/null || true
    fi
    rm -f "$ROOT/target/ci-ports/${port:-none}" "$ROOT/target/ci-ports/${ops_port:-none}"
    rm -rf "$work"
}
trap cleanup EXIT INT TERM

# ---- 1. version ----
ver=$("$bin" version) || ci_die "smoke: hune version failed"
case $ver in
"hune "[0-9]*" "????????????*) echo "smoke: $ver" ;;
*) ci_die "smoke: hune version must print 'hune <version> <commit> <target>', found '$ver'" ;;
esac

# ---- 2. check-config ----
port=$(ci_free_port)
ops_port=$(ci_free_port)
mkdir -p "$work/secrets" "$work/dashboards"
cp "$ROOT/tests/fixtures/config/ca-a.pem" "$work/secrets/clickhouse_ca.pem"
printf 'test-secret-clickhouse_password' >"$work/secrets/clickhouse_password"
sed -e "s#0.0.0.0:8080#127.0.0.1:$port#" -e "s#0.0.0.0:9090#127.0.0.1:$ops_port#" \
    -e "s#/run/secrets#$work/secrets#g" -e "s#/var/lib/hune/dashboards#$work/dashboards#" \
    "$ROOT/deploy/compose/volume/config.hcl" >"$work/config.hcl"
"$bin" check-config -c "$work/config.hcl" >"$work/check.log" 2>&1 || {
    cat "$work/check.log" >&2
    ci_die "smoke: check-config refused the configuration"
}
echo "smoke: check-config ok"

# ---- 3. serve and the health route ----
"$bin" serve -c "$work/config.hcl" >"$work/serve.log" 2>&1 &
pid=$!
i=0
ready=0
while [ "$i" -lt 100 ]; do
    if ! kill -0 "$pid" 2>/dev/null; then
        cat "$work/serve.log" >&2
        ci_die "smoke: the server ended before it was ready"
    fi
    if [ "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$ops_port/livez" || true)" = 200 ]; then
        ready=1
        break
    fi
    i=$((i + 1))
    sleep 0.2
done
if [ "$ready" -ne 1 ]; then
    cat "$work/serve.log" >&2
    ci_die "smoke: GET /livez did not give 200 in 20 s"
fi
echo "smoke: /livez 200"

# ---- 4. one API read ----
# The ops listener can answer before the main listener binds its port: try again for 10 s.
i=0
code=000
while [ "$i" -lt 50 ] && [ "$code" != 200 ]; do
    code=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/api/dashboards" || true)
    [ "$code" = 200 ] || sleep 0.2
    i=$((i + 1))
done
if [ "$code" != 200 ]; then
    cat "$work/serve.log" >&2
    ci_die "smoke: GET /api/dashboards gave $code, expected 200"
fi
echo "smoke: GET /api/dashboards 200"

# ---- 5. SIGTERM ----
kill -TERM "$pid"
i=0
while [ "$i" -lt 150 ] && kill -0 "$pid" 2>/dev/null; do
    i=$((i + 1))
    sleep 0.2
done
if kill -0 "$pid" 2>/dev/null; then
    cat "$work/serve.log" >&2
    ci_die "smoke: the server did not stop in 30 s after SIGTERM"
fi
rc=0
wait "$pid" || rc=$?
pid=
[ "$rc" -eq 0 ] || {
    cat "$work/serve.log" >&2
    ci_die "smoke: the server stopped with the exit code $rc, expected 0"
}
echo "smoke: SIGTERM exit 0"
echo "smoke: ok"
