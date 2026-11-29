#!/bin/sh
# Apply the fixture of 16.9c on a disposable broker (Apache Kafka or Redpanda) that runs in a container.
#
# Use: apply.sh --broker kafka|redpanda --container NAME --tools NAME --plain-port PORT
#   --container  the container of the broker. It has the tools of its own image: the scripts kafka-*.sh for Apache
#                Kafka, and rpk for Redpanda.
#   --tools      the container of the other image, on the same network (tests/compose/kafkasource.yaml): rpk for
#                Apache Kafka, and the scripts kafka-*.sh for Redpanda.
#   --plain-port the port of the listener with SASL and no TLS. The script logs in as the user `admin` on it.
# The script runs on the host. It runs each tool with `docker exec`, through kt.sh and rp.sh of this folder.
# Environment (mandatory): KFS_ADMIN_PASSWORD, KFS_RO_PASSWORD, KFS_RO256_PASSWORD, KFS_BAD_PASSWORD.
#   The script gives the passwords to the containers in the environment of `docker exec`. No password is in an
#   argument of the host or in a file of the repository.
# Environment (optional): DOCKER (the docker command, default docker).
#
# What the fixture holds. The tools of the image of the broker make the users, the ACLs, the topics and the data. The
# other image helps for four steps that its own tool cannot do (marked "other" below).
#   Topics     orders (3 partitions, 3,000 records with keys, JSON values, three headers; the producer sets the times;
#              three waves of 1,000 records, one second apart, so the times differ), bytes (1 partition, 8 records:
#              see below), big (one record of 5 MiB; max.message.bytes 6 MiB), logtime (message.timestamp.type
#              LogAppendTime, 10 records), codec-none, codec-gzip, codec-snappy, codec-lz4, codec-zstd (10 records each,
#              the same keys and values, made by the producer of the image with that codec), txn (committed
#              transactions of a transactional producer, "other" on Redpanda), scan3m (3,000,000 records of 10 bytes in
#              1 partition, "other" on Redpanda) and secret (5 records).
#   bytes      Offset 0: key k-text, value v-text, header type=text. Offset 1: key FF FE 01, value C3 28, headers
#              name=text and bin=FF 00 (not UTF-8; made by rpk, "other" on Apache Kafka). Offset 2: no key, value
#              "no key". Offset 3: key "no value", no value. Offset 4: no key and no value. Offset 5: key k6, value
#              {"a":1,"b":[true,null]}. Offset 6: key k7, value "not json". Offset 7: key k8, value v8, headers
#              novalue (a header with no value) and empty (a header with an empty value). Made by kafka-console-producer
#              ("other" on Redpanda), because rpk cannot write a header with no value.
#   Users      admin (super user, SCRAM-SHA-512; the broker makes it at its first start), hune_ro (SCRAM-SHA-512 and
#              PLAIN; on Apache Kafka also SCRAM-SHA-256), hune_ro256 (SCRAM-SHA-256 and PLAIN; the same ACLs: Redpanda
#              has one SCRAM mechanism for each user), and the deviant users hune_bad_write (K2), hune_bad_all (K2),
#              hune_bad_group (K4) and hune_bad_cluster (K3). They use SCRAM-SHA-512.
#   ACLs       hune_ro, hune_ro256 and each deviant user: Read on each topic except secret, and Describe on the groups
#              g1 and g2. Then each deviant user gets its own right: Write on orders, All on orders, Read on the group
#              g1, and Describe and Create on the cluster.
#   Groups     g1 commits on orders after 1,000 records (the consumer of the image). g2 has no commit.
set -eu

DOCKER=${DOCKER:-docker}
BROKER=""
CONTAINER=""
TOOLS=""
PLAIN_PORT=""
while [ $# -gt 0 ]; do
    case $1 in
    --broker) BROKER=${2:?--broker needs a value}; shift 2 ;;
    --container) CONTAINER=${2:?--container needs a name}; shift 2 ;;
    --tools) TOOLS=${2:?--tools needs a name}; shift 2 ;;
    --plain-port) PLAIN_PORT=${2:?--plain-port needs a port}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) echo "apply.sh: unknown option: $1" >&2; exit 1 ;;
    esac
done
case $BROKER in kafka | redpanda) ;; *) echo "apply.sh: --broker is kafka or redpanda" >&2; exit 1 ;; esac
[ -n "$CONTAINER" ] && [ -n "$TOOLS" ] && [ -n "$PLAIN_PORT" ] || { echo "apply.sh: a broker option is missing" >&2; exit 1; }
: "${KFS_ADMIN_PASSWORD:?KFS_ADMIN_PASSWORD is not set}"
: "${KFS_RO_PASSWORD:?KFS_RO_PASSWORD is not set}"
: "${KFS_RO256_PASSWORD:?KFS_RO256_PASSWORD is not set}"
: "${KFS_BAD_PASSWORD:?KFS_BAD_PASSWORD is not set}"
KFS_PLAIN_PORT=$PLAIN_PORT
export KFS_PLAIN_PORT KFS_ADMIN_PASSWORD KFS_RO_PASSWORD KFS_RO256_PASSWORD KFS_BAD_PASSWORD

# KCON runs the scripts kafka-*.sh. RCON runs rpk.
if [ "$BROKER" = kafka ]; then
    KCON=$CONTAINER
    RCON=$TOOLS
else
    RCON=$CONTAINER
    KCON=$TOOLS
fi

# kt_sh SCRIPT : run a shell script in KCON. rp_sh SCRIPT : the same in RCON. The script text has single quotes at
# the host, so the shell of the container expands the variables. docker exec copies the named variables from here.
EXEC_ENV="-e KFS_PLAIN_PORT -e KFS_ADMIN_PASSWORD -e KFS_RO_PASSWORD -e KFS_RO256_PASSWORD -e KFS_BAD_PASSWORD"
kt_sh() {
    # shellcheck disable=SC2086
    "$DOCKER" exec -i $EXEC_ENV "$KCON" timeout "${KFS_CMD_TIMEOUT:-600}" sh -c "$1"
}
rp_sh() {
    # shellcheck disable=SC2086
    "$DOCKER" exec -i $EXEC_ENV "$RCON" timeout "${KFS_CMD_TIMEOUT:-600}" sh -c "$1"
}
# native_sh SCRIPT : run the script in the container of the broker.
native_sh() {
    if [ "$BROKER" = kafka ]; then kt_sh "$1"; else rp_sh "$1"; fi
}
# The commands inside the containers.
KT=/fixtures/kt.sh
RP=/fixtures/rp.sh
GEN="awk -f /fixtures/gen.awk"

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT INT TERM

# ---- Parallel jobs. The tools start a JVM or a Go program each, so the script runs a few at the same time. ----
MAXPAR=${KFS_APPLY_PARALLEL:-12}
PIDS=""
FAILED=0
JOBN=0
# job NAME FUNCTION ARGS... : run the function in the background. The log of the job is in $TMP/NAME.log.
job() {
    jname=$1
    shift
    ( j0=$(date +%s); "$@"; jrc=$?; [ -z "${KFS_APPLY_TRACE:-}" ] || echo "job $jname: $(($(date +%s) - j0)) s" >&2; exit $jrc ) >"$TMP/$jname.log" 2>&1 &
    PIDS="$PIDS $!:$jname"
    JOBN=$((JOBN + 1))
    if [ "$(set -- $PIDS; echo $#)" -ge "$MAXPAR" ]; then
        job_reap_one
    fi
}
job_reap_one() {
    set -- $PIDS
    first=$1
    PIDS=${PIDS#" $first"}
    if ! wait "${first%%:*}"; then
        FAILED=1
        echo "apply.sh: job ${first#*:} failed:" >&2
        sed 's/^/    /' "$TMP/${first#*:}.log" >&2
    elif [ -n "${KFS_APPLY_TRACE:-}" ]; then
        tail -n 1 "$TMP/${first#*:}.log" >&2
    fi
}
job_wait_all() {
    while [ -n "$PIDS" ]; do job_reap_one; done
    if [ "$FAILED" -ne 0 ]; then
        echo "apply.sh: a step failed" >&2
        exit 1
    fi
}

# ---- Steps ----

# wait_admin : wait until the user admin logs in. The health check of the broker passes before the fixture.
wait_admin() {
    i=0
    until native_sh "if [ $BROKER = kafka ]; then $KT kafka-topics.sh --list; else $RP topic list; fi" >/dev/null 2>&1; do
        i=$((i + 1))
        [ "$i" -le 60 ] || { echo "apply.sh: the user admin cannot log in" >&2; exit 1; }
        sleep 1
    done
}

LISTED="orders bytes big logtime codec-none codec-gzip codec-snappy codec-lz4 codec-zstd txn scan3m"
BAD_USERS="hune_bad_write hune_bad_all hune_bad_group hune_bad_cluster"

# make_user NAME PASSWORDVAR MECHANISM : make a SCRAM user with the tool of the broker.
make_user() {
    if [ "$BROKER" = kafka ]; then
        kt_sh "$KT kafka-configs.sh --alter --add-config \"$3=[password=\$$2]\" --entity-type users --entity-name $1"
    else
        rp_sh "KFS_RP_ADMIN=1 $RP security user create $1 -p \"\$$2\" --mechanism $3"
    fi
}

# make_topic NAME PARTITIONS [CONFIG]
make_topic() {
    if [ "$BROKER" = kafka ]; then
        kt_sh "$KT kafka-topics.sh --create --topic $1 --partitions $2 --replication-factor 1 ${3:+--config $3}"
    else
        rp_sh "$RP topic create $1 -p $2 -r 1 ${3:+-c $3}"
    fi
}

# acl_topics PRINCIPALS : Read on each listed topic. PRINCIPALS is a space list.
acl_topics() {
    if [ "$BROKER" = kafka ]; then
        pr=""
        for u in $1; do pr="$pr --allow-principal User:$u"; done
        tp=""
        for t in $LISTED; do tp="$tp --topic $t"; done
        kt_sh "$KT kafka-acls.sh --add --force $pr --operation Read $tp"
    else
        pr=$(printf 'User:%s,' $1)
        tp=$(printf '%s,' $LISTED)
        rp_sh "$RP security acl create --allow-principal ${pr%,} --operation read --topic ${tp%,}"
    fi
}

# acl_groups PRINCIPALS : Describe on the groups g1 and g2.
acl_groups() {
    if [ "$BROKER" = kafka ]; then
        pr=""
        for u in $1; do pr="$pr --allow-principal User:$u"; done
        kt_sh "$KT kafka-acls.sh --add --force $pr --operation Describe --group g1 --group g2"
    else
        pr=$(printf 'User:%s,' $1)
        rp_sh "$RP security acl create --allow-principal ${pr%,} --operation describe --group g1,g2"
    fi
}

# acl_extra USER KIND : the deviant right of a deviant user.
acl_extra() {
    if [ "$BROKER" = kafka ]; then
        case $2 in
        write) kt_sh "$KT kafka-acls.sh --add --force --allow-principal User:$1 --operation Write --topic orders" ;;
        all) kt_sh "$KT kafka-acls.sh --add --force --allow-principal User:$1 --operation All --topic orders" ;;
        group) kt_sh "$KT kafka-acls.sh --add --force --allow-principal User:$1 --operation Read --group g1" ;;
        cluster) kt_sh "$KT kafka-acls.sh --add --force --allow-principal User:$1 --operation Describe --operation Create --cluster" ;;
        esac
    else
        case $2 in
        write) rp_sh "$RP security acl create --allow-principal User:$1 --operation write --topic orders" ;;
        all) rp_sh "$RP security acl create --allow-principal User:$1 --operation all --topic orders" ;;
        group) rp_sh "$RP security acl create --allow-principal User:$1 --operation read --group g1" ;;
        cluster) rp_sh "$RP security acl create --allow-principal User:$1 --operation describe,create --cluster" ;;
        esac
    fi
}

# produce_stream TOPIC KIND CODEC GENERATOR : produce the lines that GENERATOR prints, with the tool of the broker.
# GENERATOR is a shell command that runs in the container of the tool; it prints lines of the format of KIND.
# KIND is orders, codec or small. CODEC is none, gzip, snappy, lz4 or zstd.
produce_stream() {
    t=$1 kind=$2 codec=$3 generator=$4
    if [ "$BROKER" = kafka ]; then
        hdr=""
        [ "$kind" != orders ] || hdr="--reader-property parse.headers=true"
        # The options of the producer win over the config file, so the codec and the batch come as options.
        kt_sh "( $generator ) | $KT kafka-console-producer.sh --topic $t --compression-codec $codec --batch-size 1000000 --timeout 500 --reader-property parse.key=true $hdr"
    else
        if [ "$kind" = orders ]; then
            fmt='%k\t%v\t%H{3}%h{%k=%v;}\n'
        else
            fmt='%k\t%v\n'
        fi
        rp_sh "( $generator ) | $RP topic produce $t -f '$fmt' -z $codec"
    fi
}

# gen KIND FROM TO : the command that prints the records FROM to TO in the format of the tool of the broker.
gen() {
    if [ "$BROKER" = kafka ]; then f=kafka; else f=rpk; fi
    printf '%s -v kind=%s -v fmt=%s -v from=%s -v to=%s' "$GEN" "$1" "$f" "$2" "$3"
}

# produce_text TOPIC KIND FROM TO CODEC
produce_text() {
    produce_stream "$1" "$2" "$5" "$(gen "$2" "$3" "$4")"
}

# produce_orders : three waves of 1,000 records, one second apart, in one stream; then the group g1.
produce_orders() {
    produce_stream orders orders none "$(gen orders 1 1000); sleep 1; $(gen orders 1001 2000); sleep 1; $(gen orders 2001 3000)"
    if [ "$BROKER" = kafka ]; then
        kt_sh "$KT kafka-console-consumer.sh --topic orders --group g1 --from-beginning --max-messages 1000 --timeout-ms 30000 >/dev/null"
    else
        rp_sh "$RP topic consume orders -g g1 -o start -n 1000 >/dev/null"
    fi
}

# bytes_end : print the end offset of the topic bytes (one partition).
bytes_end() {
    kt_sh "$KT kafka-get-offsets.sh --topic-partitions bytes --time -1" 2>/dev/null | awk -F: '$1 == "bytes" { print $3 }'
}

# bytes_step WANT SCRIPT : run the step SCRIPT with the tools of its container (kt or rp) until the end offset of
# the topic bytes is WANT. A console producer can exit with code 0 and no record written; the offsets of the topic
# follow the order of the steps, so a step runs again only when its records are absent. Three tries at most.
bytes_step() {
    want=$1
    tool=$2
    script=$3
    tries=0
    while [ "$tries" -lt 3 ]; do
        if [ "$tool" = kt ]; then kt_sh "$script"; else rp_sh "$script"; fi
        end=$(bytes_end)
        [ "$end" = "$want" ] && return 0
        [ "$end" -lt "$want" ] 2>/dev/null || break
        tries=$((tries + 1))
    done
    echo "error: the topic bytes has the end offset ${end:-unknown}, expected $want" >&2
    return 1
}

# produce_bytes : the topic bytes (the table in the header of this file). The offsets follow the order of the calls.
produce_bytes() {
    # Offset 0 (kafka-console-producer).
    bytes_step 1 kt "printf 'type:text\tk-text\tv-text\n' | $KT kafka-console-producer.sh --topic bytes --reader-property parse.key=true --reader-property parse.headers=true"
    # Offset 1 (rpk): bytes that are not UTF-8, in the key, the value and a header.
    bytes_step 2 rp "printf 'FFFE01 C328 name=74657874;bin=FF00;\n' | $RP topic produce bytes -f '%k{hex} %v{hex} %H{2}%h{%k=%v{hex};}\n' -z none"
    # Offsets 2 to 6: records with no header. NULL is the marker of a missing key or value.
    bytes_step 7 kt "printf 'NULL\tno key\nno value\tNULL\nNULL\tNULL\nk6\t{\"a\":1,\"b\":[true,null]}\nk7\tnot json\n' | $KT kafka-console-producer.sh --topic bytes --reader-property parse.key=true --reader-property null.marker=NULL"
    # Offset 7: a header with no value and a header with an empty value.
    bytes_step 8 kt "printf 'novalue:NULL,empty:\tk8\tv8\n' | $KT kafka-console-producer.sh --topic bytes --reader-property parse.key=true --reader-property parse.headers=true --reader-property null.marker=NULL"
}

# produce_big : one record of 5 MiB.
produce_big() {
    if [ "$BROKER" = kafka ]; then
        kt_sh "KFS_CLIENT_EXTRA='max.request.size=8388608' $KT kafka-producer-perf-test.sh --topic big --num-records 1 --record-size 5242880 --throughput -1"
    else
        rp_sh "head -c 5242880 /dev/zero | tr '\\0' 'x' | $RP topic produce big -f '%v' -z none --max-message-bytes 8388608"
    fi
}

# produce_txn : committed transactions of the transactional producer of Apache Kafka (3,000 records, one commit each 500 ms).
produce_txn() {
    kt_sh "$KT kafka-producer-perf-test.sh --topic txn --num-records 3000 --record-size 100 --throughput 1500 --transactional-id hune-fixture-tx --transaction-duration-ms 500"
}

# produce_scan : 3,000,000 records of 10 bytes in one partition, with the perf producer of Apache Kafka.
produce_scan() {
    # A bigger heap than the default of kt.sh: a slow broker (the two brokers and the build run on one host) fills the
    # buffers of the producer, and the heap of 192 MiB ended with an OutOfMemoryError in one run.
    kt_sh "KAFKA_HEAP_OPTS='-Xms64m -Xmx768m' KFS_CLIENT_EXTRA='linger.ms=20
batch.size=262144
compression.type=none' $KT kafka-producer-perf-test.sh --topic scan3m --num-records 3000000 --record-size 10 --throughput -1"
}

echo "apply.sh: broker $BROKER, container $CONTAINER, tools $TOOLS"
wait_admin

# Part 1: the users, the ACLs and the topics (the three do not depend on one another).
job user-ro make_user hune_ro KFS_RO_PASSWORD SCRAM-SHA-512
if [ "$BROKER" = kafka ]; then
    job user-ro-256 make_user hune_ro KFS_RO_PASSWORD SCRAM-SHA-256
fi
job user-ro256 make_user hune_ro256 KFS_RO256_PASSWORD SCRAM-SHA-256
for u in $BAD_USERS; do
    job "user-$u" make_user "$u" KFS_BAD_PASSWORD SCRAM-SHA-512
done
job acl-topics acl_topics "hune_ro hune_ro256 $BAD_USERS"
job acl-groups acl_groups "hune_ro hune_ro256 $BAD_USERS"
job acl-write acl_extra hune_bad_write write
job acl-all acl_extra hune_bad_all all
job acl-group acl_extra hune_bad_group group
job acl-cluster acl_extra hune_bad_cluster cluster
job topic-orders make_topic orders 3
job topic-bytes make_topic bytes 1
job topic-big make_topic big 1 max.message.bytes=6291456
job topic-logtime make_topic logtime 1 message.timestamp.type=LogAppendTime
for t in codec-none codec-gzip codec-snappy codec-lz4 codec-zstd txn scan3m secret; do
    job "topic-$t" make_topic "$t" 1
done
job_wait_all

# Part 2: the data. The jobs run in the background; the long ones start first.
job scan produce_scan
job txn produce_txn
job orders produce_orders
job big produce_big
job bytes produce_bytes
job logtime produce_text logtime small 1 10 none
for c in none gzip snappy lz4 zstd; do
    job "codec-$c" produce_text "codec-$c" codec 1 10 "$c"
done
job secret produce_text secret small 1 5 none
job_wait_all
echo "apply.sh: the fixture is applied"
