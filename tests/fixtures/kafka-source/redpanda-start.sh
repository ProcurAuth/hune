#!/bin/sh
# Entrypoint of the service `redpanda` of tests/compose/kafkasource.yaml (16.9c). It runs as the user of the image.
#
# Steps:
#   1. Write redpanda.yaml for one Redpanda node and the bootstrap file of the cluster settings.
#   2. Replace this process with `rpk redpanda start`.
# Listeners (both need SASL):
#   tls    on KFS_TLS_PORT: SASL over TLS. The certificate has the name `localhost` only.
#   plain  on KFS_PLAIN_PORT: SASL with no TLS.
# Each port of the host listens on the same number in the container, and the broker announces `localhost:<port>`,
# so a client on the host reaches it. The cluster settings are the usual settings of a secured cluster:
#   kafka_enable_authorization = true      ACLs are on.
#   superusers = [admin]                   The administrator of the fixture. The first start creates its credential.
#   auto_create_topics_enabled = false
#   sasl_mechanisms = [SCRAM, PLAIN]       SCRAM-SHA-256, SCRAM-SHA-512 and PLAIN.
# The credential of the administrator comes from the variable RP_BOOTSTRAP_USER, which Redpanda reads at its
# first start. The compose file sets it from KFS_ADMIN_PASSWORD, so no file holds a password.
# Environment (mandatory): KFS_TLS_PORT, KFS_PLAIN_PORT, RP_BOOTSTRAP_USER.
# Files: /tls/server.crt and /tls/server.key (PEM), read only mount.
set -eu

: "${KFS_TLS_PORT:?KFS_TLS_PORT is not set}"
: "${KFS_PLAIN_PORT:?KFS_PLAIN_PORT is not set}"
: "${RP_BOOTSTRAP_USER:?RP_BOOTSTRAP_USER is not set}"

umask 022
conf=/etc/redpanda
mkdir -p /var/lib/redpanda/tls
cp /tls/server.crt /tls/server.key /var/lib/redpanda/tls/
cat >"$conf/redpanda.yaml" <<YAML
redpanda:
  data_directory: /var/lib/redpanda/data
  node_id: 0
  seed_servers: []
  rpc_server:
    address: 127.0.0.1
    port: 33145
  advertised_rpc_api:
    address: 127.0.0.1
    port: 33145
  admin:
    - address: 127.0.0.1
      port: 9644
  kafka_api:
    - name: tls
      address: 0.0.0.0
      port: $KFS_TLS_PORT
      authentication_method: sasl
    - name: plain
      address: 0.0.0.0
      port: $KFS_PLAIN_PORT
      authentication_method: sasl
  advertised_kafka_api:
    - name: tls
      address: localhost
      port: $KFS_TLS_PORT
    - name: plain
      address: localhost
      port: $KFS_PLAIN_PORT
  kafka_api_tls:
    - name: tls
      enabled: true
      cert_file: /var/lib/redpanda/tls/server.crt
      key_file: /var/lib/redpanda/tls/server.key
      require_client_auth: false
rpk:
  kafka_api:
    brokers:
      - 127.0.0.1:$KFS_PLAIN_PORT
  admin_api:
    addresses:
      - 127.0.0.1:9644
YAML
cat >"$conf/.bootstrap.yaml" <<YAML
superusers:
  - admin
kafka_enable_authorization: true
auto_create_topics_enabled: false
sasl_mechanisms:
  - SCRAM
  - PLAIN
default_topic_replications: 1
enable_metrics_reporter: false
YAML
exec rpk redpanda start --config "$conf/redpanda.yaml" --smp 1 --memory 1G \
    --reserve-memory 0M --check=false --overprovisioned
