#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Test of the allocator of Docker subnets of the gate (ci_net_subnet in tests/ci/ci-lib.sh, 16.17a).
# Use: tests/ci/net-alloc.sh
# The test uses a private folder of claims, so it does not disturb a run of the gate. It checks these points:
#   1. 20 processes claim a subnet at the same time and get 20 different subnets.
#   2. A claim ends with the process (ci_net_release in the exit trap), and a claim of an ended process is reaped.
#   3. The allocator skips the subnets that a Docker network holds. The test makes one network of its own, named
#      hune-dnet-test-<pid>, and removes it by this exact name.
#   4. A pool that is not valid is refused with a message that says how to choose another.
#   5. ci_net_leftovers lists a network `hune-*` of an ended process, and not one of a live process. It removes nothing.
# The test needs Docker for the points 3 and 5. It makes no other change.
set -eu
. "$(dirname "$0")/ci-lib.sh"

LIB=$(cd "$(dirname "$0")" && pwd)/ci-lib.sh
WORK=$(mktemp -d)
HUNE_CI_NET_LOCK_DIR=$WORK/claims
export HUNE_CI_NET_LOCK_DIR
NET_LIVE="hune-dnet-test-$$"
NET_DEAD=
cleanup() {
    docker network rm "$NET_LIVE" >/dev/null 2>&1 || true
    [ -z "$NET_DEAD" ] || docker network rm "$NET_DEAD" >/dev/null 2>&1 || true
    rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

fails=0
check() {
    # check NAME COMMAND... : run the command and print the result.
    ck_name=$1
    shift
    if "$@"; then
        echo "ok   $ck_name"
    else
        echo "FAIL $ck_name"
        fails=$((fails + 1))
    fi
}
links() {
    n=0
    for l in "$HUNE_CI_NET_LOCK_DIR"/*_[0-9]*; do
        [ -L "$l" ] && n=$((n + 1))
    done
    echo "$n"
}

# ---- 1 and 2: 20 concurrent claims ----
mkdir -p "$HUNE_CI_NET_LOCK_DIR" "$WORK/out"
export LIB WORK
for i in $(seq 1 20); do
    HUNE_CI_NET_POOL=10.213.240.0/20 sh -c '
        . "$LIB"
        trap ci_net_release EXIT
        s=$(ci_net_subnet) || exit 1
        echo "$s" >"$WORK/out/$$"
        # Keep the claim until the 20 processes have it.
        t=0
        while [ "$(ls "$WORK/out" | wc -l)" -lt 20 ] && [ "$t" -lt 120 ]; do sleep 0.5; t=$((t + 1)); done
        sleep 1
    ' &
done
wait
count=$(cat "$WORK"/out/* | wc -l)
unique=$(cat "$WORK"/out/* | sort -u | wc -l)
check "20 processes claim 20 subnets" [ "$count" -eq 20 ]
check "the 20 subnets are different (found $unique)" [ "$unique" -eq 20 ]
inpool=$(cat "$WORK"/out/* | grep -Ec '^10\.213\.2(4[0-9]|5[0-5])\.[0-9]+/27$' || true)
check "every subnet is a /27 of the pool 10.213.240.0/20 (found $inpool of 20)" [ "$inpool" -eq 20 ]
check "the claims end with the processes (found $(links) left)" [ "$(links)" -eq 0 ]

# A claim of a process that ended without the trap is reaped.
dead=$(sh -c 'echo $$')
ln -s "$dead" "$HUNE_CI_NET_LOCK_DIR/10.213.240.0_27"
got=$(HUNE_CI_NET_POOL=10.213.240.0/27 sh -c '. "$LIB"; s=$(ci_net_subnet); ci_net_release; echo "$s"')
check "the claim of an ended process is reaped (got $got)" [ "$got" = 10.213.240.0/27 ]
# A claim of a live process is not reaped.
ln -s "$$" "$HUNE_CI_NET_LOCK_DIR/10.213.240.0_27"
check "the claim of a live process is kept" sh -c '! HUNE_CI_NET_POOL=10.213.240.0/27 sh -c ". \"$LIB\"; ci_net_subnet" >/dev/null 2>&1'
rm -f "$HUNE_CI_NET_LOCK_DIR/10.213.240.0_27"

# ---- 4: pools that are not valid ----
for bad in foo 10.213.0.0 10.213.0.1/16 203.0.113.0/24 172.20.0.0/16 192.168.0.0/16 10.213.0.0/28 10.0.0.0/7; do
    msg=$(HUNE_CI_NET_POOL=$bad sh -c '. "$LIB"; ci_net_subnet' 2>&1 || true)
    case $msg in
    *"is not valid"*"HUNE_CI_NET_POOL=10."*) echo "ok   the pool '$bad' is refused" ;;
    *)
        echo "FAIL the pool '$bad' is not refused with a clear message: $msg"
        fails=$((fails + 1))
        ;;
    esac
done

if ! docker version >/dev/null 2>&1; then
    echo "note: Docker does not answer; the points 3 and 5 are not run"
else
    # ---- 3: a Docker network in the pool is skipped ----
    # The pool is 10.213.250.0/24 (8 subnets of /27). The network takes the lower half: 4 subnets. Only the 4 of the upper
    # half stay free, and the fifth call fails.
    POOL=10.213.250.0/24
    if HUNE_CI_NET_POOL=$POOL sh -c '. "$LIB"; ci_net_overlap 10.213.250.0/24' >/dev/null; then
        echo "note: a route or a network of this host overlaps $POOL; the point 3 is not run"
    else
        docker network create --subnet 10.213.250.0/25 "$NET_LIVE" >/dev/null
        got=$(HUNE_CI_NET_POOL=$POOL sh -c '
            . "$LIB"
            for i in 1 2 3 4; do ci_net_subnet; done
            ci_net_subnet 2>/dev/null && echo FIFTH
            ci_net_release' | sort | tr '\n' ' ')
        want="10.213.250.128/27 10.213.250.160/27 10.213.250.192/27 10.213.250.224/27 "
        check "the subnets of a Docker network are skipped (got $got)" [ "$got" = "$want" ]
        msg=$(HUNE_CI_NET_POOL=10.213.250.0/25 sh -c '. "$LIB"; ci_net_subnet' 2>&1 || true)
        case $msg in
        *"no free /27 subnet"*"HUNE_CI_NET_POOL"*) echo "ok   a pool with no free subnet fails with a message" ;;
        *)
            echo "FAIL a pool with no free subnet: $msg"
            fails=$((fails + 1))
            ;;
        esac
        check "the network of the test still exists (the allocator removes nothing)" sh -c "docker network inspect $NET_LIVE >/dev/null"

        # ---- 5: leftover networks ----
        NET_DEAD="hune-dnet-test-$dead"
        docker network create --subnet 10.213.250.128/27 "$NET_DEAD" >/dev/null
        out=$(ci_net_leftovers 2>&1)
        case $out in
        *"docker network rm"*"$NET_DEAD"*) echo "ok   the leftover network of an ended process is listed with its remove command" ;;
        *)
            echo "FAIL the leftover is not listed: $out"
            fails=$((fails + 1))
            ;;
        esac
        case $out in
        *"$NET_LIVE"*)
            echo "FAIL the network of a live process is listed"
            fails=$((fails + 1))
            ;;
        *) echo "ok   the network of a live process is not listed" ;;
        esac
        check "the leftover network still exists (the function removes nothing)" sh -c "docker network inspect $NET_DEAD >/dev/null"
    fi
fi

if [ "$fails" -ne 0 ]; then
    echo "net-alloc: FAILED ($fails)"
    exit 1
fi
echo "net-alloc: ok"
