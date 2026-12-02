# Handoff report of the branch `alert-channels` (plan row L7)

Branch `alert-channels`, from `alert-leader` (b3df29a), with a merge of `alert-int` at d8e184e (L5c with `plain_http`). Worktree `scratchpad/wt/alert-channels`. Nothing is pushed. The lot adds no crate: `Cargo.toml`, `Cargo.lock` and `deps.lock.txt` do not change. Remove this report at the merge.

## What the lot does, by paragraph

| Paragraph | Code |
|---|---|
| 28.3, 28.4 to 28.8, 28.10, 28.11 | `hune-core/src/alert/message.rs` (pure): the text of 28.3 with its lines, the escape of `discord`, the rule of fit in UTF-16 units, the title of `portal` (forms A and B), the compact body of `webhook`, the bodies of `portal`, `telegram` and `discord`, the subject of RFC 2047, `Date`, `Message-ID` and the message of `email`, and the test texts. The value text is `units::value_text` of L3. `document/canonical.rs` gives `string_text` (4.38 rule 7). |
| 28.9 rule 8 | `message::delivery_text`: the delivery text of a row. |
| 26.3, 26.13 rules 4 and 6 | `Write::StartAttempt` has `body`: the dispatcher puts the frozen text in at the first attempt. `Write::SetSendFacts` sets `last_status`, `remote_code` and `targets`. `finish_attempt_with` takes the waits (the tests scale `NOTIFY_BACKOFF` by 1/100, 32.1 rule 3). |
| 26.13 rules 1, 2, 8; 30.17 | `hune-store/src/postgres/alert_state.rs`: the reads D1 to D7 (due rows in the order of the level, `due_at` and the id, one row for each pair; the inputs of the checks at render; the repeat candidates), the statements of the first attempt, of a retry and of the send facts, and `PgStore::channel_sends` and `channel_last_sends` for the routes of L8. Schema step 4 has each column: the DDL does not change. |
| 26.13, 26.14, 26.10 rule 13 | `hune/src/alerting/dispatch.rs`: `Dispatcher` replaces `NoDispatch` in `alerting::start`. A tick takes the end of each send, runs the repeat timer, reads at most `DISPATCH_BATCH` rows, runs the first transaction (the checks at render of L6a, then the text and attempt 1, or the next attempt of a retry), and starts the sends in `Sends`. `SEND_CONCURRENCY` = 8, and one send for each pair. The send runs the second transaction. The trait `Dispatch` takes `&mut Sends`: the loop of the dispatcher owns it, so the end of the leadership drops the sends in flight. |
| 28.2, 28.4 to 28.7, 28.9 | `alerting/channels/{mod,http}.rs`: one connection for each attempt on `hyper` and `rustls` (`ring`, TLS 1.2 and 1.3, the roots of `alerting.ca_file` only), or no TLS layer for `plain_http = true`. No proxy, no redirect, `CHANNEL_RESPONSE_MAX` for the headers and the body, the deadline `timeout` over the whole attempt, `User-Agent: hune/<version>`, no control character in a header. `interpret` holds the table of 28.9 rule 2 and the remote codes of rule 7. |
| 28.8, 33.2 | `alerting/channels/smtp.rs` (about 330 lines of code): implicit TLS or `STARTTLS`, the commands of rule 3 only, the line rules of RFC 5321 and RFC 4954, a reply bound of `CHANNEL_RESPONSE_MAX`, the dot rule, no command across the start of TLS, no `STARTTLS` gives `tls` and no other command, `QUIT` never changes the result. It needs the review of T189. |
| 28.10 | `dispatch::ChannelTests`: one attempt, the key `hune-test-<UUID v7>`, `TEST_MIN_SPACING` on `mono()` for each channel, the events with `kind` = `test`, `hune_alert_channel_tests_total`. The route of 30.17 and the permits of `MAX_INFLIGHT_CHANNEL_TESTS` belong to L8. |
| 26.19, 26.20 | `notification.sent`, `notification.failed` (level `error` and `final` for the last attempt), `hune_alert_notifications_total`, `hune_alert_notification_duration_seconds`. No event holds a URL, a key, a text or a series key. |

## Tests

All runs used the image `hune-builder`, and one container of PostgreSQL (`hune-test-pg-l7-alert-channels`): 18.4, then 15. It is removed now.

| Test | Result |
|---|---|
| `hune-core` `alert_messages`: AL-N01 to AL-N22 (27 cases of `tests/golden/alert/AL-N-messages.json`), the ids against 28.12, AL-C11 (fit at the limit, one unit more, a character outside the BMP, the escape), AL-C12 (1,458 units) | pass |
| Unit tests of `message`, `channels`, `http`, `smtp` (date, subject words, labels, delivery texts, the table of 28.9 rule 2, depth 1,000, line rules, dot rule, enhanced codes) | pass |
| `server::tests::alerting_channels` with the fake servers of `fake_channels.rs`: AL-C01 to AL-C06, AL-C08, AL-C09, AL-C14, AL-C17 | 12 pass |
| `alerting_dispatch` on PostgreSQL 15 and 18: AL-C07 (6 attempts at the waits, the same bytes and key), AL-C10 and AL-C15 (the send facts, the delivery texts, no secret in the logs or `/metrics`, no send again after a new leader), AL-C16 with a silence and a final status, the repeat timer, AL-T13 (a crash after the first transaction and after the send) | 5 pass |
| `pg_alert_state` on PostgreSQL 15 and 18: AL-T15 (new), AL-T18 with the read of the sends of a channel, and the tests of L6b | 9 pass |
| `alerting_pg` (the tests of L6b) with the real dispatcher | 18 pass on 15. On 18, AL-P01 failed in 2 of 3 runs (item 14 below) |
| `cargo test -p hune` (no database) | 1,167 unit tests and each CLI file pass |
| `cargo test -p hune-core -p hune-store --features conformance --no-fail-fast` | 2,142 pass. One timing test of `sql::values` failed at a load average of 50 and passes alone |
| `cargo clippy -p hune -p hune-store -p hune-core --all-targets --features hune-store/conformance -D warnings`, `cargo fmt --check` | clean |
| `tests/ci/all.sh --only policy` with the policy words, `tools/ste_lint.py`, `scripts/check-docs.py` | ok (check-docs names this report only) |

The vector file comes from `scratchpad/lots/l7-tools/gen_al_n.py`. It computes the cells of AL-N12, AL-N13, AL-N17 and AL-N19 with code apart from the renderer. The Rust renderer passed all 27 cases at the first run.

Not run: the compose project `fake-channels` of 32.7, which is not in the repository. Also not run: AL-C06 with `SSL_CERT_FILE`, AL-C13 (hostile labels from ClickHouse), and the jobs `browser`, `api` and `load`.

## Spec issues

1. 28.5 `series[].labels`: 26.3 keeps the series key only, and a key has no escape (24.6). `message::labels_of` splits the key at `, ` and at the first `=`. A part whose name is not above the name before it goes on the value. A value with `, name=` or a name with `=` gives another label set.
2. 26.4 rule 11 says that `body` holds "the frozen text". The code keeps the title for `portal` and the JSON body for `webhook`. It keeps the text of 28.3 for `telegram` and `email`, and the escaped text for `discord`. The message of `email` comes again from `body`, `first_attempt_at`, the row id, `from` and `to`. A change of `from` or `to` between two attempts changes its bytes.
3. 28.3 rule 16 gives the title of a deleted alert, not its folder and its unit. A deleted file of a volume has no version: the webhook body then has `"folder": null`, and the value text uses the unit `none`.
4. 28.8 rule 5 does not give the form of `To`. The code puts each address after the first on its own folded line. Reason: 16 addresses of 254 bytes pass the line limit of RFC 5322.
5. A crash after the send of attempt 6 leaves a row with 6 attempts and no result. The CHECK of 26.3 refuses attempt 7. The code ends it `failed` with the class `timeout` and `final_failure` = false.
6. 26.13 checks an unknown channel at the render only. A retry whose channel left the file ends `failed` with `unknown_channel` and `final_failure` = true. It keeps its attempts.
7. 28.9 rule 2 does not name a 2xx that is not a success of the type (for example `202` of `portal`). The code gives the class `status`, final. A `201` of `portal` with no integer `targets` from 0 to 1,000,000 is `protocol` (a body without the form of the type).
8. The delivery text needs the type of the channel (`status` or `SMTP`), and the row has no column for it. L8 reads the type from the file. A channel that left the file shows `status`.
9. The label `channel` of `hune_alert_notifications_total` holds the name of a row whose channel left the file (`unknown_channel`). That name is not a block of the file (T186).
10. After a reply that ends the attempt, the client sends `QUIT` (a command of rule 3). After the `220` to `STARTTLS`, bytes that came with the reply give `protocol` and no other command. Without `STARTTLS` in the reply to `EHLO`, the client sends nothing more (rule 1).
11. 28.9 rule 7 reads `error_code` of Telegram for a `rejected` answer only. A 4xx or 5xx status of Telegram keeps no remote code.
12. The event of a test send: 26.19 gives no value of `incident`, `message` and `step` for a test. The code writes `null`.
13. A transaction of the dispatcher that fails with the class `22` or `23` adds 1 to `hune_alert_state_write_failures_total`. 26.19 has no event for it, so the code writes none.
14. Not of this lot: an assertion of AL-P01 (L6b) fails in about half of the runs. It says "the second run after the start comes 500 ms or more after the first". The first run after a restart is overdue and runs at once. The next run is the next time of the grid after its end (26.11 rules 6 and 8). Thus the gap is any value from 0 to `every`. The test is not changed.

## For the lead

- Changes outside the files of the lot: the trait `Dispatch` (`alerting/mod.rs`), the loop of the dispatcher (`leader.rs`) and `Timing::notify_backoff`. Also `pub(super)` on three items of `write.rs` and on the helpers of `alerting_pg.rs`. The test fixture of L6b had a channel with TLS and no CA file (C100). It now has a plain channel on `127.0.0.1:9`, and a window of 300 s, so the rows of those tests never come due. The harness timing has the waits / 100. The L6a harness takes the two new writes.
- L8: `dispatch::ChannelTests::new(keys)` at start, then `send(&state, keys, name, wall())` for `POST /api/channels/{name}/test`. `PgStore::channel_sends` and `channel_last_sends` with `MAX_CHANNEL_SENDS` and `MAX_ROWS_EXAMINED`, and `message::delivery_text`. The items of `ChannelTests` have `#[allow(dead_code)]` until the route uses them.
- `CHANGELOG.md`: one `Added` line for the channels, and the line of the leader no longer says "sends no message yet".
