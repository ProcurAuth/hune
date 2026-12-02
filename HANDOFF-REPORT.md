# Handoff report: branch `spec-subpath`

Branch `spec-subpath`, from `alert-int` at 4cab78a. Docs only: no code, no test file, no configuration file. Nothing is pushed. Remove this report at the merge: it is not a document of the product.

## The requirement of the owner (2026-12-02)

Each ProcurAuth service works under a path prefix with no prefix in its configuration. One Hune can be under `/hune/` and `/grafana/` at the same time.

## The model

| Rule | Paragraphs |
|---|---|
| No key `server.base_path`, no C96. Hune serves from `/`. The proxy removes the prefix. Two or more prefixes for one Hune. | 6.1, 13.8, 13.14, 29.4, 29.8, D63, CHANGELOG |
| The shell has `<base href="R">`, with `R` from the depth of the request path: `./`, `../`, `../../`. The 404 shell too. | 6.25, 9.3, 9.6 |
| `main.js` pins the base to `document.baseURI` before the first history entry. Each history entry stays under the prefix. | 9.5, 9.6 |
| No redirect, no cookie, no `X-Forwarded-Prefix`. The create `Location` is `dashboards/<uid>` or `alerts/<uid>`, relative to the request. | 6.1, 6.2, 6.4, 30.5 |
| `alerting.public_url` is the one absolute URL. | 6.1, 29.4 |
| A document link can start with `./`. `.//` and `./\` are refused. | 4.5a, 4.23, 9.18, 9.19b |
| Importer: `--link-prefix <old>`, links to `./d/<uid>`, maps with no prefix and keys `~^<uid>$`, only changed uids, report v2. `/grafana/` leads to Hune from T. | 15.2, 15.11, 15.15, 15.17 |
| Proxy rules and nginx with two prefixes. The action document is at the root of Hune. | 11.7, 12.5, 12.6, 12.6a, OPERATIONS.md |
| Tests: A31, B26, I11 rewritten. B573 (history, also Firefox), K28 and a static front rule are new. B786 for the alerts page. | 16.5, 16.8, 16.10, 16.13, B786 |
| The choices that the owner did not set. | 19.43 |

## Checks

- `python3 tools/ste_lint.py`: 0 errors on each changed file.
- `python3 -I scripts/check-docs.py`: 0 problems. `python3 -I scripts/build-site.py --check`: current.
- The policy job: see the log `lots/spec-subpath-policy.log`.

## Not done here (code lot L15 `subpath`)

`docs/configuration-reference.md` and `docs/reference.html` still have the key: the code lot regenerates them (K13). `tests/browser/README.md` describes the runner of today. The plan is `lots/PLAN-DELTA-subpath.md`.
