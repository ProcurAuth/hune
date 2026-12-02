# Hune configuration with `storage.read_only = true` (29.11): volumes only, access mode authzen, the alert module on.
# The state of the alerts is in the database of the block `alerting.postgres` (26.1a). The file is not a reference file.

server {
  listen                  = "0.0.0.0:8080"
  ops_listen              = "0.0.0.0:9090"
  base_path               = "/"
  history                 = false
  export                  = true
  max_connections         = 1024
  idle_timeout            = "75s"
  shutdown_grace          = "30s"
  max_request_bytes       = 8388608
  max_result_memory_bytes = 536870912
}

log {
  level = "info"
}

telemetry {
  enabled = false
}

storage {
  read_only = true

  volume "lab" {
    title           = "Lab"
    path            = "/var/lib/hune/dashboards"
    rescan_interval = "5s"
  }
}

access {
  mode = "authzen"

  identity {
    header           = "X-Identity-Token"
    issuer           = "https://edge.example"
    audience         = "dashboards"
    public_keys_file = "/run/secrets/edge/jwks.json"
    max_age          = "5m"
    clock_skew       = "1m"
  }

  pdp {
    url             = "https://pdp.example:4182"
    token_file      = "/run/secrets/pdp/token"
    ca_file         = "/run/secrets/pdp/ca.pem"
    plain_http      = false
    timeout         = "500ms"
    cache_ttl       = "30s"
    max_connections = 4
  }
}

clickhouse "prod" {
  label                      = "Production"
  url                        = "https://clickhouse:8443"
  auth                       = "password"
  user                       = "hune"
  password_file              = "/run/secrets/clickhouse/password"
  database                   = "analytics"
  connect_timeout            = "5s"
  max_execution_time         = "1m"
  max_result_rows            = 100000
  max_result_bytes           = 33554432
  max_query_size             = 1048576
  max_concurrent             = 16
  queue_wait                 = "5s"
  max_concurrent_per_subject = 6

  tls {
    ca_file     = "/run/secrets/clickhouse/ca.pem"
    server_name = "clickhouse"
  }
}

alerting {
  enabled                    = true
  min_interval               = "30s"
  max_evaluation_time        = "30s"
  max_concurrent_evaluations = 8
  max_series                 = 1000
  max_cells                  = 1000000
  max_silence                = "168h"
  quick_silence              = "1h"
  value_retention            = "720h"
  incident_retention         = "2160h"
  transition_retention       = "720h"
  repeat_interval            = "4h"
  group_window               = "30s"
  max_series_listed          = 20
  public_url                 = "https://hune.example.org"
  ca_file                    = "/run/secrets/alerting-ca/ca.pem"

  postgres {
    host                = "hune-alerting-rw"
    port                = 5432
    database            = "hune_alerting"
    user_file           = "/run/secrets/alerting-pg/username"
    password_file       = "/run/secrets/alerting-pg/password"
    sslmode             = "verify-full"
    max_connections     = 4
    connect_timeout     = "5s"
    statement_timeout   = "10s"
    schema_lock_timeout = "60s"

    tls {
      ca_file     = "/run/secrets/alerting-pg-ca/ca.crt"
      server_name = "hune-alerting-rw"
    }

    owner {
      host              = "hune-alerting-rw"
      port              = 5432
      user_file         = "/run/secrets/alerting-pg-owner/username"
      password_file     = "/run/secrets/alerting-pg-owner/password"
      statement_timeout = "120s"
    }
  }
}

channel "portal-oncall" {
  type         = "portal"
  label        = "Portal on-call"
  timeout      = "10s"
  base_url     = "https://portal.example.org"
  plain_http   = false
  api_key_file = "/run/secrets/portal-oncall/api-key"
  group        = "oncall"
}
