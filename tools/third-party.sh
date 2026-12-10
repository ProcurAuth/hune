#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Generate LICENSE-THIRD-PARTY (17.4) from `cargo metadata --locked`, with no network.
# Use: tools/third-party.sh [OUTPUT_FILE]      (default: the standard output)
# The crates are those of deps.lock.txt: the resolved graph of the two glibc targets, outside the workspace.
# The local copy of a crate under vendor/ counts as a third-party crate. Its LICENSE file is in the copy.
# For each crate the file gives the name, the version, the licence expression and the text of its licence
# files (LICENSE*, COPYING*, UNLICENSE*, NOTICE*). Crates with equal texts share one block.
# It adds the MIT notice of the copied chart engine and of the copied colour tokens, the notice of the font Inter
# (SIL Open Font License 1.1, embedded in the binary) and the notice of the crate hclconf.
# Check: each licence file under web/ (LICENSE*, LICENCE*, COPYING*, NOTICE*, OFL*) must be one of the notices
# that this script adds, else the script stops with an error and writes nothing. A new copied file in web/ thus
# needs its notice here. The font notice must hold the text of the SIL Open Font License, Version 1.1.
# It adds the notice of the GNU C Library (glibc): the binary links it static, under the LGPL 2.1 or later. The version
# is the one of the package libc6 of the machine that runs the script (the builder image), and the licence text is the
# file /usr/share/common-licenses/LGPL-2.1 of that machine. The script stops with an error when one of the two is absent.
# The crate sources must be in the cargo cache (run `cargo fetch --locked` or a build first).
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The licence files of web/ that this script adds below. The binary embeds web/ (9.3).
web_notices="web/js/vendor/chdash/LICENSE web/fonts/inter/LICENSE"
find web -type f \( -iname 'LICENSE*' -o -iname 'LICENCE*' -o -iname 'COPYING*' -o -iname 'NOTICE*' -o -iname 'OFL*' \) |
    sort >"$tmp/web-notices.txt"
missing=
while read -r f; do
    case " $web_notices " in
    *" $f "*) ;;
    *) missing="$missing $f" ;;
    esac
done <"$tmp/web-notices.txt"
[ -z "$missing" ] || { echo "third-party.sh: no notice block for:$missing (add it to this script)" >&2; exit 1; }
for f in $web_notices; do
    [ -f "$f" ] || { echo "third-party.sh: $f does not exist" >&2; exit 1; }
done
for f in web/fonts/inter/InterVariable-main.woff2 web/fonts/inter/InterVariable-rare.woff2; do
    [ -f "$f" ] || { echo "third-party.sh: $f does not exist" >&2; exit 1; }
done
grep -q 'SIL Open Font License, Version 1.1' web/fonts/inter/LICENSE ||
    { echo "third-party.sh: web/fonts/inter/LICENSE does not hold the SIL Open Font License, Version 1.1" >&2; exit 1; }
glibc_version=$(dpkg-query -W -f='${Version}' libc6 2>/dev/null || true)
[ -n "$glibc_version" ] || { echo "third-party.sh: the package libc6 is not installed (run this script in the builder image)" >&2; exit 1; }
glibc_licence=/usr/share/common-licenses/LGPL-2.1
[ -f "$glibc_licence" ] || { echo "third-party.sh: $glibc_licence does not exist" >&2; exit 1; }
for t in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
    cargo metadata --locked --offline --format-version 1 --filter-platform "$t" >"$tmp/$t.json"
done
out=$(python3 -I - "$tmp" <<'PY'
import glob, hashlib, json, os, sys

pkgs = {}
for f in sorted(glob.glob(os.path.join(sys.argv[1], "*.json"))):
    d = json.load(open(f))
    ids = {n["id"] for n in d["resolve"]["nodes"]}
    vendor = d["workspace_root"] + "/vendor/"
    for p in d["packages"]:
        if p["id"] in ids and (p.get("source") is not None or p["manifest_path"].startswith(vendor)):
            pkgs[(p["name"], p["version"])] = p
blocks = {}
for (name, ver), p in sorted(pkgs.items()):
    root = os.path.dirname(p["manifest_path"])
    texts = []
    for fn in sorted(os.listdir(root)):
        up = fn.upper()
        if up.startswith(("LICENSE", "LICENCE", "COPYING", "UNLICENSE", "NOTICE")) and os.path.isfile(os.path.join(root, fn)):
            texts.append("--- %s ---\n%s" % (fn, open(os.path.join(root, fn), encoding="utf-8", errors="replace").read().rstrip()))
    text = "\n\n".join(texts) if texts else "(no licence file in the crate; the licence expression above applies)"
    if not texts and p.get("license") == "Apache-2.0":
        text += "\n(the text of the Apache License 2.0 is in the file LICENSE-APACHE of this release)"
    key = hashlib.sha256((str(p.get("license")) + text).encode()).hexdigest()
    blocks.setdefault(key, {"license": p.get("license") or p.get("license_file") or "unknown", "crates": [], "text": text})
    blocks[key]["crates"].append("%s %s" % (name, ver))
print("Licence notices of the third-party software in this release of Hune.\n")
for key in sorted(blocks, key=lambda k: blocks[k]["crates"][0]):
    b = blocks[key]
    print("=" * 78)
    print("Crates: " + ", ".join(b["crates"]))
    print("Licence: " + str(b["license"]))
    print("=" * 78)
    print(b["text"])
    print()
PY
)
{
    printf '%s\n' "$out"
    echo "=============================================================================="
    echo "Copied chart engine of ClickHouse Dash (web/js/vendor/chdash, web/css/vendor/chdash)"
    echo "Licence: MIT"
    echo "Colour theme of the chrome: the token values of web/css/vendor/chdash/00-tokens.css,"
    echo "copied from src/static/css/00-tokens.css of ClickHouse Dash (tag v1.3.1, commit e970694e5e0b17b07cf187f3128af93fa1a82b76, licence MIT)."
    echo "Time range picker: the layout, the texts, the keys and the values of web/css/picker.css follow"
    echo "src/static/app_timerange.js and its CSS in ClickHouse Dash (same tag and commit, licence MIT). The code of web/js/time_picker.js is new."
    echo "=============================================================================="
    cat web/js/vendor/chdash/LICENSE
    echo
    echo "=============================================================================="
    echo "Font Inter 4.1 (web/fonts/inter/InterVariable-main.woff2 and InterVariable-rare.woff2, embedded in the binary)"
    echo "The two files are Modified Versions of InterVariable.woff2: tools/split_font.py splits it by unicode range. Inter has no Reserved Font Name."
    echo "Licence: OFL-1.1 (SIL Open Font License, Version 1.1)"
    echo "=============================================================================="
    cat web/fonts/inter/LICENSE
    echo
    echo "=============================================================================="
    echo "Crate hclconf (crates/hclconf)"
    echo "=============================================================================="
    if ls crates/hclconf/LICENSE* >/dev/null 2>&1; then
        cat crates/hclconf/LICENSE*
    else
        cat crates/hclconf/PROVENANCE
    fi
    # The SQLite source in vendor/libsqlite3-sys is in the public domain: it has no licence file. The notice is the
    # blessing at the head of sqlite3.c. The check fails if a new copy of the source changes it.
    grep -q 'May you do good and not evil' vendor/libsqlite3-sys/sqlite3/sqlite3.c ||
        { echo "third-party.sh: vendor/libsqlite3-sys/sqlite3/sqlite3.c does not hold the public domain notice of SQLite" >&2; exit 1; }
    echo
    echo "=============================================================================="
    echo "SQLite (vendor/libsqlite3-sys/sqlite3/sqlite3.c, linked static for the alert state file of a volume)"
    echo "Licence: public domain. The notice at the head of the source file is:"
    echo "=============================================================================="
    echo "The author disclaims copyright to this source code.  In place of"
    echo "a legal notice, here is a blessing:"
    echo
    echo "   *   May you do good and not evil."
    echo "   *   May you find forgiveness for yourself and forgive others."
    echo "   *   May you share freely, never taking more than you give."
    echo
    echo "=============================================================================="
    echo "GNU C Library (glibc) $glibc_version, linked static into the binary"
    echo "Licence: LGPL-2.1-or-later (GNU Lesser General Public License, version 2.1; the text follows)."
    echo "The link also adds the GCC runtime library (libgcc, libgcc_eh): GPL-3.0-or-later with the GCC Runtime Library Exception."
    echo "Source: the source package glibc of Debian, version $glibc_version (for example with apt-get source glibc=$glibc_version"
    echo "on Debian 13, or from https://sources.debian.org/src/glibc/)."
    echo "Relink: build Hune again from its source with a changed glibc. The source of Hune is in the repository"
    echo "https://github.com/ProcurAuth/hune. Put the changed libc.a in the builder image and run the build of"
    echo "section 17.2 of docs/07-migration-tests-delivery.md in that repository."
    echo "=============================================================================="
    cat "$glibc_licence"
} >"$tmp/result.txt"
if [ "$#" -ge 1 ]; then
    cp "$tmp/result.txt" "$1"
else
    cat "$tmp/result.txt"
fi
