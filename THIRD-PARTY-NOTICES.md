# Third-party notices

Hune is under the licence `MIT OR Apache-2.0` (see `LICENSE-MIT` and `LICENSE-APACHE`). The binary also holds the files and
the Rust crates below. Each one keeps its own licence. The release archive has the file `LICENSE-THIRD-PARTY`. It holds the full
licence text of each crate. The script `tools/third-party.sh` makes it.

Each component is under a permissive licence, with one exception: the GNU C Library (glibc), which the binary links static.
Its licence is the LGPL 2.1 or later. See the section "GNU C Library" below.

## Files of the interface

These files are in `web/`. The binary embeds them. The page never loads them from another place.

| Component | Version | Licence | Where |
| --- | --- | --- | --- |
| Chart engine and colour tokens of ClickHouse Dash | tag v1.3.1, commit `e970694e5e0b17b07cf187f3128af93fa1a82b76` | MIT | `web/js/vendor/chdash/`, `web/css/vendor/chdash/`, with its `LICENSE` |
| Font Inter | 4.1 | SIL OFL-1.1 | `web/fonts/inter/`, with its `LICENSE` (the original is in `tools/font/`) |
| Icons: the paths of `chevron-down`, `chevron-right`, `chevron-up` and the spinner | see the file | MIT (Tabler Icons) | `web/icons.svg` |

### ClickHouse Dash chart engine

The copy has marked edits. Each edit is a comment that starts with `// hune:`. The file `vendor/chdash.patch` holds all the
edits, and `web/js/vendor/chdash/chdash.lock.json` holds the hash of each file. The layout of the time picker follows the
picker of ClickHouse Dash (same tag). The code of the picker is new.

```text
MIT License

Copyright (c) 2026 clickhouse-dash contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Inter

The font files are `InterVariable-main.woff2` and `InterVariable-rare.woff2`. They are a Font Software under the SIL Open Font License, Version 1.1.
Hune does not sell the font by itself.

The two files are Modified Versions of the file `InterVariable.woff2` of Inter 4.1. The script `tools/split_font.py` splits the glyphs
by unicode range and changes nothing else. The font keeps its name, its copyright notice and its license text in the name table. The copyright notice of Inter
does not name a Reserved Font Name, so the license permits the two files under the same name. The script reads the unchanged original, `tools/font/InterVariable-source.woff2`.

```text
Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION AND CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

### Tabler Icons

Four icons of the sprite have the same paths as Tabler Icons (`chevron-down`, `chevron-right`, `chevron-up` and `loader-2`).
Copyright (c) 2020-2025 Paweł Kuna. MIT licence: the text is the same as the MIT text of ClickHouse Dash above, with this
copyright line.

## Vendored crates

The directory `vendor/mongodb/` is a copy of the crate `mongodb` 3.10.0, under the licence Apache-2.0. Hune changes it in a few
places, so that the driver reads no environment variable and its parser of the URI does not panic. Each changed Rust line has a
comment that starts with `// hune:`.
`vendor/mongodb.patch` holds the changes, and `vendor/mongodb.lock.json` holds the hash of each file. The copy keeps the text
of the licence in `vendor/mongodb/LICENSE`.

The directory `vendor/libsqlite3-sys/` is a copy of the crate `libsqlite3-sys` 0.40.0 (licence MIT, package checksum
`b06e69070b7e12262b0cd90832f0a7396f142a2b330181255562decf9f0c6215` in the index of crates.io). It holds the C source of
SQLite 3.54.1 (the amalgamation `sqlite3/sqlite3.c`), which Hune compiles and links static for the alert state file of a
volume. The authors of SQLite put the source of SQLite in the public domain, so it has no licence text and no condition:
the notice of SQLite is "The author disclaims copyright to this source code. In place of a legal notice, here is a
blessing: May you do good and not evil. May you find forgiveness for yourself and forgive others. May you share freely,
never taking more than you give." The Rust files of the crate are under the MIT licence of `vendor/libsqlite3-sys/LICENSE`.
Hune replaces the build script `build.rs` (a fixed list of compile options, no bindgen, no pkg-config, no loadable
extension, no environment variable), includes the pregenerated bindings from the source tree in `src/lib.rs`, and sets no
default feature in `Cargo.toml`. The changed lines have a comment that starts
with `// hune:` or `# hune:`. `vendor/libsqlite3-sys.patch` holds the changes, and `vendor/libsqlite3-sys.lock.json` holds the
hash of each file. The crate `rusqlite` 0.43.0 (MIT) comes from the registry.

## GNU C Library

The release binary is a static glibc executable (D198 in `docs/01-overview.md`). The binary holds the parts of the GNU C Library
(glibc) that it uses. glibc has the licence LGPL-2.1-or-later (GNU Lesser General Public License, version 2.1 or later). The
builder image of `tests/images.lock` has glibc 2.41 of Debian 13 (the package `libc6`). The file `LICENSE-THIRD-PARTY` of each
archive names the exact package version and holds the text of the licence. The static link also adds the GCC runtime
library (`libgcc` and `libgcc_eh`), under the GPL 3.0 or later with the GCC Runtime Library Exception.

Source of glibc: the source package `glibc` of Debian at the version that `LICENSE-THIRD-PARTY` names. Get it with
`apt-get source glibc=<version>` on Debian 13, or from `https://sources.debian.org/src/glibc/`.

Relink: the source of Hune is in this repository. To use a changed glibc, put the changed `libc.a` in the builder image
(`build/Dockerfile.build`) and run the build of section 17.2 of `docs/07-migration-tests-delivery.md`. The build links the
new file into the binary. An earlier release of Hune that used musl (MIT) had no such duty.

## Ported code

`crates/hune-core/src/units.rs` holds a Rust port of the functions `__ieee754_log` (`e_log.c`) and `__ieee754_log10`
(`e_log10.c`) of fdlibm 5.3. The JavaScript engines use these functions for `Math.log` and `Math.log10`. The value text of an
alert message must be the text of the page (28.11), so the port gives the same bits. The port keeps the notice of fdlibm:

```text
Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.

Developed at SunPro, a Sun Microsystems, Inc. business.
Permission to use, copy, modify, and distribute this
software is freely granted, provided that this notice
is preserved.
```

## Rust crates

The release binary links the crates below (`Cargo.lock` fixes each version). The list comes from `cargo metadata` for the
targets `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`, without the crates of the workspace and the crates that
only the tests use. Each crate gives its licence expression. When a crate offers a choice (`OR`), the choice is yours.
The crates `procurauth-core` and `procurauth-pep` come from the repository ProcurAuth/procurauth. The crates `mongodb` and
`libsqlite3-sys` are the vendored copies.

| Crate | Version | Licence |
| --- | --- | --- |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| ahash | 0.8.12 | MIT OR Apache-2.0 |
| aho-corasick | 1.1.5 | Unlicense OR MIT |
| async-trait | 0.1.92 | MIT OR Apache-2.0 |
| atomic-waker | 1.1.2 | Apache-2.0 OR MIT |
| base16ct | 0.2.0 | Apache-2.0 OR MIT |
| base64 | 0.22.1 | MIT OR Apache-2.0 |
| base64ct | 1.8.3 | Apache-2.0 OR MIT |
| bitflags | 2.13.2 | MIT OR Apache-2.0 |
| bitvec | 1.1.1 | MIT |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 |
| block-buffer | 0.12.1 | MIT OR Apache-2.0 |
| bson | 3.1.0 | MIT |
| byteorder | 1.5.0 | Unlicense OR MIT |
| bytes | 1.12.1 | MIT |
| cc | 1.11.1 | MIT OR Apache-2.0 |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 |
| chacha20 | 0.10.2 | MIT OR Apache-2.0 |
| cmov | 0.5.4 | Apache-2.0 OR MIT |
| const-oid | 0.9.6 | Apache-2.0 OR MIT |
| const-oid | 0.10.2 | Apache-2.0 OR MIT |
| const-random | 0.1.18 | MIT OR Apache-2.0 |
| const-random-macro | 0.1.16 | MIT OR Apache-2.0 |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 |
| cpufeatures | 0.3.1 | MIT OR Apache-2.0 |
| crunchy | 0.2.4 | MIT |
| crypto-bigint | 0.5.5 | Apache-2.0 OR MIT |
| crypto-common | 0.1.6 | MIT OR Apache-2.0 |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 |
| ctutils | 0.4.4 | Apache-2.0 OR MIT |
| curve25519-dalek | 4.1.3 | BSD-3-Clause |
| curve25519-dalek-derive | 0.1.1 | MIT/Apache-2.0 |
| darling | 0.24.1 | MIT |
| darling_core | 0.24.1 | MIT |
| darling_macro | 0.24.1 | MIT |
| deadpool | 0.13.1 | MIT OR Apache-2.0 |
| deadpool-postgres | 0.14.2 | MIT OR Apache-2.0 |
| deadpool-runtime | 0.3.1 | MIT OR Apache-2.0 |
| der | 0.7.10 | Apache-2.0 OR MIT |
| der_derive | 0.7.3 | Apache-2.0 OR MIT |
| deranged | 0.5.9 | MIT OR Apache-2.0 |
| derive-syn-parse | 0.2.0 | MIT OR Apache-2.0 |
| derive-where | 1.7.0 | MIT OR Apache-2.0 |
| digest | 0.10.7 | MIT OR Apache-2.0 |
| digest | 0.11.3 | MIT OR Apache-2.0 |
| ecdsa | 0.16.9 | Apache-2.0 OR MIT |
| ed25519 | 2.2.3 | Apache-2.0 OR MIT |
| ed25519-dalek | 2.2.0 | BSD-3-Clause |
| elliptic-curve | 0.13.8 | Apache-2.0 OR MIT |
| equivalent | 1.0.3 | Apache-2.0 OR MIT |
| errno | 0.3.14 | MIT OR Apache-2.0 |
| fallible-iterator | 0.2.0 | MIT/Apache-2.0 |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 |
| fastrand | 2.5.0 | Apache-2.0 OR MIT |
| ff | 0.13.1 | MIT/Apache-2.0 |
| find-msvc-tools | 0.1.15 | MIT OR Apache-2.0 |
| flagset | 0.4.7 | Apache-2.0 |
| foldhash | 0.2.0 | Zlib |
| funty | 2.0.0 | MIT |
| futures-channel | 0.3.34 | MIT OR Apache-2.0 |
| futures-core | 0.3.34 | MIT OR Apache-2.0 |
| futures-io | 0.3.34 | MIT OR Apache-2.0 |
| futures-macro | 0.3.34 | MIT OR Apache-2.0 |
| futures-sink | 0.3.34 | MIT OR Apache-2.0 |
| futures-task | 0.3.34 | MIT OR Apache-2.0 |
| futures-util | 0.3.34 | MIT OR Apache-2.0 |
| generic-array | 0.14.9 | MIT |
| getrandom | 0.2.17 | MIT OR Apache-2.0 |
| getrandom | 0.3.4 | MIT OR Apache-2.0 |
| getrandom | 0.4.3 | MIT OR Apache-2.0 |
| group | 0.13.0 | MIT/Apache-2.0 |
| hashbrown | 0.17.1 | MIT OR Apache-2.0 |
| hashlink | 0.12.2 | MIT OR Apache-2.0 |
| hex | 0.4.3 | MIT OR Apache-2.0 |
| hmac | 0.12.1 | MIT OR Apache-2.0 |
| hmac | 0.13.0 | MIT OR Apache-2.0 |
| http | 1.5.0 | MIT OR Apache-2.0 |
| http-body | 1.1.0 | MIT |
| http-body-util | 0.1.5 | MIT |
| httparse | 1.10.1 | MIT OR Apache-2.0 |
| httpdate | 1.0.3 | MIT OR Apache-2.0 |
| hybrid-array | 0.4.15 | MIT OR Apache-2.0 |
| hyper | 1.12.0 | MIT |
| hyper-util | 0.1.21 | MIT |
| ident_case | 1.0.1 | MIT/Apache-2.0 |
| indexmap | 2.14.2 | Apache-2.0 OR MIT |
| itoa | 1.0.19 | MIT OR Apache-2.0 |
| libc | 0.2.191 | MIT OR Apache-2.0 |
| libsqlite3-sys | 0.40.0 | MIT |
| linux-raw-sys | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| lock_api | 0.4.14 | MIT OR Apache-2.0 |
| log | 0.4.35 | MIT OR Apache-2.0 |
| lz4_flex | 0.14.2 | MIT |
| macro_magic | 0.5.1 | MIT |
| macro_magic_core | 0.5.1 | MIT |
| macro_magic_core_macros | 0.5.1 | MIT |
| macro_magic_macros | 0.5.1 | MIT |
| md-5 | 0.11.0 | MIT OR Apache-2.0 |
| memchr | 2.8.3 | Unlicense OR MIT |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| mio | 1.2.4 | MIT |
| mongocrypt | 0.4.0 | Apache-2.0 |
| mongocrypt-sys | 0.1.6+1.18.2 | Apache-2.0 |
| mongodb | 3.10.0 | Apache-2.0 |
| mongodb-internal-macros | 3.10.0 | Apache-2.0 |
| num-conv | 0.2.2 | MIT OR Apache-2.0 |
| once_cell | 1.21.4 | MIT OR Apache-2.0 |
| p256 | 0.13.2 | Apache-2.0 OR MIT |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 |
| pbkdf2 | 0.13.0 | MIT OR Apache-2.0 |
| pem-rfc7468 | 0.7.0 | Apache-2.0 OR MIT |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 |
| phf | 0.13.1 | MIT |
| phf_shared | 0.13.1 | MIT |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT |
| pkcs8 | 0.10.2 | Apache-2.0 OR MIT |
| postgres-protocol | 0.6.12 | MIT OR Apache-2.0 |
| postgres-types | 0.2.14 | MIT OR Apache-2.0 |
| powerfmt | 0.2.1 | MIT OR Apache-2.0 |
| ppv-lite86 | 0.2.21 | MIT OR Apache-2.0 |
| primeorder | 0.13.6 | Apache-2.0 OR MIT |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| procurauth-core | 1.1.1 | Apache-2.0 |
| procurauth-pep | 1.1.1 | Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| radium | 0.7.0 | MIT |
| rand | 0.9.5 | MIT OR Apache-2.0 |
| rand | 0.10.3 | MIT OR Apache-2.0 |
| rand_chacha | 0.9.0 | MIT OR Apache-2.0 |
| rand_core | 0.6.4 | MIT OR Apache-2.0 |
| rand_core | 0.9.5 | MIT OR Apache-2.0 |
| rand_core | 0.10.1 | MIT OR Apache-2.0 |
| regex | 1.13.1 | MIT OR Apache-2.0 |
| regex-automata | 0.4.18 | MIT OR Apache-2.0 |
| regex-syntax | 0.8.11 | MIT OR Apache-2.0 |
| rfc6979 | 0.4.0 | Apache-2.0 OR MIT |
| ring | 0.17.14 | Apache-2.0 AND ISC |
| rusqlite | 0.43.0 | MIT |
| rustc_version | 0.4.1 | MIT OR Apache-2.0 |
| rustc_version_runtime | 0.3.0 | MIT |
| rustix | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| rustls | 0.23.46 | Apache-2.0 OR ISC OR MIT |
| rustls-pki-types | 1.15.1 | MIT OR Apache-2.0 |
| rustls-webpki | 0.103.16 | ISC |
| ruzstd | 0.9.1 | MIT |
| ryu | 1.0.23 | Apache-2.0 OR BSL-1.0 |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 |
| sec1 | 0.7.3 | Apache-2.0 OR MIT |
| semver | 1.0.28 | MIT OR Apache-2.0 |
| serde | 1.0.229 | MIT OR Apache-2.0 |
| serde_bytes | 0.11.19 | MIT OR Apache-2.0 |
| serde_core | 1.0.229 | MIT OR Apache-2.0 |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| serde_with | 3.24.0 | MIT OR Apache-2.0 |
| serde_with_macros | 3.24.0 | MIT OR Apache-2.0 |
| sha1 | 0.11.0 | MIT OR Apache-2.0 |
| sha2 | 0.10.9 | MIT OR Apache-2.0 |
| sha2 | 0.11.1 | MIT OR Apache-2.0 |
| shlex | 2.0.1 | MIT OR Apache-2.0 |
| signal-hook-registry | 1.4.8 | MIT OR Apache-2.0 |
| signature | 2.2.0 | Apache-2.0 OR MIT |
| simdutf8 | 0.1.5 | MIT OR Apache-2.0 |
| siphasher | 1.0.4 | MIT OR Apache-2.0 |
| slab | 0.4.12 | MIT |
| smallvec | 1.16.5 | MIT OR Apache-2.0 |
| snap | 1.1.2 | BSD-3-Clause |
| socket2 | 0.6.5 | MIT OR Apache-2.0 |
| spki | 0.7.3 | Apache-2.0 OR MIT |
| stringprep | 0.1.5 | MIT/Apache-2.0 |
| strsim | 0.11.1 | MIT |
| subtle | 2.6.1 | BSD-3-Clause |
| syn | 2.0.119 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| take_mut | 0.2.2 | MIT |
| tap | 1.0.1 | MIT |
| tempfile | 3.27.0 | MIT OR Apache-2.0 |
| thiserror | 2.0.21 | MIT OR Apache-2.0 |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 |
| time | 0.3.55 | MIT OR Apache-2.0 |
| time-core | 0.1.9 | MIT OR Apache-2.0 |
| time-macros | 0.2.32 | MIT OR Apache-2.0 |
| tiny-keccak | 2.0.2 | CC0-1.0 |
| tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| tls_codec | 0.4.2 | Apache-2.0 OR MIT |
| tls_codec_derive | 0.4.2 | Apache-2.0 OR MIT |
| tokio | 1.54.1 | MIT |
| tokio-macros | 2.7.2 | MIT |
| tokio-postgres | 0.7.18 | MIT OR Apache-2.0 |
| tokio-postgres-rustls | 0.14.0 | MIT |
| tokio-rustls | 0.26.6 | MIT OR Apache-2.0 |
| tokio-util | 0.7.20 | MIT |
| tracing | 0.1.44 | MIT |
| tracing-attributes | 0.1.31 | MIT |
| tracing-core | 0.1.36 | MIT |
| try-lock | 0.2.5 | MIT |
| twox-hash | 2.1.5 | MIT |
| typed-builder | 0.22.0 | MIT OR Apache-2.0 |
| typed-builder-macro | 0.22.0 | MIT OR Apache-2.0 |
| typenum | 1.20.1 | MIT OR Apache-2.0 |
| unicode-bidi | 0.3.18 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| unicode-normalization | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| unicode-properties | 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| untrusted | 0.9.0 | ISC |
| uuid | 1.29.2 | Apache-2.0 OR MIT |
| version_check | 0.9.5 | MIT/Apache-2.0 |
| want | 0.3.2 | MIT |
| webpki-roots | 1.0.12 | CDLA-Permissive-2.0 |
| whoami | 2.1.3 | Apache-2.0 OR BSL-1.0 OR MIT |
| wyz | 0.5.1 | MIT |
| x509-cert | 0.2.5 | Apache-2.0 OR MIT |
| zerocopy | 0.8.63 | BSD-2-Clause OR Apache-2.0 OR MIT |
| zeroize | 1.9.1 | Apache-2.0 OR MIT |
| zeroize_derive | 1.5.0 | Apache-2.0 OR MIT |
| zmij | 1.0.23 | MIT |
