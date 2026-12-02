# Handoff report: branch `spec-volume`

Branch `spec-volume`, from `alert-int` at 9c8425b. Docs only: no code, no test file, no configuration file. Nothing is pushed.

## The change

The owner decision of 2026-12-02 reverses 33.4. A file with `storage.read_only = true` now runs the alert files of its volumes.

| Paragraph | Change |
|---|---|
| 22.11, 25.14 rules 10 to 13 | The read-only rule. The effects of a change of a file: `move` is new, a new leader applies `delete` to a run row with no alert, and an invalid file keeps its last valid content. |
| 26.1a (new) | The state database: one Hune database for each file, one schema, the schema work of D20 in the leader loop, the window read on the lock session. |
| 26.7 to 26.19 | The lock session and the pool use the state database. The pause reason `schema_waiting`. The field `block` of `store.schema.*`. |
| 27.2, 27.5, 27.17, 27.18 | `alert.write` only with a PostgreSQL primary store. |
| 29.3, 29.4a (new), 29.6 to 29.12 | The block `alerting.postgres`, C90 with one message, C101 to C103, W30 with two messages, W34, W35, the read-only example. |
| 30.1, 30a.6, 30a.19, 30a.21 | The state database; Silence on a read-only group; the Dry run tooltip of a deployment with no primary store. |
| 31 | T158, T159, T166 changed; T190 to T192 added. The threat block is T150 to T199. |
| 32 | AL-P21 to AL-P24, AL-T19, AL-A27, AL-X20, AL-K14, AL-K15, B794; AL-K03, AL-K04, AL-X16 and B712 changed. |
| 33 | 33.4 decided; 33.6 and 33.17 changed; 33.29 and 33.30 added. |

The other documents: `docs/01`, `docs/02`, `docs/05`, `docs/06`, `docs/08`, `README.md`, `docs/CONFIGURATION.md`, `docs/OPERATIONS.md`, `docs/ACCESS.md`, `docs/ARCHITECTURE.md`, and the site pages.

## Checks

| Check | Result |
|---|---|
| `python3 -I tools/ste_lint.py` on each changed file | 0 errors |
| `python3 scripts/check-docs.py` | 0 problems |
| `python3 -I scripts/build-site.py` | 10 pages written, committed |
| `sh tests/ci/all.sh --only policy` with the policy words | 42 checks ok |

## Not done

- `docs/configuration-reference.md` is generated from the code. It still has the old text of C90. Lot L5 makes it again.
- `CHANGELOG.md` has no line for this change. The lots of the code add it.

## Spec issues

1. The request asks for a separate command for the schema work. The current rule D20 (0.4.0) runs the schema work in `serve`, and `migrate-store` is gone. The text follows D20. The Home policy has no Jobs and no initContainers, which fits D20.
2. 30a.6 said "no action" for a read-only group, against 27.15a and 30a.17. The text now keeps Silence.
3. 33.4 names the earlier decision, as the request asks. The owner rule "the tree tells no history" can want it removed before the release.
4. A channel of the type `portal` needs `https` (28.2). The portal has no TLS, so Hune reaches it through the HTTPS route of the edge.
