// SPDX-License-Identifier: MIT OR Apache-2.0
// The configuration of the alert load test (32.13): the reference of the profile `local`, with these changes.
// - `storage`: the PostgreSQL primary store (the values of the profile `distributed`, with no TLS) and the volume `main` with the
//   dashboard `load45` as a second store that is not primary.
// - `alerting`: enabled, with the reference values of 29.4, except `min_interval` (30 s, the example of 26.9).
// - Two channels, `portal-oncall` (type portal) and `billing-webhook` (type webhook), on the fake receivers of `alerting.mjs`.
// - The ports and the ClickHouse address of the run, and the `tls` block of the ClickHouse source removed.
// Use: node tests/load/alerting-config.mjs --reference FILE --out FILE --secrets DIR --volume DIR --listen ADDR --ops ADDR
//        --ch-url URL --pg-port N --database NAME --fake URL --max-concurrent N
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const args = {};
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i += 2) {
  if (!argv[i].startsWith("--") || argv[i + 1] === undefined) {
    console.error(`alerting-config.mjs: bad argument ${argv[i]}`);
    process.exit(2);
  }
  args[argv[i].slice(2)] = argv[i + 1];
}
for (const k of ["reference", "out", "secrets", "volume", "listen", "ops", "ch-url", "pg-port", "database", "fake", "max-concurrent"]) {
  if (args[k] === undefined) {
    console.error(`alerting-config.mjs: --${k} is necessary`);
    process.exit(2);
  }
}

let text = readFileSync(args.reference, "utf8");

/** Remove the top-level block that starts with `name` (the text of its header line), by the matching of braces. */
function cutBlock(source, header) {
  const start = source.search(new RegExp(`^${header} \\{`, "m"));
  if (start < 0) {
    console.error(`alerting-config.mjs: block not found: ${header}`);
    process.exit(2);
  }
  let depth = 0;
  for (let i = source.indexOf("{", start); i < source.length; i += 1) {
    if (source[i] === "{") depth += 1;
    if (source[i] === "}") {
      depth -= 1;
      if (depth === 0) {
        const end = source[i + 1] === "\n" ? i + 2 : i + 1;
        return { before: source.slice(0, start), after: source.slice(end) };
      }
    }
  }
  console.error(`alerting-config.mjs: unbalanced braces in block ${header}`);
  process.exit(2);
}

const set = (re, to) => {
  if (!re.test(text)) {
    console.error(`alerting-config.mjs: pattern not found: ${re}`);
    process.exit(2);
  }
  text = text.replace(re, to);
};

const q = (s) => JSON.stringify(s);
const secret = (name) => q(join(args.secrets, name));

set(/^(\s*listen\s*=\s*)"[^"]*"/m, `$1${q(args.listen)}`);
set(/^(\s*ops_listen\s*=\s*)"[^"]*"/m, `$1${q(args.ops)}`);
set(/^(\s*url\s*=\s*)"[^"]*"/m, `$1${q(args["ch-url"])}`);
set(/^(\s*password_file\s*=\s*)"[^"]*"/m, `$1${secret("ch-password")}`);
set(/^(\s*max_concurrent\s*=\s*)\d+/m, `$1${Number(args["max-concurrent"])}`);
set(/^\s*tls\s*\{[^}]*\}\s*\n/m, "");

for (const header of ["storage", "alerting"]) {
  const cut = cutBlock(text, header);
  text = cut.before + cut.after;
}

const storage = `storage {
  postgres {
    host                = "127.0.0.1"
    port                = ${Number(args["pg-port"])}
    database            = ${q(args.database)}
    user_file           = ${secret("app-user")}
    password_file       = ${secret("app-password")}
    sslmode             = "disable"
    max_connections     = 8
    connect_timeout     = "5s"
    statement_timeout   = "10s"
    poll_interval       = "5s"
    schema_lock_timeout = "60s"
    primary             = true
    history_keep        = 100

    owner {
      host              = "127.0.0.1"
      port              = ${Number(args["pg-port"])}
      user_file         = ${secret("owner-user")}
      password_file     = ${secret("owner-password")}
      statement_timeout = "120s"
    }
  }

  volume "main" {
    title           = "Load"
    path            = ${q(args.volume)}
    rescan_interval = "5s"
  }
}
`;

const alerting = `alerting {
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
  public_url                 = "http://hune.test"
}

channel "portal-oncall" {
  type         = "portal"
  label        = "Portal on-call"
  timeout      = "5s"
  base_url     = ${q(args.fake)}
  plain_http   = true
  api_key_file = ${secret("portal-key")}
  group        = "oncall"
}

channel "billing-webhook" {
  type              = "webhook"
  label             = "Billing webhook"
  timeout           = "5s"
  url               = ${q(args.fake + "/hooks/billing")}
  plain_http        = true
  header_name       = "X-Api-Key"
  header_value_file = ${secret("webhook-header")}
}
`;

writeFileSync(args.out, text.replace(/\n+$/, "\n") + "\n" + storage + "\n" + alerting);
