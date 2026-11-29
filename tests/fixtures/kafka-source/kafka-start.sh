#!/bin/sh
# Entrypoint of the service `kafka` of tests/compose/kafkasource.yaml (16.9c). It runs as the user of the image.
#
# Steps:
#   1. Write server.properties for one Apache Kafka node in KRaft combined mode.
#   2. Format the storage on the first start. The format step creates the SCRAM credential of the administrator.
#   3. Replace this process with the broker.
# Listeners:
#   SASL_TLS    on KFS_TLS_PORT: SASL over TLS (SCRAM-SHA-256, SCRAM-SHA-512, PLAIN). The certificate has the name
#               `localhost` only.
#   SASL_PLAIN  on KFS_PLAIN_PORT: the same mechanisms, with no TLS.
#   INTERNAL    on 127.0.0.1:9094 inside the container: PLAINTEXT for the health check. The principal ANONYMOUS is a
#               super user, so the port stays in the container: the compose file does not publish it.
#   CONTROLLER  on 127.0.0.1:9093 inside the container: PLAINTEXT, for the quorum of the one node.
# Each port of the host listens on the same number in the container, and the broker announces `localhost:<port>`,
# so a client on the host reaches it. The authorizer is StandardAuthorizer with
# allow.everyone.if.no.acl.found=false. Automatic topic creation is off.
# Environment (mandatory): KFS_TLS_PORT, KFS_PLAIN_PORT, KFS_ADMIN_PASSWORD, KFS_RO_PASSWORD, KFS_RO256_PASSWORD.
# Files: /tls/server.pem (key and certificate, PEM), read only mount.
# The PLAIN users are in the JAAS text of server.properties. This file is in /tmp of the container only.
set -eu

: "${KFS_TLS_PORT:?KFS_TLS_PORT is not set}"
: "${KFS_PLAIN_PORT:?KFS_PLAIN_PORT is not set}"
: "${KFS_ADMIN_PASSWORD:?KFS_ADMIN_PASSWORD is not set}"
: "${KFS_RO_PASSWORD:?KFS_RO_PASSWORD is not set}"
: "${KFS_RO256_PASSWORD:?KFS_RO256_PASSWORD is not set}"

umask 077
conf=/tmp/kafka-conf
data=/var/lib/kafka/data
mkdir -p "$conf"
cp /tls/server.pem "$conf/server.pem"

scram='org.apache.kafka.common.security.scram.ScramLoginModule required;'
plain="org.apache.kafka.common.security.plain.PlainLoginModule required user_hune_ro=\"$KFS_RO_PASSWORD\" user_hune_ro256=\"$KFS_RO256_PASSWORD\";"
{
    cat <<PROPS
process.roles=broker,controller
node.id=1
controller.quorum.voters=1@127.0.0.1:9093
controller.listener.names=CONTROLLER
listeners=CONTROLLER://127.0.0.1:9093,INTERNAL://127.0.0.1:9094,SASL_TLS://0.0.0.0:$KFS_TLS_PORT,SASL_PLAIN://0.0.0.0:$KFS_PLAIN_PORT
advertised.listeners=INTERNAL://127.0.0.1:9094,SASL_TLS://localhost:$KFS_TLS_PORT,SASL_PLAIN://localhost:$KFS_PLAIN_PORT
listener.security.protocol.map=CONTROLLER:PLAINTEXT,INTERNAL:PLAINTEXT,SASL_TLS:SASL_SSL,SASL_PLAIN:SASL_PLAINTEXT
inter.broker.listener.name=INTERNAL
log.dirs=$data
num.partitions=1
auto.create.topics.enable=false
delete.topic.enable=true
offsets.topic.replication.factor=1
transaction.state.log.replication.factor=1
transaction.state.log.min.isr=1
share.coordinator.state.topic.replication.factor=1
share.coordinator.state.topic.min.isr=1
group.initial.rebalance.delay.ms=0
authorizer.class.name=org.apache.kafka.metadata.authorizer.StandardAuthorizer
allow.everyone.if.no.acl.found=false
super.users=User:admin;User:ANONYMOUS
sasl.enabled.mechanisms=SCRAM-SHA-256,SCRAM-SHA-512,PLAIN
ssl.keystore.type=PEM
ssl.keystore.location=$conf/server.pem
ssl.enabled.protocols=TLSv1.3,TLSv1.2
ssl.client.auth=none
listener.name.sasl_tls.scram-sha-256.sasl.jaas.config=$scram
listener.name.sasl_tls.scram-sha-512.sasl.jaas.config=$scram
listener.name.sasl_tls.plain.sasl.jaas.config=$plain
listener.name.sasl_plain.scram-sha-256.sasl.jaas.config=$scram
listener.name.sasl_plain.scram-sha-512.sasl.jaas.config=$scram
listener.name.sasl_plain.plain.sasl.jaas.config=$plain
PROPS
} >"$conf/server.properties"

cluster=5L6g3nShT-eMCtK--X86sw
if [ ! -e "$data/meta.properties" ]; then
    /opt/kafka/bin/kafka-storage.sh format -t "$cluster" -c "$conf/server.properties" \
        --add-scram "SCRAM-SHA-512=[name=admin,password=$KFS_ADMIN_PASSWORD]" >/dev/null
fi
export KAFKA_HEAP_OPTS="-Xms256m -Xmx1g"
exec /opt/kafka/bin/kafka-server-start.sh "$conf/server.properties"
