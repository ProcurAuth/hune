// SPDX-License-Identifier: MIT OR Apache-2.0
// FE-161: the text of an error with `part`, and the line of the keys (9.22b, rules 3 and 10; 7.97).
import test from "node:test";
import assert from "node:assert/strict";
import { badgeText, firstError, partMessage, partOf } from "../../web/js/queries.js";
import { lookupLine } from "../../web/js/editor/query_ops.js";

// An error as the API client gives it: `part` is an extra member (6.8).
const apiError = (message, part, code = "sql_invalid") => Object.assign(new Error(message), { status: 422, code, retryable: false, extra: part === undefined ? {} : { part }, requestId: "r1" });
const slot = (ref, error) => ({ ref, state: "error", frame: null, error });

test("FE-161 an error with part = lookup gets the prefix \"Lookup: \" in a panel with one query", () => {
  const error = firstError([slot("A", apiError("Unknown column x.", "lookup"))], false);
  assert.equal(error.message, "Lookup: Unknown column x.");
  assert.equal(error.code, "sql_invalid");
  assert.equal(error.status, 422);
  assert.equal(partOf(error), "lookup", "the wrapped error keeps its part");
});

test("FE-161 with extra queries the prefix of the query comes first: \"Query B: Lookup: <message>\"", () => {
  const error = firstError([slot("A", apiError("a", "query")), slot("B", apiError("Unknown column x.", "lookup"))], true);
  assert.equal(error.message, "Query A: a", "the first failed slot is A");
  const only = firstError([{ ref: "A", state: "ready", frame: {}, error: null }, slot("B", apiError("Unknown column x.", "lookup"))], true);
  assert.equal(only.message, "Query B: Lookup: Unknown column x.");
});

test("FE-161 an error with part = query or with no part keeps its text", () => {
  for (const part of ["query", undefined, "other", 7, null]) {
    const e = apiError("Boom.", part);
    assert.equal(partMessage(e), "Boom.", String(part));
    assert.equal(firstError([slot("A", e)], false), e, "the same error object, as before");
    assert.equal(firstError([slot("B", e)], true).message, "Query B: Boom.");
  }
  // The part can also be a member of the error itself.
  assert.equal(partOf({ part: "lookup" }), "lookup");
  assert.equal(partOf(null), null);
});

test("FE-161 the line of the badge has the prefix in the message", () => {
  const slots = [slot("A", apiError("a", "query", "query_error")), slot("B", apiError("Unknown column x.", "lookup")), slot("C", apiError("c", undefined, "forbidden"))];
  assert.equal(badgeText(slots), "Error:\nQuery A: query_error: a\nQuery B: sql_invalid: Lookup: Unknown column x.\nQuery C: forbidden: c");
});

test("FE-161 the line of the keys: a frame with the member lookup, a frame without it, and no frame", () => {
  assert.equal(lookupLine({ rows: 3, lookup: { query_id: "q", keys: 10, rows: 7, stats: {} } }), "Lookup: matched 7 of 10 keys.");
  assert.equal(lookupLine({ rows: 3, lookup: { keys: 1, rows: 0 } }), "Lookup: matched 0 of 1 keys.");
  assert.equal(lookupLine({ rows: 0, columns: [] }), "Lookup: the query gave no key.");
  assert.equal(lookupLine(null), "", "empty before the first preview and after an error");
  assert.equal(lookupLine(undefined), "");
  assert.equal(lookupLine({ lookup: { keys: "3", rows: 1 } }), "", "a member that is not read says nothing");
  assert.equal(lookupLine({ lookup: null }), "");
});
