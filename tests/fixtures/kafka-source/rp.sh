#!/bin/sh
# Run rpk of the image redpandadata/redpanda with a login (16.9c). It runs inside a container that has rpk.
#
# Use: rp.sh ARGS...
#   The script adds the options -X for the servers and the login. The stdin and the exit code of rpk pass through.
# Environment (all optional; the defaults give the administrator on the listener with no TLS):
#   KFS_PLAIN_PORT        the port of the listener with no TLS (mandatory when KFS_CLIENT_BOOTSTRAP is not set).
#   KFS_CLIENT_BOOTSTRAP  the server list. Default: localhost:$KFS_PLAIN_PORT.
#   KFS_CLIENT_USER, KFS_CLIENT_PASSWORD, KFS_CLIENT_MECHANISM, KFS_CLIENT_TLS, KFS_CLIENT_CA: as for kt.sh.
#   KFS_RP_ADMIN          1 when the command needs the Admin API of the node (users): the script adds
#                         admin.hosts=127.0.0.1:9644, which only a container of the network of Redpanda reaches.
# rpk gets the password in an argument, which only a process of this container sees.
set -eu

user=${KFS_CLIENT_USER:-admin}
password=${KFS_CLIENT_PASSWORD:-${KFS_ADMIN_PASSWORD:-}}
[ -n "$password" ] || { echo "rp.sh: no password" >&2; exit 2; }
mech=${KFS_CLIENT_MECHANISM:-SCRAM-SHA-512}
bootstrap=${KFS_CLIENT_BOOTSTRAP:-localhost:${KFS_PLAIN_PORT:?KFS_PLAIN_PORT is not set}}

set -- -X "brokers=$bootstrap" -X "user=$user" -X "pass=$password" -X "sasl.mechanism=$mech" "$@"
if [ "${KFS_CLIENT_TLS:-0}" = 1 ]; then
    set -- -X tls.enabled=true -X "tls.ca=${KFS_CLIENT_CA:-/tls/ca.pem}" "$@"
fi
if [ "${KFS_RP_ADMIN:-0}" = 1 ]; then
    set -- -X admin.hosts=127.0.0.1:9644 "$@"
fi
exec /usr/bin/rpk --ignore-profile "$@"
