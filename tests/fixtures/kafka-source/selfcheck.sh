#!/bin/sh
# Self check of the fixture of the job `kafkasource` (16.9c): does apply.sh give the users and the data that the cases
# expect, and does the account of 8c.14 have no right to write? It uses plain clients of the images only (the scripts
# kafka-*.sh and rpk). It needs no code of Hune. This script also holds the case KF13.
#
# Use: selfcheck.sh --broker kafka|redpanda --container NAME --tools NAME --plain-port PORT --tls-port PORT
#   The options are the options of apply.sh, with the port of the listener with TLS. The containers run the compose
#   project tests/compose/kafkasource.yaml. The script runs each client with `docker exec`.
# Environment (mandatory): KFS_ADMIN_PASSWORD, KFS_RO_PASSWORD, KFS_RO256_PASSWORD, KFS_BAD_PASSWORD.
#   The passwords go to the containers as process variables of `docker exec`. Not one of them is on a command line of
#   the host. Environment (optional): DOCKER (default docker).
# Output: one line "ok" or "FAIL" for each check, named FKnn, then the line "failed N". The checks that make the case
#   KF13 are named FK13*. Exit code: 0 when all checks pass, 1 else.
#
# The checks.
#   FK01  the end offset of each topic, and the start offset 0 (the counts of apply.sh).
#   FK02  the topic bytes: the exact bytes of its 8 records, with keys, values and headers.
#   FK03  the codecs: each topic codec-* has the codec of its name and the records of codec-none (by rpk).
#   FK04  the topic logtime has the timestamp type LogAppendTime; the topic txn has 3,000 records that a reader with the
#         isolation read_committed sees, and it has transaction markers; the topic big has one record of 5 MiB.
#   FK05  the group g1 has committed 1,000 offsets on orders; the group g2 has no commit.
#   FK06  the logins: SCRAM-SHA-512, SCRAM-SHA-256 and PLAIN on the listener with TLS, with the CA of the run; the
#         listener with no TLS; a wrong password, a wrong CA and the name 127.0.0.1 (no IP address in the certificate)
#         fail. The deviant users log in.
#   FK13  the account alone (8c.14). The user hune_ro tries each action of the list of 8c.14 with the scripts of
#         Apache Kafka (FK13-kt-*) and with rpk (FK13-rp-*). Each action fails with its code, and the topic orders
#         does not change. A fetch of orders with no group works.
#   The code of a failure is the code of the Kafka protocol. The tools print its name or the name of its Java class:
#   29 TOPIC_AUTHORIZATION_FAILED, 30 GROUP_AUTHORIZATION_FAILED, 31 CLUSTER_AUTHORIZATION_FAILED.
#   Finding of the first run, for 8c.14: a producer with the default settings (idempotent) gets 31 from InitProducerId,
#   not 29, on both brokers. A producer with enable.idempotence=false gets 29. rpk has no such option, so FK13-rp-produce
#   expects 31.
set -eu

DOCKER=${DOCKER:-docker}
BROKER=""
CONTAINER=""
TOOLS=""
PLAIN_PORT=""
TLS_PORT=""
while [ $# -gt 0 ]; do
    case $1 in
    --broker) BROKER=${2:?--broker needs a value}; shift 2 ;;
    --container) CONTAINER=${2:?--container needs a name}; shift 2 ;;
    --tools) TOOLS=${2:?--tools needs a name}; shift 2 ;;
    --plain-port) PLAIN_PORT=${2:?--plain-port needs a port}; shift 2 ;;
    --tls-port) TLS_PORT=${2:?--tls-port needs a port}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) echo "selfcheck.sh: unknown option: $1" >&2; exit 1 ;;
    esac
done
case $BROKER in kafka | redpanda) ;; *) echo "selfcheck.sh: --broker is kafka or redpanda" >&2; exit 1 ;; esac
[ -n "$CONTAINER" ] && [ -n "$TOOLS" ] && [ -n "$PLAIN_PORT" ] && [ -n "$TLS_PORT" ] ||
    { echo "selfcheck.sh: a broker option is missing" >&2; exit 1; }
: "${KFS_ADMIN_PASSWORD:?KFS_ADMIN_PASSWORD is not set}"
: "${KFS_RO_PASSWORD:?KFS_RO_PASSWORD is not set}"
: "${KFS_RO256_PASSWORD:?KFS_RO256_PASSWORD is not set}"
: "${KFS_BAD_PASSWORD:?KFS_BAD_PASSWORD is not set}"
KFS_PLAIN_PORT=$PLAIN_PORT
export KFS_PLAIN_PORT KFS_ADMIN_PASSWORD KFS_RO_PASSWORD KFS_RO256_PASSWORD KFS_BAD_PASSWORD

if [ "$BROKER" = kafka ]; then
    KCON=$CONTAINER
    RCON=$TOOLS
else
    RCON=$CONTAINER
    KCON=$TOOLS
fi
KT=/fixtures/kt.sh
RP=/fixtures/rp.sh

# cx CONTAINER SCRIPT : run a shell script in a container. The variables KFS_* that the caller exported go along.
cx() {
    "$DOCKER" exec -i -e KFS_PLAIN_PORT -e KFS_ADMIN_PASSWORD -e KFS_CLIENT_USER -e KFS_CLIENT_PASSWORD \
        -e KFS_CLIENT_MECHANISM -e KFS_CLIENT_TLS -e KFS_CLIENT_BOOTSTRAP -e KFS_CLIENT_CA -e KFS_CLIENT_EXTRA \
        "$1" timeout "${KFS_CMD_TIMEOUT:-90}" sh -c "$2"
}
kt() { cx "$KCON" "$*"; }
rp() { cx "$RCON" "$*"; }

# The users. Each function sets the login of the calling shell; the checks run in subshells.
as_ro() { export KFS_CLIENT_USER=hune_ro KFS_CLIENT_PASSWORD=$KFS_RO_PASSWORD KFS_CLIENT_MECHANISM=SCRAM-SHA-512; }
as_ro256() { export KFS_CLIENT_USER=hune_ro256 KFS_CLIENT_PASSWORD=$KFS_RO256_PASSWORD KFS_CLIENT_MECHANISM=SCRAM-SHA-256; }
as_bad() { export KFS_CLIENT_USER=$1 KFS_CLIENT_PASSWORD=$KFS_BAD_PASSWORD KFS_CLIENT_MECHANISM=SCRAM-SHA-512; }
via_tls() { export KFS_CLIENT_TLS=1 KFS_CLIENT_BOOTSTRAP="${1:-localhost}:$TLS_PORT"; }

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT INT TERM

# ---- The result lines. A check writes lines to a file of $TMP. The script prints the files in the order of the names. ----
ok() { printf 'ok      %s\n' "$*"; }
fail() { printf 'FAIL    %s\n' "$*"; }
# verdict ID TEXT CONDITION... : print ok when the command succeeds.
verdict() {
    vid=$1
    vtext=$2
    shift 2
    if "$@"; then ok "$vid $vtext"; else fail "$vid $vtext"; fi
}

MAXPAR=${KFS_CHECK_PARALLEL:-12}
PIDS=""
NJOB=0
# job ID FUNCTION ARGS... : run a check in the background; its lines go to $TMP/<number>-<ID>.out.
job() {
    NJOB=$((NJOB + 1))
    jf=$(printf '%s/%03d-%s.out' "$TMP" "$NJOB" "$1")
    shift
    ( "$@" ) >"$jf" 2>&1 &
    PIDS="$PIDS $!"
    if [ "$(set -- $PIDS; echo $#)" -ge "$MAXPAR" ]; then
        set -- $PIDS
        wait "$1" || true
        PIDS=${PIDS#" $1"}
    fi
}
job_wait_all() {
    for p in $PIDS; do wait "$p" || true; done
    PIDS=""
}

# code_of_text : read text, print the codes of the failures that it names, in one line.
code_of_text() {
    awk '
        /TOPIC_AUTHORIZATION_FAILED|TopicAuthorizationException/ { t = 1 }
        /GROUP_AUTHORIZATION_FAILED|GroupAuthorizationException/ { g = 1 }
        /CLUSTER_AUTHORIZATION_FAILED|ClusterAuthorizationException/ { c = 1 }
        END { s = ""; if (t) s = s " 29"; if (g) s = s " 30"; if (c) s = s " 31"; sub(/^ /, "", s); print s }'
}

# ---- FK01 ----
check_counts() {
    latest=$(kt "$KT kafka-get-offsets.sh --topic-partitions orders,bytes,big,logtime,codec-none,codec-gzip,codec-snappy,codec-lz4,codec-zstd,txn,scan3m,secret --time -1" 2>&1) ||
        { fail "FK01 kafka-get-offsets failed: $latest"; return 0; }
    earliest=$(kt "$KT kafka-get-offsets.sh --topic-partitions orders,bytes,big,logtime,codec-none,codec-gzip,codec-snappy,codec-lz4,codec-zstd,txn,scan3m,secret --time -2" 2>&1) ||
        { fail "FK01 kafka-get-offsets failed: $earliest"; return 0; }
    sum_of() { printf '%s\n' "$latest" | awk -F: -v t="$1" '$1 == t { s += $3; n++ } END { print s + 0 ":" n + 0 }'; }
    for pair in orders:3000:3 bytes:8:1 big:1:1 logtime:10:1 codec-none:10:1 codec-gzip:10:1 codec-snappy:10:1 \
        codec-lz4:10:1 codec-zstd:10:1 scan3m:3000000:1 secret:5:1; do
        t=${pair%%:*}
        rest=${pair#*:}
        want="${rest%%:*}:${rest#*:}"
        got=$(sum_of "$t")
        verdict "FK01" "topic $t: end offsets (sum:partitions) $got, expected $want" test "$got" = "$want"
    done
    got=$(sum_of txn)
    verdict "FK01" "topic txn: end offsets $got, expected more than 3000 (records and markers) in 1 partition" \
        test "${got%%:*}" -gt 3000 -a "${got#*:}" = 1
    nz=$(printf '%s\n' "$earliest" | awk -F: '$3 != 0 { n++ } END { print n + 0 }')
    verdict "FK01" "each start offset is 0 ($nz are not)" test "$nz" = 0
}

# ---- FK02 ----
check_bytes() {
    got=$(kt "$KT kafka-console-consumer.sh --topic bytes --partition 0 --offset earliest --max-messages 8 --timeout-ms 20000 \
--formatter-property print.offset=true --formatter-property print.headers=true --formatter-property print.key=true \
--formatter-property print.value=true 2>/dev/null" | od -An -v -tx1 | tr -d ' \n') || got=error
    # Offset, headers, key and value, separated by tabs. A missing key and a missing value print as `null`, a record with
    # no header prints NO_HEADERS, and a header with no value prints `null`: the check tells a missing value from an
    # empty one.
    want=$(printf 'Offset:0\ttype:text\tk-text\tv-text\nOffset:1\tname:text,bin:\377\000\t\377\376\001\t\303(\nOffset:2\tNO_HEADERS\tnull\tno key\nOffset:3\tNO_HEADERS\tno value\tnull\nOffset:4\tNO_HEADERS\tnull\tnull\nOffset:5\tNO_HEADERS\tk6\t{"a":1,"b":[true,null]}\nOffset:6\tNO_HEADERS\tk7\tnot json\nOffset:7\tnovalue:null,empty:\tk8\tv8\n' | od -An -v -tx1 | tr -d ' \n')
    verdict "FK02" "topic bytes: the 8 records have the keys, the values and the headers of apply.sh" test "$got" = "$want"
}

# ---- FK03 ----
check_codecs() {
    base=$(rp "$RP topic consume codec-none -o start -n 10 -f '%o %k %v\n' | md5sum") || base=none
    for c in gzip snappy lz4 zstd; do
        codec=$(rp "$RP topic consume codec-$c -o start -n 1 -f '%a{compression}\n'" 2>&1 | head -n 1) || codec=error
        verdict "FK03" "topic codec-$c: the codec of the batch is '$codec', expected $c" test "$codec" = "$c"
        same=$(rp "$RP topic consume codec-$c -o start -n 10 -f '%o %k %v\n' | md5sum") || same=error
        verdict "FK03" "topic codec-$c: the 10 records equal the records of codec-none" test "$same" = "$base"
    done
    codec=$(rp "$RP topic consume codec-none -o start -n 1 -f '%a{compression}\n'" 2>&1 | head -n 1) || codec=error
    verdict "FK03" "topic codec-none: the codec of the batch is '$codec', expected none" test "$codec" = none
}

# ---- FK04 ----
check_topics() {
    cfg=$(kt "$KT kafka-configs.sh --describe --entity-type topics --entity-name logtime" 2>&1) || cfg=error
    verdict "FK04" "topic logtime: the configuration has message.timestamp.type=LogAppendTime" \
        sh -c 'printf "%s\n" "$1" | grep -q "message.timestamp.type=LogAppendTime"' _ "$cfg"
    ts=$(rp "$RP topic consume logtime -o start -n 10 -f '%a{timestamp-type}\n' | sort -u | tr -d '\n'") || ts=error
    verdict "FK04" "topic logtime: the timestamp type of each record is 1 (LogAppendTime), found '$ts'" test "$ts" = 1
    cfg=$(kt "$KT kafka-configs.sh --describe --entity-type topics --entity-name big" 2>&1) || cfg=error
    verdict "FK04" "topic big: the configuration has max.message.bytes=6291456" \
        sh -c 'printf "%s\n" "$1" | grep -q "max.message.bytes=6291456"' _ "$cfg"
    len=$(rp "$RP topic consume big -o start -n 1 -f '%V\n'" 2>&1 | head -n 1) || len=error
    verdict "FK04" "topic big: the value has $len bytes, expected 5242880" test "$len" = 5242880
    n=$(rp "$RP topic consume txn -o start -n 3000 --read-committed -f '%o\n' | wc -l") || n=error
    verdict "FK04" "topic txn: a read_committed reader gets $n records, expected 3000" test "$n" = 3000
}

# ---- FK05 ----
check_groups() {
    g1=$(kt "$KT kafka-consumer-groups.sh --describe --group g1" 2>&1) || g1=error
    sum=$(printf '%s\n' "$g1" | awk '$1 == "g1" && $2 == "orders" && $4 ~ /^[0-9]+$/ { s += $4 } END { print s + 0 }')
    verdict "FK05" "group g1: the committed offsets on orders add up to $sum, expected 1000" test "$sum" = 1000
    g2=$(kt "$KT kafka-consumer-groups.sh --describe --group g2" 2>&1 || true)
    rows=$(printf '%s\n' "$g2" | awk '$1 == "g2" && $4 ~ /^[0-9]+$/ { n++ } END { print n + 0 }')
    verdict "FK05" "group g2: $rows committed offsets, expected 0" test "$rows" = 0
}

# ---- FK06 ----
# probe : read one topic with rpk as the current login. The exit code is the result.
probe() { rp "$RP topic describe orders -p" >/dev/null 2>&1; }
check_logins() {
    ( as_ro; via_tls; verdict FK06 "TLS listener, hune_ro, SCRAM-SHA-512" probe )
    ( as_ro256; via_tls; verdict FK06 "TLS listener, hune_ro256, SCRAM-SHA-256" probe )
    ( as_ro; export KFS_CLIENT_MECHANISM=PLAIN; via_tls; verdict FK06 "TLS listener, hune_ro, PLAIN" probe )
    ( as_ro256; export KFS_CLIENT_MECHANISM=PLAIN; via_tls; verdict FK06 "TLS listener, hune_ro256, PLAIN" probe )
    if [ "$BROKER" = kafka ]; then
        ( as_ro; export KFS_CLIENT_MECHANISM=SCRAM-SHA-256; via_tls; verdict FK06 "TLS listener, hune_ro, SCRAM-SHA-256 (Apache Kafka)" probe )
    fi
    ( as_ro; verdict FK06 "listener with no TLS, hune_ro, SCRAM-SHA-512" probe )
    ( as_ro; export KFS_CLIENT_PASSWORD=wrong-password; via_tls
      if probe; then fail "FK06 a wrong password logs in"; else ok "FK06 a wrong password fails"; fi )
    ( as_ro; via_tls; export KFS_CLIENT_CA=/tls/wrong-ca.pem
      if probe; then fail "FK06 the wrong CA is accepted"; else ok "FK06 the wrong CA fails"; fi )
    ( as_ro; via_tls 127.0.0.1
      if probe; then fail "FK06 the name 127.0.0.1 passes the name check"; else ok "FK06 the name 127.0.0.1 fails the name check (the certificate holds localhost only)"; fi )
    for u in hune_bad_write hune_bad_all hune_bad_group hune_bad_cluster; do
        ( as_bad "$u"; via_tls; verdict FK06 "TLS listener, $u logs in" probe )
    done
}

# ---- FK13 ----
# attempt ID TEXT EXPECTED_CODE CONTAINER SCRIPT : run the script as hune_ro; it must fail with the code.
attempt() {
    aid=$1
    atext=$2
    acode=$3
    acon=$4
    ascript=$5
    ( as_ro
      aout=$(cx "$acon" "$ascript" 2>&1 </dev/null) && arc=0 || arc=$?
      gotcodes=$(printf '%s\n' "$aout" | code_of_text)
      if [ "$gotcodes" = "$acode" ]; then ok "$aid $atext -> $acode"
      else fail "$aid $atext: expected $acode, got '${gotcodes:-no code}' (exit $arc)"; printf '%s\n' "$aout" | head -n 5 | cut -c1-200 | sed 's/^/        /'; fi )
}
# fetch_ok ID TEXT CONTAINER SCRIPT : the script, run as hune_ro, must print two offsets.
fetch_ok() {
    ( as_ro
      fout=$(cx "$3" "$4" 2>/dev/null </dev/null) || fout=error
      verdict "$1" "$2" test "$(printf '%s\n' "$fout" | grep -c .)" -ge 2 )
}
KT_NOIDEM='KFS_CLIENT_EXTRA=enable.idempotence=false'
DEL_RECORDS="printf '{\"partitions\":[{\"topic\":\"orders\",\"partition\":0,\"offset\":1}],\"version\":1}' >/dev/shm/del-\$\$.json; $KT kafka-delete-records.sh --offset-json-file /dev/shm/del-\$\$.json; rc=\$?; rm -f /dev/shm/del-\$\$.json; exit \$rc"
# The attempts with the scripts of Apache Kafka. Each one is a job, so they run at the same time.
queue_kafka_tools() {
    # The producer without idempotence sends a Produce request, so the answer is the code 29 of the topic.
    job kt-produce attempt FK13-kt-produce "kafka-console-producer to orders, enable.idempotence=false" 29 "$KCON" \
        "echo x | $KT_NOIDEM $KT kafka-console-producer.sh --topic orders"
    job kt-produce-idem attempt FK13-kt-produce-idem "kafka-console-producer to orders, default settings (InitProducerId)" 31 "$KCON" \
        "echo x | $KT kafka-console-producer.sh --topic orders"
    job kt-commit attempt FK13-kt-commit "offset reset of the group billing on orders" 30 "$KCON" \
        "$KT kafka-consumer-groups.sh --group billing --topic orders --reset-offsets --to-earliest --execute"
    job kt-join attempt FK13-kt-join "kafka-console-consumer on orders with the group billing (a join)" 30 "$KCON" \
        "$KT kafka-console-consumer.sh --topic orders --group billing --from-beginning --max-messages 1 --timeout-ms 30000"
    job kt-create attempt FK13-kt-create "kafka-topics --create x" 29 "$KCON" "$KT kafka-topics.sh --create --topic x --partitions 1"
    job kt-delete attempt FK13-kt-delete "kafka-topics --delete orders" 29 "$KCON" "$KT kafka-topics.sh --delete --topic orders"
    job kt-delete-records attempt FK13-kt-delete-records "kafka-delete-records on orders" 29 "$KCON" "$DEL_RECORDS"
    job kt-alter attempt FK13-kt-alter "kafka-configs --alter on orders" 29 "$KCON" \
        "$KT kafka-configs.sh --alter --entity-type topics --entity-name orders --add-config retention.ms=1000"
    job kt-acl attempt FK13-kt-acl "kafka-acls --add" 31 "$KCON" \
        "$KT kafka-acls.sh --add --force --allow-principal User:nobody --operation Read --topic orders"
    job kt-secret attempt FK13-kt-secret "kafka-console-consumer on secret with no group" 29 "$KCON" \
        "$KT kafka-console-consumer.sh --topic secret --partition 0 --offset earliest --max-messages 1 --timeout-ms 8000"
    job kt-fetch fetch_ok FK13-kt-fetch "kafka-console-consumer on orders with no group reads 2 records" "$KCON" \
        "$KT kafka-console-consumer.sh --topic orders --partition 0 --offset earliest --max-messages 2 --timeout-ms 20000 --formatter-property print.offset=true"
}
queue_rpk() {
    # rpk always makes an idempotent producer, so its Produce starts with InitProducerId and gets the code 31.
    job rp-produce attempt FK13-rp-produce "rpk topic produce orders (idempotent producer, InitProducerId)" 31 "$RCON" "echo x | $RP topic produce orders"
    job rp-commit attempt FK13-rp-commit "rpk group seek billing on orders" 30 "$RCON" "$RP group seek billing --to start --topics orders"
    # rpk tries again after a failed join, so the command has a time limit.
    job rp-join attempt FK13-rp-join "rpk topic consume orders with the group billing" 30 "$RCON" "timeout 6 $RP topic consume orders -g billing -n 1 -o start"
    job rp-create attempt FK13-rp-create "rpk topic create x" 29 "$RCON" "$RP topic create x"
    job rp-delete attempt FK13-rp-delete "rpk topic delete orders" 29 "$RCON" "$RP topic delete orders"
    job rp-delete-records attempt FK13-rp-delete-records "rpk topic trim-prefix orders" 29 "$RCON" "$RP topic trim-prefix orders -o 1 -p 0 --no-confirm"
    job rp-alter attempt FK13-rp-alter "rpk topic alter-config orders" 29 "$RCON" "$RP topic alter-config orders --set retention.ms=1000"
    job rp-acl attempt FK13-rp-acl "rpk security acl create" 31 "$RCON" \
        "$RP security acl create --allow-principal User:nobody --operation read --topic orders"
    job rp-secret attempt FK13-rp-secret "rpk topic consume secret with no group" 29 "$RCON" "$RP topic consume secret -n 1 -p 0 -o start"
    job rp-fetch fetch_ok FK13-rp-fetch "rpk topic consume orders with no group reads 2 records" "$RCON" \
        "$RP topic consume orders -n 2 -p 0 -o start -f '%o\n'"
}
# After the attempts: nothing changed. The attempts ran as hune_ro; this check runs as the administrator.
check_untouched() {
    latest=$(kt "$KT kafka-get-offsets.sh --topic-partitions orders --time -1" 2>&1 | sort | tr '\n' ' ') || latest=error
    earliest=$(kt "$KT kafka-get-offsets.sh --topic-partitions orders --time -2" 2>&1 | sort | tr '\n' ' ') || earliest=error
    total=$(printf '%s\n' "$latest" | tr ' ' '\n' | awk -F: 'NF == 3 { s += $3 } END { print s + 0 }')
    verdict FK13 "after the attempts the start offsets of orders are 0 ($earliest)" test "$earliest" = "orders:0:0 orders:1:0 orders:2:0 "
    verdict FK13 "after the attempts the end offsets of orders add up to 3000 ($latest)" test "$total" = 3000
    topics=$(kt "$KT kafka-topics.sh --list" 2>&1 | grep -c '^x$' || true)
    verdict FK13 "after the attempts the topic x does not exist" test "$topics" = 0
    groups=$(kt "$KT kafka-consumer-groups.sh --list" 2>&1 | grep -c '^billing$' || true)
    verdict FK13 "after the attempts the group billing does not exist" test "$groups" = 0
}

job counts check_counts
job bytes check_bytes
job codecs check_codecs
job topics check_topics
job groups check_groups
job logins check_logins
queue_kafka_tools
queue_rpk
job_wait_all
# The attempts ran as hune_ro. This check runs as the administrator, after them.
check_untouched >"$TMP/900-untouched.out" 2>&1

cat "$TMP"/*.out
n=$(cat "$TMP"/*.out | grep -c '^FAIL' || true)
echo "failed $n"
[ "$n" = 0 ]
