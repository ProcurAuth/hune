# Load test

This directory holds the load test of 16.16 of the specification. It measures the overhead of the server on the
synthetic 45-panel dashboard. The M2 exit criterion of 18.5 uses it with 5 viewers.

## Files

| File | Use |
|---|---|
| `run.sh` | Start ClickHouse and Hune, run the driver, stop everything. |
| `dashboard.mjs` | The load driver. It is the Node equivalent of `tests/load/dashboard.js`. |
| `gen.mjs` | Make the synthetic dashboard as a volume folder. |
| `config.d/limits.xml` | Raise `max_concurrent_queries` of the test ClickHouse. |
| `alerting.sh` | Start ClickHouse, PostgreSQL and Hune, run the scenarios of the alert load test, stop everything. |
| `alerting.mjs` | The driver of the alert load test (AL-L01 to AL-L04 of 32.13). |
| `alerting-config.mjs` | Make the configuration of the alert load test from the reference of the profile `local`. |

k6 is not part of this tree, because k6 needs a download. The driver `dashboard.mjs` keeps the scenario of 16.16 and
needs only Node 22. A k6 script `dashboard.js` can replace it later, with the same scenario.

## Scenario

1. The script starts a ClickHouse container on `127.0.0.1`, with the init SQL of the `source` job.
2. The script writes a volume with the folder `load` and the dashboard `load45`. The dashboard has 45 panels.
   The panels are `table` and `timeseries` in turn. Each panel runs `SELECT number FROM numbers(100)`.
3. The script writes the configuration from `hune print-reference --format hcl --profile local`. It sets the
   addresses, the volume path, the ClickHouse URL and `max_concurrent`. It removes the key `ca_file` of the source.
4. The script starts the release binary with `hune serve`.
5. The driver reads `GET /api/dashboards`. It stops when the dashboard is not `valid`.
6. Baseline phase: each viewer sends the SQL straight to ClickHouse over HTTP, with the settings of 8.3.
7. Load phase: each viewer calls the panel query route of Hune (6.20).
8. In both phases, a viewer loads the 45 panels with at most 6 queries in flight. Then it refreshes every R seconds.
9. The driver reads `VmRSS` of the Hune process in `/proc/<pid>/status` every 10 s during the load phase.

By default the first load of each viewer starts at a random time in the first refresh period. Browsers are not in
step. Set `STAGGER=false` to make all viewers load at the same time.

## Use

```sh
# The M2 parameters of 18.5: 5 viewers, refresh 30 s, 5 minutes.
VIEWERS=5 REFRESH=30 DURATION=300 tests/load/run.sh m2

# The parameters of 16.16: 52 viewers, refresh 30 s, 30 minutes.
VIEWERS=52 REFRESH=30 DURATION=1800 tests/load/run.sh full
```

| Variable | Default | Meaning |
|---|---|---|
| `VIEWERS` | `52` | The number of viewers. |
| `REFRESH` | `30` | The refresh period in seconds. |
| `DURATION` | `1800` | The length of the load phase in seconds. |
| `BASELINE` | `120` | The length of the baseline phase in seconds. |
| `STAGGER` | `true` | Spread the first load of the viewers over one refresh period. |
| `HUNE_BIN` | `target/load-build/release/hune` | The binary. The script builds it when it is absent. |
| `CH_TAG` | `26.8.34.13` | The tag of the ClickHouse image. |
| `CH_PORT`, `HUNE_PORT`, `OPS_PORT` | `18323`, `18380`, `18390` | The host ports on `127.0.0.1`. |
| `DOCKER`, `NODE` | `docker`, `node` | The commands. |

The script needs Docker, Node 22, `curl` and a built binary. It writes its files in `target/load/<label>/`.
The file `<label>.json` holds all numbers. The script stops the server with `SIGTERM` and removes the container on
each path, also after an error.

## Pass criteria

| Criterion | Limit |
|---|---|
| Errors | No answer is an error, in both phases. |
| Overhead | p95 of Hune minus p95 of the direct query is at most 50 ms. |
| Memory | The growth of `VmRSS` is below 5 percent in the last two thirds of the load phase. |

The time of a query is the time at the client. It starts at the send of the request and ends at the end of the body.

The memory growth is the change between two means. The first mean is of the first 3 samples of the last part.
The second mean is of the last 3 samples.
The exit code is 0 when all criteria pass and 1 when one fails. A set-up error gives 2.

## Limits of the measure

- The client, Hune and ClickHouse run on one machine. They share the CPU. The result is an upper bound of the overhead.
- Use the release binary. A debug binary gives no valid result.
- The baseline is shorter than the load phase by default. It has fewer samples, so its p95 has more noise.
- The ClickHouse container has no CPU limit.

## Alert load test

The script `alerting.sh` runs the load test of the alert module (AL-L01 to AL-L04 of 32.13 of `docs/09-alerting.md`).
Start it with `tests/load/run.sh alerting [SCENARIO...]`. The job `load` runs it by hand. `tests/ci/all.sh` and
`tests/ci/nightly.sh` do not run it, because the main run lasts more than 40 minutes.

The binary is a release build. Build it in Docker with the helpers of `tests/ci/ci-lib.sh`:

```sh
. tests/ci/ci-lib.sh; ci_init; ci_build_binary "$(ci_host_triple)" target release
```

The script starts one ClickHouse container and one PostgreSQL container. It removes both on each path. For each
scenario it makes a new database and starts a new `hune serve`. The state is on the disk of the host, with
`fsync` on, because the write rate of PostgreSQL is the measure.

| Scenario | Alerts | Series of each alert | Firing | Viewers |
|---|---|---|---|---|
| `main` | 1,000 | 10 | 100 | 52, for the whole steady state |
| `step250`, `step500`, `step1000` | 250, 500, 1,000 | 10 | 10 % | none |
| `burst` | 1,000 | 10 | 0, then all at one time (T175) | none |
| `series100` | 1,000 | 100 | 100 | none |
| `series1000` | 1,000 | 1,000 | 100 | none |
| `ref30` | 1,000 | 1,000 | 100 | none; `every` = `"30s"`, the reference load of 26.9 |

`step` runs `step250`, `step500`, `step1000`, `burst` and `series100`. Each alert has `every` = `"1m"` (`"30s"` for
`ref30`). It has one query of the format `time_series` on `analytics.alert_metric`, a Reduce and a Threshold. It has one
escalation step with the two fake channels. The metric rows are the only data. The driver changes them with one insert
for the burst.

| Variable | Default | Meaning |
|---|---|---|
| `DURATION` | `1800` | The steady state of `main`, in seconds. AL-L03 reads its last 20 minutes. |
| `STEP_DURATION` | `300` | The steady state of each other scenario, in seconds. |
| `WARMUP` | `180` | The seconds after the creation of the alerts that the criteria skip. The first run of each alert is in them. |
| `NOALERT` | `300` | The reference run of the viewers with no alert, in seconds (`main` only). |
| `VIEWERS`, `REFRESH` | `52`, `30` | The viewers of 16.16, as for `run.sh`. |
| `PG_LOG` | `1` | PostgreSQL logs each statement with its time. The driver reads from it the time of the write of a run. |
| `HUNE_BIN` | `target/<triple>/release/hune` | The binary. `<triple>` is the output of `ci_host_triple`. |
| `CH_PORT`, `PG_PORT`, `HUNE_PORT`, `OPS_PORT`, `FAKE_PORT` | `18423`, `18432`, `18480`, `18490`, `18495` | The host ports on `127.0.0.1`. |

The output of a scenario is in `target/load/alerting/<scenario>/`: `<scenario>.json` has all numbers, `<scenario>.txt` is
the report, and `run_log.txt` has the start time of each run. The exit code is 0 when all criteria pass, 1 when one
fails, and 2 for a set-up error.

How the driver measures each figure:

- The p95 of the lag is the upper bound of a bucket of `hune_alert_run_lag_seconds`. The report also gives the exact
  lag from `hune_alert_run_log`, with the grid of 26.11 rule 5.
- A skipped due time is a gap of more than 90 s between two runs of one alert in `hune_alert_run_log`.
- The rows each second for each table are the changes of `pg_stat_user_tables`, sampled each 10 s.
- The write of a run is the time from `BEGIN` to `COMMIT` of the lock session (`application_name` = `hune-alerting`) in
  the log of PostgreSQL. Hune has no metric for it.
- The use of the pool is the count of the connections of PostgreSQL in the state `active`, with the application name
  of the pool. The lock session is not in the pool (26.10 rule 1).
- The p95 of a panel query comes from `dashboard.mjs`. The same 52 viewers run once with no alert and once in the main
  run.
- The memory trend is `VmRSS`, sampled each second. The growth is the change between the mean of the first minute and
  the mean of the last minute of the last 20 minutes.

Limits of the measure: the load generator, Hune, ClickHouse and PostgreSQL share the CPU of one host. The statement
log of PostgreSQL costs a little time (turn it off with `PG_LOG=0`). The runs of the sampler of `runs_in_flight` each
250 ms can miss a short peak.
