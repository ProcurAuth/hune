# Handoff report: branch `spec-plain`

Branch `spec-plain`, from `alert-int` at 0d03c5f. Docs only: no code, no test file and no configuration file. Nothing is pushed. Remove this report at the merge: it is not a document of the product.

## The two decisions of the owner (2026-12-02)

| Decision | Paragraphs |
|---|---|
| A channel of the type `portal` or `webhook` can use plain HTTP with the key `plain_http`. The key has no default. `telegram` and `discord` have no such key, and `email` keeps TLS. | 21.6, 28.2 rules 2 to 4, 11 and 12, 28.4, 28.5, 29.3, 29.4, 29.5, 29.7, 29.11, 33.31; `docs/06` 13.13, 13.17, 13.23 |
| C104 (as C5): the scheme of the URL agrees with `plain_http`. C100: `alerting.ca_file` exists exactly when the file has a channel with TLS. A third message refuses a CA file when each channel uses plain HTTP. | 29.8; `docs/06` 13.14 |
| W36: `plain_http = true` for a host that is not a loopback address. | 29.9; `docs/06` 13.15 |
| T193: the key and the messages in clear text on the private network. T178, T181, 31.3 and 12.14 name it. | 31; `docs/05` 12.4, 12.14; `SECURITY-MODEL.md` |
| The command `hune check-files --config <path>`. It reads the volumes with the readers of the start and runs the class S checks of the dashboards and of the alert files. It reads no secret and no CA file, writes nothing and uses no network. | `docs/06` 13.18, 13.19a; `docs/01` 3.1; `docs/02` 5.19, 5.22; 22.11, 29.12, T158, 33.17, 33.30 |
| Tests | AL-C17, AL-K16, AL-K17, K27 (new); AL-K03, AL-K04, AL-K15 (changed) |
| Operator documents | `OPERATIONS.md`, `CONFIGURATION.md` |

The plan delta for the code lots is `scratchpad/lots/PLAN-DELTA-plain.md`: L5c (configuration), L7 (channel clients), L8 (the page route `GET /alerts` and its preload list) and the new lot L14 (`check-files`). `scratchpad/lots/HOME-ALERTING.md` has the portal channel in plain HTTP and the check before a deploy.

## Checks

| Check | Result |
|---|---|
| `python3 -I tools/ste_lint.py` on each changed file | 0 errors |
| `python3 -I scripts/check-docs.py` | 0 problems |
| `python3 -I scripts/build-site.py` | 9 pages written, committed |
| `tests/ci/policy.sh` with the word list, in Docker | 42 checks pass, "Configuration reference" too |

## Not done

- `docs/configuration-reference.md` comes from the code. Lot L5c makes it again with the rows of `plain_http` and the new text of `alerting.ca_file`.
- `CHANGELOG.md` has no line for this change. The code lots add it.

## Spec issues

1. `check-files` runs the class S checks only, as the owner asked. A class C fault passes the command, and it opens the `error` incident at the first run. 33.30 keeps this point open.
2. `check-files` reads no CA file, so a CI job needs no certificate. The mode of `health` reads the CA files of the file in the code. The command thus needs its own read mode.
3. W36 warns only for a host that is not a loopback address, as the owner asked. W3 of the PDP warns for each host.
4. The example host of a portal in plain HTTP in 29.11 is a neutral name. The homelab name is only in `HOME-ALERTING.md`.
