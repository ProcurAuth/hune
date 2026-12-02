# Handoff report of lot L5 (`alert-config`)

Branch `alert-config`, from `alert-spec` (941675c). Worktree `scratchpad/wt/alert-config`. Nothing is pushed.

## What the lot does, by paragraph

| Paragraph | Change |
|---|---|
| 29.1, 29.3 | The block `alerting` is necessary (count 1). The labelled block `channel "<name>"` has 0 to 64 blocks and is forbidden with `alerting.enabled = false`. |
| 29.4 | The 16 keys of `alerting`, with their ranges. Each key except `enabled` and `ca_file` is necessary with `enabled = true` and forbidden with `false`. `ca_file` is optional for the engine and C100 decides. |
| 29.5, 29.6 | The 21 rows of `channel`. `type` is a local mode key. `base_url` and `user` have one variant for each type that uses them. The secrets accept E and F only. `user` of `email` accepts V, E and F. |
| 29.7 | The checks of stage 2: `public_url`, the label of a channel, the URLs of a channel (a secret URL shows `(value hidden)`), `chat_id`, `api_key`, `group`, `header_name`, `header_value`, `smtp_host`, `from`, `to`. |
| 29.8 | C90 to C96, C99 and C100 in stage 3 (`config/rules.rs`), with the messages of 29.8. C97 and C98 are mode errors of the engine in stage 1. |
| 29.9 | W30 after W1. W31, W32 and W33 after W19. |
| 29.10 | `print-config` and the start log: the block `alerting` after each block, then the `channel` blocks in file order, each with the keys of its type. |
| 29.11, E342 to E344 | The reference files of 13.16 and 13.17 come from the key table (reference blocks of the engine). `docs/configuration-reference.md` and `docs/reference.html` are generated. |
| 29.12 | `health` and the store commands read no E or F value of a channel and no CA file of the channels. Each mode checks the values of the file of the two blocks, and runs C90 to C100. |
| E383 to E394 | The block `alerting { enabled = false }` in the deploy files, the demo, `tests/api/authzen.hcl`, `tests/conformance/config.hcl`, the two process tests of `hune-source` and `tests/tools/test_to_grafana.py`. The fixtures of 13.16, 13.17 and 13.20. |
| AL-K13 | The four seeds of `fuzz/corpus/hcl_config/` that copy a file are copies again. |
| 17.10 | `CHANGELOG.md`: a new section `## Unreleased` with a `BREAKING:` line and an `Added` line. |

The typed configuration has `Config::alerting` (`AlertingConfig`, `AlertingEnabled`, `ChannelConfig`, `ChannelKind`, `PortalRecipient`, `SmtpTls`). No code reads it yet. The alert runtime is not in this lot.

### The engine change in `hclconf`

The plan permits `crates/hclconf/` only for a new value kind. The lot adds no value kind, but it needs four rules of the engine:

1. A local mode key: a term on a key of the same labelled block (`channel.type`). The mode error names the key with its label: ``not permitted when `channel "x".type` is "telegram"; the key is only for `channel "x".type` = "email"``.
2. Variants: two keys of one block with one path, each with a local term on the same mode key and another value. The mode key chooses the variant before the check of the value (29.5: "the engine checks the value against that row only").
3. A mode on a labelled block: `alerting.enabled = false` forbids each `channel` block (C97).
4. Reference blocks: a labelled block at the top can give several blocks of a reference file, with their own values. The reference document shows `"<name>"` and the text of a variant, for example ``(type `telegram`)``.

The tests are in `crates/hclconf/tests/local_modes.rs`. The old engine tests pass unchanged.

## Tests

All runs in the builder image (`hune-builder`).

| Command | Result |
|---|---|
| `cargo test -p hclconf` | 97 pass, 12 of them new |
| `cargo test -p hune` | 1121 unit tests and each CLI file pass; the DB and broker tests are ignored as before |
| `cargo test -p hune-source` | pass; the container tests are ignored as before (the two process tests of E392 and E393 need a broker) |
| `cargo clippy -p hclconf -p hune -p hune-source --all-targets -- -D warnings` | clean |
| `cargo fmt -p hclconf -p hune -p hune-source --check` | clean |
| `tools/ste_lint.py` on the reference and `CHANGELOG.md`, `scripts/check-docs.py` | 0 problems |
| `tests/ci/all.sh --only policy` (with the word list) | all checks pass, "Configuration reference" too |

New tests: `config/tests/alerting.rs` has 18 tests (AL-K01 to AL-K08, AL-K11 to AL-K13). `config_cli.rs` has `al_k07_...` and `al_k02_...`. Its test K14 now runs with the alert module on, a channel of each HTTP type and the `_env` keys of the channels. The loops K01 of `config/tests.rs` take each new key (ranges, lengths, enums).

Changed tests, with no weaker check: the helper `split_clickhouse` of `config/tests.rs` splits a reference file at its block `clickhouse`. Thus the block `alerting` stays once in a file of many source blocks. Two tests turn the module off (`alerting_off`). In them, C90 (a volume as the primary store) or C96 (a bad `server.base_path`) is now an error that the test is not about.

`tests/browser/lib/env.mjs`: the match of the block `clickhouse "prod"` was greedy, so the copy `zdown` took the block `alerting` too. The match now stops at the end of the block. I checked the regex with node; I did not run the browser job.

## What I did not run

- The jobs `browser`, `load`, `api`, `image`, `conformance`, `kafkasource`, `redissource`, `pgwire` (they need containers or a release build). The configuration files of these jobs have the block.
- AL-K10 (job `api`, a send through a channel): it needs the dispatcher of L7. K14 covers the `print-config` part.
- The fuzz target `hcl_config`. Its source includes `keys.rs` with `#[path]`, and `keys.rs` already uses `super::geomap::MAX_ZOOM_BOUND` at `alert-spec`, so the target does not build before this lot either.
- `tests/tools/test_to_grafana.py`: 11 round trip tests fail before and after the lot (its HCL has `storage.backend` of an old schema). No CI script runs it. E394 is applied.

## Spec issues

1. E344 is not the output of the code. These cells of the generated reference differ:
   - In E344, the row `channel "<name>".type` has the description of `smtp_port`.
   - The reference column of the code writes `absent (local), ... (distributed)`, and lists the values of the three reference blocks.
   - `max_series` and `max_series_listed` take the text of 29.4. E344 gives other numbers (64 KiB, "one series row").
   - `label` is `a text of 1 to 240 bytes`, with the check of 1 to 60 characters in stage 2, as the label of a source.
   - `user (type portal)` shows `absent`.
2. E342 adds two sentences to a paragraph of five: the STE lint refuses 7 sentences (PARA). The two sentences are a paragraph of their own.
3. 13.18 says that `health` runs each check of the values that it reads, and reads the CA files. 29.12 and AL-K11 say that the commands read no CA file of the channels. The code follows 29.12 for `alerting.ca_file` only. 13.18 also says that the store commands check 13.13 for `storage` only; 29.12 says that they check 29.7 for the values of the file. The code follows 29.12.
4. The address rule of 29.7 does not refuse an empty text before `@` (`@b.example` has 3 bytes and one `@`). The code refuses it (closed behaviour).
5. C100 gives an example with 3 blocks only. The code writes `1 block` for one block and `<n> blocks` for more.
6. The message of W31 starts with `alerting.max_cells:` and the key of W31 is `alerting.max_cells`, so `check-config` writes `warning: alerting.max_cells: alerting.max_cells: the cells ...`. The code follows the text of 29.9.
7. AL-K13 names the seeds of `fuzz/corpus/hcl_config/`; DOC-EDITS ("Edits that the writers proposed and that I did not keep") keeps them out. The code follows AL-K13: the four seeds are copies of their files again, and a test checks it.
8. Not of this lot: the example of 13.20 in `docs/06-configuration-operation.md` has no lines `server.history` and `server.export`, but `tests/fixtures/config/local.print-config.txt` has them (drift at `alert-spec`).

## For the lead

- `serve` starts with `alerting.enabled = true` and runs nothing of the module until L6b merges. Decide if the start must refuse `true` until then (the specification has no such rule, so I added none).
- `CHANGELOG.md` has a new section `## Unreleased`. The other lots will add their lines there too.
- Merge points: `crates/hune/src/config/{keys,mod,rules,stage2,typed,url,render}.rs`, `crates/hclconf/src/{check,schema,reference,lib}.rs`, `crates/hune/src/server/tests/harness.rs` (one line: `alerting: AlertingConfig::Disabled`).
