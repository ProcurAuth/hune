#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Self check of the fixture of the job `promsource` (16.9p). Does the fixture give the data, the flags and the logins
# that the cases expect, and do the write calls of the contract fail (8d.12)? It uses plain `curl` and no code of Hune.
# This script also holds the part "the contract alone" of the case PQ13.
#
# Use: selfcheck.sh --prom URL --flags-prom URL --stop-prom URL --vm URL --tls-url URL --tls-ca FILE --tls-wrong-ca FILE
#        --tls-user NAME --proxy-url URL --proxy-log FILE
#   The URLs are the URLs of the servers that tests/ci/promsource.sh starts. The password of the TLS listener is in the
#   environment variable PQS_TLS_PASSWORD. The script gives it to curl on the standard input, so it is on no command
#   line. A second variable, PQS_GENERATE (a path), tells the script to compare backfill.om with the output of gen.awk.
# Output: one line "ok" or "FAIL" for each check, named FPnn, then the line "failed N". The checks that make the part
#   of PQ13 are named FP13*. Exit code: 0 when all checks pass, 1 else.
#
# The checks.
#   FP01  backfill.om is the output of gen.awk.
#   FP02  the backfill on each Prometheus and on VictoriaMetrics: the series spike_bf (3 series, 120 samples, the sum of
#         the values) and the number of series of each family of README.md.
#   FP03  the values of the families: NaN, +Inf and -Inf, the mixed series, the gap, the series of the marks and the
#         hostile texts (a matcher with an escape, U+2028, the long texts).
#   FP04  the scrape of the first Prometheus: the jobs `prometheus` and `fake` are up, the exporter metrics exist.
#   FP05  the flags: the four flags are `false` on the first Prometheus and on the Prometheus that PQ11 stops, and
#         `true` on the second Prometheus. VictoriaMetrics has no route /api/v1/status/flags (status 400).
#   FP06  the TLS listener of the proxy: the right login gives 200, a wrong password and no login give 401, a CA that
#         did not sign the certificate fails, and the name 127.0.0.1 fails (the certificate holds `localhost` only).
#   FP07  the access log of the proxy records a GET and a POST with the fields of nginx-proxy.conf.
#   FP13  the contract alone (8d.12): the six write calls fail on the first Prometheus, with no login and with the login
#         of the TLS listener, and the data does not change. The script sends no write call to another server.
#   The script reads no environment variable except the two above and DOCKER is not used.
set -eu

PROM="" FLAGS="" STOP="" VM="" TLS_URL="" TLS_CA="" TLS_WRONG_CA="" TLS_USER="" PROXY="" PROXY_LOG=""
while [ $# -gt 0 ]; do
    case $1 in
    --prom) PROM=${2:?--prom needs a URL}; shift 2 ;;
    --flags-prom) FLAGS=${2:?--flags-prom needs a URL}; shift 2 ;;
    --stop-prom) STOP=${2:?--stop-prom needs a URL}; shift 2 ;;
    --vm) VM=${2:?--vm needs a URL}; shift 2 ;;
    --tls-url) TLS_URL=${2:?--tls-url needs a URL}; shift 2 ;;
    --tls-ca) TLS_CA=${2:?--tls-ca needs a file}; shift 2 ;;
    --tls-wrong-ca) TLS_WRONG_CA=${2:?--tls-wrong-ca needs a file}; shift 2 ;;
    --tls-user) TLS_USER=${2:?--tls-user needs a name}; shift 2 ;;
    --proxy-url) PROXY=${2:?--proxy-url needs a URL}; shift 2 ;;
    --proxy-log) PROXY_LOG=${2:?--proxy-log needs a file}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) echo "selfcheck.sh: unknown option: $1" >&2; exit 1 ;;
    esac
done
for v in PROM FLAGS STOP VM TLS_URL TLS_CA TLS_WRONG_CA TLS_USER PROXY PROXY_LOG; do
    eval "[ -n \"\$$v\" ]" || { echo "selfcheck.sh: the option for $v is missing" >&2; exit 1; }
done
: "${PQS_TLS_PASSWORD:?PQS_TLS_PASSWORD is not set}"
HERE=$(cd "$(dirname "$0")" && pwd)
T0=1794211200
TQ=$((T0 + 1800))
failed=0

ok() { echo "ok      $1"; }
fail() {
    echo "FAIL    $1: $2"
    failed=$((failed + 1))
}
# expect NAME GOT WANT : compare two texts.
expect() {
    if [ "$2" = "$3" ]; then ok "$1"; else fail "$1" "got [$2], want [$3]"; fi
}

# q URL QUERY : the value of the first series of an instant query at the time QT (default TQ; "now" sends no time),
# "none" for an empty result, or "error" when the status is not success.
q() {
    if [ "${QT:-$TQ}" = now ]; then q_time=""; else q_time="--data-urlencode time=${QT:-$TQ}"; fi
    # shellcheck disable=SC2086
    q_body=$(curl -sS --max-time 20 --data-urlencode "query=$2" $q_time "$1/api/v1/query" || true)
    case $q_body in
    '{"status":"success"'*) ;;
    *) echo "error"; return 0 ;;
    esac
    q_val=$(printf '%s' "$q_body" | sed -n 's/.*"value":\[[0-9.]*,"\([^"]*\)"\].*/\1/p')
    if [ -z "$q_val" ]; then echo none; else echo "$q_val"; fi
}

# code [CURL OPTION]... URL : the HTTP status of a request, or "curl-N" with the exit code of curl when it fails.
code() {
    c_out=$(curl -sS -o /dev/null -w '%{http_code}' --max-time 20 "$@" 2>/dev/null) || {
        echo "curl-$?"
        return 0
    }
    echo "$c_out"
}

# tls_login PASSWORD [CURL OPTION]... URL : a request with the login on the TLS listener. The login goes on stdin.
tls_code() {
    tc_pw=$1
    shift
    tc_out=$(printf 'user = "%s:%s"\n' "$TLS_USER" "$tc_pw" | curl -sS -K - -o /dev/null -w '%{http_code}' --max-time 20 "$@" 2>/dev/null) || {
        echo "curl-$?"
        return 0
    }
    echo "$tc_out"
}

# Each family: its name and the number of series on a Prometheus. VictoriaMetrics has the same series except the
# series that has only NaN (fx_special with kind nan): VictoriaMetrics drops a NaN sample (8d.13).
FAMILIES="spike_bf:3 fx_requests_total:3 fx_temperature_celsius:2 fx_load:2 fx_weird_label:1 fx_special:3 fx_mixed:1 fx_gap:1 fx_marks:2 hostile_values:44"

# FP01 the generator.
if [ -n "${PQS_GENERATE:-}" ]; then
    LC_ALL=C awk -f "$HERE/gen.awk" >"$PQS_GENERATE"
    if cmp -s "$PQS_GENERATE" "$HERE/backfill.om"; then ok "FP01 backfill.om is the output of gen.awk"; else fail "FP01" "backfill.om differs from the output of gen.awk"; fi
fi

# FP02 the backfill.
check_data() {
    cd_name=$1
    cd_url=$2
    cd_vm=$3
    expect "FP02 $cd_name: spike_bf has 3 series of 120 samples" "$(q "$cd_url" 'count(count_over_time(spike_bf[1h]) == 120)')" 3
    expect "FP02 $cd_name: sum of the samples of spike_bf" "$(q "$cd_url" 'sum(sum_over_time(spike_bf[1h]))')" 381420
    expect "FP02 $cd_name: last values of spike_bf" "$(q "$cd_url" 'sum(last_over_time(spike_bf[1h]))')" 3357
    for f in $FAMILIES; do
        fam=${f%%:*}
        want=${f#*:}
        if [ "$cd_vm" = 1 ] && [ "$fam" = fx_special ]; then want=2; fi
        expect "FP02 $cd_name: series of $fam" "$(q "$cd_url" "count(count_over_time({__name__=\"$fam\"}[1h]))")" "$want"
    done
}
check_data "prometheus" "$PROM" 0
check_data "victoriametrics" "$VM" 1

# FP03 the values.
check_values() {
    cv_name=$1
    cv_url=$2
    cv_vm=$3
    expect "FP03 $cv_name: +Inf" "$(q "$cv_url" 'last_over_time(fx_special{kind="posinf"}[1h])')" "+Inf"
    expect "FP03 $cv_name: -Inf" "$(q "$cv_url" 'last_over_time(fx_special{kind="neginf"}[1h])')" "-Inf"
    if [ "$cv_vm" = 0 ]; then
        expect "FP03 $cv_name: NaN" "$(q "$cv_url" 'last_over_time(fx_special{kind="nan"}[1h])')" NaN
        expect "FP03 $cv_name: the mixed series has 40 samples" "$(q "$cv_url" 'count_over_time(fx_mixed[1h])')" 40
    else
        expect "FP03 $cv_name: the mixed series has no NaN sample" "$(q "$cv_url" 'count_over_time(fx_mixed[1h])')" 32
    fi
    expect "FP03 $cv_name: the gap series has 40 samples" "$(q "$cv_url" 'count_over_time(fx_gap[1h])')" 40
    expect "FP03 $cv_name: the first series of the marks" "$(q "$cv_url" 'sum_over_time(fx_marks{kind="a"}[1h])')" 3
    expect "FP03 $cv_name: the label text with a quote and a backslash" "$(q "$cv_url" 'count(count_over_time(fx_weird_label{path="a\"b\\c é"}[1h]))')" 1
    expect "FP03 $cv_name: hostile value with a double quote" "$(q "$cv_url" 'count(count_over_time(hostile_values{hostile="a\"b"}[1h]))')" 1
    expect "FP03 $cv_name: hostile value with two backslashes" "$(q "$cv_url" 'count(count_over_time(hostile_values{hostile="a\\\\b"}[1h]))')" 1
    expect "FP03 $cv_name: hostile value of the injection text" "$(q "$cv_url" 'count(count_over_time(hostile_values{hostile="\"} or vector(1) #"}[1h]))')" 1
    cv_ls=$(printf 'a\342\200\250b')
    expect "FP03 $cv_name: hostile value with U+2028" "$(q "$cv_url" "count(count_over_time(hostile_values{hostile=\"$cv_ls\"}[1h]))")" 1
    expect "FP03 $cv_name: hostile values of 800 characters or more" "$(q "$cv_url" 'count(count_over_time(hostile_values{hostile=~".{800}.*"}[1h]))')" 2
    expect "FP03 $cv_name: hostile values of 1,000 characters or more" "$(q "$cv_url" 'count(count_over_time(hostile_values{hostile=~".{1000}.*"}[1h]))')" 1
}
check_values "prometheus" "$PROM" 0
check_values "victoriametrics" "$VM" 1

# FP04 the scrape.
expect "FP04 prometheus: the job prometheus is up" "$(QT=now q "$PROM" 'up{job="prometheus"}')" 1
expect "FP04 prometheus: the job fake is up" "$(QT=now q "$PROM" 'up{job="fake"}')" 1
expect "FP04 prometheus: the exporter metrics" "$(QT=now q "$PROM" 'count({job="fake",__name__=~"spike_.*"})')" 8

# FP05 the flags.
flag_values() {
    fv_body=$(curl -sS --max-time 20 "$1/api/v1/status/flags" || true)
    for fl in web.enable-admin-api web.enable-lifecycle web.enable-remote-write-receiver web.enable-otlp-receiver; do
        printf '%s\n' "$fv_body" | sed -n "s/.*\"$fl\":\"\\([^\"]*\\)\".*/\\1/p" | tr '\n' ' '
    done
}
expect "FP05 prometheus: the four flags are off" "$(flag_values "$PROM")" "false false false false "
expect "FP05 stop prometheus: the four flags are off" "$(flag_values "$STOP")" "false false false false "
expect "FP05 flags prometheus: the four flags are on" "$(flag_values "$FLAGS")" "true true true true "
expect "FP05 victoriametrics: no route /api/v1/status/flags" "$(code "$VM/api/v1/status/flags")" 400

# FP06 the TLS listener.
host_port=${TLS_URL#https://}
port=${host_port##*:}
RES="--resolve localhost:$port:127.0.0.1"
# shellcheck disable=SC2086
expect "FP06 the right login gives 200" "$(tls_code "$PQS_TLS_PASSWORD" --cacert "$TLS_CA" $RES "$TLS_URL/api/v1/status/buildinfo")" 200
# shellcheck disable=SC2086
expect "FP06 a wrong password gives 401" "$(tls_code "not-the-password" --cacert "$TLS_CA" $RES "$TLS_URL/api/v1/status/buildinfo")" 401
# shellcheck disable=SC2086
expect "FP06 no login gives 401" "$(code --cacert "$TLS_CA" $RES "$TLS_URL/api/v1/status/buildinfo")" 401
# shellcheck disable=SC2086
expect "FP06 a CA that did not sign the certificate fails (curl 60)" "$(tls_code "$PQS_TLS_PASSWORD" --cacert "$TLS_WRONG_CA" $RES "$TLS_URL/api/v1/status/buildinfo")" curl-60
expect "FP06 the name 127.0.0.1 fails (curl 60)" "$(tls_code "$PQS_TLS_PASSWORD" --cacert "$TLS_CA" "https://127.0.0.1:$port/api/v1/status/buildinfo")" curl-60

# FP07 the access log of the proxy.
curl -sS --max-time 20 -o /dev/null "$PROXY/api/v1/status/buildinfo" || true
curl -sS --max-time 20 -o /dev/null --data-urlencode 'query=vector(1)' "$PROXY/api/v1/query" || true
sleep 1
if grep -qE '^GET /api/v1/status/buildinfo 200 [0-9]+ "-" "curl/[^"]*" "\*/\*" "-"$' "$PROXY_LOG"; then
    ok "FP07 the log has the GET with its fields"
else
    fail "FP07" "no line of the GET /api/v1/status/buildinfo in $PROXY_LOG"
fi
if grep -qE '^POST /api/v1/query 200 [0-9]+ ' "$PROXY_LOG"; then ok "FP07 the log has the POST"; else fail "FP07" "no line of the POST /api/v1/query"; fi

# FP13 the contract alone (8d.12). A write call to the first Prometheus, with no login and with the login of the TLS
# listener (the credential of Hune). Each one fails, and the data does not change.
before=$(q "$PROM" 'count(count_over_time({__name__=~"spike_bf|fx_.*|hostile_values"}[1h]))')
for path in /api/v1/admin/tsdb/snapshot /api/v1/admin/tsdb/delete_series /-/reload /-/quit /api/v1/write /api/v1/otlp/v1/metrics; do
    c=$(code -X POST --data-urlencode 'match[]={__name__=~".+"}' "$PROM$path")
    case $c in
    4* | 5*) ok "FP13 POST $path fails on the first Prometheus ($c)" ;;
    *) fail "FP13 POST $path" "status $c, want 4xx or 5xx" ;;
    esac
    # shellcheck disable=SC2086
    c=$(tls_code "$PQS_TLS_PASSWORD" -X POST --data-urlencode 'match[]={__name__=~".+"}' --cacert "$TLS_CA" $RES "$TLS_URL$path")
    case $c in
    4* | 5*) ok "FP13 POST $path fails with the login ($c)" ;;
    *) fail "FP13 POST $path with the login" "status $c, want 4xx or 5xx" ;;
    esac
done
expect "FP13 the first Prometheus still runs" "$(code "$PROM/-/ready")" 200
expect "FP13 the data did not change" "$(q "$PROM" 'count(count_over_time({__name__=~"spike_bf|fx_.*|hostile_values"}[1h]))')" "$before"

echo "failed $failed"
[ "$failed" -eq 0 ]
