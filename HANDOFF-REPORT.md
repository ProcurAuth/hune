# Handoff report of the lots L5c and L14 (`alert-config3`)

Branch `alert-config3`, from `alert-int` at 4cab78a. Worktree `scratchpad/wt/alert-config3`. Nothing is pushed. Remove this report at the merge: it is not a document of the product.

## What the lots do, by paragraph

| Paragraph | Change |
|---|---|
| 28.2 rules 2 to 4, 11, 12; 29.5 | Two variant rows `channel.plain_http` (Boolean, V only, no default) for the types `portal` and `webhook`, after `base_url` and after `url`. A block of another type with the key gives the mode error of C98. The reference value of both reference blocks is `false`. |
| 29.7 | `base_url` of `portal` and `url` of `webhook` accept `https` or `http` (`url::ChannelScheme`). `telegram` and `discord` keep `https` only. Stage 2 keeps the two URLs for C104 and W36. |
| 29.8 C100, C104 | C100 counts the channels with TLS, and has its third message. C104 follows C103 and copies C5, for each `portal` and `webhook` block in file order. |
| 29.9 W36 | After W35, one line for each plain channel to a host that is not a loopback address, in file order. |
| 29.4, typed configuration | `ChannelKind::Portal { plain_http, .. }` and `ChannelKind::Webhook { plain_http, .. }`. `AlertingEnabled::ca_file` is `None` when no channel uses TLS. |
| 29.11, fixtures | `plain_http = false` in `distributed.hcl`, `read-only.hcl`, `tests/golden/alert/config.hcl` and the two seed copies. `docs/configuration-reference.md` (from `hune print-reference --format markdown`), `docs/reference.html` and `docs/changelog.html` (from `scripts/build-site.py`) are generated. |
| 13.18, 13.19a, 29.12 | `ReadMode::Files`: the mode `Nothing` with no CA file read. `hune check-files --config <path>` in `cli/check_files.rs`: exit codes 0, 1 and 2, nothing on the standard output. |
| 5.19, 5.21, 5.43 | Each `storage.volume` opens read-only, the primary too. `Stores::check_files` (in `hune-store`) lists each fault of 5.43 items 2 to 6. `open_checked` keeps its first fault, and both use the same text functions. |
| 17.10 | `CHANGELOG.md`: the configuration entry names C104, W36 and `plain_http`, and one `Added` line for `check-files`. |

## Tests

New: AL-K16 (6 tests in `config/tests/alerting.rs`), `the_mode_files_of_check_files_reads_no_value_and_no_ca_file` (`config/tests/modes.rs`), `check_files_lists_each_fault_of_the_start_in_the_order_of_13_19a` (`hune-store/tests/stores.rs`), `crates/hune/tests/check_files_cli.rs` (K27: 6 tests, AL-K17: 4 tests), the fixture volume `tests/fixtures/volumes/check-files/good`.

Changed, with no weaker check: AL-K03 (C100 with the TLS count), AL-K04 (W36 after W35) and AL-K05 (the rule text of the webhook URL). Also AL-K07 (the two `plain_http` lines), AL-K15 (`check-files` too), and the CLI parse and usage tests.

All runs used the builder image `hune-builder`. The lot starts no database container.

| Command | Result |
|---|---|
| `cargo test -p hune -p hclconf --locked` | pass: `hclconf` 97, `hune` 1,148 unit tests (64 ignored, as before), each CLI file |
| `cargo test -p hune-store --features conformance --locked` | pass (the PostgreSQL tests stay ignored) |
| `cargo test -p hune-core --test alert_document` (the golden `config.hcl`) | 32 pass |
| `cargo test -p hune --test check_files_cli --test config_modes_cli`, in a container with `--network none` | 10 and 8 pass |
| `cargo clippy -p hclconf -p hune-store -p hune --all-targets -- -D warnings`, and `-p hune-store --features conformance` | clean |
| `cargo fmt -p hclconf -p hune-store -p hune --check` | clean |
| `python3 -I scripts/check-docs.py` | 0 problems |
| `python3 -I tools/ste_lint.py` on `CHANGELOG.md`, `docs/configuration-reference.md` and this report | 0 errors |
| `tests/ci/all.sh --only policy` with the policy words | 42 checks pass, "Configuration reference" too |

Not run: the jobs that need containers or a release build (`api`, `browser`, `image`, `store`, `pgwire` and the others), and the fuzz target `hcl_config`.

## Spec issues

1. 13.19a gives the order of the faults, not the place of the warnings of the ignored entries. The code writes the warnings of 13.15 first. Then each volume gives its fault of 5.21, or its warnings of ignored entries, its file faults and item 3. The warnings come in the byte order of the paths. The faults across the volumes come last.
2. The start text of a file error with an empty JSON pointer has two spaces: `is not valid:  not_unique: ...` (the form `<pointer> <code>: <message>` of 4.37). `check-files` keeps the text of the start.
3. K27 says "in a container with `--network none`". The job `rust` runs `cargo test` in the builder with the network. No CI case runs `check-files` in the image, and a new case of 16.15 needs an id from the owner. The tests prove that no connection reaches `alerting.postgres` with a fake listener.
4. With `alerting.enabled = false`, a read-only volume that holds only alert files gives item 3 of 5.43, as `serve` does.
