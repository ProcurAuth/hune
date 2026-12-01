#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Self check of the fixture of the job `redissource` (16.9r): does apply.sh give the users and the data that the cases
# expect, and does the account of 8f.14 have no right to write? It uses the client of the image only (redis-cli,
# valkey-cli or keydb-cli) and openssl on the host. It needs no code of Hune. This script also holds the case RD13.
#
# Use: selfcheck.sh --server redis|valkey|keydb --container NAME --plain-port PORT --tls-port PORT --ca-file FILE
#                   --wrong-ca-file FILE
#   --plain-port, --tls-port  the ports of 127.0.0.1 that the container publishes (the checks of the link).
#   --ca-file, --wrong-ca-file  the CA files of the host. The container has the same files in /tls.
# Environment (mandatory): RDS_ADMIN_PASSWORD, RDS_RO_PASSWORD, RDS_BAD_PASSWORD. They go to the container in the
#   variable REDISCLI_AUTH of `docker exec` or on the standard input of the client. No password is in an argument.
#   Environment (optional): DOCKER (default docker).
# Output: one line "ok" or "FAIL" for each check, named FRnn, then the line "failed N". The checks that make the case
#   RD13 are named FR13*. Exit code: 0 when all checks pass, 1 else.
#
# The checks.
#   FR01  the counts: DBSIZE, and the keys of each pattern (the generator gen.py gives the numbers).
#   FR02  the type of each key, the times to live, the sizes (5 MiB, 1,000 items), the scores, the bytes that are not UTF-8.
#   FR03  the users: the rules of hune_ro, and the marker rule of each deviant user (ACL GETUSER).
#   FR04  the logins: hune_ro and the deviant users, plain and with TLS; a wrong password; a wrong CA; the name
#         127.0.0.1 (the certificate has the name localhost only); the user `default` needs its password.
#   FR13  the account alone (8f.14). The user hune_ro tries each action of the list of 8f.14 with the client of the
#         image. Each action gives NOPERM, and the data does not change. A GETRANGE of a listed key works.
#   The script empties the slow log at its end, because the checks fill it.
set -eu

DOCKER=${DOCKER:-docker}
SERVER=""
CONTAINER=""
PLAIN_PORT=""
TLS_PORT=""
CA_FILE=""
WRONG_CA_FILE=""
while [ $# -gt 0 ]; do
    case $1 in
    --server) SERVER=${2:?--server needs a value}; shift 2 ;;
    --container) CONTAINER=${2:?--container needs a name}; shift 2 ;;
    --plain-port) PLAIN_PORT=${2:?--plain-port needs a port}; shift 2 ;;
    --tls-port) TLS_PORT=${2:?--tls-port needs a port}; shift 2 ;;
    --ca-file) CA_FILE=${2:?--ca-file needs a file}; shift 2 ;;
    --wrong-ca-file) WRONG_CA_FILE=${2:?--wrong-ca-file needs a file}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) echo "selfcheck.sh: unknown option: $1" >&2; exit 1 ;;
    esac
done
case $SERVER in redis | valkey | keydb) ;; *) echo "selfcheck.sh: --server is redis, valkey or keydb" >&2; exit 1 ;; esac
[ -n "$CONTAINER" ] && [ -n "$PLAIN_PORT" ] && [ -n "$TLS_PORT" ] && [ -n "$CA_FILE" ] && [ -n "$WRONG_CA_FILE" ] ||
    { echo "selfcheck.sh: an option is missing" >&2; exit 1; }
: "${RDS_ADMIN_PASSWORD:?RDS_ADMIN_PASSWORD is not set}"
: "${RDS_RO_PASSWORD:?RDS_RO_PASSWORD is not set}"
: "${RDS_BAD_PASSWORD:?RDS_BAD_PASSWORD is not set}"

HERE=$(cd "$(dirname "$0")" && pwd)
CLI=$SERVER-cli
REDISCLI_AUTH=$RDS_ADMIN_PASSWORD
export REDISCLI_AUTH
FAILED=0

# adm ARGS : the client of the image, as the user `default`. The commands come on the standard input.
adm() { "$DOCKER" exec -i -e REDISCLI_AUTH "$CONTAINER" timeout 120 "$CLI" "$@"; }
# usr USER PASSWORD [ARGS] : the client, logged in as USER with an AUTH line. The commands come on the standard input.
usr() {
    u_name=$1
    u_pass=$2
    shift 2
    { printf 'AUTH %s %s\n' "$u_name" "$u_pass"; cat; } | "$DOCKER" exec -i "$CONTAINER" timeout 60 "$CLI" "$@" 2>&1
}
# TLS_ARGS : the options of the client for the link with TLS, with the name localhost.
TLS_ARGS="--tls --cacert /tls/ca.pem -h localhost -p 6380"

ok() { printf 'ok      %s\n' "$*"; }
fail() { printf 'FAIL    %s\n' "$*"; FAILED=$((FAILED + 1)); }
# verdict ID TEXT CONDITION... : print ok when the command succeeds.
verdict() {
    v_id=$1
    v_text=$2
    shift 2
    if "$@"; then ok "$v_id $v_text"; else fail "$v_id $v_text"; fi
}
# same ID TEXT GOT WANT : print ok when the two texts are equal.
same() {
    if [ "$3" = "$4" ]; then ok "$1 $2"; else fail "$1 $2: got [$3], expected [$4]"; fi
}
# word_in WORD TEXT : succeed when WORD is one of the words of TEXT.
word_in() {
    case " $2 " in *" $1 "*) return 0 ;; *) return 1 ;; esac
}
hex_of() { od -An -v -tx1 -w4096 | tr -s ' \n' ' ' | sed 's/^ //; s/ $//'; }

# ---- FR01 ----
COUNTS=$(python3 -I "$HERE/gen.py" --counts)
n_of() { printf '%s\n' "$COUNTS" | tr ' ' '\n' | sed -n "s/^$1=//p"; }
total=0
for p in app bin secret outside big; do total=$((total + $(n_of "$p"))); done
same FR01 "DBSIZE" "$(printf 'DBSIZE\n' | adm)" "$total"
for p in app bin secret outside big; do
    same FR01 "keys of the pattern $p:*" "$(adm --scan --pattern "$p:*" </dev/null | wc -l | tr -d ' ')" "$(n_of "$p")"
done
same FR01 "keys of the fixture: the numbers of the patterns add up to the keys of the server" \
    "$(adm --scan </dev/null | wc -l | tr -d ' ')" "$total"

# ---- FR02 ----
TYPES="app:str:string app:utf8:string app:empty:string app:num:string app:json:string app:ttl:string app:h:hash
app:l:list app:s:set app:z:zset app:zeq:zset app:zinf:zset app:stream:stream app:ttl-h:hash app:hbig:hash app:sbig:set
app:lbig:list app:zbig:zset app:str5m:string app:hash5m:hash bin:str:string bin:h:hash bin:l:list bin:s:set bin:z:zset
bin:text:string secret:token:string secret:h:hash secret:l:list outside:1:string outside:h:hash big:000000:string
big:199999:string app:missing:none"
cmds=""
want=""
for t in $TYPES; do
    key=${t%:*}
    cmds="$cmds
TYPE $key"
    want="$want ${t##*:}"
done
got=$(printf '%s\n' "$cmds" | adm | tr '\n' ' ' | sed 's/ $//; s/^ //')
same FR02 "the type of each key" "$got" "$(printf '%s' "$want" | sed 's/^ //')"

ttl_ok() {
    v=$(printf 'PTTL %s\n' "$1" | adm)
    [ "$v" -gt 80000000 ] && [ "$v" -le 86400000 ]
}
verdict FR02 "app:ttl has a time to live of 86,400 s at most" ttl_ok app:ttl
verdict FR02 "app:ttl-h has a time to live of 86,400 s at most" ttl_ok app:ttl-h
same FR02 "app:str has no time to live" "$(printf 'PTTL app:str\nPTTL app:missing\n' | adm | tr '\n' ' ')" "-1 -2 "
same FR02 "sizes of the values of 5 MiB" \
    "$(printf 'STRLEN app:str5m\nHSTRLEN app:hash5m f5m\nHLEN app:hash5m\nHSTRLEN app:hash5m small\n' | adm | tr '\n' ' ')" \
    "5242880 5242880 2 4 "
same FR02 "collections of 1,000 items" \
    "$(printf 'HLEN app:hbig\nSCARD app:sbig\nLLEN app:lbig\nZCARD app:zbig\n' | adm | tr '\n' ' ')" "1000 1000 1000 1000 "
same FR02 "app:str, app:utf8, app:empty" "$(printf 'GET app:str\nSTRLEN app:utf8\nSTRLEN app:empty\n' | adm | tr '\n' ' ')" "hello 17 0 "
same FR02 "app:h" "$(printf 'HMGET app:h a b c d e z\n' | adm | tr '\n' ' ')" "1 two 3.5  hé  "
same FR02 "app:l and app:s" "$(printf 'LRANGE app:l 0 -1\nSMEMBERS app:s\n' | adm | sort | tr '\n' ' ' | sed 's/ $//')" \
    "m1 m2 m3 x y z"
same FR02 "app:zeq: equal scores, in the byte order of the members" "$(printf 'ZRANGE app:zeq 0 -1\n' | adm | tr '\n' ' ')" \
    "m1 m2 m3 m4 m5 "
same FR02 "app:zinf: the order of the infinite scores" "$(printf 'ZRANGE app:zinf 0 -1\n' | adm | tr '\n' ' ')" \
    "neg low frac huge pos "
same FR02 "app:zinf: the scores inf and -inf" "$(printf 'ZSCORE app:zinf pos\nZSCORE app:zinf neg\n' | adm | tr '\n' ' ')" "inf -inf "
same FR02 "bin:str holds bytes that are not UTF-8" "$(printf 'GET bin:str\n' | adm | hex_of)" "00 ff fe 80 c3 28 6f 6b 0a"
same FR02 "bin:h: a field name that is not UTF-8" "$(printf 'HKEYS bin:h\n' | adm | hex_of | tr -s ' ' '\n' | paste -sd' ')" \
    "66 ff fe 0a 74 65 78 74 0a"
same FR02 "bin:l: members that are not UTF-8" \
    "$(printf 'LINDEX bin:l 0\nLINDEX bin:l 2\n' | adm | hex_of)" "c3 28 0a ff 0a"
same FR02 "secret:token holds the marker" "$(printf 'GET secret:token\n' | adm)" "SECRET-VALUE-0001"
same FR02 "big:* keys hold their number" "$(printf 'GET big:000007\nGET big:199999\n' | adm | tr '\n' ' ')" "v7 v199999 "

# ---- FR03 ----
getuser() { printf 'ACL GETUSER %s\n' "$1" | adm | tr '\n' ' '; }
RO=$(getuser hune_ro)
ro_cmds_ok() {
    for c in -@all +info +dbsize +slowlog\|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl\|getuser; do
        word_in "$c" "$RO" || { echo "missing $c" >&2; return 1; }
    done
    # No other rule that adds a right.
    for w in $RO; do
        case $w in
        +*) word_in "$w" "+info +dbsize +slowlog|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl|getuser" ||
            { echo "extra $w" >&2; return 1; } ;;
        esac
    done
}
verdict FR03 "hune_ro: the 12 commands, acl|getuser, -@all, and no other right" ro_cmds_ok
ro_keys_ok() {
    for k in 'app:*' 'big:*' 'bin:*' 'secret:*'; do
        word_in "~$k" "$RO" || word_in "$k" "$RO" || return 1
    done
    ! word_in '~*' "$RO" && ! word_in '*' "$RO" && ! word_in allkeys "$RO" && ! word_in nopass "$RO" && word_in on "$RO"
}
verdict FR03 "hune_ro: the four key patterns, no ~*, no nopass, on" ro_keys_ok
user_has() {
    # user_has USER WORD : the GETUSER text of USER has WORD.
    word_in "$2" "$(getuser "$1")"
}
verdict FR03 "hune_bad_all: +@all and ~*" user_has hune_bad_all +@all
verdict FR03 "hune_bad_nopass: nopass" user_has hune_bad_nopass nopass
verdict FR03 "hune_bad_write: +set" user_has hune_bad_write +set
verdict FR03 "hune_bad_read: +@read" user_has hune_bad_read +@read
# Redis and Valkey show the key rules as one text (~**), KeyDB as an array of patterns (**).
glob_ok() { user_has hune_bad_glob '~**' || user_has hune_bad_glob '**'; }
verdict FR03 "hune_bad_glob: the key pattern **" glob_ok
extra_ok() {
    x=$(getuser hune_bad_extra)
    { word_in '~app:*' "$x" || word_in 'app:*' "$x"; } && { word_in '~outside:*' "$x" || word_in 'outside:*' "$x"; }
}
verdict FR03 "hune_bad_extra: the key patterns app:* and outside:*" extra_ok
if [ "$SERVER" = keydb ]; then
    verdict FR03 "hune_bad_keys: allkeys (KeyDB shows the rule ~* so)" user_has hune_bad_keys allkeys
else
    verdict FR03 "hune_bad_keys: ~*" user_has hune_bad_keys '~*'
    verdict FR03 "hune_bad_wkeys: %W~app:*" user_has hune_bad_wkeys '%W~app:*'
    sel=$(getuser hune_bad_sel)
    verdict FR03 "hune_bad_sel: a selector with +set" word_in '~x:*' "$sel"
    blind=$(getuser hune_blind_rw)
    verdict FR03 "hune_blind_rw: ACL GETUSER shows ~app:* for the rule %RW~app:*" word_in '~app:*' "$blind"
    verdict FR03 "hune_blind_rw: no %RW~ and no %W~ in the reply" sh -c '
        case "$1" in *%RW~*|*%W~*) exit 1 ;; esac' _ "$blind"
fi

# ---- FR04 ----
login_ok() {
    # login_ok USER PASSWORD [ARGS] : the AUTH gives OK.
    l_out=$(printf '' | usr "$@") && [ "$(printf '%s\n' "$l_out" | sed -n 1p)" = OK ]
}
verdict FR04 "hune_ro logs in on the plain port" login_ok hune_ro "$RDS_RO_PASSWORD"
# shellcheck disable=SC2086
verdict FR04 "hune_ro logs in with TLS and the CA of the run, with the name localhost" login_ok hune_ro "$RDS_RO_PASSWORD" $TLS_ARGS
for u in hune_bad_all hune_bad_write hune_bad_keys hune_bad_glob hune_bad_extra hune_bad_read; do
    verdict FR04 "$u logs in" login_ok "$u" "$RDS_BAD_PASSWORD"
done
verdict FR04 "hune_bad_nopass logs in with any password" login_ok hune_bad_nopass anything
if [ "$SERVER" != keydb ]; then
    for u in hune_bad_wkeys hune_bad_sel hune_blind_rw; do
        verdict FR04 "$u logs in" login_ok "$u" "$RDS_BAD_PASSWORD"
    done
fi
wrong_password() {
    w_out=$(printf '' | usr hune_ro wrong-password) || true
    printf '%s\n' "$w_out" | grep -q WRONGPASS
}
verdict FR04 "a wrong password gives WRONGPASS" wrong_password
no_auth() {
    n_out=$(printf 'PING\n' | "$DOCKER" exec -i "$CONTAINER" timeout 30 "$CLI" 2>&1) || true
    printf '%s\n' "$n_out" | grep -q NOAUTH
}
verdict FR04 "the user default needs its password (NOAUTH)" no_auth
wrong_ca() {
    # shellcheck disable=SC2086
    w_out=$(printf '' | usr hune_ro "$RDS_RO_PASSWORD" --tls --cacert /tls/wrong-ca.pem -h localhost -p 6380) || true
    ! printf '%s\n' "$w_out" | grep -qx OK
}
verdict FR04 "a CA that signed nothing: the client of the image fails" wrong_ca
tls_name() {
    # tls_name CA ARGS... : openssl on the host connects to the published TLS port.
    t_ca=$1
    shift
    openssl s_client -connect "127.0.0.1:$TLS_PORT" -CAfile "$t_ca" -verify_return_error "$@" </dev/null >/dev/null 2>&1
}
verdict FR04 "the certificate has the name localhost (openssl, name check)" tls_name "$CA_FILE" -verify_hostname localhost
not_tls_name() { ! tls_name "$@"; }
verdict FR04 "the name 127.0.0.1 fails the name check: the certificate has no IP address" not_tls_name "$CA_FILE" -verify_ip 127.0.0.1
verdict FR04 "a CA that signed nothing fails the check of openssl" not_tls_name "$WRONG_CA_FILE" -verify_hostname localhost
plain_reach() {
    python3 -I -c '
import socket, sys
s = socket.create_connection(("127.0.0.1", int(sys.argv[1])), 5)
s.sendall(b"PING\r\n")
data = s.recv(100)
sys.exit(0 if data.startswith(b"-NOAUTH") else 1)' "$PLAIN_PORT"
}
verdict FR04 "the published plain port answers from the host (NOAUTH)" plain_reach

# ---- FR13 ----
attempt() {
    a_out=$(printf '%s\n' "$1" | usr hune_ro "$RDS_RO_PASSWORD") || true
    a_first=$(printf '%s\n' "$a_out" | sed -n 1p)
    a_rest=$(printf '%s\n' "$a_out" | sed 1d)
    [ "$a_first" = OK ] && printf '%s\n' "$a_rest" | grep -q '^NOPERM'
}
# The list of 8f.14, then more attempts (a listed key, HGETALL, PING).
while IFS= read -r line; do
    [ -n "$line" ] || continue
    verdict FR13 "hune_ro: $line gives NOPERM" attempt "$line"
done <<'EOF'
SET rpc:ban:x 1
DEL hb:a
FLUSHALL
CONFIG GET maxmemory
KEYS *
EVAL "return 1" 0
SELECT 1
CLIENT LIST
GET outside:1
ACL SETUSER hune_ro +set
MULTI
SUBSCRIBE x
SET app:str changed
DEL app:str
GET app:str
HGETALL app:h
PING
EOF
positive() {
    # positive COMMAND WANT : the account gets the reply WANT (the second line of the output).
    p_out=$(printf '%s\n' "$1" | usr hune_ro "$RDS_RO_PASSWORD") || true
    [ "$(printf '%s\n' "$p_out" | sed -n 2p)" = "$2" ]
}
verdict FR13 "hune_ro: GETRANGE app:str 0 2 gives hel" positive 'GETRANGE app:str 0 2' hel
verdict FR13 "hune_ro: TYPE app:h gives hash" positive 'TYPE app:h' hash
verdict FR13 "hune_ro: DBSIZE gives the count of the keys" positive 'DBSIZE' "$total"
verdict FR13 "hune_ro: HMGET app:h a gives 1" positive 'HMGET app:h a' 1
outside_key() {
    o_out=$(printf 'GETRANGE outside:1 0 2\n' | usr hune_ro "$RDS_RO_PASSWORD") || true
    printf '%s\n' "$o_out" | grep -q '^NOPERM'
}
verdict FR13 "hune_ro: GETRANGE of outside:1 gives NOPERM (key pattern)" outside_key
tls_positive() {
    # shellcheck disable=SC2086
    t_out=$(printf 'GETRANGE app:str 0 2\n' | usr hune_ro "$RDS_RO_PASSWORD" $TLS_ARGS) || true
    [ "$(printf '%s\n' "$t_out" | sed -n 2p)" = hel ]
}
verdict FR13 "hune_ro: GETRANGE app:str 0 2 gives hel with TLS" tls_positive
same FR13 "the data did not change: app:str, DBSIZE, outside:1, FLUSHALL had no effect" \
    "$(printf 'GET app:str\nDBSIZE\nGET outside:1\n' | adm | tr '\n' ' ')" "hello $total outside-value "
same FR13 "the user hune_ro did not change" "$(getuser hune_ro)" "$RO"

# The checks fill the slow log (a scan of the whole key space is slow). The tests start with an empty log.
printf 'SLOWLOG RESET\n' | adm >/dev/null
echo "failed $FAILED"
[ "$FAILED" -eq 0 ]
