# Handoff report: lot L15 `subpath`

Branch `subpath`, from `alert-int` at aa130a4. Nothing is pushed. Remove this report at the merge: it is not a
document of the product.

## What the lot does, by paragraph

| Paragraphs | Change |
|---|---|
| 6.1, 13.8, 13.14, 29.4, 29.8, K28 | The key `server.base_path`, its rule and the check C96 are removed. The attribute is now unknown. The description of `alerting.public_url` follows 29.4. The reference, `print-config`, the fixtures, the seeds, the deploy and example files, and the config texts of the tests have no `base_path`. |
| 6.1, 6.28 | The router takes the path after the first `/` (`route::relative`). A path with no `/` gives `404 not_found`. |
| 6.25, 9.3, 9.6 | The shell has `<base href="{{base}}">`. The server keeps each shell as head and tail and joins `R` of the depth of the request (`web_assets::base_of`, `Shell::page`), also for the shell with the status 404. `HEAD` gives the `Content-Length` of its `GET`. |
| 6.4 | The `Location` of `POST /api/dashboards` is `dashboards/<uid>`. The old `api/dashboards/<uid>` resolved to `/api/api/dashboards/<uid>`. `POST /api/alerts` already gave `alerts/<uid>`. |
| 9.6 step 2, 9.1, 4.23, 9.19b | `main.js` pins `<base>` to `document.baseURI` before the first history entry. `links.js`, `markdown.js`, the editor check, `is_valid_url_prefix` and the importer accept `./` and refuse `.//` and `./\`. |
| 15.2, 15.11, 15.17 | `--link-prefix <old>` (the form `<old>=<new>` gives exit 2). Links become `./d/<uid>`. The maps hold no prefix, a line only for a changed uid, keys `~^<uid>$`, relative short targets. `--nginx-map` needs no `--link-prefix`. `report_version` 2. |
| 12.6a, 16.10, 32.17 | The browser harness: `lib/strip_proxy.mjs`, `lib/prefix.mjs`, cases B26, B573 and B786 in `cases/prefix.mjs`. |
| 19.43 | Closed with the decisions of the owner of 2026-12-02. |

## Tests

- `cargo test -p hune -p hclconf -p hune-core` (no PostgreSQL job): all pass. `cargo test -p hune-grafana`: all pass.
  The two tests of `config_modes_cli` that failed in the first run passed after the fix of their option.
- K28: `k28_no_key_sets_a_path_prefix` and `k28_the_public_url_with_a_path_needs_no_other_key`.
- A31: `a31_hune_has_no_path_prefix`. The harness also refuses each 3xx answer and each `Set-Cookie` of the suite.
- The depth table: `the_base_is_the_relative_path_from_the_depth_of_the_request` and
  `each_shell_has_the_base_of_the_depth_of_the_request`. The router: `routing_starts_at_the_root`.
- The `Location` bug: `a04_create_and_exists` expects `dashboards/created`, so it fails on the old code.
- The `./` vectors of `url_prefix` and of the importer. I11: `links_and_the_nginx_map`, the CLI cases and the nginx step.
- `cargo clippy -p hune -p hune-core -p hune-grafana -p hclconf --all-targets -- -D warnings` and `cargo fmt --check`: clean.
- Front suite in the pinned Node image: 3125 tests, 1 timing failure (FE-75) under load. FE-75 passed alone.
- `tests/ci/nginx-maps.sh` (I11, nginx 1.28 with no network): 11 requests ok.
- Browser, Chrome: B26, B573, B786 ok. 23 cases that touch paths: 23 ok.
  These are B01 to B03, B14, B15, B23 to B25, B27, B58, B59, B65, B76 to B78, B88, B102 to B104, B211, B272, B412, B413.
- Browser, Firefox 153 ESR: B26, B573 and B786 ok.
- `check-docs`, `build-site --check` and the STE lint of the changed documents: 0 problems.
- The policy job (`tests/ci/all.sh --only policy` with the word list): ok.
- Not run: the PostgreSQL jobs, thus AL-A02 (`Location: alerts/<uid>`) and `pg_cli` with the new option.
  Also not run: the process tests of `hune-source` (only their configuration text changed),
  `tests/tools/test_to_grafana.py`, the full browser suite and WebKit.

Page budget (9.30): the page measure grows by 465 bytes (1,526,942 of 1,530,880). The static closure grows by
465 bytes (823,404 of 827,392). The alert pages grow by 160 bytes.

## Spec issues

1. 10.3a: the editor error "The URL must start with /, ?, #, http:// or https://." does not name
   `./`, which 4.23 rule 2 permits. The code keeps the text of the spec.
2. The ranges "C90 to C104" (docs/09 lines 79, 4310 and 5862, and the CHANGELOG) still include the removed C96.
3. 15.17 gives the items of a uid or a short uid outside `[A-Za-z0-9_-]` and of a short link to another page with no
   condition. The maps now need no option, so these items come in each run, also with no `--nginx-map`. Before,
   they came only with `--link-prefix`. A run with no map now must accept them. The test export of one dashboard
   has no `short-urls.json` for this reason.
4. I11 names the uids `ABC` and `abc`. The golden export has no such pair. The nginx step checks the same rule with
   the changed uid `Mixed_Case_Uid` against `mixed_case_uid` and `MIXED_CASE_UID`, which reach Hune.
5. 9.6 step 2 puts the pin before the read of the boot block. `config.js` reads the boot block when the module
   loads, before the body of `main.js`. The read does not use the base, so the order has no effect.
