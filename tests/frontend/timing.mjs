// SPDX-License-Identifier: MIT OR Apache-2.0
// The mark of a timing test (16.17, job `timing`): a test whose result depends on a measured time.
// `timingTest` is `test` with the title prefix `[timing] `. The job `frontend` skips these tests and the job `timing` runs
// them alone, one at a time, on a quiet host: `node --test --test-name-pattern='\[timing\]' --test-concurrency=1`.
// The assertions and the budgets are the same in both modes: only the place where the test runs changes.
import test from "node:test";

export const TIMING_PREFIX = "[timing] ";

/**
 * Register a timing test. The arguments are those of `test(name, options, fn)`: the options are optional.
 * @param {string} name The title, with no prefix.
 * @param {object|Function} optionsOrFn The options of the test, or the function of the test.
 * @param {Function} [fn] The function of the test, when the options come before it.
 */
export function timingTest(name, optionsOrFn, fn) {
  const title = `${TIMING_PREFIX}${name}`;
  return typeof optionsOrFn === "function" ? test(title, optionsOrFn) : test(title, optionsOrFn, fn);
}
