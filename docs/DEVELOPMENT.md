# Development

This document tells how to build, test and release Hune. Part 7 of the [specification](SPECIFICATION.md) has the full rules (sections 16 and 17). The [contribution guide](../CONTRIBUTING.md) tells how to propose a change.

## Tools

The toolchain is fixed in `rust-toolchain.toml` (Rust 1.99.1, with the two glibc targets). The CI scripts run in Docker, so the host needs only Docker. The front-end tests need Node 22 and have no npm dependency. The browser tests need Google Chrome.

## Build

```sh
cargo build --release --locked -p hune
```

The Git dependencies `procurauth-core` and `procurauth-pep` come from `https://github.com/ProcurAuth/procurauth` at a fixed commit. `Cargo.lock` fixes every version. The directory `vendor/mongodb/` is a patched copy of the crate `mongodb` that reads no environment variable (see [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md)). `tools/check-vendor-lock.sh` checks the copies against their lock files.

The directory `vendor/libsqlite3-sys/` is a patched copy of the crate `libsqlite3-sys`. It holds the C source of SQLite (the amalgamation, in the public domain). The SQLite file of the alert state uses it (section 26.1b of the specification). The library is static, so the binary needs no system library. The build needs no network after the copy is in the repository. The binary grows by about 1.2 MB.

The build script of the copy has one fixed list of compile options. It reads no environment variable of its own and uses no `pkg-config` and no `bindgen`. The build compiles the C file, so the build host needs a C compiler. The CI scripts use `gcc` for the glibc targets. The static link needs the file `libc.a` of the package `libc6-dev`.

Only the module `crates/hune-store/src/sqlite/` uses the crates `rusqlite` and `libsqlite3-sys`. `tools/check-vendor-lock.sh --sqlite` checks the copy against `vendor/libsqlite3-sys.lock.json` and `vendor/libsqlite3-sys.patch`.

The crate `hune` has two default features: `mongo-driver` and `kafka-codecs`. The second one turns on the decompressors of the Kafka record batches (gzip, snappy, lz4 and zstd). The clients of Kafka, MySQL and Redis are code of Hune, with no crate of their product. The MySQL and Redis clients have no feature. A build with `--no-default-features` has neither feature.

## Checks

| Check | Command |
| --- | --- |
| Format | `cargo fmt --all -- --check` |
| Lints | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Rust tests | `cargo test --workspace --locked` (add `-- --skip timing_` to skip the timing tests) |
| Front-end tests | `node --test tests/frontend/*.test.mjs` (add `--test-skip-pattern='\[timing\]'` to skip the timing tests) |
| Timing tests | `tests/ci/timing.sh --local` |
| Policy | `tests/ci/policy.sh` |
| Documents and site | `python3 -I scripts/check-docs.py` |
| Copied files | `tools/check-vendor-lock.sh` (also `--sqlite`, `--mongodb`, `--chdash` and `--lexer`, one at a time) |

The Rust tests that need a database or a server are ignored by default. The scripts in `tests/ci/` start the containers that they need and remove them. The tests of the SQLite state (`crates/hune-store/tests/sqlite_*.rs`) need no server. They run with `cargo test -p hune-store --locked`. The tests of the volume alert files and of the seed need no server either. The tests of `serve` on PostgreSQL, the seed included, run with `tests/ci/pgwire.sh`.

## The merge gate

The script `tests/ci/all.sh` runs the jobs of the gate at the same time: `policy`, `clippy`, `rust`, `store`, `pgsource`, `mongosource`, `kafkasource`, `promsource`, `mysqlsource`, `redissource`, `api`, `source`, `frontend`, `timing`, `browser`, `import`, `image`, `procurauth` and `failover`. Each job runs to its end, also after a failure, and writes its output to `target/ci-logs/<job>.log`. At the end the script prints the duration of each job and the tail of each failed log.

The job `clippy` runs the format and lint checks. The job `rust` runs the tests, in groups of test programs at the same time. To skip a test in the job `rust`, add a filter to the variable `RUST_TEST_ARGS` in `tests/ci/rust.sh`.

The job `timing` runs the tests whose result depends on a measured time (a budget of 50 ms, a check of a linear time). The front-end tests have the title prefix `[timing] `, and the Rust tests have `timing_` in their name. The jobs `frontend` and `rust` skip them. The job `timing` runs them when every other job except `image` has ended, so that a busy host cannot fail them. Add `--with-timing` to `tests/ci/frontend.sh` or to `tests/ci/rust.sh` to run them in the job of their layer (16.17b of the specification).


The option `--only JOB[,JOB]` runs some jobs, `--from JOB` runs the jobs from `JOB` on, and `--max-jobs N` limits the number of tasks at the same time. The jobs are heavy: run only the one that covers your change. When all jobs pass on a clean tree, the script records the commit in `target/ci-all.ok`.

The gate does not use the default address pools of Docker, which a shared host can fill. Each Docker network of the gate gets a free `/27` subnet from the pool `10.213.0.0/16`, with `ci_net_subnet` of `tests/ci/ci-lib.sh`. To use another pool, set `HUNE_CI_NET_POOL` to a private CIDR, for example `HUNE_CI_NET_POOL=10.214.0.0/16 tests/ci/all.sh`. Do this when a VPN or a LAN uses the default pool.

The claims are links in `/tmp/hune-ci-net-<uid>`. If a killed run leaves networks `hune-*`, `all.sh` prints a warning with the `docker network rm` command. It removes nothing. A new compose file for a job must give `${CI_SUBNET}` to its default network, as `tests/compose/pgsource.yaml` does. The script `tests/ci/net-alloc.sh` tests the allocator.

The gate tests the binary of the profile `ci` (thin LTO), which builds much faster than the shipped binary. The variable `HUNE_CI_PROFILE=release` makes the task `build-binary` build the profile `release` (fat LTO) instead. The binary of each profile is in its own folder: `target/<triple>/ci/hune` or `target/<triple>/release/hune`.

The script `tests/ci/smoke-binary.sh BINARY` checks that a binary starts, answers and stops on SIGTERM. It needs no Docker. The nightly run tests the jobs `store`, `image` and `procurauth` on the fat binary.

The workflows in `.github/workflows/` run the same jobs on GitHub. They are an option. The scripts need no GitHub Actions.

## The Kafka source tests

The job `kafkasource` runs the container tests of the Kafka source (cases KF01 to KF20 of the specification, section 16.9c). It uses the newest Apache Kafka 4 release in the mode KRaft and the newest Redpanda release. Each image is pinned by its digest in `tests/images.lock`. The two brokers run at the same time on `127.0.0.1`, with synthetic data and random passwords.

Run `tests/ci/kafkasource.sh` to run all the cases on both brokers. The option `--brokers kafka` or `--brokers redpanda` selects one broker. The variable `HUNE_KFS_NO_PULL=1` makes the script use the images of the local cache.

To run one test, start one broker and keep it:

```sh
tests/ci/kafkasource.sh --dev target/kafkasource-dev
. target/kafkasource-dev/env.sh
cargo test -p hune-source --locked --offline -- --include-ignored kf06
tests/ci/kafkasource.sh --down target/kafkasource-dev
```

The name of a test starts with its case id in lower case. The test runs in the crate `hune-source` or in the crate `hune`. The option `--dev` starts the first broker of the list, applies the fixture and writes `env.sh` with the variables `HUNE_TEST_KFS_*`. The folder holds passwords, so keep it under `target/`. The program of Hune reads none of these variables. The option `--down` removes the containers.

## The Prometheus source tests

The job `promsource` runs the container tests of the Prometheus source (cases PQ01 to PQ16 of the specification, section 16.9p). It uses the newest Prometheus 3.x release and the newest VictoriaMetrics release. Each image is pinned by its digest in `tests/images.lock`. The job also starts a second Prometheus with the four write flags on, and two `nginx` containers. The servers run on `127.0.0.1`, with synthetic data and a random password.

The job uses `docker run` on the default bridge of Docker. It makes no Docker network and no compose project. Each port is a free port of `127.0.0.1`. A `trap` removes each container, also after a failure.

Run `tests/ci/promsource.sh` to run all the cases on both servers. The variable `HUNE_PQS_NO_PULL=1` makes the script use the images of the local cache. The cases PQ01, PQ05, PQ06, PQ07, PQ09, PQ11 and PQ14 also have a part with no server. This part runs in the job `rust`.

To run one test, start the servers and keep them:

```sh
tests/ci/promsource.sh --dev target/promsource-dev
. target/promsource-dev/env.sh
cargo test -p hune-source --locked --offline -- --include-ignored pq06
tests/ci/promsource.sh --down target/promsource-dev
```

The name of a test starts with its case id in lower case. The test runs in the crate `hune-source` or in the crate `hune`. The option `--dev` starts the servers, loads the fixture and writes `env.sh` with the variables `HUNE_TEST_PQS_*`. The folder holds a password, so keep it under `target/`. The program of Hune reads none of these variables. The option `--down` removes the containers.

## The MySQL source tests

The job `mysqlsource` runs the container tests of the MySQL source (cases MY01 to MY25 of the specification, section 16.9d). It uses MySQL 8.4 LTS, MySQL 26.10, MariaDB 11.4 and MariaDB 12.3. Each image is pinned by its digest in `tests/images.lock`. The four servers run at the same time on `127.0.0.1`, with synthetic data. The script makes the passwords and the certificates at each run.

Run `tests/ci/mysqlsource.sh` to run all the cases on the four servers. The option `--versions "8.4 11.4"` selects some servers. The versions 9.7 and 11.8 are for a manual run. The variable `HUNE_MYS_NO_PULL=1` makes the script use the images of the local cache. The cases MY21 to MY25 need no server: they run in the job `rust`, with a fake server in the same process.

To run one test, start one server and keep it:

```sh
tests/ci/mysqlsource.sh --dev target/mysqlsource-dev
. target/mysqlsource-dev/env.sh
cargo test -p hune-source --locked --offline -- --include-ignored my06
tests/ci/mysqlsource.sh --down target/mysqlsource-dev
```

The option `--dev` starts the first version of the list, applies the fixture and writes `env.sh` with the variables `HUNE_TEST_MYS_*`. Add `--versions 11.4` to start MariaDB 11.4. The folder holds passwords, so keep it under `target/`. The program of Hune reads none of these variables. The option `--down` removes the container.

## The Redis source tests

The job `redissource` runs the container tests of the Redis source (cases RD01 to RD18 of the specification, section 16.9r). It uses the newest Redis, Valkey and KeyDB releases. Each image is pinned by its digest in `tests/images.lock`. The three servers run at the same time on `127.0.0.1`, with synthetic data and random passwords.

The job makes no Docker network and uses no compose file, because the host can have no free address pool. Each server is one container of `docker run` on the default bridge network. Its two ports (one with TLS, one with no TLS) are published on `127.0.0.1` only. The script removes the containers in a `trap`. The job takes about 30 s after the build.

Run `tests/ci/redissource.sh` to run all the cases on the three servers. The option `--servers redis` selects one server. The variable `HUNE_RDS_NO_PULL=1` makes the script use the images of the local cache.

To run one test, start one server and keep it:

```sh
tests/ci/redissource.sh --servers redis --dev target/redissource-dev
. target/redissource-dev/env.sh
cargo test -p hune-source --locked --offline -- --include-ignored rd06
tests/ci/redissource.sh --down target/redissource-dev
```

The name of a test starts with its case id in lower case. The option `--dev` starts the first server of the list, applies the fixture and writes `env.sh` with the variables `HUNE_TEST_RDS_*`. The folder holds passwords, so keep it under `target/`. The program of Hune reads none of these variables. The option `--down` removes the container.

## Release

The release path is the pair of scripts `tests/ci/all.sh` and `tests/ci/release.sh`. The GitHub workflow `release.yaml` makes the same release as an option.

1. Set the version in `Cargo.toml` and add the section `## X.Y.Z - date` to `CHANGELOG.md`.
2. Run `tests/ci/all.sh` on a clean `main`.
3. Run `tests/ci/release-build.sh X.Y.Z` on a machine of each architecture. It builds twice with the profile `release` (fat LTO), checks that the two builds are equal, runs `tests/ci/smoke-binary.sh` on the binary, and makes `dist/hune_X.Y.Z_linux_<arch>.tar.gz`.
4. Run `tests/ci/release.sh X.Y.Z`. It checks the input, makes `SHA256SUMS`, makes a draft release with `gh`, checks it and publishes it. The option `--amd64-only` releases the amd64 archive only.

A release holds binaries and sources. It holds no container image, and no script of the project logs in to a registry or pushes an image. The archive has a `Dockerfile` that you can build on your machine.

## Documents

The Markdown files are the source of the website. After a change to a file in `docs/`, run `python3 -I scripts/build-site.py`. The page `docs/configuration-reference.md` comes from the code: run `hune print-reference --format markdown > docs/configuration-reference.md`. Write in ASD-STE100: `python3 -I tools/ste_lint.py <file>` checks the rules that a tool can check.

The social preview picture `docs/assets/og.png` comes from `docs/assets/og.svg`. After a change to `og.svg`, run `node scripts/make-og-png.mjs`. The script needs Node 22, Google Chrome and Python 3 with Pillow. It uses no network and adds no dependency to the product. Chrome shows the SVG at 1200 by 630 pixels with the font of `tools/font/`, and Pillow reduces the picture to 256 colours.

The picture holds the SHA-256 of `og.svg` in a text chunk. `python3 -I scripts/check-docs.py` stops when the picture and `og.svg` do not agree, or when the size of the picture is not the size of the tags `og:image`. `node scripts/make-og-png.mjs --check` makes the picture again and compares the bytes. The same Chrome and the same Pillow give the same bytes.

## The font files

The page serves the font Inter as two files in `web/fonts/inter/`, split by unicode range. The script `tools/split_font.py` makes them from `tools/font/InterVariable-source.woff2`, the unchanged font. The script needs Python 3, `fontTools` and `brotli`, and no network.

Run `python3 tools/split_font.py` to write the two files. It prints the two `unicode-range` values for `web/css/fonts.css`. Copy them into the file by hand. Run `python3 tools/split_font.py --check` to make sure that the two files and the values in `web/css/fonts.css` are the ones of the script.

To change what the first file holds, edit `FIRST_RANGES` in the script and run the script again. A text that mixes the two files loses the `kerning` between them. So keep in the first file each character that a title can use. The font file is a Modified Version under the SIL Open Font License: see [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md).
