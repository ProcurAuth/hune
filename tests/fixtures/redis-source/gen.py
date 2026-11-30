#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Data generator of the fixture of 16.9r.

Use: python3 -I gen.py [--counts | --keys]
  (no option)  write to the standard output the commands of the fixture as RESP, for `redis-cli --pipe`.
               The stream has no AUTH command and no password: the client of the image logs in.
  --counts     print the number of keys of each pattern, for example "app=20 bin=6 secret=3 outside=2 big=200000".
  --keys       print the name of each key of the patterns app, bin, secret and outside, one for each line.

Each key depends on this file only, so the three servers get the same data. The names of the keys are printable
ASCII (7.83). The values of the keys of the pattern `bin:` are not UTF-8. The keys app:str5m and app:hash5m (a field
f5m of 5 MiB) are the work of apply.sh. The counts and the list of keys include them.
"""

import sys

BIG_KEYS = 200_000


def cmd(*args):
    """Encode one command as an array of bulk strings."""
    out = [b"*%d\r\n" % len(args)]
    for a in args:
        if isinstance(a, str):
            a = a.encode("utf-8")
        elif isinstance(a, int):
            a = b"%d" % a
        out.append(b"$%d\r\n" % len(a))
        out.append(a)
        out.append(b"\r\n")
    return b"".join(out)


def small_commands():
    """The keys of the patterns app, bin, secret and outside: a list of (key, command) pairs."""
    c = []

    def add(key, *args):
        c.append((key, cmd(*args)))

    # app: one key of each type, with and without a time to live.
    add("app:str", "SET", "app:str", "hello")
    add("app:utf8", "SET", "app:utf8", "héllo wörld ✓")
    add("app:empty", "SET", "app:empty", "")
    add("app:num", "SET", "app:num", "42")
    add("app:json", "SET", "app:json", '{"a":1,"b":[true,null]}')
    add("app:ttl", "SET", "app:ttl", "expires", "EX", 86400)
    add("app:h", "HSET", "app:h", "a", "1", "b", "two", "c", "3.5", "d", "", "e", "hé")
    add("app:l", "RPUSH", "app:l", "x", "y", "z")
    add("app:s", "SADD", "app:s", "m1", "m2", "m3")
    add("app:z", "ZADD", "app:z", 1, "a", 2, "b", 2, "c", 3, "d")
    add("app:zeq", "ZADD", "app:zeq", 1, "m1", 1, "m2", 1, "m3", 1, "m4", 1, "m5")
    add("app:zinf", "ZADD", "app:zinf", "-inf", "neg", "-1.5", "low", "0.1", "frac", "1e20", "huge", "inf", "pos")
    add("app:stream", "XADD", "app:stream", "1-1", "field", "value")
    add("app:ttl-h", "HSET", "app:ttl-h", "a", "1")
    add("app:ttl-h", "EXPIRE", "app:ttl-h", 86400)
    # Collections of 1,000 items: they need more than one call of HSCAN, SSCAN and ZRANGE. A command holds 100 items
    # at most: `keydb-cli --pipe` loses a command of 20,000 bytes or more.
    for start in range(0, 1000, 100):
        rng = range(start, start + 100)
        add("app:hbig", "HSET", "app:hbig", *[x for i in rng for x in ("field-%04d" % i, "value-%04d" % i)])
        add("app:sbig", "SADD", "app:sbig", *["member-%04d" % i for i in rng])
        add("app:lbig", "RPUSH", "app:lbig", *["item-%04d" % i for i in rng])
        add("app:zbig", "ZADD", "app:zbig", *[x for i in rng for x in (i // 2, "member-%04d" % i)])
    # bin: bytes that are not UTF-8.
    add("bin:str", "SET", "bin:str", b"\x00\xff\xfe\x80\xc3\x28ok")
    add("bin:h", "HSET", "bin:h", b"f\xff\xfe", b"v\x80\x81", "text", "plain")
    add("bin:l", "RPUSH", "bin:l", b"\xc3\x28", b"plain", b"\xff")
    add("bin:s", "SADD", "bin:s", b"\xc3\x28", b"plain")
    add("bin:z", "ZADD", "bin:z", 1, b"\xc3\x28", 2, b"plain")
    add("bin:text", "SET", "bin:text", "plain text")
    # secret: values that Hune never reads (the list `redact`).
    add("secret:token", "SET", "secret:token", "SECRET-VALUE-0001")
    add("secret:h", "HSET", "secret:h", "k", "SECRET-VALUE-0002")
    add("secret:l", "RPUSH", "secret:l", "SECRET-VALUE-0003")
    # outside: keys that the list `keys` of the tests does not hold.
    add("outside:1", "SET", "outside:1", "outside-value")
    add("outside:h", "HSET", "outside:h", "a", "1")
    return c


def counts():
    sc = small_commands()
    n = {"app": 0, "bin": 0, "secret": 0, "outside": 0}
    seen = set()
    for key, _ in sc:
        if key in seen:
            continue
        seen.add(key)
        n[key.split(":", 1)[0]] += 1
    n["app"] += 2  
    n["big"] = BIG_KEYS
    return n


def main():
    if len(sys.argv) > 1:
        if sys.argv[1] == "--counts":
            n = counts()
            print(" ".join("%s=%d" % (k, n[k]) for k in ("app", "bin", "secret", "outside", "big")))
            return 0
        if sys.argv[1] == "--keys":
            seen = []
            for key, _ in small_commands():
                if key not in seen:
                    seen.append(key)
            seen += ["app:str5m", "app:hash5m"]
            print("\n".join(seen))
            return 0
        sys.stderr.write("gen.py: unknown option: %s\n" % sys.argv[1])
        return 2
    w = sys.stdout.buffer.write
    for _, command in small_commands():
        w(command)
    # The string of 5 MiB and the hash with a field of 5 MiB (the cap of a value, 8f.7) are not here: apply.sh makes
    # them with `-x`, because `keydb-cli --pipe` loses a command of 20,000 bytes or more.
    # The pattern big: 200,000 keys for the cap of a walk.
    for i in range(BIG_KEYS):
        w(cmd("SET", "big:%06d" % i, "v%d" % i))
    return 0


sys.exit(main())
