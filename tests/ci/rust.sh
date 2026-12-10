#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `rust` (16.17): the tests of the workspace, in groups that run at the same time.
# Use: tests/ci/rust.sh [--local] [--with-timing]
#   (default) runs cargo in the builder image of 17.2.
#   --local   runs the same commands on the host, with no Docker.
#   --with-timing  also runs the timing tests (the tests with `timing_` in their name). By default the job skips them:
#             the job `timing` (tests/ci/timing.sh) runs them one at a time on a quiet host.
# Steps: cargo test --workspace --locked --no-run (the build; it has nothing to do after the task build-debug of
#   tests/ci/all.sh); then eight calls of cargo test --workspace --locked at the same time, one for each group of
#   test programs: the unit tests of the libraries, the unit tests of the binary, the doc tests, and the integration
#   tests by the first letter of their file name. Every call keeps --workspace, so it has the features of the
#   build and builds nothing. The set of tests is the set of cargo test --workspace --locked.
# The format and lint steps are in the job `clippy` (tests/ci/clippy.sh).
# The tests run the seeded random tests of 16.4 (seeds 1 to 64) and the configuration tests of 16.5.
# The output of each group goes to its own file. The script prints the files one after the other at the end.
set -eu
. "$(dirname "$0")/ci-lib.sh"
CI_ACCEPT_TIMING=1
ci_init "$@"

# The arguments for the test programs, after `--`, in each call. The timing tests have `timing_` in their name (16.17b): the job
# `timing` runs them, so this job skips them. The option --with-timing keeps them. `--skip NAME` is a substring filter.
RUST_TEST_ARGS='--skip timing_'
[ "$WITH_TIMING" -eq 0 ] || RUST_TEST_ARGS=

# The groups of integration tests: the patterns of `cargo test --test`, one for each group. The patterns hold every
# name that starts with a to z. The check below stops the job when a test file has another first character.
LETTER_GROUPS='a* [b-l]* m* [n-r]* [s-z]*'

for ci_f in crates/*/tests/*.rs crates/*/tests/*/main.rs; do
    [ -e "$ci_f" ] || continue
    case $ci_f in
    */main.rs)
        ci_n=${ci_f%/main.rs}
        ci_n=${ci_n##*/}
        ;;
    *)
        ci_n=${ci_f##*/}
        ci_n=${ci_n%.rs}
        ;;
    esac
    case $ci_n in
    [a-z]*) ;;
    *) ci_die "the test program '$ci_n' ($ci_f) does not start with a to z: no group of tests/ci/rust.sh runs it" ;;
    esac
done
if grep -q '^\[\[test\]\]' crates/*/Cargo.toml; then
    ci_die "a Cargo.toml has a [[test]] table: tests/ci/rust.sh must run its programs"
fi

LOGDIR=$ROOT/target/ci-rust.$$
rm -rf "$LOGDIR"
mkdir -p "$LOGDIR"
PIDS=

stop_groups() {
    for sg_p in $PIDS; do
        pkill -TERM -P "$sg_p" 2>/dev/null || true
        kill "$sg_p" 2>/dev/null || true
    done
}
trap 'rm -rf "$LOGDIR"' EXIT
trap 'echo "rust: signal: stop the groups" >&2; stop_groups; exit 130' INT TERM

# start_group NAME ARGS... : run cargo test for the selected programs in the background. NAME.rc holds the exit code.
start_group() {
    sg_name=$1
    shift
    (
        sg_rc=0
        # shellcheck disable=SC2086
        in_builder cargo test --workspace --locked --no-fail-fast "$@" -- $RUST_TEST_ARGS \
            </dev/null >"$LOGDIR/$sg_name.log" 2>&1 || sg_rc=$?
        printf '%s\n' "$sg_rc" >"$LOGDIR/$sg_name.rc.tmp"
        mv "$LOGDIR/$sg_name.rc.tmp" "$LOGDIR/$sg_name.rc"
    ) &
    PIDS="$PIDS $!"
    GROUPS_RUN="$GROUPS_RUN $sg_name"
    echo "rust: start group $sg_name"
}

# The build. After the task build-debug it has nothing to do. Alone, it builds each test program one time, so the
# groups below build nothing and do not wait for the build lock of one another.
in_builder cargo test --workspace --locked --no-run

GROUPS_RUN=
start_group lib --lib
start_group bin --bins
start_group doc --doc
set -f
for ci_g in $LETTER_GROUPS; do
    # The group name is the pattern with no special character.
    ci_gname=$(printf '%s' "$ci_g" | tr -d '*[]' | tr '-' '_')
    start_group "tests-$ci_gname" --test "$ci_g"
done
set +f

# Wait for the groups. Print a line when a group ends.
ci_open=$GROUPS_RUN
while [ -n "$ci_open" ]; do
    ci_still=
    for ci_g in $ci_open; do
        if [ -f "$LOGDIR/$ci_g.rc" ]; then
            echo "rust: end   group $ci_g (exit code $(cat "$LOGDIR/$ci_g.rc"))"
        else
            ci_still="$ci_still $ci_g"
        fi
    done
    ci_open=$ci_still
    [ -z "$ci_open" ] || sleep 1
done
wait

# The output of each group, one after the other, and the total of the results.
ci_failed=
for ci_g in $GROUPS_RUN; do
    ci_rc=$(cat "$LOGDIR/$ci_g.rc")
    echo
    echo "==== rust: group $ci_g (exit code $ci_rc) ===="
    cat "$LOGDIR/$ci_g.log"
    [ "$ci_rc" -eq 0 ] || ci_failed="$ci_failed $ci_g"
done
echo
# A group that builds again shows `Compiling` lines: the call of cargo has other features than the build.
if grep -hE '^ +Compiling ' "$LOGDIR"/*.log >/dev/null 2>&1; then
    ci_warn "a group of tests built again: the groups must use the artifacts of the build"
fi
# The two output streams of cargo can mix in the file: a text of the error output can come in the middle of a result
# line. The counts are read from the text of the counts only, with no regard to the start of the line.
cat "$LOGDIR"/*.log | awk '
    match($0, /[0-9]+ passed; [0-9]+ failed; [0-9]+ ignored; [0-9]+ measured; [0-9]+ filtered out/) {
        split(substr($0, RSTART, RLENGTH), a, /[ ;]+/)
        n++; p += a[1]; f += a[3]; i += a[5]; m += a[7]; o += a[9]
    }
    END { printf "rust: total of %d test programs: %d passed, %d failed, %d ignored, %d measured, %d filtered out\n", n, p, f, i, m, o }'
if [ -n "$ci_failed" ]; then
    echo "rust: FAILED groups:$ci_failed" >&2
    exit 1
fi
echo "rust: ok"
