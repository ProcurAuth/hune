# SPDX-License-Identifier: MIT OR Apache-2.0
# Generator of backfill.om, the backfill file of the job `promsource` (16.9p). Synthetic data only.
# Use: LC_ALL=C awk -f gen.awk > backfill.om
# The output is the same on each run: the times are fixed (T0 = 1794211200) and no value is random.
# The script selfcheck.sh makes the file again and compares it with backfill.om. README.md describes each family.

# esc(S): the escape of a label value in OpenMetrics. Backslash, double quote and line feed. No value has a line feed.
function esc(s,    r, i, c) {
    r = ""
    for (i = 1; i <= length(s); i++) {
        c = substr(s, i, 1)
        if (c == "\\" || c == "\"") r = r "\\"
        r = r c
    }
    return r
}

# rep(S, N): the text S, N times.
function rep(s, n,    r, i) {
    r = ""
    for (i = 0; i < n; i++) r = r s
    return r
}

# fmt(V): the text of a number. An integer has no point. Other values have 2 decimals.
function fmt(v) {
    if (v == int(v)) return sprintf("%d", v)
    return sprintf("%.2f", v)
}

# head(NAME, TYPE): the type line of a family.
function head(name, type) {
    printf "# TYPE %s %s\n", name, type
}

# sample(NAME, LABELS, VALUE_TEXT, K, STEP): one sample line, at the time T0 + K * STEP.
function sample(name, labels, value, k, step) {
    printf "%s{%s} %s %d\n", name, labels, value, T0 + k * step
}

BEGIN {
    T0 = 1794211200

    # spike_bf: 3 series, 14 samples each, 15 s apart. The value of the sample i of the series k is 1000 * k + i.
    head("spike_bf", "gauge")
    for (k = 0; k < 3; k++)
        for (i = 0; i < 120; i++)
            sample("spike_bf", sprintf("series=\"s%d\",grp=\"bf\"", k), fmt(1000 * k + i), i, 15)

    # fx_requests: a counter with 3 labels. 3 series, 40 samples each. The series zone=eu code=200 grows by 10 each
    # sample (so rate() is 10 / 15 per second), the others by 1 and by 0.
    head("fx_requests", "counter")
    for (i = 0; i < 40; i++) sample("fx_requests_total", "method=\"GET\",code=\"200\",zone=\"eu\"", fmt(100 + 10 * i), i, 15)
    for (i = 0; i < 40; i++) sample("fx_requests_total", "method=\"POST\",code=\"500\",zone=\"us\"", fmt(3 + i), i, 15)
    for (i = 0; i < 40; i++) sample("fx_requests_total", "method=\"GET\",code=\"404\",zone=\"eu\"", fmt(12), i, 15)

    # fx_temperature_celsius: a gauge with 2 labels. 2 series, 40 samples each.
    head("fx_temperature_celsius", "gauge")
    for (i = 0; i < 40; i++) sample("fx_temperature_celsius", "room=\"a\",floor=\"1\"", fmt(20 + (i % 8) / 4), i, 15)
    for (i = 0; i < 40; i++) sample("fx_temperature_celsius", "room=\"b\",floor=\"2\"", fmt(19.25 - (i % 5) / 4), i, 15)

    # fx_load: a gauge with 1 label. 2 series, 40 samples each.
    head("fx_load", "gauge")
    for (i = 0; i < 40; i++) sample("fx_load", "host=\"h1\"", fmt(i % 4), i, 15)
    for (i = 0; i < 40; i++) sample("fx_load", "host=\"h2\"", fmt(2 + (i % 3) / 2), i, 15)

    # fx_weird_label: a label value with a double quote, a backslash and UTF-8 (a-quote-b-backslash-c-space-e acute).
    head("fx_weird_label", "gauge")
    for (i = 0; i < 40; i++) sample("fx_weird_label", "path=\"a\\\"b\\\\c \303\251\",kind=\"x\"", fmt(7), i, 15)

    # fx_special: NaN, +Inf and -Inf. One series for each value, 40 samples each.
    head("fx_special", "gauge")
    for (i = 0; i < 40; i++) sample("fx_special", "kind=\"nan\"", "NaN", i, 15)
    for (i = 0; i < 40; i++) sample("fx_special", "kind=\"posinf\"", "+Inf", i, 15)
    for (i = 0; i < 40; i++) sample("fx_special", "kind=\"neginf\"", "-Inf", i, 15)

    # fx_mixed: one series with the five kinds of value in turn: 1, NaN, +Inf, -Inf, 2. 40 samples.
    head("fx_mixed", "gauge")
    split("1 NaN +Inf -Inf 2", mixed, " ")
    for (i = 0; i < 40; i++) sample("fx_mixed", "kind=\"mixed\"", mixed[(i % 5) + 1], i, 15)

    # fx_gap: a series with no sample for 600 s. It has the samples 0 to 19 and 60 to 79 (15 s apart). The gap is
    # longer than the look-back of 5 min, so a range query has no point in a part of the gap.
    head("fx_gap", "gauge")
    for (i = 0; i < 80; i++)
        if (i < 20 || i >= 60) sample("fx_gap", "kind=\"gap\"", fmt(i), i, 15)

    # fx_marks: the series of the annotation rule of 7.58, 60 s apart. The first series has the values 0, 1, 1, 0, 1
    # (the example of 7.58) and the labels title, text and tags. The second series has the values 1, 0, 0, 0, 0 and a
    # text only.
    head("fx_marks", "gauge")
    split("0 1 1 0 1", m1, " ")
    split("1 0 0 0 0", m2, " ")
    for (i = 0; i < 5; i++)
        sample("fx_marks", "kind=\"a\",title=\"Deploy\",text=\"first region and a point\",tags=\"rollout\"", m1[i + 1], i, 60)
    for (i = 0; i < 5; i++)
        sample("fx_marks", "kind=\"b\",text=\"second\"", m2[i + 1], i, 60)

    # hostile_values: one series for each hostile text of the label `hostile` (PQ05). 4 samples each, 15 s apart.
    # Each text has no control character. The texts hold quote marks of the three kinds, backslashes, `#`, braces,
    # `$`, the macros, a backtick, U+2028 (the bytes E2 80 A8), characters of a regular expression and long texts.
    # The longest text has 1,014 bytes. VictoriaMetrics drops a series with a label value above 1,024 bytes, so no text
    # is longer. The order below is the order of the file. README.md lists it.
    n = 0
    h[++n] = "a\"b"
    h[++n] = "a'b"
    h[++n] = "a`b"
    h[++n] = "a\\b"
    h[++n] = "a\\\\b"
    h[++n] = "a\\\"b"
    h[++n] = "#comment"
    h[++n] = "a # b"
    h[++n] = "{"
    h[++n] = "}"
    h[++n] = "{job=\"x\"}"
    h[++n] = "$"
    h[++n] = "$job"
    h[++n] = "${job}"
    h[++n] = "$__interval"
    h[++n] = "$__rate_interval"
    h[++n] = "[$__range]"
    h[++n] = "a\342\200\250b"
    h[++n] = ".*"
    h[++n] = "a.b"
    h[++n] = "(a|b)"
    h[++n] = "a|b"
    h[++n] = "\"'`"
    h[++n] = "\\"
    h[++n] = "\""
    h[++n] = "'"
    h[++n] = "`"
    h[++n] = "\303\251 \303\274 \346\227\245\346\234\254\350\252\236"
    h[++n] = " padded "
    h[++n] = "a=b"
    h[++n] = "a!=b"
    h[++n] = "a=~b"
    h[++n] = "}\""
    h[++n] = "\"} or vector(1) #"
    h[++n] = "x\"} or {__name__=~\".+\"} #"
    h[++n] = "\\u0022"
    h[++n] = "%22 %7B %7D %5C"
    h[++n] = "a&b=c&query=up"
    h[++n] = "[a]"
    h[++n] = "^$"
    h[++n] = "x*y+z?"
    h[++n] = rep("ab\"\\'`#{}$", 10)
    h[++n] = rep("ab\"\\'`#{}$", 100)
    h[++n] = rep("ab\"\\'`#{}$\342\200\250", 78)
    head("hostile_values", "gauge")
    for (j = 1; j <= n; j++)
        for (i = 0; i < 4; i++)
            sample("hostile_values", "hostile=\"" esc(h[j]) "\"", fmt(j), i, 15)

    print "# EOF"
}
