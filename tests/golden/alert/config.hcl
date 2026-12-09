# The configuration of the vectors AL-V (23.27, 32.3, item 1).
# It holds the blocks that the vectors read: the source "logs" of the kind clickhouse, the source
# "metrics" of the kind prometheus, the channels "ops-telegram" and "portal-oncall", the four channels
# of the vectors of destinations (the bots "chat-bot" and "team-discord", the locked channel
# "locked-bot" and the channel "billing-webhook"), and the block alerting with min_interval = "30s".
# It is not a whole configuration file: it has no block server, storage or access.

clickhouse "logs" {
  label                      = "Logs"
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
}

prometheus "metrics" {
  label              = "Metrics"
  url                = "https://prometheus:9090"
  auth               = "basic"
  user_file          = "/run/secrets/prometheus/username"
  password_file      = "/run/secrets/prometheus/password"
  scrape_interval    = "15s"
  flags_check        = "required"
  connect_timeout    = "5s"
  max_execution_time = "1m"
  max_result_rows    = 100000
  max_result_bytes   = 33554432
  max_series         = 2000
  max_query_size     = 16384
  max_concurrent     = 16
  queue_wait         = "5s"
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
}

channel "ops-telegram" {
  type           = "telegram"
  label          = "Ops Telegram"
  timeout        = "10s"
  base_url       = "https://api.telegram.org"
  bot_token_file = "/run/secrets/telegram/token"
  chat_id        = "-1001234567890"
}

channel "portal-oncall" {
  type         = "portal"
  label        = "Portal on-call"
  timeout      = "10s"
  base_url     = "https://portal.example.org"
  api_key_file = "/run/secrets/portal-oncall/api-key"
  group        = "oncall"
}

channel "chat-bot" {
  type           = "telegram"
  label          = "Chat bot"
  timeout        = "10s"
  base_url       = "https://api.telegram.org"
  bot_token_file = "/run/secrets/chat-bot/token"
}

channel "team-discord" {
  type           = "discord"
  label          = "Team Discord"
  timeout        = "10s"
  base_url       = "https://discord.com/api/v10"
  bot_token_file = "/run/secrets/discord/bot-token"
}

channel "locked-bot" {
  type           = "discord"
  label          = "Locked bot"
  timeout        = "10s"
  base_url       = "https://discord.com/api/v10"
  bot_token_file = "/run/secrets/locked-bot/bot-token"
  channel_id     = "1234567890123456789"
}

channel "billing-webhook" {
  type              = "webhook"
  label             = "Billing webhook"
  timeout           = "10s"
  url               = "https://hooks.example.org/v1/alerts"
  header_name       = "X-Api-Key"
  header_value_file = "/run/secrets/billing-webhook/api-key"
}
