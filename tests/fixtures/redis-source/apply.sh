#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Apply the fixture of 16.9r on a disposable server (Redis, Valkey or KeyDB) that runs in a container.
#
# Use: apply.sh --server redis|valkey|keydb --container NAME
#   --container  the container of the server. It has the client of its own image: redis-cli, valkey-cli or keydb-cli.
# The script runs on the host. It runs the client with `docker exec` on the port 6379 inside the container.
# Environment (mandatory): RDS_ADMIN_PASSWORD (the password of the user `default`), RDS_RO_PASSWORD (the user
#   `hune_ro`) and RDS_BAD_PASSWORD (each deviant user). The script gives the passwords to the client in two ways only:
#   the variable REDISCLI_AUTH of `docker exec`, and the standard input of the client. No password is in an argument
#   of a process or in a file.
# Environment (optional): DOCKER (the docker command, default docker).
#
# What the fixture holds.
#   Users     hune_ro (8f.14: the 12 commands of a full account and acl|getuser, the key patterns app:* big:* bin:*
#             secret:*, no channel). The deviant users, one for each rule of R1 (8f.13). Each has the password
#             RDS_BAD_PASSWORD, except hune_bad_nopass. They have the rights of hune_ro, with one change:
#               hune_bad_all     +@all ~* &*                    (rule 3 on Redis and Valkey, rule 2 on KeyDB)
#               hune_bad_nopass  the flag nopass                (rule 2)
#               hune_bad_write   +set                           (rule 3)
#               hune_bad_keys    ~*                             (rule 4 on Redis and Valkey, rule 2 on KeyDB)
#               hune_bad_glob    ~** in place of the patterns   (rule 4: the glob is not an item of keys)
#               hune_bad_extra   ~app:* ~outside:*              (rule 4: outside:* is not an item of keys)
#               hune_bad_read    +@read, +info and +acl|getuser in place of the list (rule 3). The two commands of
#                                the probe let the probe pass R0 and reach R1.
#               hune_bad_wkeys   %W~app:*     (Redis and Valkey only; KeyDB refuses the rule)  (rule 4)
#               hune_bad_sel     the selector (+set ~x:*)  (Redis and Valkey only)  (rule 5)
#             Also hune_blind_rw (Redis and Valkey only): the key rule %RW~app:* that ACL GETUSER shows as ~app:*.
#             Check R1 cannot see it, so the state is `up` (8f.16).
#   Data      The generator gen.py gives each key under the patterns app, bin, secret and outside, and the 200,000 keys
#             of big:* (value v<number>). This script adds app:str5m (a string of 5 MiB of the letter x) and
#             app:hash5m (a hash with the field small and the field f5m of 5 MiB). `keydb-cli --pipe` loses a command
#             of 20,000 bytes or more, so these two keys go in with the option -x.
#   At the end the script empties the slow log and saves the users to the ACL file (ACL SAVE). The server of the container
#   must run with an `aclfile`.
set -eu

DOCKER=${DOCKER:-docker}
SERVER=""
CONTAINER=""
while [ $# -gt 0 ]; do
    case $1 in
    --server) SERVER=${2:?--server needs a value}; shift 2 ;;
    --container) CONTAINER=${2:?--container needs a name}; shift 2 ;;
    -h | --help)
        grep '^#' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) echo "apply.sh: unknown option: $1" >&2; exit 1 ;;
    esac
done
case $SERVER in redis | valkey | keydb) ;; *) echo "apply.sh: --server is redis, valkey or keydb" >&2; exit 1 ;; esac
[ -n "$CONTAINER" ] || { echo "apply.sh: --container is missing" >&2; exit 1; }
: "${RDS_ADMIN_PASSWORD:?RDS_ADMIN_PASSWORD is not set}"
: "${RDS_RO_PASSWORD:?RDS_RO_PASSWORD is not set}"
: "${RDS_BAD_PASSWORD:?RDS_BAD_PASSWORD is not set}"

HERE=$(cd "$(dirname "$0")" && pwd)
CLI=$SERVER-cli
# The client logs in as `default` with the variable REDISCLI_AUTH.
REDISCLI_AUTH=$RDS_ADMIN_PASSWORD
export REDISCLI_AUTH
admin() {
    "$DOCKER" exec -i -e REDISCLI_AUTH "$CONTAINER" "$CLI" "$@"
}

# Wait for the server: it needs a few seconds at the first start.
i=0
until printf 'PING\n' | admin 2>/dev/null | grep -q '^PONG'; do
    i=$((i + 1))
    [ "$i" -lt 100 ] || { echo "apply.sh: $SERVER does not answer PING" >&2; exit 1; }
    sleep 0.3
done

COMMANDS='+info +dbsize +slowlog|get +scan +type +pttl +getrange +hmget +hscan +lrange +sscan +zrange +acl|getuser'
KEYS='~app:* ~big:* ~bin:* ~secret:*'
BASE="reset on >$RDS_BAD_PASSWORD"
# users_for_all : the users of the three servers. Each line is one command of the client.
users_for_all() {
    printf '%s\n' "ACL SETUSER hune_ro reset on >$RDS_RO_PASSWORD $KEYS resetchannels -@all $COMMANDS"
    printf '%s\n' "ACL SETUSER hune_bad_all $BASE ~* &* +@all"
    printf '%s\n' "ACL SETUSER hune_bad_nopass reset on nopass $KEYS resetchannels -@all $COMMANDS"
    printf '%s\n' "ACL SETUSER hune_bad_write $BASE $KEYS resetchannels -@all $COMMANDS +set"
    printf '%s\n' "ACL SETUSER hune_bad_keys $BASE ~* resetchannels -@all $COMMANDS"
    printf '%s\n' "ACL SETUSER hune_bad_glob $BASE ~** resetchannels -@all $COMMANDS"
    printf '%s\n' "ACL SETUSER hune_bad_extra $BASE ~app:* ~outside:* resetchannels -@all $COMMANDS"
    printf '%s\n' "ACL SETUSER hune_bad_read $BASE $KEYS resetchannels -@all +@read +info +acl|getuser"
}
# users_new : the rules that Redis 7 and Valkey know and KeyDB 6.3 refuses (8f.15).
users_new() {
    printf '%s\n' "ACL SETUSER hune_bad_wkeys $BASE %W~app:* resetchannels -@all $COMMANDS"
    printf '%s\n' "ACL SETUSER hune_bad_sel $BASE $KEYS resetchannels -@all $COMMANDS \"(+set ~x:*)\""
    printf '%s\n' "ACL SETUSER hune_blind_rw $BASE %RW~app:* resetchannels -@all $COMMANDS"
}

if [ "$SERVER" = keydb ]; then
    want=8
    reply=$(users_for_all | admin 2>&1)
else
    want=11
    reply=$( { users_for_all; users_new; } | admin 2>&1)
fi
got=$(printf '%s\n' "$reply" | grep -c '^OK$' || true)
if [ "$got" -ne "$want" ]; then
    echo "apply.sh: ACL SETUSER gave $got replies OK of $want on $SERVER" >&2
    printf '%s\n' "$reply" | grep -v '^OK$' >&2 || true
    exit 1
fi

# The data. The generator writes RESP; the client of the image loads it.
out=$(python3 -I "$HERE/gen.py" | admin --pipe 2>&1) || { echo "apply.sh: the load of the data failed on $SERVER" >&2; printf '%s\n' "$out" >&2; exit 1; }
case $out in
*"errors: 0,"*) ;;
*) echo "apply.sh: the load of the data gave errors on $SERVER" >&2; printf '%s\n' "$out" >&2; exit 1 ;;
esac

# The two values of 5 MiB. The value is the last argument of the command and it comes from the standard input.
"$DOCKER" exec -e REDISCLI_AUTH "$CONTAINER" sh -c "head -c 5242880 /dev/zero | tr '\\0' x | $CLI -x SET app:str5m" |
    grep -qx OK || { echo "apply.sh: SET app:str5m failed on $SERVER" >&2; exit 1; }
"$DOCKER" exec -e REDISCLI_AUTH "$CONTAINER" sh -c "head -c 5242880 /dev/zero | tr '\\0' x | $CLI -x HSET app:hash5m f5m" |
    grep -qx 1 || { echo "apply.sh: HSET app:hash5m f5m failed on $SERVER" >&2; exit 1; }
# ACL SAVE writes the users to the ACL file of the container, so they stay after a restart (the container starts the
# server with an `aclfile`).
printf 'HSET app:hash5m small tiny\nSLOWLOG RESET\nACL SAVE\n' | admin | grep -c '^OK$' | grep -qx 2 ||
    { echo "apply.sh: the last commands failed on $SERVER" >&2; exit 1; }
echo "apply.sh: the fixture is applied on $SERVER"
