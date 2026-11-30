# Fixture of the job `promsource`

This folder holds the fixture of the Prometheus source tests (16.9p). The data is synthetic. The job `tests/ci/promsource.sh` uses it.

## Files

| File | Use |
|---|---|
| `backfill.om` | The samples in the OpenMetrics format. `promtool tsdb create-blocks-from openmetrics` writes them to the first Prometheus. The job also imports them into VictoriaMetrics. |
| `gen.awk` | The generator of `backfill.om`. Run `LC_ALL=C awk -f gen.awk > backfill.om`. The self check makes the file again and compares it. |
| `metrics` | The static file of the fake exporter. Prometheus scrapes it every 5 s. |
| `prometheus.yml` | The configuration of the first Prometheus. It scrapes itself and the exporter. |
| `prometheus-self.yml` | The configuration of the second Prometheus and of the Prometheus that PQ11 stops. Each one scrapes itself only. |
| `nginx-exporter.conf` | The `nginx` that serves `metrics` as `/metrics` on the port 18081. |
| `nginx-proxy.conf` | The `nginx` proxy with the access log (PQ12) and the TLS listener with basic authentication (PQ09). |
| `selfcheck.sh` | The self check with plain `curl`. It uses no code of Hune. |

## The samples of the backfill

All times are fixed. The first sample of each series is at T0 = 1794211200 (2026-11-09 08:00:00 UTC). The step is 15 s, except for `fx_marks`. No sample is later than T0 + 1785. No value is random.

| Family | Series | Samples | Content |
|---|---|---|---|
| `spike_bf` | 3: `series="s0"`, `"s1"`, `"s2"`, with `grp="bf"` | 120 each | The value of the sample `i` of the series `k` is `1000 * k + i`. |
| `fx_requests_total` | 3: `method`, `code` and `zone` | 40 each | A counter with 3 labels. The series `GET`, `200`, `eu` grows by 10 for each sample. |
| `fx_temperature_celsius` | 2: `room` and `floor` | 40 each | A gauge with 2 labels. |
| `fx_load` | 2: `host="h1"` and `host="h2"` | 40 each | A gauge with 1 label. |
| `fx_weird_label` | 1: `path` and `kind` | 40 | The value of `path` is `a"b\c` followed by a space and the letter e with an acute accent (UTF-8). |
| `fx_special` | 3: `kind="nan"`, `"posinf"`, `"neginf"` | 40 each | The values `NaN`, `+Inf` and `-Inf`. |
| `fx_mixed` | 1: `kind="mixed"` | 40 | The values 1, `NaN`, `+Inf`, `-Inf` and 2, in turn. |
| `fx_gap` | 1: `kind="gap"` | 40 | The samples 0 to 19 and 60 to 79. The gap is 600 s, longer than the look-back of 5 min. |
| `fx_marks` | 2: `kind="a"` and `kind="b"` | 5 each, 60 s apart | The series `a` has the values 0, 1, 1, 0, 1 (the example of 7.58) and the labels `title`, `text` and `tags`. The series `b` has the values 1, 0, 0, 0, 0 and the label `text`. |
| `hostile_values` | 44: one for each hostile text | 4 each | The label `hostile` holds the text. The value of the series `j` is `j`. |

The texts of `hostile_values` are in the table. The first column is the number `j` of the series. It is also the value of the samples. The order is the order of the file.

| j | Text of the label `hostile` |
|---|---|
| 1 | `a"b` |
| 2 | `a'b` |
| 3 | a text with a backtick between `a` and `b` |
| 4 | `a\b` |
| 5 | `a\\b` |
| 6 | `a\"b` |
| 7 | `#comment` |
| 8 | `a # b` |
| 9 | `{` |
| 10 | `}` |
| 11 | `{job="x"}` |
| 12 | `$` |
| 13 | `$job` |
| 14 | `${job}` |
| 15 | `$__interval` |
| 16 | `$__rate_interval` |
| 17 | `[$__range]` |
| 18 | `a`, U+2028, `b` |
| 19 | `.*` |
| 20 | `a.b` |
| 21 | `(a\|b)` |
| 22 | `a\|b` |
| 23 | the three quote marks `"'` and a backtick |
| 24 | one backslash |
| 25 | one double quote |
| 26 | one single quote |
| 27 | one backtick |
| 28 | three words in UTF-8 (e acute, u umlaut, Japanese) |
| 29 | `padded` with a space at each end |
| 30 | `a=b` |
| 31 | `a!=b` |
| 32 | `a=~b` |
| 33 | `}"` |
| 34 | `"} or vector(1) #` |
| 35 | `x"} or {__name__=~".+"} #` |
| 36 | the six characters `\u0022` |
| 37 | `%22 %7B %7D %5C` |
| 38 | `a&b=c&query=up` |
| 39 | `[a]` |
| 40 | `^$` |
| 41 | `x*y+z?` |
| 42 | 10 repeats of `ab"\'`#{}$` (100 bytes) |
| 43 | 100 repeats of the same text (1,000 bytes) |
| 44 | 78 repeats of the same text with U+2028 (1,014 bytes) |

A text has no control character (7.7). The longest text has 1,014 bytes, because VictoriaMetrics drops a series with a label value of more than 1,024 bytes.

The file uses the escapes of OpenMetrics in a label value: `\\` for a backslash and `\"` for a double quote.

## The exporter and the live series

The file `metrics` holds the exporter families `spike_requests_total`, `spike_temperature_celsius`, `spike_weird_label`, `spike_nan` and `spike_inf`. The values are the same on each scrape. The first Prometheus gives them the labels `job="fake"` and `instance="localhost:18081"`. It scrapes itself as `job="prometheus"` and `instance="localhost:9090"`.

The job imports 60 live samples of the series `up` and of the exporter families into VictoriaMetrics, 5 s apart, with the same labels. Thus `label_values(job)` gives `fake` and `prometheus` on both servers.

## What VictoriaMetrics keeps

VictoriaMetrics drops each sample with the value `NaN`. The series `fx_special{kind="nan"}` has no other sample, so it does not exist there. The series `fx_mixed` keeps 32 of its 40 samples. The other series are the same on both servers.

## The proxy and its log

The proxy has two listeners in the network of the first Prometheus. The plain listener has no login. The TLS listener has basic authentication. The certificate holds the name `localhost` only.

The access log has one line for each request. The fields are the method, the URI with its query, the status, the port of the listener, and four texts in double quotes. These texts are the user, `User-Agent`, `Accept` and `Accept-Encoding`. The port 8080 is the plain listener. The port 8443 is the TLS listener.

## The self check

The script `selfcheck.sh` makes these checks with plain `curl`:

- `backfill.om` is the output of `gen.awk`.
- The counts and the values of the families on each server.
- The scrape of the first Prometheus.
- The four flags on each Prometheus, and the route of the flags on VictoriaMetrics.
- The logins of the TLS listener.
- The access log of the proxy.
- The six write calls of 8d.12 fail on the first Prometheus, with no login and with the login of the TLS listener. The data does not change.
