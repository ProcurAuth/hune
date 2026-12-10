#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `timing` (16.17): the tests that a measured time decides, one part at a time, on a quiet host.
# Use: tests/ci/timing.sh [--local]
#   (default) runs the front-end timing tests in a container (as the job `frontend`) and the Rust timing tests in the
#             builder image of 17.2.
#   --local   runs the same commands on the host, with no Docker.
# The front-end timing tests are the tests with the title prefix `[timing] ` (tests/frontend/timing.mjs). The command is
#   node --test --test-reporter=tap --test-name-pattern='\[timing\]' --test-concurrency=1 --max-semi-space-size=128 --min-semi-space-size=128 tests/frontend/*.test.mjs
# The Rust timing tests are the tests with `timing_` in their name. The command is
#   cargo test --workspace --locked timing_ -- --test-threads=1
# The jobs `frontend` and `rust` skip these tests, so a busy host cannot fail them. tests/ci/all.sh starts this job when
# every other job except `image` has ended. A run of the job on a busy host proves nothing about a time budget.
# The job fails when a part runs no test, because then a rename has made the name filter empty.
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init "$@"

out_fe=$(mktemp)
out_rs=$(mktemp)
trap 'rm -f "$out_fe" "$out_rs"' EXIT INT TERM
failed=

# check_part NAME RC PATTERN : tell the result of a part. It fails when the part ran no test.
check_part() {
    cp_name=$1
    cp_rc=$2
    cp_ran=$3
    if [ "$cp_rc" -ne 0 ]; then
        echo "timing: the $cp_name part FAILED (exit code $cp_rc)" >&2
        failed="$failed $cp_name"
    elif [ "$cp_ran" -eq 0 ]; then
        echo "timing: the $cp_name part ran no test: the name filter matches nothing" >&2
        failed="$failed $cp_name"
    else
        echo "timing: the $cp_name part ran $cp_ran tests"
    fi
}

# The parts run one after the other, never at the same time: a second process on the host makes a time budget fail.
# The young generation of V8 is large, so that the garbage collector does not step in at the size of a test input. A step
# at one size gives a false jump of the time, and the checks of a linear time compare the times of four sizes.
NODE_GC_FLAGS='--max-semi-space-size=128 --min-semi-space-size=128'
rc_fe=0
rc_rs=0
ci_node_test --test-reporter=tap --test-name-pattern='\[timing\]' --test-concurrency=1 $NODE_GC_FLAGS >"$out_fe" 2>&1 || rc_fe=$?
in_builder cargo test --workspace --locked timing_ -- --test-threads=1 >"$out_rs" 2>&1 || rc_rs=$?

cat "$out_fe"
ran=$(grep -c '^ok [0-9]* - \[timing\] ' "$out_fe" || true)
check_part frontend "$rc_fe" "${ran:-0}"

cat "$out_rs"
ran=$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' "$out_rs" | awk '{ n += $1 } END { print n + 0 }')
check_part rust "$rc_rs" "${ran:-0}"

[ -z "$failed" ] || {
    echo "timing: FAILED:$failed" >&2
    exit 1
}
echo "timing: ok"
