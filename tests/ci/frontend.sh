#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Job `frontend` (16.17, 16.10a): the pure functions of the browser, with golden vectors.
# Use: tests/ci/frontend.sh [--local] [--with-timing]
#   (default) runs `node --test` in a container: the browser test image when tests/browser/Dockerfile
#             exists, else the Node image of tests/images.lock. The tests need no browser and no binary.
#   --local   runs the same command with the Node of the host.
#   --with-timing  also runs the timing tests (the tests whose title starts with `[timing] `). By default the job
#             skips them: the job `timing` (tests/ci/timing.sh) runs them alone on a quiet host.
set -eu
. "$(dirname "$0")/ci-lib.sh"
CI_ACCEPT_TIMING=1
ci_init "$@"

if [ "$WITH_TIMING" -eq 1 ]; then
    ci_node_test
else
    ci_node_test --test-skip-pattern='\[timing\]'
fi
echo "frontend: ok"
