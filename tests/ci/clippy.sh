#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `clippy` (16.17): format and lint. The job `rust` runs the tests.
# Use: tests/ci/clippy.sh [--local]
#   (default) runs cargo in the builder image of 17.2.
#   --local   runs the same commands on the host, with no Docker.
# Steps: cargo fmt --all --check; cargo clippy --workspace --all-targets --locked -- -D warnings.
# The job does not use the test artifacts of the job `rust`: clippy builds the check artifacts. tests/ci/all.sh gives
# the job its own cargo target folder, so the job runs at the same time as the build of the test artifacts.
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init "$@"

in_builder cargo fmt --all --check
in_builder cargo clippy --workspace --all-targets --locked -- -D warnings
echo "clippy: ok"
