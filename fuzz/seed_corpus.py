#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Make the seed corpora of the fuzz targets (16.16) from the fixtures of the repository.

Use: python3 -I fuzz/seed_corpus.py
The script writes small files to fuzz/corpus/<target>/. It does not delete a file that the
fuzzer made. A seed file has the name "seed-<name>".
"""
import json
import pathlib
import re
import struct

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "fuzz" / "corpus"
MAX_SEED_BYTES = 64 * 1024


def put(target, name, data, limit=MAX_SEED_BYTES):
    if isinstance(data, str):
        data = data.encode("utf-8")
    if len(data) > limit:
        return
    folder = OUT / target
    folder.mkdir(parents=True, exist_ok=True)
    safe = re.sub(r"[^A-Za-z0-9._-]+", "_", name)[:80]
    (folder / ("seed-" + safe)).write_bytes(data)


def golden_cases():
    for name in ("macros", "contexts", "variables", "spec"):
        path = ROOT / "tests" / "golden" / "sql" / (name + ".json")
        for index, case in enumerate(json.loads(path.read_text())):
            yield "%s-%02d" % (name, index), case


def seed_lexer():
    for name, case in golden_cases():
        put("lexer", "golden-" + name, "\n".join(case["sql"]))
    vectors = json.loads((ROOT / "tests" / "fixtures" / "sql-lex-vectors.json").read_text())
    for index, vector in enumerate(vectors):
        put("lexer", "vector-%02d" % index, vector["sql"])
    hand = [
        "select $$a'b$$, $tag$ x $tag$ from t",
        "/* a /* nested */ b */ select 1 -- end",
        "select 'it''s', 'a\\'b', \"q\"\"n\", `b\\`c` # no comment",
        "select 1.5e-3, .5, 0x1F, 1e, 1_000, -5 --5\nfrom t",
        "select 'é中\U0001F600',     1",
        "select '$e', ${e:csv}, $__timeFilter(ts), $",
        "select 'unclosed",
        "/* unclosed",
        "$tag$ unclosed",
    ]
    for index, text in enumerate(hand):
        put("lexer", "hand-%02d" % index, text)


def seed_lexer_pg():
    """Seeds of the target lexer_pg: the vectors of 7.20, the templates of the PostgreSQL golden files, hand texts."""
    vectors = json.loads((ROOT / "tests" / "fixtures" / "sql-lex-vectors-pg.json").read_text())
    for index, vector in enumerate(vectors):
        put("lexer_pg", "vector-%02d" % index, vector["sql"])
    for path in sorted((ROOT / "tests" / "golden" / "expansion-pg").glob("*.json")):
        case = json.loads(path.read_text())
        put("lexer_pg", "golden-" + path.stem, case["template"])
        if case.get("expected"):
            put("lexer_pg", "expected-" + path.stem, case["expected"])
    hand = [
        "select E'a\\'b', B'101', X'1F', N'x', U&'d\\0061t' UESCAPE '!'",
        "select $1, $2::text, $a$ x $a$, $$ $$, a$b, $",
        "select 1 /* a /* nested */ b */ -- end\n# x",
        "select x @-1, y !-2, z <->-3, a ||/ b, c#>>d",
        "select 'a'\n'b' 'c'\n  E'd\\''\n'e'",
        "select U&\"d\\0061t\", \"a\"\"b\", 1.5e+3, 1e, .5, 1_000, 0x1F, 1..2",
        "select 'unclosed",
        "select E'unclosed\\",
        "/* unclosed",
        "$tag$ unclosed",
        "select U&",
        "select 'é中\U0001F600', $é$ x $é$",
    ]
    for index, text in enumerate(hand):
        put("lexer_pg", "hand-%02d" % index, text)


HEADER_KEYS = ("s", "n", "l", "q", "c", "a", "t")


def expand_header(template, flags=0, points=1200, length=21599):
    start = 1794211200
    return struct.pack(">BBHIHHH", template, flags, points, start, length, 0, 0)


def expand_seed(template, sql, sections, flags=0):
    body = b""
    if template == 0:
        body += sql.encode("utf-8") + b"\0"
    body += b"\0".join(b"\x01".join(v.encode("utf-8") for v in values) for values in sections)
    return expand_header(template, flags) + body


def seed_expand():
    mapping = {"query": "q", "custom": "c", "text": "s"}
    for name, case in golden_cases():
        sql = "\n".join(case["sql"])
        used = {}
        sections = {}
        for var in case["variables"]:
            kind = var["kind"]
            letter = "l" if kind == "query" and var.get("multi") else mapping[kind]
            if letter in used.values():
                continue
            used[var["name"]] = letter
        for old, letter in used.items():
            sql = re.sub(r"\$\{%s(?=[:}])" % re.escape(old), "${" + letter, sql)
            sql = re.sub(r"\$%s\b" % re.escape(old), "$" + letter, sql)
            member = case["request"].get(old)
            if member is not None:
                sections[letter] = member["values"]
        ordered = [sections.get(key, []) for key in HEADER_KEYS]
        put("expand", "golden-" + name, expand_seed(0, sql, ordered))
    hostile = [
        ["x"],
        ["1"],
        ["-5"],
        ["a' OR 1=1 --"],
        ["\\"],
        ["\\' ; DROP TABLE t; --"],
        ["$__timeFilter(x) ${s:raw} $s"],
        ["/*"],
        ["*/ 1 /*"],
        ["--"],
        [""],
        ["1", "-2", "3.5"],
        ["a", "b'c", "d\\e"],
        [" ", " "],
        ["$$"],
    ]
    for template in range(1, 12):
        for index, values in enumerate(hostile):
            sections = [values, values, values, values, [], [], []]
            put("expand", "template-%02d-%02d" % (template, index), expand_seed(template, "", sections))


def seed_expand_open():
    """Seeds of the target expand with the flag bits 4 and 5 (F41): the open `custom` and `query` variables."""
    open_custom, open_query = 16, 32
    texts = [
        "SELECT '$c', ${a:singlequote}, ${c:sqlstring} FROM t",
        "SELECT 1 FROM `$a` WHERE x = $c",
        "SELECT 1 WHERE x IN (${c:csv}) AND y = ${a:raw}",
        "SELECT 1 WHERE x = '$q' AND y IN ($l) AND z = ${t:singlequote}",
    ]
    hostile = [["x"], ["1"], ["a' OR 1=1 --"], ["\\"], ["$secret"], ["$__all"], [""], ["a", "b'c", "d\\e"], ["/*"], ["--"]]
    for t_index, text in enumerate(texts):
        for h_index, values in enumerate(hostile):
            sections = [[], [], values, values, values, values[:1], values[:1]]
            for flags, tag in ((open_custom, "custom"), (open_query, "query"), (open_custom | open_query, "both")):
                put("expand", "open-%s-%02d-%02d" % (tag, t_index, h_index), expand_seed(0, text, sections, flags=flags))


def seed_expand_pg():
    """Seeds of the target expand with the flag bit 3 (the dialect postgres): the golden files and the templates."""
    mapping = {"query": "q", "custom": "c", "text": "s"}
    pg = 8
    for path in sorted((ROOT / "tests" / "golden" / "expansion-pg").glob("*.json")):
        case = json.loads(path.read_text())
        sql = case["template"]
        used = {}
        sections = {}
        for var in case["variables"]:
            kind = var["kind"]
            letter = "l" if kind == "query" and var.get("multi") else mapping.get(kind, "q")
            if letter in used.values():
                continue
            used[var["name"]] = letter
        for old, letter in used.items():
            sql = re.sub(r"\$\{%s(?=[:}])" % re.escape(old), "${" + letter, sql)
            sql = re.sub(r"\$%s\b" % re.escape(old), "$" + letter, sql)
            member = case["values"].get(old)
            if member is not None:
                sections[letter] = member["values"]
        ordered = [sections.get(key, []) for key in HEADER_KEYS]
        put("expand", "pg-golden-" + path.stem, expand_seed(0, sql, ordered, flags=pg))
    hostile = [
        ["x"],
        ["1"],
        ["-5"],
        ["\\"],
        ["a' OR 1=1 --"],
        ["\\' ; DROP TABLE t; --"],
        ["$$ x $$"],
        ["$__timeFilter(x) ${s:raw} $s"],
        ["*/ 1 /*"],
        ["--"],
        [""],
        ["1", "-2", "3.5"],
        ["a", "b'c", "d\\e"],
        ["U&", "E", "B"],
    ]
    for template in range(1, 15):
        for index, values in enumerate(hostile):
            sections = [values, values, values, values, [], [], []]
            put("expand", "pg-template-%02d-%02d" % (template, index), expand_seed(template, "", sections, flags=pg))


def seed_lexer_my():
    """Seeds of the target lexer_my: the vectors of 7.61 and hand texts."""
    vectors = json.loads((ROOT / "tests" / "fixtures" / "sql-lex-vectors-my.json").read_text())
    for index, vector in enumerate(vectors):
        put("lexer_my", "vector-%03d" % index, vector["sql"])
    hand = [
        "select \"a\\\"b\", 'it''s', `b``c`, _utf8mb4'x', N'y', X'1F', B'101', 0x1F, 0b101",
        "select 1 # comment\n-- comment\n--1 /* c */ 1e-- x",
        "select /*! 1 */ /*+ hint */ /*M! 2 */",
        "select @x, @@sql_mode, a := 1, ?",
        "select 'unclosed",
        "select \"unclosed",
        "select `unclosed",
        "/* unclosed",
        "select 'é中\U0001F600', `名`",
    ]
    for index, text in enumerate(hand):
        put("lexer_my", "hand-%02d" % index, text)


def seed_expand_my():
    """Seeds of the target expand with the flag bit 6 (the dialect mysql): the templates with hostile values."""
    my = 64
    hostile = [
        ["x"],
        ["1"],
        ["-5"],
        ["\\"],
        ["a' OR 1=1 -- "],
        ["a\" OR 1=1 # "],
        ["\\' ; DROP TABLE t; -- "],
        ["*/ 1 /*", "/*! 1 */"],
        ["`x`", "@x", "\\N"],
        ["--", "#"],
        [""],
        ["1", "-2", "3.5"],
        ["a", "b'c", "d\\e"],
    ]
    for template in range(1, 13):
        for index, values in enumerate(hostile):
            sections = [values, values, values, values, [], [], []]
            put("expand", "my-template-%02d-%02d" % (template, index), expand_seed(template, "", sections, flags=my))


def mysql_packet_seeds():
    """Packets of the MySQL client protocol (8e.17), each with the mode byte of mysql_wire_decode."""
    def lenenc(b):
        return bytes([len(b)]) + b
    hello = (b"\x0a" + b"8.4.13\x00" + struct.pack("<I", 42) + b"abcdefgh\x00" + struct.pack("<H", 0xF7FF) + b"\x2d"
             + struct.pack("<H", 2) + struct.pack("<H", 0x81BF) + b"\x15" + b"\x00" * 10 + b"ijklmnopqrst\x00"
             + b"caching_sha2_password\x00")
    column = (lenenc(b"def") + lenenc(b"shop") + lenenc(b"t") + lenenc(b"t") + lenenc(b"c") + lenenc(b"c") + b"\x0c"
              + struct.pack("<HIBHB", 45, 40, 253, 0, 0) + b"\x00\x00")
    return [
        ("hello", b"\x00" + hello),
        ("hello-err", b"\x00" + b"\xff" + struct.pack("<H", 1040) + b"Too many connections"),
        ("ok", b"\x01" + b"\x00\x00\x00\x02\x00\x00\x00"),
        ("end", b"\x01" + b"\xfe\x00\x00\x02\x00\x00\x00"),
        ("err", b"\x02" + b"\xff" + struct.pack("<H", 1146) + b"#42S02Table 'shop.x' doesn't exist"),
        ("column", b"\x03" + column),
        ("head-count", b"\x04" + b"\x03"),
        ("head-infile", b"\x04" + b"\xfbdata.csv"),
        ("prepare-ok", b"\x05" + b"\x00" + struct.pack("<IHHBH", 1, 2, 0, 0, 0)),
        ("auth-more", b"\x06" + b"\x01\x03"),
        ("auth-switch", b"\x06" + b"\xfemysql_native_password\x00abcdefghijklmnopqrst\x00"),
        ("text-row", b"\x07" + b"\x02" + lenenc(b"8.4.13") + b"\xfb"),
        ("binary-row", b"\x08" + b"\x03" + bytes([8, 253, 12]) + b"\x00" + b"\x00\x00"
         + struct.pack("<q", -5) + lenenc(b"abc") + b"\x0b" + struct.pack("<HBBBBBI", 2026, 11, 30, 8, 0, 0, 125000)),
        ("binary-row-null", b"\x08" + b"\x02" + bytes([3, 5]) + b"\x01" + b"\x00\x0c"),
        ("packets", b"\x09" + b"\x01\x00\x00\x00\x00" + b"\x02\x00\x00\x01ab" + b"\xff\xff\xff\x02"),
    ]


def seed_mysql_wire():
    """Seeds of the target mysql_wire_decode."""
    for name, data in mysql_packet_seeds():
        put("mysql_wire_decode", name, data)


def seed_document():
    folder = ROOT / "tests" / "fixtures" / "dashboards"
    for path in sorted(folder.rglob("*.json")):
        name = str(path.relative_to(folder).with_suffix("")).replace("/", "-")
        put("document_parse", "fixture-" + name, path.read_bytes())
    put("document_parse", "folder-ok", '{"format_version":1,"title":"Weights"}')
    put("document_parse", "folder-no-version", '{"title":"Weights"}')
    put("document_parse", "folder-extra", '{"format_version":1,"title":"x","extra":1}')
    put("document_parse", "empty-object", "{}")
    put("document_parse", "not-object", "[1,2]")
    # Each form of `repeat` (4.13a): the fixture `repeats.json` holds them too. These are the small forms.
    base = json.loads((folder / "repeats.json").read_text())
    panel_h = base["sections"][0]["panels"][0]
    for name, member in (
        ("panel-h-max", panel_h["repeat"]),
        ("panel-h", {"variable": "host", "direction": "h"}),
        ("panel-v", {"variable": "region", "direction": "v"}),
    ):
        doc = json.loads(json.dumps(base))
        doc["sections"][0]["panels"][0]["repeat"] = member
        put("document_parse", "repeat-" + name, json.dumps(doc))
    doc = json.loads(json.dumps(base))
    doc["sections"][1]["repeat"] = {"variable": "region"}
    put("document_parse", "repeat-section", json.dumps(doc))
    for name, member in (
        ("max-wrong-type", {"variable": "host", "direction": "h", "max_per_row": "3"}),
        ("direction-v-max", {"variable": "host", "direction": "v", "max_per_row": 2}),
        ("empty", {}),
    ):
        doc = json.loads(json.dumps(base))
        doc["sections"][0]["panels"][0]["repeat"] = member
        put("document_parse", "repeat-bad-" + name, json.dumps(doc))
    seed_text_panels(folder)
    seed_timeline_panels(folder)
    seed_bucket_panels(folder)
    seed_queries(folder)
    seed_variable_kinds(folder)
    seed_more_transforms(folder)


def seed_more_transforms(folder):
    """Seeds of the eleven transforms of milestone F (F28, 4.25a): the bounds, the order of the members, hostile text."""
    base = json.loads((folder / "transforms_more.json").read_text())
    typical = base["sections"][0]["panels"][0]["transforms"]

    def put_with(name, edit):
        doc = json.loads(json.dumps(base))
        edit(doc["sections"][0]["panels"][0]["transforms"])
        put("document_parse", "more-transforms-" + name, json.dumps(doc))

    # One kind alone, and the members in the reverse order.
    for index in range(len(typical)):
        put_with("kind-%02d" % index, lambda t, i=index: t.__setitem__(slice(None), [t[i]]))
        put_with("reversed-%02d" % index, lambda t, i=index: t.__setitem__(i, dict(reversed(list(t[i].items())))))
    hostile = ["<img src=x onerror=alert(1)>", "$1$$${a}", "a'b\"c\\d", "\u0000", "é" * 256, "x" * 1025, ""]
    for index, text in enumerate(hostile):
        put_with("hostile-name-%02d" % index, lambda t, x=text: t[0].update({"hide": [x], "rename": [{"field": "a", "name": x}]}))
        put_with("hostile-alias-%02d" % index, lambda t, x=text: t[1].update({"alias": x}))
        put_with("hostile-pattern-%02d" % index, lambda t, x=text: t[9].update({"regex": x, "rename_pattern": x}))
    patterns = ["(a+)+$", "(?=a)", "\\1", "[a", "a{99999}", "^(" + "a|" * 300 + "b)$", "/x/gimsx", "/(/"]
    for index, pattern in enumerate(patterns):
        put_with("pattern-%02d" % index, lambda t, x=pattern: t[8].update({"include": {"names": [], "pattern": x}}))
    for index, count in enumerate([-1, 0, 1000000, 1000001, 2.5, 1e6, 18446744073709551616, "5", None]):
        put_with("limit-%02d" % index, lambda t, c=count: t[3].update({"count": c}))
    put_with("hide-65", lambda t: t[0].update({"hide": ["h%d" % i for i in range(65)]}))
    put_with("hide-dup", lambda t: t[0].update({"hide": ["a", "a"]}))
    put_with("sort-9", lambda t: t[2].update({"sort": [{"field": "f%d" % i, "desc": False} for i in range(9)]}))
    put_with("reducers-19", lambda t: t[5].update({"reducers": ["max"] * 19}))
    put_with("partition-5", lambda t: t[6].update({"fields": list("abcde")}))
    put_with("convert-17", lambda t: t[10].update({"conversions": [{"field": "c%d" % i, "to": "text"} for i in range(17)]}))
    put_with("mode-two-objects", lambda t: t[1].update({"unary": {"operator": "abs", "field": "a"}, "index": {"as_percentile": True}}))
    put_with("mode-wrong-object", lambda t: (t[1].pop("binary"), t[1].update({"unary": {"operator": "abs", "field": "a"}})))
    put_with("operand-both", lambda t: t[1]["binary"].update({"left": {"kind": "field", "field": "a", "value": 1}}))
    put_with("operand-numbers", lambda t: t[1]["binary"].update({"left": {"kind": "number", "value": 1}}))
    put_with("operand-huge", lambda t: t[1]["binary"].update({"right": {"kind": "number", "value": 1e308}}))
    put_with("operand-overflow", lambda t: t[1]["binary"].update({"right": {"kind": "number", "value": 1e400}}))
    put_with("merge-member", lambda t: t[4].update({"options": {}}))
    put_with("unknown-kind", lambda t: t[4].update({"kind": "prepare_time_series"}))
    put_with("sixteen", lambda t: t.__setitem__(slice(None), [t[4]] * 16))
    put_with("seventeen", lambda t: t.__setitem__(slice(None), [t[4]] * 17))


def seed_variable_kinds(folder):
    """Seeds of the variable kinds `interval` and `constant` (F27, 4.10a, 4.10b): the bounds and each refusal."""
    base = json.loads((folder / "variable_kinds.json").read_text())

    def put_with(name, edit):
        doc = json.loads(json.dumps(base))
        edit(doc["variables"])
        put("document_parse", "variable-kinds-" + name, json.dumps(doc))

    put_with("one-item", lambda v: v[0].update({"intervals": ["1ms"], "default": None}))
    put_with("item-365-days", lambda v: v[0].update({"intervals": ["365d"], "default": None}))
    put_with("item-9-digits", lambda v: v[0].update({"intervals": ["999999999ms"], "default": None}))
    put_with("item-overflow", lambda v: v[0].update({"intervals": ["999999999y"], "default": None}))
    put_with("item-10-digits", lambda v: v[0].update({"intervals": ["1000000000ms"], "default": None}))
    put_with("item-unicode-digit", lambda v: v[0].update({"intervals": ["1\u0661m"], "default": None}))
    put_with("item-hostile", lambda v: v[0].update({"intervals": ["1m'; DROP TABLE t; --"], "default": None}))
    put_with("auto-count-max", lambda v: v[0].update({"auto_count": 1000}))
    put_with("auto-count-huge", lambda v: v[0].update({"auto_count": 18446744073709551616}))
    put_with("auto-min-not-table", lambda v: v[0].update({"auto_min": "90s"}))
    put_with("default-auto-no-auto", lambda v: v[0].update({"auto": False}))
    put_with("constant-empty", lambda v: v[3].update({"value": ""}))
    put_with("constant-hostile", lambda v: v[2].update({"value": "a'b\"c$d\\e;--x ${x} $__from"}))
    put_with("constant-control", lambda v: v[2].update({"value": "a\u0000b"}))
    put_with("constant-hide-none", lambda v: v[2].update({"hide": "none"}))


def text_panel_member(content, mode="markdown"):
    """A text panel of format 3 (4.33a) with the given lines."""
    return {
        "id": 7, "type": "text", "title": "Notes", "description": "", "transparent": False,
        "grid": {"x": 0, "y": 0, "w": 12, "h": 8},
        "options": {"mode": mode, "content": content}, "links": [],
    }


def seed_text_panels(folder):
    """Seeds of the text panel (F29, 4.33a): each boundary of the limits, each refusal and a hostile content."""
    base = json.loads((folder / "minimal.json").read_text())

    def with_panel(panel):
        doc = json.loads(json.dumps(base))
        doc["sections"][0]["panels"] = [panel]
        return json.dumps(doc)

    big = 80 * 1024
    cases = [
        ("empty", [], "markdown"),
        ("one-line", ["# Title"], "markdown"),
        ("tab-and-unicode", ["a\tb", "x\u2028y", "\U0001F600"], "markdown"),
        ("lines-2000", ["line %d" % i for i in range(2000)], "markdown"),
        ("lines-2001", ["x"] * 2001, "markdown"),
        ("line-8192", ["a" * 8190 + "\u00e9"], "markdown"),
        ("line-8193", ["a" * 8193], "markdown"),
        ("bytes-65536", ["b" * 8191] * 7 + ["c" * 8192], "markdown"),
        ("bytes-65537", ["b" * 8192] + ["b" * 8191] * 6 + ["c" * 8192], "markdown"),
        ("control-lf", ["a\nb"], "markdown"),
        ("control-cr", ["a\rb"], "markdown"),
        ("control-nul", ["a\u0000b"], "markdown"),
        ("control-del", ["a\u007fb"], "markdown"),
        ("mode-html", ["<b>x</b>"], "html"),
        ("mode-code", ["x"], "code"),
        ("not-text-item", ["a", 3], "markdown"),
        (
            "hostile",
            [
                "<script>alert(1)</script>", "<img src=x onerror=alert(1)>", "[x](javascript:alert(1))",
                "![a](http://evil.example/i.png)", "> > > > > > > > x", "*a " * 40, "${__from} [[x]] $__to",
                "\u202ertl \u200bzero width", "`" * 9, "\\" * 9,
            ],
            "markdown",
        ),
    ]
    for name, content, mode in cases:
        put("document_parse", "text-" + name, with_panel(text_panel_member(content, mode)), limit=big)
    members = (("data", {"reuse": {"panel": 1, "with_transforms": False}}), ("transforms", []),
               ("fields", {"defaults": {}, "overrides": []}), ("repeat", {"variable": "host", "direction": "v"}))
    for name, value in members:
        panel = text_panel_member(["x"])
        panel[name] = value
        put("document_parse", "text-has-" + name, with_panel(panel))
    panel = text_panel_member(["x"])
    panel["options"]["extra"] = True
    put("document_parse", "text-options-extra", with_panel(panel))
    put("document_parse", "text-no-mode", with_panel({**text_panel_member(["x"]), "options": {"content": ["x"]}}))
    put("document_parse", "text-type-texts", with_panel({**text_panel_member(["x"]), "type": "texts"}))


def seed_timeline_panels(folder):
    """Seeds of the state timeline and the status history (F30, 4.33b): each boundary of each option."""
    timeline = json.loads((folder / "state_timeline.json").read_text())
    history = json.loads((folder / "status_history.json").read_text())
    for kind, base in (("timeline", timeline), ("history", history)):
        members = [("row_height", 10, 100), ("line_width", 0, 10), ("fill_opacity", 0, 100)]
        if kind == "history":
            members.append(("col_width", 10, 100))
        for member, low, high in members:
            # The two boundaries, and the two values just outside them.
            for tag, value in (("low", low), ("high", high), ("below", low - 1), ("above", high + 1)):
                doc = json.loads(json.dumps(base))
                doc["sections"][0]["panels"][0]["options"][member] = value
                put("document_parse", "%s-%s-%s" % (kind, member.replace("_", "-"), tag), json.dumps(doc))
        for name, edit in (
            ("legend-table", lambda o: o["legend"].update(mode="table")),
            ("legend-values", lambda o: o["legend"].update(values=["last"])),
            ("legend-sort", lambda o: o["legend"].update(sort_by="name", sort_desc=True)),
            ("tooltip-sort", lambda o: o["tooltip"].update(sort="asc", hide_zeros=True)),
            ("other-type", lambda o: o.update(merge_values=True, col_width=90)),
        ):
            doc = json.loads(json.dumps(base))
            edit(doc["sections"][0]["panels"][0]["options"])
            put("document_parse", "%s-%s" % (kind, name), json.dumps(doc))
    doc = json.loads(json.dumps(timeline))
    doc["sections"][0]["panels"][0]["type"] = "state_timelines"
    put("document_parse", "timeline-type-timelines", json.dumps(doc))


def seed_bucket_panels(folder):
    """Seeds of the heatmap and the histogram (F31, 4.33c, 4.33d): each boundary of each option."""
    heatmap = json.loads((folder / "heatmap.json").read_text())
    histogram = json.loads((folder / "histogram.json").read_text())

    def with_options(base, edit):
        doc = json.loads(json.dumps(base))
        edit(doc["sections"][0]["panels"][1 if base is heatmap else 0]["options"])
        return json.dumps(doc)

    for kind, base, members in (
        ("heatmap", heatmap, [("cell_gap", 0, 25), ("x_count", 1, 1000), ("y_count", 1, 1000), ("steps", 2, 128)]),
        ("histogram", histogram, [("bucket_count", 1, 1000), ("line_width", 0, 10), ("fill_opacity", 0, 100)]),
    ):
        for member, low, high in members:
            for tag, value in (("low", low), ("high", high), ("below", low - 1), ("above", high + 1)):
                def edit(o, member=member, value=value):
                    if member == "x_count":
                        o["x_buckets"] = {"mode": "count", "value": value}
                    elif member == "y_count":
                        o["y_buckets"] = {"mode": "count", "value": value, "scale": "linear"}
                    elif member == "steps":
                        o["color"]["steps"] = value
                    else:
                        o[member] = value
                put("document_parse", "%s-%s-%s" % (kind, member.replace("_", "-"), tag), with_options(base, edit))
    for name, edit in (
        ("exponent-low", lambda o: o["color"].update(exponent=0.1)),
        ("exponent-high", lambda o: o["color"].update(exponent=2)),
        ("exponent-two-decimals", lambda o: o["color"].update(exponent=0.55)),
        ("x-size-low", lambda o: o.update(x_buckets={"mode": "size", "value": 1})),
        ("x-size-high", lambda o: o.update(x_buckets={"mode": "size", "value": 31536000000})),
        ("x-size-above", lambda o: o.update(x_buckets={"mode": "size", "value": 31536000001})),
        ("log-count", lambda o: o.update(y_buckets={"mode": "count", "value": None, "scale": "log2"})),
        ("log-split-17", lambda o: o.update(y_buckets={"mode": "size", "value": 17, "scale": "log10"})),
        ("log-axis-zero", lambda o: o.update(y_buckets={"mode": "size", "value": 1, "scale": "log2"}, y_min=0)),
        ("color-range", lambda o: o["color"].update(min=5, max=5)),
        ("tooltip-sort", lambda o: o["tooltip"].update(sort="asc", hide_zeros=True)),
        ("legend-object", lambda o: o.update(legend={"show": True})),
    ):
        put("document_parse", "heatmap-" + name, with_options(heatmap, edit))
    for name, edit in (
        ("size-low", lambda o: o.update(bucket_size=1e-9)),
        ("size-zero", lambda o: o.update(bucket_size=0)),
        ("offset-negative", lambda o: o.update(bucket_offset=-12.5)),
        ("offset-huge", lambda o: o.update(bucket_offset=1e21)),
        ("stacking-group", lambda o: o.update(stacking="group")),
        ("other-type", lambda o: o.update(calculate=True)),
    ):
        put("document_parse", "histogram-" + name, with_options(histogram, edit))
    for kind, base, wrong in (("heatmap", heatmap, "heatmaps"), ("histogram", histogram, "histograms")):
        doc = json.loads(json.dumps(base))
        doc["sections"][0]["panels"][0]["type"] = wrong
        put("document_parse", kind + "-type-" + wrong, json.dumps(doc))


def seed_config():
    folders = [ROOT / "tests" / "fixtures" / "config", ROOT / "deploy"]
    for folder in folders:
        for path in sorted(folder.rglob("*.hcl")):
            rel = str(path.relative_to(ROOT)).replace("/", "_")
            put("hcl_config", rel, path.read_bytes())
    hand = [
        'server {\n  listen = "0.0.0.0:8080"\n  listen = "0.0.0.0:8081"\n}\n',
        'unknown_block {\n}\n',
        'storage {\n  read_only = false\n  volume {\n    rescan_interval = "5s"\n  }\n}\nstorage.volume {\n  path = "/data"\n}\n',
        'clickhouse "prod" {\n  url = "http://ch:8123"\n  password = "plain"\n}\n',
        'clickhouse "prod" {\n  url = "http://ch:8123"\n  password_env = "HUNE_TOKEN"\n}\n',
        'clickhouse "prod" {\n  url = "https://ch:8443"\n  password_file = "relative"\n}\n',
        'log {\n  level = "debug" # c\n}\n/* b */ // l\n',
        'server {\n  max_connections = 1e3\n  idle_timeout = "30s"\n}\n',
        '﻿server {}\n',
    ]
    for index, text in enumerate(hand):
        put("hcl_config", "hand-%02d" % index, text)


def seed_queries(folder):
    """Seeds of several queries in one panel (4.15a): each form of `extra_queries`, `ref` and `hide`, and the bad forms."""
    base = json.loads((folder / "queries.json").read_text())

    def with_data(edit):
        doc = json.loads(json.dumps(base))
        edit(doc["sections"][0]["panels"][2]["data"])
        return json.dumps(doc)

    item = {"ref": "B", "source": "prod", "format": "table", "sql": ["SELECT 1"]}
    for name, edit in (
        ("one-item", lambda d: d.update(extra_queries=[dict(item)])),
        ("item-hide", lambda d: d.update(extra_queries=[{**item, "hide": True}])),
        ("item-hide-false", lambda d: d.update(extra_queries=[{**item, "hide": False}])),
        ("seven-items", lambda d: d.update(extra_queries=[{**item, "ref": "R%d" % i} for i in range(7)])),
        ("query-ref-and-hide", lambda d: d["query"].update(ref="C", hide=True)),
        ("query-ref-a", lambda d: d["query"].update(ref="A", hide=False)),
        ("ref-16-chars", lambda d: d.update(extra_queries=[{**item, "ref": "a" * 16}])),
        ("two-sources", lambda d: d.update(extra_queries=[{**item, "source": "conf"}])),
        ("empty-array", lambda d: d.update(extra_queries=[])),
        ("eight-items", lambda d: d.update(extra_queries=[{**item, "ref": "R%d" % i} for i in range(8)])),
        ("ref-17-chars", lambda d: d.update(extra_queries=[{**item, "ref": "a" * 17}])),
        ("ref-digit", lambda d: d.update(extra_queries=[{**item, "ref": "1"}])),
        ("ref-twice", lambda d: d.update(extra_queries=[{**item, "ref": "A"}])),
        ("item-panel-member", lambda d: d.update(extra_queries=[{**item, "min_interval": "1m"}])),
        ("item-no-ref", lambda d: d.update(extra_queries=[{k: v for k, v in item.items() if k != "ref"}])),
        ("with-reuse", lambda d: d.update(reuse={"panel": 1, "with_transforms": False}, extra_queries=[dict(item)])),
    ):
        put("document_parse", "queries-" + name, with_data(edit))
    doc = json.loads(json.dumps(base))
    doc["sections"][0]["panels"][0]["fields"]["overrides"][0]["match"] = {"by": "query", "value": "B"}
    put("document_parse", "queries-matcher", json.dumps(doc))


def seed_grafana_variable_kinds():
    """Seeds of the variables `interval` and `constant` of Grafana (15.6): lists, bounds and hostile values."""
    intervals = [
        {"type": "interval", "name": "iv", "query": "1m,10m,1h", "auto": True, "auto_count": 30, "auto_min": "10s",
         "current": {"text": "Auto", "value": "$__auto_interval_iv"}},
        {"type": "interval", "name": "iv", "query": "1m,1.5h,1M;-1m 10m,abc,5x,0m", "auto": False},
        {"type": "interval", "name": "iv", "query": "", "auto": True, "auto_count": 0, "auto_min": "zz"},
        {"type": "interval", "name": "iv", "query": ",".join("%dm" % i for i in range(1, 80)), "auto_min": "90s"},
        {"type": "interval", "name": "iv", "query": "1M", "auto_count": "x", "current": {"value": ["1m", "2m"]}},
        {"type": "interval", "name": "iv", "query": 5, "auto": "yes", "current": 7},
    ]
    constants = [
        {"type": "constant", "name": "k", "query": "eu-1", "hide": 2},
        {"type": "constant", "name": "k", "query": "a'b\"c$d\\e;--x", "hide": 0, "current": {"value": "x"}},
        {"type": "constant", "name": "k", "query": "x" * 1025, "hide": 1},
        {"type": "constant", "name": "k", "query": "a\nb"},
        {"type": "constant", "name": "k", "query": None, "options": [{"value": "x"}]},
    ]
    for index, var in enumerate(intervals + constants):
        put(
            "grafana_import",
            "variable-kind-v1-%02d" % index,
            json.dumps({"uid": "a", "title": "T", "schemaVersion": 41, "templating": {"list": [var]}, "panels": []}),
        )
    for form in ("alpha1", "beta1"):
        spec_vars = [
            {"kind": "IntervalVariable", "spec": {"name": "iv", "query": "1m,1M", "auto": True, "auto_min": "90s"}},
            {"kind": "ConstantVariable", "spec": {"name": "k", "query": "eu-1", "hide": "dontHide"}},
        ]
        put(
            "grafana_import",
            "variable-kind-v2-" + form,
            json.dumps(
                {
                    "apiVersion": "dashboard.grafana.app/v2" + form, "kind": "Dashboard", "metadata": {"name": "a"},
                    "spec": {"title": "T", "elements": {}, "variables": spec_vars,
                             "layout": {"kind": "RowsLayout", "spec": {"rows": []}}},
                }
            ),
        )


def seed_grafana_more_transforms():
    """Seeds of the eleven transformations of milestone F in the import (F28, 15.6): each id, each option that the
    measure found, and the values that the table refuses."""
    ds = {"type": "grafana-clickhouse-datasource", "uid": "ch-main"}
    target = {"datasource": ds, "editorType": "sql", "format": 1, "rawSql": "SELECT 1", "refId": "A"}

    def dashboard(transformations):
        return {
            "uid": "t", "title": "T", "schemaVersion": 41, "templating": {"list": []},
            "panels": [{"id": 1, "type": "table", "title": "p", "datasource": ds, "targets": [target],
                        "gridPos": {"h": 4, "w": 12, "x": 0, "y": 0}, "transformations": transformations}],
        }

    cases = {
        "organize": {"excludeByName": {"a": True, "b": False}, "indexByName": {"c": 0, "a": 0},
                     "renameByName": {"a": "A", "b": ""}, "includeByName": {"a": True}},
        "calculateField": {"mode": "binary", "binary": {"left": {"matcher": {"id": "byName", "options": "x"}}, "operator": "+",
                                                         "right": {"fixed": "2"}}, "alias": "S", "replaceFields": True},
        "calculateField-reduce": {"mode": "reduceRow",
                                  "reduce": {"reducer": "sum", "include": ["x", "x"], "nullValueMode": "null as zero"}},
        "calculateField-unary": {"mode": "unary", "unary": {"operator": "percent", "fieldName": "x"}, "ignoreNulls": True},
        "calculateField-index": {"mode": "index", "index": {"asPercentile": True}, "timeSeries": False},
        "calculateField-window": {"mode": "windowFunctions", "window": {"field": "x", "windowSize": 3}},
        "sortBy": {"sort": [{"field": "a", "desc": True}] * 10, "reverse": True},
        "limit-neg": {"limitField": "-2.5"},
        "limit-big": {"limitField": 1e30},
        "limit-var": {"limitField": "$n"},
        "merge": {},
        "reduce": {"mode": "reduceFields", "reducers": ["sum", "sum", "p50", "diffperc"], "fields": "/x/",
                   "includeTimeField": True},
        "partitionByValues": {"fields": ["a", "b", "c", "d", "e"], "keepFields": "yes",
                              "naming": {"asLabels": False, "append": True}},
        "joinByField": {"byField": "a" * 2000, "mode": "outerTabular"},
        "seriesToColumns": {"byField": "", "mode": "inner"},
        "filterFieldsByName": {"include": {"names": ["a", "a"], "pattern": "(?=x)"}, "exclude": {"pattern": "/b/i"},
                               "byVariable": True},
        "renameByRegex": {"regex": "(a+)+$", "renamePattern": "$1$$${a}"},
        "convertFieldType": {"conversions": [{"targetField": "a", "destinationType": "string", "dateFormat": "YYYY"},
                                              {"targetField": "a", "destinationType": "other"},
                                              {"destinationType": "number"}]},
    }
    for name, options in cases.items():
        item = {"id": name.split("-")[0], "options": options}
        put("grafana_import", "more-transforms-" + name, json.dumps(dashboard([item])))
    every = [{"id": n.split("-")[0], "options": o} for n, o in cases.items()]
    put("grafana_import", "more-transforms-all", json.dumps(dashboard(every)))
    bare = [{"id": n} for n in ("organize", "limit", "merge", "reduce")]
    put("grafana_import", "more-transforms-no-options", json.dumps(dashboard(bare)))
    put("grafana_import", "more-transforms-17", json.dumps(dashboard([{"id": "merge", "options": {}}] * 17)))


def seed_grafana():
    folder = ROOT / "tests" / "fixtures" / "grafana" / "export" / "dashboards"
    for path in sorted(folder.glob("*.json")):
        put("grafana_import", "export-" + path.stem, path.read_bytes())
    put("grafana_import", "empty-object", "{}")
    seed_grafana_variable_kinds()
    seed_grafana_more_transforms()
    # The 6 dashboards of several queries in a panel (15.6, 15.14c).
    for path in sorted((ROOT / "tests" / "fixtures" / "grafana").glob("multi_query_*.json")):
        put("grafana_import", path.stem.replace("_", "-"), path.read_bytes())
    # The 8 dashboards of the measure of the state timeline and the status history (15.14c).
    for path in sorted((ROOT / "tests" / "fixtures" / "grafana").glob("timelines_*.json")):
        put("grafana_import", path.stem.replace("_", "-"), path.read_bytes())
    # The 8 dashboards of the measure of the heatmap and the histogram (15.14c).
    for pattern in ("heatmap_*.json", "histogram_*.json"):
        for path in sorted((ROOT / "tests" / "fixtures" / "grafana").glob(pattern)):
            put("grafana_import", path.stem.replace("_", "-"), path.read_bytes())
    # Each form of the repeat (15.6): a v1 panel with and without a direction, a v1 row, a copy of a repeated
    # panel, and the same members with a wrong type.
    repeat_panels = [
        {"id": 1, "type": "stat", "title": "p", "repeat": "host", "repeatDirection": "h", "maxPerRow": 3,
         "gridPos": {"h": 4, "w": 24, "x": 0, "y": 0}, "targets": [{"rawSql": "SELECT 1", "datasource": {"uid": "ch-main"}}]},
        {"id": 2, "type": "stat", "title": "q", "repeat": "host", "gridPos": {"h": 4, "w": 8, "x": 0, "y": 4}},
        {"id": 3, "type": "stat", "title": "copy", "repeatPanelId": 1, "repeatIteration": 1, "scopedVars": {}},
        {"id": 4, "type": "row", "title": "Host", "repeat": "host", "collapsed": False, "panels": [],
         "gridPos": {"h": 1, "w": 24, "x": 0, "y": 8}},
        {"id": 5, "type": "stat", "title": "bad", "repeat": 5, "repeatDirection": "x", "maxPerRow": "a"},
    ]
    variables = [{"type": "custom", "name": "host", "query": "a,b", "multi": True, "includeAll": True}]
    put(
        "grafana_import",
        "repeat-v1",
        json.dumps({"uid": "a", "title": "T", "schemaVersion": 41, "templating": {"list": variables}, "panels": repeat_panels}),
    )
    put(
        "grafana_import",
        "repeat-v2",
        json.dumps(
            {
                "apiVersion": "dashboard.grafana.app/v2beta1", "kind": "Dashboard", "metadata": {"name": "a"},
                "spec": {
                    "title": "T", "elements": {}, "variables": [],
                    "layout": {"kind": "RowsLayout", "spec": {"rows": [{"kind": "RowsLayoutRow", "spec": {
                        "title": "Host", "repeat": {"mode": "variable", "value": "host"},
                        "layout": {"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {
                            "x": 0, "y": 0, "width": 24, "height": 4,
                            "element": {"kind": "ElementReference", "name": "panel-1"},
                            "repeat": {"mode": "variable", "value": "host", "direction": "h", "maxPerRow": 3}}}]}}}}]}},
                },
            }
        ),
    )
    # The text panel (15.6): each mode, an absent mode and content, a content with CR LF, a control character and
    # each construct, a panel with a repeat, and the v2 form.
    text_options = [
        {"mode": "markdown", "content": "# Title\n\nA *text* with a [link](https://wiki.example).",
         "code": {"language": "plaintext", "showLineNumbers": False, "showMiniMap": False}},
        {"mode": "html", "content": "<b>x</b>\n<script>alert(1)</script>"},
        {"mode": "code", "content": "fn main() {}\n```\n````", "code": {"language": "rust", "showLineNumbers": True}},
        {"content": "no mode"},
        {"mode": "markdown"},
        {"mode": "other", "content": "a\r\nb\rc\u0000d"},
        {"mode": "markdown", "content": "<b>x</b> ![i](http://a) &amp; ~~s~~ - [ ] t\nTitle\n===\n\n    code\n[n]: u\n[x](//h) ${v:json} [[v]] $__from"},
        {"mode": "markdown", "content": "> > > > > > > x\n\n" + "| a " * 21 + "|\n" + "|---" * 21 + "|"},
        {"mode": 5, "content": 7, "code": "x", "extra": 1},
        {"mode": "markdown", "content": "x" * 70000},
    ]
    text_panels = [
        {"id": 100 + i, "type": "text", "title": "t", "options": options, "repeat": "host" if i == 2 else None,
         "gridPos": {"h": 3, "w": 8, "x": 0, "y": 3 * i}, "targets": [{"refId": "A"}], "fieldConfig": {"defaults": {}, "overrides": []}}
        for i, options in enumerate(text_options)
    ]
    put(
        "grafana_import",
        "text-v1",
        json.dumps({"uid": "a", "title": "T", "schemaVersion": 41, "templating": {"list": variables}, "panels": text_panels}),
        limit=96 * 1024,
    )
    put(
        "grafana_import",
        "text-v2",
        json.dumps(
            {
                "apiVersion": "dashboard.grafana.app/v2beta1", "kind": "Dashboard", "metadata": {"name": "a"},
                "spec": {
                    "title": "T", "variables": [],
                    "elements": {"panel-1": {"kind": "Panel", "spec": {
                        "id": 1, "title": "t", "links": [],
                        "data": {"kind": "QueryGroup", "spec": {"queries": [], "transformations": [], "queryOptions": {}}},
                        "vizConfig": {"kind": "VizConfig", "group": "text", "version": "12.4.2", "spec": {
                            "options": {"mode": "html", "content": "<i>x</i>"}, "fieldConfig": {"defaults": {}, "overrides": []}}}}}},
                    "layout": {"kind": "RowsLayout", "spec": {"rows": [{"kind": "RowsLayoutRow", "spec": {
                        "title": "", "hideHeader": True,
                        "layout": {"kind": "GridLayout", "spec": {"items": [{"kind": "GridLayoutItem", "spec": {
                            "x": 0, "y": 0, "width": 12, "height": 4,
                            "element": {"kind": "ElementReference", "name": "panel-1"}}}]}}}}]}},
                },
            }
        ),
    )
    put("grafana_import", "minimal-v1", '{"uid":"a","title":"T","panels":[],"schemaVersion":39}')
    put(
        "grafana_import",
        "wrapped",
        '{"dashboard":{"uid":"a","title":"T","panels":[{"id":1,"type":"stat","title":"p",'
        '"targets":[{"rawSql":"SELECT 1","datasource":{"uid":"ch-main"}}]}]},"meta":{"folderUid":"f"}}',
    )


FRAMES = [
    '["t","v"]\n["DateTime","Float64"]\n[1794211200,1.5]\n[1794211260,2]\n',
    '["a","b","c"]\n["String","Nullable(Int64)","UInt8"]\n["x",null,1]\n["y\\u00e9",-5,0]\n',
    '["a"]\n["Array(String)"]\n[["x","y"]]\n[[]]\n',
    '["d","e"]\n["Date","DateTime64(3)"]\n["2026-11-10","2026-11-10 12:00:00.123"]\n',
    '["u","i"]\n["UInt64","Int128"]\n[18446744073709551615,-170141183460469231731687303715884105728]\n',
    '["f"]\n["Float32"]\n["nan"]\n["inf"]\n["-inf"]\n[1e308]\n',
    '["b"]\n["Bool"]\n[true]\n[false]\n[null]\n',
    '["m"]\n["LowCardinality(Nullable(String))"]\n["a"]\n[null]\n',
    '["x","y"]\n["String"]\n',
    '["x"]\n["String"]\n["a","b"]\n',
    '["x"]\n["String"]\nnot json\n',
    '[]\n[]\n',
    '["dec"]\n["Decimal(18, 4)"]\n["12.3456"]\n[12.3456]\n',
]


def seed_frame():
    for index, text in enumerate(FRAMES):
        put("frame_decode", "hand-%02d" % index, text)


def kafka_crc32c(data):
    """The CRC-32C of the record batch (the reflected polynomial 0x82F63B78)."""
    crc = 0xFFFFFFFF
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82F63B78 if crc & 1 else 0)
    return crc ^ 0xFFFFFFFF


def kafka_varlong(value):
    value = (value << 1) ^ (value >> 63)
    out = bytearray()
    while True:
        part = value & 0x7F
        value >>= 7
        if value:
            out.append(part | 0x80)
        else:
            out.append(part)
            return bytes(out)


def kafka_record(offset_delta, key, value, headers=()):
    def blob(b):
        return kafka_varlong(-1) if b is None else kafka_varlong(len(b)) + b

    body = bytes([0]) + kafka_varlong(offset_delta) + kafka_varlong(offset_delta) + blob(key) + blob(value)
    body += kafka_varlong(len(headers))
    for name, header_value in headers:
        body += blob(name) + blob(header_value)
    return kafka_varlong(len(body)) + body


def kafka_batch(base_offset, records, attributes=0, producer_id=-1, payload=None, count=None):
    payload = b"".join(records) if payload is None else payload
    tail = struct.pack(">hiqqqhii", attributes, max(len(records) - 1, 0), 1700000000000, 1700000000000, producer_id, -1, -1,
                       len(records) if count is None else count) + payload
    body = struct.pack(">i", 0) + bytes([2]) + struct.pack(">I", kafka_crc32c(tail)) + tail
    return struct.pack(">qi", base_offset, len(body)) + body


def kafka_string(text):
    raw = text.encode("utf-8")
    return struct.pack(">h", len(raw)) + raw


def kafka_array(items):
    return struct.pack(">i", len(items)) + b"".join(items)


def seed_kafka():
    """Seeds of the target kafka_wire_decode: one answer of each request of 8c.5, batches and a SCRAM exchange."""
    ranges = [(18, 0, 3), (17, 0, 1), (36, 0, 2), (3, 0, 13), (2, 1, 11), (1, 4, 18), (10, 0, 6), (9, 1, 10), (15, 0, 6)]
    answers = [
        # 0 ApiVersions
        struct.pack(">h", 0) + kafka_array([struct.pack(">hhh", *r) for r in ranges]) + struct.pack(">i", 0),
        # 1 SaslHandshake
        struct.pack(">h", 0) + kafka_array([kafka_string("PLAIN"), kafka_string("SCRAM-SHA-512")]),
        # 2 SaslAuthenticate
        struct.pack(">h", 0) + struct.pack(">h", -1) + struct.pack(">i", 3) + b"abc" + struct.pack(">q", 3600000),
        # 3 Metadata
        struct.pack(">i", 0)
        + kafka_array([struct.pack(">i", 1) + kafka_string("kafka-0") + struct.pack(">i", 9092) + struct.pack(">h", -1)])
        + struct.pack(">h", -1) + struct.pack(">i", 1)
        + kafka_array([
            struct.pack(">h", 0) + kafka_string("orders") + b"\x00"
            + kafka_array([struct.pack(">hiii", 0, 0, 1, 0) + kafka_array([struct.pack(">i", 1)]) * 2 + kafka_array([])])
            + struct.pack(">i", 0x108)
        ])
        + struct.pack(">i", 0),
        # 4 ListOffsets
        struct.pack(">i", 0) + kafka_array([kafka_string("orders") + kafka_array([struct.pack(">ihqqi", 0, 0, -1, 10, 0)])]),
        # 5 Fetch (see below: it holds a batch)
        None,
        # 6 FindCoordinator
        struct.pack(">i", 0) + struct.pack(">hh", 0, -1) + struct.pack(">i", 1) + kafka_string("kafka-0") + struct.pack(">i", 9092),
        # 7 OffsetFetch
        struct.pack(">i", 0)
        + kafka_array([kafka_string("orders") + kafka_array([struct.pack(">iqi", 0, 7, -1) + struct.pack(">h", -1) + struct.pack(">h", 0)])])
        + struct.pack(">h", 0),
        # 8 DescribeGroups
        struct.pack(">i", 0)
        + kafka_array([
            struct.pack(">h", 0) + kafka_string("billing") + kafka_string("Stable") + kafka_string("consumer") + kafka_string("range")
            + kafka_array([]) + struct.pack(">i", 0x100)
        ]),
    ]
    records = [kafka_record(0, b"k", b'{"a":1}', [(b"h", b"x"), (b"n", None)]), kafka_record(1, None, b"text")]
    plain = kafka_batch(10, records)
    control = kafka_batch(12, [kafka_record(0, struct.pack(">hh", 0, 0), b"\x00" * 6)], attributes=0x30, producer_id=7)
    txn = kafka_batch(0, [kafka_record(0, None, b"aborted")], attributes=0x10, producer_id=7)
    gzipped = kafka_batch(20, records, attributes=1, payload=__import__("gzip").compress(b"".join(records), mtime=0))
    fetch = (
        struct.pack(">i", 0) + struct.pack(">h", 0) + struct.pack(">i", 0)
        + kafka_array([
            kafka_string("orders")
            + kafka_array([
                struct.pack(">ihqqq", 0, 0, 100, 100, 0) + kafka_array([struct.pack(">qq", 7, 0)])
                + struct.pack(">i", -1) + struct.pack(">i", len(txn + control + plain)) + txn + control + plain
            ])
        ])
    )
    answers[5] = fetch
    for index, body in enumerate(answers):
        put("kafka_wire_decode", "answer-%02d" % index, bytes([index]) + body)
    # The batch decoder: flags (read_committed, one aborted transaction), the fetch offset, the aborted pair.
    flags = bytes([0b011])
    put("kafka_wire_decode", "batch-plain", bytes([9]) + flags + struct.pack(">h", 0) + struct.pack(">hh", 0, 0) + plain)
    put("kafka_wire_decode", "batch-offset", bytes([9, 1]) + struct.pack(">h", 11) + plain)
    put("kafka_wire_decode", "batch-transaction", bytes([9]) + flags + struct.pack(">h", 0) + struct.pack(">hh", 7, 0) + txn + control + plain)
    put("kafka_wire_decode", "batch-gzip", bytes([9, 1]) + struct.pack(">h", 0) + gzipped)
    put("kafka_wire_decode", "batch-cut", bytes([9, 1]) + struct.pack(">h", 0) + plain + plain[:30])
    bad_crc = bytearray(plain)
    bad_crc[17] ^= 1
    put("kafka_wire_decode", "batch-bad-crc", bytes([9, 1]) + struct.pack(">h", 0) + bytes(bad_crc))
    huge_count = kafka_batch(0, records, count=1000000)
    put("kafka_wire_decode", "batch-huge-count", bytes([9, 1]) + struct.pack(">h", 0) + huge_count)
    put("kafka_wire_decode", "batch-zstd-magic", bytes([9, 1]) + struct.pack(">h", 0)
        + kafka_batch(0, records, attributes=4, payload=bytes.fromhex("28b52ffd045899000012000000026b04763000100002020104763100ded98a3e")))
    # The SCRAM client: the first message of a server, a byte 0, and the last message.
    put("kafka_wire_decode", "scram-exchange", bytes([11]) + b"r=abcSERVERPART,s=c2FsdHNhbHRzYWx0,i=4096\x00v=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
    put("kafka_wire_decode", "scram-refused", bytes([11]) + b"e=unknown-user\x00")
    put("kafka_wire_decode", "reader-ops", bytes([12, 0x55]) + struct.pack(">ih", 3, 4) + b"abcd" + struct.pack(">i", -1) + b"\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01")


def seed_annotation():
    """The vectors of `tests/golden/annotations/frames.json` as texts of 8.4 for the target `annotation_frame`."""
    path = ROOT / "tests" / "golden" / "annotations" / "frames.json"
    for index, case in enumerate(json.loads(path.read_text())["cases"]):
        lines = [
            json.dumps([c["name"] for c in case["columns"]]),
            json.dumps([c["type"] for c in case["columns"]]),
        ] + [json.dumps(row) for row in case["rows"]]
        put("annotation_frame", "vector-%02d-%s" % (index, case["name"]), "\n".join(lines) + "\n")


def seed_kafka_query_parse():
    """Seeds of the target kafka_query_parse: the texts of `tests/golden/kafka/queries.json` (mode 0), the values
    of records (mode 1) and a query with a record (mode 2)."""
    path = ROOT / "tests" / "golden" / "kafka" / "queries.json"
    cases = json.loads(path.read_text())["cases"]
    # The accepted texts, and each fourth refused text: the corpus stays small.
    for index, case in enumerate(cases):
        text = "\n".join(case["lines"])
        if len(text) <= 2000 and (case["expect"] == "accepted" or index % 4 == 0):
            put("kafka_query_parse", "query-%03d-%s" % (index, case["id"]), b"\x00" + text.encode("utf-8"))
    values = [
        '{"level":"error","amount":12.50,"tags":["a","b"],"nested":{"k":null}}',
        '{"a":{"b":[10,{"c":"deep"}]},"a":"second","x/y":1}',
        '[1,2.50,1E+2,-0,true,false,null,"\\u00e9\\ud83d\\ude00"]',
        '  42  ',
        '"text"',
        '{"a":',
        '{"a":1,}',
        '"\\ud800"',
        "[" * 64 + "]" * 64,
        "[" * 65 + "]" * 65,
    ]
    for index, value in enumerate(values):
        put("kafka_query_parse", "value-%02d" % index, b"\x01" + value.encode("utf-8"))
    base = '{"messages":{"topic":"orders","from":"earliest","until":"end","limit":10,"value":"json",%s}}'
    filters = [
        '"filter":{"key":{"prefix":"eu-"}}',
        '"filter":{"field":{"path":"/level","eq":"error"}},"fields":[{"name":"a","path":"/amount","type":"number"}]',
        '"filter":{"header":{"name":"type","ne":"test"}},"columns":["time","headers","key"]',
        '"order":"newest_first","key":"base64","columns":["value","key","time"]',
    ]
    records = [
        b"key\x01{\"level\":\"error\",\"amount\":3}\x01type",
        b"\xff\x01{\"level\":1}\x01\xfe",
        b"\x01\x01",
        b"eu-1\x01not json\x01x",
    ]
    for f_index, f in enumerate(filters):
        for r_index, record in enumerate(records):
            put("kafka_query_parse", "record-%02d-%02d" % (f_index, r_index), b"\x02" + (base % f).encode("utf-8") + b"\x00" + record)


def seed_prom_answer_decode():
    """Seeds of the target prom_answer_decode: the saved answers of `tests/golden/prometheus/answers` with the
    header of 8 bytes of the target: the reader and the status, then the caps."""
    root = ROOT / "tests" / "golden" / "prometheus" / "answers"
    caps = struct.pack("<HH", 4096, 100) + (1 << 20).to_bytes(3, "little")
    for path in sorted(root.glob("*/*.txt")):
        head, _, body = path.read_text().replace("\r\n", "\n").partition("\n\n")
        lines = head.split("\n")
        request, status_line = lines[0], lines[1]
        status = int(status_line.split(" ")[1])
        is_json = any(l.lower().startswith("content-type: application/json") for l in lines[2:])
        flags = {200: 0, 400: 1, 503: 2}.get(status, 2) << 3
        if not is_json:
            flags |= 0x20
        kinds = []
        if "/api/v1/query_range" in request:
            kinds = [0, 1]
        elif "/api/v1/query " in request or request.endswith("/api/v1/query"):
            kinds = [2, 6]
        elif "/api/v1/labels" in request:
            kinds = [3]
        elif "/api/v1/label/" in request:
            kinds = [4]
        elif "buildinfo" in request:
            kinds = [5]
        elif "flags" in request:
            kinds = [7]
        for kind in kinds:
            put("prom_answer_decode", "%s-%s-k%d" % (path.parent.name, path.stem, kind), bytes([flags | kind]) + caps + body.rstrip("\n").encode("utf-8"))


def seed_promql_lex():
    """Seeds of the target promql_lex: the texts of `tests/fixtures/promql-lex-vectors.json`, one for each use."""
    vectors = json.loads((ROOT / "tests" / "fixtures" / "promql-lex-vectors.json").read_text())
    for index, vector in enumerate(vectors):
        flags = index % 8
        put("promql_lex", "vector-%03d" % index, bytes([flags]) + vector["text"].encode("utf-8"))
    hand = [
        (0, 'sum by (instance) (rate(http_requests_total{job=~"$t", code!="500"}[$__rate_interval]))'),
        (4, 'up{job="$t", env=~"$m", x=\'$c\'}'),
        (4, 'up{a=`$k`}'),
        (1, 'up{a="$av"} # $__interval'),
        (2, 'ALERTS{alertname=~"$m"}'),
        (3, 'label_values(up{job=~"$m"}, instance)'),
        (3, 'label_names()'),
        (0, '5$__interval'),
    ]
    for index, (flags, text) in enumerate(hand):
        put("promql_lex", "hand-%02d" % index, bytes([flags]) + text.encode("utf-8"))


def seed_redis_resp_decode():
    """Seeds of the target redis_resp_decode: replies of the five types of RESP2, the nulls, nested arrays, the
    types of RESP3, the caps, and the replies of a real server (SCAN, INFO, ACL GETUSER, SLOWLOG GET)."""
    replies = {
        "simple": b"+OK\r\n",
        "error": b"-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
        "error-lower": b"-err lower\r\n",
        "integer": b":-2\r\n",
        "bulk": b"$5\r\nhello\r\n",
        "bulk-crlf": b"$8\r\na\r\nb$1\r\n\r\n",
        "null-bulk": b"$-1\r\n",
        "null-array": b"*-1\r\n",
        "empty-array": b"*0\r\n",
        "scan": b"*2\r\n$2\r\n17\r\n*2\r\n$3\r\nk:1\r\n$3\r\nk:2\r\n",
        "scan-end": b"*2\r\n$1\r\n0\r\n*0\r\n",
        "zrange": b"*4\r\n$1\r\na\r\n$1\r\n1\r\n$1\r\nb\r\n$22\r\n0.10000000000000001\r\n",
        "slowlog": b"*1\r\n*6\r\n:14\r\n:1309448221\r\n:15\r\n*2\r\n$4\r\nPING\r\n$1\r\nx\r\n$9\r\n127.0.0.1\r\n$0\r\n\r\n",
        "acl-getuser": b"*8\r\n$5\r\nflags\r\n*2\r\n$2\r\non\r\n$16\r\nsanitize-payload\r\n$8\r\ncommands\r\n$5\r\n-@all\r\n$4\r\nkeys\r\n$6\r\n~app:*\r\n$9\r\nselectors\r\n*0\r\n",
        "depth4": b"*1\r\n*1\r\n*1\r\n*1\r\n:1\r\n",
        "depth5": b"*1\r\n*1\r\n*1\r\n*1\r\n*1\r\n:1\r\n",
        "resp3-null": b"_\r\n",
        "resp3-map": b"%1\r\n+a\r\n:1\r\n",
        "resp3-double": b",1.5\r\n",
        "huge-count": b"*4611686018427387904\r\n",
        "huge-length": b"$999999999999999999\r\n",
        "leading-zero": b"$03\r\nabc\r\n",
        "two": b"+A\r\n:1\r\n",
        "cut": b"*2\r\n$3\r\nab",
    }
    for mode in range(3):
        for name, data in replies.items():
            put("redis_resp_decode", "%s-%d" % (name, mode), bytes([mode]) + data)
    # Mode 3: the encoder gets a key with RESP bytes, and the fields of a hash read.
    put("redis_resp_decode", "encode-plain", b"\x03abc")
    put("redis_resp_decode", "encode-resp-bytes", b"\x03a\r\n*3\r\n$4\x00\xff")
    put("redis_resp_decode", "encode-fields", b"\x03key" + b"x" * 997 + b"f1f2\x00\r\n\xff" * 5)


def seed_lookup_join():
    """Seeds of the target lookup_join: one flag byte, the frame A, a line `---`, the frame B (all as texts of 8.4)."""
    def frame(names, types, rows):
        return "\n".join([json.dumps(names), json.dumps(types)] + [json.dumps(r) for r in rows]) + "\n"

    a = frame(["k", "n"], ["UInt64", "UInt8"], [["42", 1], ["7", 2], ["42", 3], [None, 4], ["9007199254740993", 5]])
    cases = {
        "owner": (14, a, frame(["m", "f", "g"], ["UInt64", "String", "Int64"], [["7", "a", "1"], ["42", "b", "-2"]])),
        "all-null-b": (14, a, frame(["m", "f", "g"], ["Nullable(UInt64)", "String", "String"], [["7", "a", "b"], [None, "c", "d"]])),
        "sparse": (15, a, frame(["m", "f"], ["Int32", "String"], [[7, "a"]])),
        "no-b": (1, a, ""),
        "dup-match": (14, a, frame(["m", "f", "g"], ["UInt64", "String", "String"], [["7", "a", "b"], ["7", "c", "d"]])),
        "float-key": (14, frame(["k"], ["Float64"], [[1], [2.0], [1e3]]), frame(["m", "f", "g"], ["Float64", "String", "String"], [[1, "a", "b"], [1000, "c", "d"]])),
        "bad-key": (14, frame(["k"], ["Decimal(10, 2)"], [["1.50"]]), frame(["m", "f", "g"], ["String", "String", "String"], [])),
        "cap-keys": (2, a, frame(["m", "f", "g"], ["UInt64", "String", "String"], [])),
        "cap-size": (46, a, frame(["m", "f", "g"], ["UInt64", "String", "String"], [["7", "a", "b"], ["42", "c", "d"]])),
        "no-rows": (14, frame(["k", "n"], ["UInt64", "UInt8"], []), ""),
    }
    for name, (flags, left, right) in cases.items():
        put("lookup_join", name, bytes([flags]) + (left + "---\n" + right).encode("utf-8"))


def seed_alert_math():
    """Seeds of the target alert_math: the refs of each vector AL-Q (23.29), a line end, its text. The Math texts of
    the vectors AL-G (23.28) and of the worked example (22.23) follow."""
    golden = ROOT / "tests" / "golden" / "alert"
    for case in json.loads((golden / "AL-Q-math.json").read_text())["cases"]:
        put("alert_math", case["id"], " ".join(case["refs"]) + "\n" + case["text"])
    for case in json.loads((golden / "AL-G-expressions.json").read_text())["cases"]:
        refs = " ".join(i["ref"] for i in case["inputs"])
        for x in case["expressions"]:
            if x["kind"] == "math":
                put("alert_math", case["id"], refs + "\n" + x["expression"])
    alert = json.loads((ROOT / "tests" / "fixtures" / "alerts" / "api-errors.alert.json").read_text())
    for x in alert["expressions"]:
        if x["kind"] == "math":
            put("alert_math", "worked-example", "A B C\n" + x["expression"])


if __name__ == "__main__":
    seed_lexer()
    seed_lexer_pg()
    seed_lexer_my()
    seed_expand()
    seed_expand_pg()
    seed_expand_my()
    seed_expand_open()
    seed_document()
    seed_config()
    seed_grafana()
    seed_frame()
    seed_kafka()
    seed_annotation()
    seed_kafka_query_parse()
    seed_prom_answer_decode()
    seed_promql_lex()
    seed_mysql_wire()
    seed_redis_resp_decode()
    seed_lookup_join()
    seed_alert_math()
