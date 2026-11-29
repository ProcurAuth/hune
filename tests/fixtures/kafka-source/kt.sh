#!/bin/sh
# Run one Kafka tool of the image apache/kafka with a login (16.9c). It runs inside a container that has /opt/kafka.
#
# Use: kt.sh TOOL ARGS...
#   TOOL is the name of a script of /opt/kafka/bin, for example kafka-topics.sh. The script adds the options
#   --bootstrap-server and --command-config. The file of the second option is in /dev/shm, with the mode 0600, and the
#   script removes it at the end. The stdin and the exit code of the tool pass through.
# Environment (all optional; the defaults give the administrator on the listener with no TLS):
#   KFS_PLAIN_PORT        the port of the listener with no TLS (mandatory when KFS_CLIENT_BOOTSTRAP is not set).
#   KFS_CLIENT_BOOTSTRAP  the server list. Default: localhost:$KFS_PLAIN_PORT.
#   KFS_CLIENT_USER       the user. Default: admin.
#   KFS_CLIENT_PASSWORD   the password. Default: $KFS_ADMIN_PASSWORD.
#   KFS_CLIENT_MECHANISM  SCRAM-SHA-256, SCRAM-SHA-512 or PLAIN. Default: SCRAM-SHA-512.
#   KFS_CLIENT_TLS        1 for SASL over TLS with the CA /tls/ca.pem. Default: 0.
#   KFS_CLIENT_CA         the CA file for the TLS login. Default: /tls/ca.pem.
#   KFS_CLIENT_EXTRA      more lines for the properties file, one property in each line.
# The password is in the environment of the process and in the file of /dev/shm. It is not in an argument.
set -eu

tool=${1:?kt.sh: the name of a tool is missing}
shift
user=${KFS_CLIENT_USER:-admin}
password=${KFS_CLIENT_PASSWORD:-${KFS_ADMIN_PASSWORD:-}}
[ -n "$password" ] || { echo "kt.sh: no password" >&2; exit 2; }
mech=${KFS_CLIENT_MECHANISM:-SCRAM-SHA-512}
bootstrap=${KFS_CLIENT_BOOTSTRAP:-localhost:${KFS_PLAIN_PORT:?KFS_PLAIN_PORT is not set}}
case $mech in
SCRAM-SHA-256 | SCRAM-SHA-512) module=org.apache.kafka.common.security.scram.ScramLoginModule ;;
PLAIN) module=org.apache.kafka.common.security.plain.PlainLoginModule ;;
*) echo "kt.sh: unknown mechanism $mech" >&2; exit 2 ;;
esac

umask 077
props=/dev/shm/kt-$$.properties
trap 'rm -f "$props"' EXIT INT TERM
{
    if [ "${KFS_CLIENT_TLS:-0}" = 1 ]; then
        echo "security.protocol=SASL_SSL"
        echo "ssl.truststore.type=PEM"
        echo "ssl.truststore.location=${KFS_CLIENT_CA:-/tls/ca.pem}"
    else
        echo "security.protocol=SASL_PLAINTEXT"
    fi
    echo "sasl.mechanism=$mech"
    printf 'sasl.jaas.config=%s required username="%s" password="%s";\n' "$module" "$user" "$password"
    [ -z "${KFS_CLIENT_EXTRA:-}" ] || printf '%s\n' "$KFS_CLIENT_EXTRA"
} >"$props"

# The tools start a JVM each. A small heap and the first compiler tier keep the start short.
export KAFKA_HEAP_OPTS="${KAFKA_HEAP_OPTS:--Xms32m -Xmx192m}"
export KAFKA_JVM_PERFORMANCE_OPTS="${KAFKA_JVM_PERFORMANCE_OPTS:--XX:TieredStopAtLevel=1 -XX:+UseSerialGC}"
# The tool runs as a child, so the trap can remove the file.
/opt/kafka/bin/"$tool" --bootstrap-server "$bootstrap" --command-config "$props" "$@"
