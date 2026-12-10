# SPDX-License-Identifier: MIT OR Apache-2.0
# Shared helpers of the CI scripts of tests/ci (16.17). Source this file. Do not run it.
#
# Use in a job script:
#   . "$(dirname "$0")/ci-lib.sh"
#   ci_init "$@"          # sets ROOT, LOCAL (0 or 1), RUN_ID and the PATH
#   in_builder cargo test --workspace --locked
#
# Modes:
#   Docker (default): cargo runs in the builder image `hune-builder` (build/Dockerfile.build).
#   --local         : the same commands run on the host, with no Docker.
#
# Docker networks: the gate never lets Docker choose a subnet from its default address pools (they are few, and a host
# that other work shares has them full). Each network gets a subnet from ci_net_subnet, from the pool HUNE_CI_NET_POOL
# (default 10.213.0.0/16). See the section "Docker networks of the gate" below and 16.17a of docs/07.
#
# Images come from tests/images.lock only. Each line gives the variable IMAGE_<NAME>.
# No script of tests/ci pushes an image or logs in to a registry (16.18).

set -eu

BUILDER_TAG=hune-builder

ci_die() {
    echo "error: $*" >&2
    exit 1
}

ci_warn() {
    echo "warning: $*" >&2
}

# ci_init [--local] [--with-timing] : find the repository root and read the common options.
# The option --with-timing is for the scripts that set CI_ACCEPT_TIMING=1 before the call (frontend.sh and rust.sh): it
# adds the timing tests to the run of the job. WITH_TIMING is 0 or 1.
ci_init() {
    ROOT=$(cd "$(dirname "$0")/../.." && pwd)
    cd "$ROOT"
    LOCAL=0
    WITH_TIMING=0
    for ci_arg in "$@"; do
        case $ci_arg in
        --local) LOCAL=1 ;;
        --with-timing)
            [ "${CI_ACCEPT_TIMING:-0}" -eq 1 ] || ci_die "unknown option: $ci_arg (use --local or no option)"
            WITH_TIMING=1
            ;;
        -h | --help)
            grep '^#' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) ci_die "unknown option: $ci_arg (use --local or no option)" ;;
        esac
    done
    RUN_ID=${GITHUB_RUN_ID:-local$$}
    if [ -d "$HOME/.cargo/bin" ]; then
        PATH="$HOME/.cargo/bin:$PATH"
        export PATH
    fi
    export ROOT LOCAL WITH_TIMING RUN_ID
}

# ci_node_test OPTION... : run `node --test OPTION... tests/frontend/*.test.mjs`. With --local it uses the Node of the
# host. Else it runs in the browser test image when tests/browser/Dockerfile exists, and in the Node image of
# tests/images.lock when it does not. The tests need no browser and no binary. The glob form is on purpose:
# `node --test tests/frontend/` (a directory) fails on Node 22.
ci_node_test() {
    if [ "$LOCAL" -eq 1 ]; then
        node --test "$@" tests/frontend/*.test.mjs
        return $?
    fi
    if [ -f tests/browser/Dockerfile ]; then
        ci_node_image=hune-browser-test:$RUN_ID
        docker build -t "$ci_node_image" tests/browser || return 1
    else
        ci_node_image=$(ci_lock_ref node)
    fi
    docker run --rm --user "$(id -u):$(id -g)" -v "$ROOT:/src:ro" -w /src "$ci_node_image" \
        sh -c 'node --test "$@" tests/frontend/*.test.mjs' sh "$@"
}

# ci_lock_ref NAME : print the reference of the line NAME in tests/images.lock.
ci_lock_ref() {
    ci_line=$(grep -E "^$1 " "$ROOT/tests/images.lock" | head -n 1 || true)
    [ -n "$ci_line" ] || ci_die "no line '$1' in tests/images.lock"
    case $ci_line in
    *'digest: TO-PIN'*) ci_warn "tests/images.lock: '$1' has no digest (TO-PIN)" ;;
    esac
    printf '%s\n' "$ci_line" | awk '{print $2}'
}

# ci_export_images : export IMAGE_<NAME> for each image line of tests/images.lock.
ci_export_images() {
    while read -r ci_name ci_ref ci_rest; do
        case $ci_name in '' | '#'*) continue ;; esac
        ci_var=$(printf '%s' "$ci_name" | tr 'a-z.-' 'A-Z__')
        export "IMAGE_$ci_var=$ci_ref"
    done <"$ROOT/tests/images.lock"
}

# ci_toolchain : print the channel of rust-toolchain.toml.
ci_toolchain() {
    sed -n 's/^channel *= *"\(.*\)"/\1/p' "$ROOT/rust-toolchain.toml"
}

# ci_host_triple : the glibc target of the architecture of this machine. This is the only place that knows the two
# triples. The release binary is a static glibc executable (D198): the target is `gnu` and the flags of ci_static_flags
# link the C library into the file. Each script and each workflow reads the triple from this function.
ci_host_triple() {
    case $(uname -m) in
    x86_64 | amd64) echo x86_64-unknown-linux-gnu ;;
    aarch64 | arm64) echo aarch64-unknown-linux-gnu ;;
    *) ci_die "unsupported architecture $(uname -m)" ;;
    esac
}

# ci_static_flags : the rustc flags that make the binary static: glibc and the other C libraries go into the file, and the
# link makes a static-pie executable with no program interpreter. Both build paths of ci_build_binary add them.
# The link uses the GNU linker (bfd) through gcc. The linker rust-lld, which rustc uses by default for the gnu target of
# x86_64, gives two different files for the same source: its order of the merged strings is not stable. The GNU linker gives
# the same file each time, which the reproducible build of 17.2 needs.
ci_static_flags() {
    printf '%s\n' "-C target-feature=+crt-static -C link-arg=-fuse-ld=bfd"
}

# ci_build_builder : build the builder image of 17.2 when it does not exist.
ci_build_builder() {
    if docker image inspect "$BUILDER_TAG" >/dev/null 2>&1; then
        return 0
    fi
    ci_rust_image=$(ci_lock_ref rust)
    ci_deny=$(ci_lock_ref cargo-deny-version)
    docker build -f "$ROOT/build/Dockerfile.build" \
        --build-arg "RUST_IMAGE=$ci_rust_image" --build-arg "CARGO_DENY_VERSION=$ci_deny" \
        -t "$BUILDER_TAG" "$ROOT/build"
}

# in_builder CMD... : run a command in the builder image (Docker mode) or on the host (--local).
# The container runs as the user of the caller, so target/ stays owned by the caller.
# CARGO_HOME is under target/, which .gitignore holds. Network access is on: cargo fetches crates.
in_builder() {
    if [ "$LOCAL" -eq 1 ]; then
        "$@"
        return $?
    fi
    ci_build_builder
    mkdir -p "$ROOT/target/ci-cargo-home"
    # CARGO_TARGET_DIR (a path under the root, for example target/policy) goes into the container. tests/ci/all.sh
    # gives each group of jobs its own target folder, so the jobs do not wait for the build lock of one another.
    # CI_CPU_SHARES is the CPU weight of the container (the default of Docker is 1024). tests/ci/all.sh gives a low
    # weight to the jobs that are not on its longest chain, so the long release build gets the CPU first.
    docker run --rm --user "$(id -u):$(id -g)" \
        -v "$ROOT:/src" -w /src \
        -e HOME=/tmp -e CARGO_HOME=/src/target/ci-cargo-home \
        -e "RUSTUP_TOOLCHAIN=$(ci_toolchain)" \
        --cpu-shares "${CI_CPU_SHARES:-1024}" \
        ${CARGO_TARGET_DIR:+-e "CARGO_TARGET_DIR=$CARGO_TARGET_DIR"} \
        "$BUILDER_TAG" "$@"
}

# in_builder_offline CMD... : like in_builder, with the options of the second stage of 17.2.
# Sources come from target/cargo-vendor/ (see ci_vendor). The container has no network.
in_builder_offline() {
    if [ "$LOCAL" -eq 1 ]; then
        "$@"
        return $?
    fi
    ci_build_builder
    docker run --rm --network none --user "$(id -u):$(id -g)" \
        -v "$ROOT:/src" -w /src \
        -e HOME=/tmp -e CARGO_HOME=/src/target/ci-cargo-home \
        -e "RUSTUP_TOOLCHAIN=$(ci_toolchain)" \
        -e "SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)" \
        -e "HUNE_BUILD_COMMIT=$(git rev-parse HEAD)" \
        -e CARGO_INCREMENTAL=0 \
        -e CC_x86_64_unknown_linux_gnu=gcc -e CC_aarch64_unknown_linux_gnu=gcc \
        -e "RUSTFLAGS=--remap-path-prefix=/src=/hune --remap-path-prefix=/usr/local/cargo=/cargo $(ci_static_flags)" \
        "$BUILDER_TAG" "$@"
}

# ci_vendor : stage 1 of 17.2, with network. Fetches the sources of Cargo.lock into target/cargo-vendor/.
# The directory vendor/ of the repository holds the local copies of the crates mongodb and libsqlite3-sys: cargo vendor
# would delete them, so the fetched sources go to target/cargo-vendor/ (a path crate is not fetched).
# The config goes to target/vendor-config.toml (the file at the root would be untracked).
ci_vendor() {
    # tests/ci/all.sh vendors one time before it starts the jobs (HUNE_CI_VENDORED=1). Two vendor runs at once
    # would rewrite target/cargo-vendor/ while a build reads it.
    if [ "${HUNE_CI_VENDORED:-0}" = 1 ]; then
        return 0
    fi
    mkdir -p "$ROOT/target"
    # A new vendor run writes each source file again, and cargo then builds the git dependencies and the crates
    # above them again (more than 3 minutes). The stamp holds the hash of Cargo.lock of the last vendor run: when
    # it is the same, the sources are the same, and the step has nothing to do.
    ci_vstamp=$ROOT/target/cargo-vendor.lock-sha256
    ci_vhash=$(sha256sum "$ROOT/Cargo.lock" | cut -d' ' -f1)
    if [ -d "$ROOT/target/cargo-vendor" ] && [ -s "$ROOT/target/vendor-config.toml" ] && [ -f "$ci_vstamp" ] &&
        [ "$(cat "$ci_vstamp")" = "$ci_vhash" ]; then
        return 0
    fi
    rm -f "$ci_vstamp"
    if [ "$LOCAL" -eq 1 ]; then
        cargo vendor --locked --versioned-dirs "$ROOT/target/cargo-vendor" >"$ROOT/target/vendor-config.toml"
    else
        in_builder sh -c 'cargo vendor --locked --versioned-dirs /src/target/cargo-vendor > target/vendor-config.toml'
    fi
    printf '%s\n' "$ci_vhash" >"$ci_vstamp"
}

# ci_profile [PROFILE] : print the cargo profile of the binary: the argument, else the variable HUNE_CI_PROFILE, else `ci`.
# The profile `ci` (thin LTO) is the binary that the jobs of the gate test. The profile `release` (fat LTO) is the shipped
# binary. This is the only place that knows the default and the two values.
ci_profile() {
    ci_prof=${1:-${HUNE_CI_PROFILE:-ci}}
    case $ci_prof in
    ci | release) printf '%s\n' "$ci_prof" ;;
    *) ci_die "HUNE_CI_PROFILE must be ci or release, found '$ci_prof'" ;;
    esac
}

# ci_binary_path TRIPLE [TARGET_DIR] [PROFILE] : print the path of the binary, relative to the root:
# TARGET_DIR/TRIPLE/PROFILE/hune. Cargo gives each profile its own folder, so two profiles never overwrite one another.
# Prefix the path with "$ROOT/" for a path on the host. Use the relative path in a container.
ci_binary_path() {
    ci_bprof=$(ci_profile "${3:-}") || exit 1
    printf '%s\n' "${2:-target}/$1/$ci_bprof/hune"
}

# ci_build_binary TRIPLE [TARGET_DIR] [PROFILE] : stage 2 of 17.2 (no network).
# The binary is the file that ci_binary_path prints. TARGET_DIR is relative to the root; the default is target.
# The profile is `ci` by default (see ci_profile). The release script gives `release`.
ci_build_binary() {
    ci_triple=$1
    ci_tdir=${2:-target}
    ci_bprof=$(ci_profile "${3:-}") || exit 1
    if [ "$LOCAL" -eq 1 ]; then
        # No vendor step on the host: cargo uses its own registry cache.
        SOURCE_DATE_EPOCH=$(git log -1 --format=%ct) HUNE_BUILD_COMMIT=$(git rev-parse HEAD) \
            CARGO_INCREMENTAL=0 CC_x86_64_unknown_linux_gnu=gcc CC_aarch64_unknown_linux_gnu=gcc \
            RUSTFLAGS="--remap-path-prefix=$ROOT=/hune $(ci_static_flags)" \
            cargo build --profile "$ci_bprof" --locked --target "$ci_triple" --target-dir "$ci_tdir" -p hune
    else
        ci_vendor
        in_builder_offline cargo build --profile "$ci_bprof" --locked --offline --config target/vendor-config.toml \
            --target "$ci_triple" --target-dir "$ci_tdir" -p hune
    fi
}

# ci_build_image TAG : build the image of 17.5 locally. It never pushes. The context is target/ci-image-ctx.
ci_build_image() {
    ci_tag=$1
    ci_triple=$(ci_host_triple)
    ci_ctx=$ROOT/target/ci-image-ctx
    rm -rf "$ci_ctx"
    mkdir -p "$ci_ctx"
    cp "$ROOT/$(ci_binary_path "$ci_triple")" "$ci_ctx/hune"
    cp "$ROOT/build/Dockerfile" "$ci_ctx/Dockerfile"
    docker build -t "$ci_tag" "$ci_ctx"
}

# ci_free_port : print a TCP port that is free on 127.0.0.1 now and that no other script of this host reserved.
# The port is below the range of the ephemeral ports of the kernel (32768 and up), so a client socket never takes
# it. The script reserves the port with a file in target/ci-ports/ (the variable CI_PORTS_DIR changes the folder).
# The file holds the process id of the caller. Another call skips a port that a live process reserved. A job that
# runs in parallel with other jobs (tests/ci/all.sh) never gets a port twice. Call it as `p=$(ci_free_port)`.
ci_free_port() {
    ci_pdir=${CI_PORTS_DIR:-${ROOT:-.}/target/ci-ports}
    mkdir -p "$ci_pdir"
    ci_tries=0
    while [ "$ci_tries" -lt 300 ]; do
        ci_tries=$((ci_tries + 1))
        ci_cand=$(python3 -I -c '
import random, socket
for _ in range(200):
    p = random.randint(20000, 29999)
    s = socket.socket()
    try:
        s.bind(("127.0.0.1", p))
    except OSError:
        continue
    finally:
        s.close()
    print(p)
    break
')
        [ -n "$ci_cand" ] || continue
        if (set -C && printf '%s\n' "$$" >"$ci_pdir/$ci_cand") 2>/dev/null; then
            printf '%s\n' "$ci_cand"
            return 0
        fi
        # The port is reserved. Take it again only when its owner has ended.
        ci_owner=$(cat "$ci_pdir/$ci_cand" 2>/dev/null || true)
        if [ -n "$ci_owner" ] && ! kill -0 "$ci_owner" 2>/dev/null; then
            rm -f "$ci_pdir/$ci_cand"
        fi
    done
    ci_die "no free port found"
}

# ---- Docker networks of the gate (16.17a) ----
#
# Docker takes the subnet of a new network from its default address pools: 172.17.0.0/16 to 172.31.0.0/16 and
# 192.168.0.0/16 in blocks of /20, about 31 networks in all. On a host that other work shares, the pools are full and
# `docker compose up` fails with "all predefined address pools have been fully subnetted". So no network of the gate uses
# the default pools. Each one gets an explicit subnet from ci_net_subnet.
#
# Pool: HUNE_CI_NET_POOL (a CIDR, default 10.213.0.0/16). It must be a private range that is not in a default pool of
#   Docker. Each subnet is a /27 (30 addresses). The largest project of the gate (mongosource) has 6 containers, so a /27 is
#   enough. The pool /16 holds 2048 of them.
# Claim: the subnet is claimed with a symbolic link in the folder HUNE_CI_NET_LOCK_DIR (default /tmp/hune-ci-net-<uid>). The
#   link is named after the subnet and points to the process id of the owner. `ln -s` fails when the link exists, so two
#   processes never claim the same subnet. The folder is in /tmp so that two gate runs of two work trees share it.
#   A claim of an ended process is removed at the next call. Each script calls ci_net_release in its exit trap.
# Overlap: a subnet is free when no route of `ip route`, no address of an interface, no Docker network and no live claim
#   overlaps it. The subnet of a network that a killed run left stays in the list of the Docker networks, so the allocator
#   skips it. It never removes a network.
CI_NET_POOL_DEFAULT=10.213.0.0/16
# The last /27 of the default pool is for the compose files that people run by hand. The allocator never gives it.
CI_NET_MANUAL=10.213.255.224/27

# The functions of awk for IPv4 addresses and CIDR. `cidr(s)` sets CS (first address), CE (last address) and CP (prefix)
# and returns 1; it returns 0 when s is not an IPv4 address or an IPv4 CIDR. A bare address is a /32. The first address of
# an unaligned CIDR (an interface address 10.0.0.152/24) is the first address of its network.
CI_NET_AWK='
function aton(s,   a, n, i) {
    n = split(s, a, ".")
    if (n != 4) return -1
    for (i = 1; i <= 4; i++) if (a[i] !~ /^[0-9][0-9]?[0-9]?$/ || a[i] + 0 > 255) return -1
    return ((a[1] * 256 + a[2]) * 256 + a[3]) * 256 + a[4]
}
function ntoa(n) {
    return int(n / 16777216) % 256 "." int(n / 65536) % 256 "." int(n / 256) % 256 "." n % 256
}
function cidr(s,   p, n, a, sz) {
    n = split(s, p, "/")
    if (n > 2) return 0
    a = aton(p[1])
    if (a < 0) return 0
    CP = 32
    if (n == 2) {
        if (p[2] !~ /^[0-9][0-9]?$/ || p[2] + 0 > 32) return 0
        CP = p[2] + 0
    }
    sz = 2 ^ (32 - CP)
    CS = int(a / sz) * sz
    CE = CS + sz - 1
    CA = a
    return 1
}
'

# ci_pid_alive PID : succeed when the process PID exists (also when it is of another user).
ci_pid_alive() {
    kill -0 "$1" 2>/dev/null || [ -d "/proc/$1" ]
}

# ci_net_lock_dir : print the folder of the claims, and make it.
ci_net_lock_dir() {
    ci_nl_dir=${HUNE_CI_NET_LOCK_DIR:-/tmp/hune-ci-net-$(id -u)}
    mkdir -p "$ci_nl_dir" || ci_die "cannot make the folder of the network claims: $ci_nl_dir (set HUNE_CI_NET_LOCK_DIR)"
    chmod 700 "$ci_nl_dir" 2>/dev/null || true
    printf '%s\n' "$ci_nl_dir"
}

# ci_net_pool_check POOL [PREFIX] : succeed when POOL is a valid pool for subnets of PREFIX (default 27). Else print the
# reason and how to choose another pool on the standard error.
ci_net_pool_check() {
    ci_pc_msg=$(awk -v pool="$1" -v prefix="${2:-27}" "$CI_NET_AWK"'
    function inside(s, e, lo, hi) { return s >= lo && e <= hi }
    function meets(s, e, lo, hi) { return s <= hi && e >= lo }
    BEGIN {
        if (!cidr(pool)) { print "not an IPv4 CIDR (use a form like 10.213.0.0/16)"; exit 1 }
        if (CS != CA) { print "the address has bits set beyond the prefix (the first address of the range is " ntoa(CS) "/" CP ")"; exit 1 }
        if (CP < 8 || CP > prefix + 0) { print "the prefix must be from 8 to " prefix " (it holds subnets of /" prefix ")"; exit 1 }
        s = CS; e = CE
        ok = inside(s, e, aton("10.0.0.0"), aton("10.255.255.255")) || inside(s, e, aton("172.16.0.0"), aton("172.31.255.255")) || inside(s, e, aton("192.168.0.0"), aton("192.168.255.255"))
        if (!ok) { print "it is not in a private range (10.0.0.0/8, 172.16.0.0/12 or 192.168.0.0/16)"; exit 1 }
        if (meets(s, e, aton("172.17.0.0"), aton("172.31.255.255")) || meets(s, e, aton("192.168.0.0"), aton("192.168.255.255"))) {
            print "it overlaps a default address pool of Docker (172.17.0.0/16 to 172.31.0.0/16, 192.168.0.0/16): the gate must not use them"; exit 1
        }
    }') || {
        echo "error: HUNE_CI_NET_POOL='$1' is not valid: $ci_pc_msg" >&2
        echo "       Choose a private pool outside the default pools of Docker, for example HUNE_CI_NET_POOL=10.214.0.0/16." >&2
        return 1
    }
}

# ci_net_used [LOCKS] : print the CIDR in use on this host, one in each line: the routes, the addresses of the interfaces
# and the subnets of the Docker networks. With the argument `locks` it adds the live claims of ci_net_subnet.
ci_net_used() {
    if command -v ip >/dev/null 2>&1; then
        ip -4 route show 2>/dev/null | awk '$1 ~ /^[0-9]/ { print $1 }' || true
        ip -4 -o addr show 2>/dev/null | awk '{ print $4 }' || true
    fi
    if command -v docker >/dev/null 2>&1; then
        ci_nu_ids=$(docker network ls -q 2>/dev/null || true)
        if [ -n "$ci_nu_ids" ]; then
            # shellcheck disable=SC2086
            docker network inspect --format '{{range .IPAM.Config}}{{.Subnet}}{{"\n"}}{{end}}' $ci_nu_ids 2>/dev/null || true
        fi
    fi
    if [ "${1:-}" = locks ]; then
        ci_net_reap
        ci_nu_dir=$(ci_net_lock_dir)
        for ci_nu_l in "$ci_nu_dir"/*_[0-9]*; do
            [ -L "$ci_nu_l" ] || continue
            basename "$ci_nu_l" | tr '_' '/'
        done
    fi
}

# ci_net_reap : remove the claims whose owner process has ended.
ci_net_reap() {
    ci_nr_dir=$(ci_net_lock_dir)
    for ci_nr_l in "$ci_nr_dir"/*_[0-9]*; do
        [ -L "$ci_nr_l" ] || continue
        ci_nr_pid=$(readlink "$ci_nr_l" 2>/dev/null || true)
        case $ci_nr_pid in '' | *[!0-9]*) continue ;; esac
        if ! ci_pid_alive "$ci_nr_pid"; then
            # Rename first: of two processes that reap the same claim, one wins the rename.
            ci_nr_tmp="$ci_nr_l.reap.$$"
            if mv "$ci_nr_l" "$ci_nr_tmp" 2>/dev/null; then
                rm -f "$ci_nr_tmp"
            fi
        fi
    done
}

# ci_net_release [SUBNET] : remove the claim of SUBNET, or all the claims of this process when it has no argument. Call it
# without argument in the exit trap of the script. It never fails.
ci_net_release() {
    ci_nl_dir=${HUNE_CI_NET_LOCK_DIR:-/tmp/hune-ci-net-$(id -u)}
    if [ -n "${1:-}" ]; then
        ci_nx_l="$ci_nl_dir/$(printf '%s' "$1" | tr '/' '_')"
        if [ "$(readlink "$ci_nx_l" 2>/dev/null || true)" = "$$" ]; then
            rm -f "$ci_nx_l"
        fi
        return 0
    fi
    for ci_nx_l in "$ci_nl_dir"/*_[0-9]*; do
        [ -L "$ci_nx_l" ] || continue
        if [ "$(readlink "$ci_nx_l" 2>/dev/null || true)" = "$$" ]; then
            rm -f "$ci_nx_l"
        fi
    done
    return 0
}

# ci_net_overlap CIDR : print the first route, interface address or Docker network that overlaps CIDR, and succeed.
# It fails (prints nothing) when there is no overlap.
ci_net_overlap() {
    ci_net_used | awk -v c="$1" "$CI_NET_AWK"'
    BEGIN { cidr(c); S = CS; E = CE; found = 0 }
    $0 ~ /^[0-9]/ && cidr($0) && CS <= E && CE >= S { print $0; found = 1; exit }
    END { exit found ? 0 : 1 }'
}

# ci_net_subnet [PREFIX] : print a free subnet (default /27) of the pool and claim it for this process. The claim ends with
# ci_net_release, or when the process ends. Call it as `CI_SUBNET=$(ci_net_subnet)`: the owner is the process of the
# script, also in a subshell. It fails with a message when the pool has no free subnet.
ci_net_subnet() {
    ci_ns_prefix=${1:-27}
    ci_ns_pool=${HUNE_CI_NET_POOL:-$CI_NET_POOL_DEFAULT}
    ci_net_pool_check "$ci_ns_pool" "$ci_ns_prefix" || return 1
    ci_ns_dir=$(ci_net_lock_dir)
    ci_ns_try=0
    while [ "$ci_ns_try" -lt 4 ]; do
        ci_ns_try=$((ci_ns_try + 1))
        ci_ns_ns=$(date +%N 2>/dev/null || true)
        case $ci_ns_ns in '' | *[!0-9]*) ci_ns_ns=0 ;; esac
        # The candidates: the free subnets of the pool, in an order that depends on the process id and on the time.
        ci_ns_list=$(ci_net_used locks | awk -v pool="$ci_ns_pool" -v prefix="$ci_ns_prefix" -v manual="$CI_NET_MANUAL" \
            -v pid="$$" -v ns="$ci_ns_ns" "$CI_NET_AWK"'
            $0 ~ /^[0-9]/ && cidr($0) { us[++n] = CS; ue[n] = CE }
            END {
                cidr(pool); ps = CS; pp = CP
                cidr(manual); ms = CS
                sz = 2 ^ (32 - prefix); cnt = 2 ^ (prefix - pp)
                srand(pid * 1000003 + ns % 1000003)
                start = int(rand() * cnt)
                step = (cnt > 1) ? 2 * int(rand() * (cnt / 2)) + 1 : 1
                lim = (cnt < 4096) ? cnt : 4096
                for (k = 0; k < lim; k++) {
                    c = ps + ((start + k * step) % cnt) * sz
                    if (c == ms) continue
                    ok = 1
                    for (j = 1; j <= n; j++) if (us[j] <= c + sz - 1 && ue[j] >= c) { ok = 0; break }
                    if (ok) print ntoa(c) "/" prefix
                }
            }')
        [ -n "$ci_ns_list" ] || break
        for ci_ns_c in $ci_ns_list; do
            ci_ns_link="$ci_ns_dir/$(printf '%s' "$ci_ns_c" | tr '/' '_')"
            ln -s "$$" "$ci_ns_link" 2>/dev/null || continue
            # The claim is made. Look again at the routes and the networks: one may have appeared since the list.
            if ci_net_overlap "$ci_ns_c" >/dev/null; then
                rm -f "$ci_ns_link"
                continue
            fi
            printf '%s\n' "$ci_ns_c"
            return 0
        done
    done
    echo "error: no free /$ci_ns_prefix subnet in the pool $ci_ns_pool for the Docker networks of the gate." >&2
    echo "       Every subnet of the pool overlaps a route, an interface, a Docker network or a claim of another run." >&2
    echo "       First overlaps: $(ci_net_used locks | awk -v pool="$ci_ns_pool" "$CI_NET_AWK"'BEGIN { cidr(pool); ps = CS; pe = CE } $0 ~ /^[0-9]/ && cidr($0) && CS <= pe && CE >= ps { printf "%s ", $0; if (++m == 3) exit }')" >&2
    echo "       Set HUNE_CI_NET_POOL to another private /16 that no network of this host uses, for example 10.214.0.0/16." >&2
    return 1
}

# ci_net_leftovers : print a warning for each network `hune-*` that has no container and whose process id (the first
# number in its name, with or without the prefix `local`) is not a live process. It prints the command that removes them.
# It removes nothing. The allocator skips the subnet of such a network, so a leftover does not stop a run.
ci_net_leftovers() {
    command -v docker >/dev/null 2>&1 || return 0
    ci_nv_list=
    for ci_nv_n in $(docker network ls --filter name=hune- --format '{{.Name}}' 2>/dev/null || true); do
        case $ci_nv_n in hune-*) ;; *) continue ;; esac
        ci_nv_pid=$(printf '%s' "$ci_nv_n" | tr '_-' '  ' | awk '{ for (i = 2; i <= NF; i++) { t = $i; sub(/^local/, "", t); if (t ~ /^[0-9]+$/ && length(t) >= 3) { print t; exit } } }')
        [ -n "$ci_nv_pid" ] || continue
        if ci_pid_alive "$ci_nv_pid"; then
            continue
        fi
        ci_nv_c=$(docker network inspect --format '{{len .Containers}}' "$ci_nv_n" 2>/dev/null || echo 1)
        [ "$ci_nv_c" = 0 ] || continue
        ci_nv_list="$ci_nv_list $ci_nv_n"
    done
    if [ -n "$ci_nv_list" ]; then
        ci_warn "leftover Docker networks of ended runs (they hold subnets; the gate skips them and removes none):$ci_nv_list"
        ci_warn "remove them if they are yours: docker network rm$ci_nv_list"
    fi
    return 0
}

# ci_compose_project JOB : print the compose project name hune-<job>-<run id> (16.1).
ci_compose_project() {
    printf 'hune-%s-%s\n' "$1" "$RUN_ID"
}

# ci_compose_run FILE SERVICE JOB : run a compose project to its end, take the exit code of SERVICE,
# print the last 200 log lines of each container on failure, remove only this project.
# The log goes to target/ci-JOB.log. Returns the exit code of SERVICE.
# The function exports CI_SUBNET, a free subnet of the pool of the gate (ci_net_subnet). The compose file must give it to its
# default network: `networks: default: ipam: config: - subnet: ${CI_SUBNET:-10.213.255.224/27}`.
ci_compose_run() {
    ci_file=$1
    ci_service=$2
    ci_job=$3
    ci_proj=$(ci_compose_project "$ci_job")
    ci_log=$ROOT/target/ci-$ci_job.log
    mkdir -p "$ROOT/target"
    ci_export_images
    CI_SUBNET=$(ci_net_subnet) || return 1
    export CI_SUBNET
    ci_rc=0
    docker compose -p "$ci_proj" -f "$ci_file" up --abort-on-container-exit \
        --exit-code-from "$ci_service" >"$ci_log" 2>&1 || ci_rc=$?
    cat "$ci_log"
    if [ "$ci_rc" -ne 0 ]; then
        docker compose -p "$ci_proj" -f "$ci_file" logs --tail 200 || true
    fi
    docker compose -p "$ci_proj" -f "$ci_file" down -v --remove-orphans >/dev/null 2>&1 || true
    ci_net_release "$CI_SUBNET"
    return "$ci_rc"
}

# ci_compose_exec FILE SERVICE JOB [SECONDS] : run SERVICE of a compose project with `docker compose run`.
# Compose starts the services that SERVICE needs and waits for their conditions. The exit code is the code of SERVICE.
# Use this function when a service of the project ends with the code 0 before the others, for example a download.
# With `up --abort-on-container-exit`, that early end stops the whole project, and the run does not end.
# The output shows at once and goes to target/ci-JOB.log. A time limit (default 1800 seconds) ends the run with code 124.
# The function prints the last 200 log lines of each container on failure and removes only this project.
# It exports CI_SUBNET in the same way as ci_compose_run.
ci_compose_exec() {
    ci_file=$1
    ci_service=$2
    ci_job=$3
    ci_limit=${4:-1800}
    ci_proj=$(ci_compose_project "$ci_job")
    ci_log=$ROOT/target/ci-$ci_job.log
    ci_rcfile=$ROOT/target/ci-$ci_job.rc
    mkdir -p "$ROOT/target"
    ci_export_images
    CI_SUBNET=$(ci_net_subnet) || return 1
    export CI_SUBNET
    {
        ci_x=0
        timeout "$ci_limit" docker compose -p "$ci_proj" -f "$ci_file" run --rm "$ci_service" || ci_x=$?
        echo "$ci_x" >"$ci_rcfile"
    } 2>&1 | tee "$ci_log"
    ci_rc=$(cat "$ci_rcfile")
    rm -f "$ci_rcfile"
    if [ "$ci_rc" -eq 124 ]; then
        echo "ci: the service $ci_service did not end in $ci_limit seconds" >&2
    fi
    if [ "$ci_rc" -ne 0 ]; then
        docker compose -p "$ci_proj" -f "$ci_file" logs --tail 200 || true
    fi
    docker compose -p "$ci_proj" -f "$ci_file" down -v --remove-orphans >/dev/null 2>&1 || true
    ci_net_release "$CI_SUBNET"
    return "$ci_rc"
}

# ---- The merge gate (16.17) ----

CI_MILESTONES="M0 M1 M2 M3a M3b M4 M5 M6 M7 MPG MMG MKF MPQ MMY MRD"

# ci_ms_index MILESTONE : print the position of the milestone in the order M0..M7, MPG, MMG, MKF, MPQ, MMY, MRD (MPG is after M7, MMG after MPG, MKF after MMG, MPQ after MKF, MMY after MPQ, MRD after MMY).
ci_ms_index() {
    ci_i=0
    for ci_m in $CI_MILESTONES; do
        if [ "$ci_m" = "$1" ]; then
            echo "$ci_i"
            return 0
        fi
        ci_i=$((ci_i + 1))
    done
    ci_die "unknown milestone '$1' in tests/ci/milestone"
}

# ci_gate_cases JOB : print the case tokens of JOB that the gate requires, with the milestone of
# tests/ci/milestone, one token for each line. A token that starts with "!" removes cases.
ci_gate_cases() {
    ci_cur=$(ci_ms_index "$(tr -d ' \n' <"$ROOT/tests/ci/milestone")")
    while read -r ci_ms ci_job ci_ids; do
        case $ci_ms in '' | '#'*) continue ;; esac
        [ "$ci_job" = "$1" ] || continue
        [ "$(ci_ms_index "$ci_ms")" -le "$ci_cur" ] || continue
        printf '%s\n' "$ci_ids" | tr ',' '\n'
    done <"$ROOT/tests/ci/gate-cases.txt"
}

# ci_case_listed CASE : read tokens on stdin; print "yes" when the gate requires the case.
ci_case_listed() {
    awk -v c="$1" '
    function num(s) { sub(/^[^0-9]*/, "", s); sub(/[^0-9].*$/, "", s); return s + 0 }
    function pre(s) { sub(/[0-9].*$/, "", s); return s }
    function match_token(t, c,    a, lo, hi, p) {
        if (t == "-" || t == "") return 0
        if (t == "*") return 1
        if (index(t, "..") > 0) {
            split(t, a, /\.\./)
            if (pre(a[1]) != pre(c)) return 0
            if (c !~ /^[A-Za-z-]+[0-9]+$/) return 0
            return (num(c) >= num(a[1]) && num(c) <= num(a[2]))
        }
        if (t ~ /\*$/) { p = substr(t, 1, length(t) - 1); return index(c, p) == 1 }
        return t == c
    }
    { t = $0
      if (substr(t, 1, 1) == "!") { if (match_token(substr(t, 2), c)) excluded = 1 }
      else if (match_token(t, c)) listed = 1 }
    END { print (listed && !excluded) ? "yes" : "no" }'
}

# ci_failed_cases LOG : print the case ids of the tests that failed in a cargo test log.
# Convention: a test name starts with the case id, for example a01_list (A01), k14a_env (K14a),
# sc_44_x (SC-44), g05_health (G05). Other tests give no case id.
ci_cases_in_log() {
    # $1 = log, $2 = ok or FAILED. The sed removes the prefix "service-1  | " of compose.
    sed 's/^[^|]*| *//' "$1" | awk -v want="$2" '
    $1 == "test" && $NF == want {
        name = $2
        sub(/^.*::/, "", name)
        if (match(name, /^(sc|sv|sp|sx)_[0-9]+/)) {
            id = toupper(substr(name, 1, 2)) "-" substr(name, 4, RLENGTH - 3)
            print id
        } else if (match(name, /^[a-zA-Z]+[0-9]+[a-z]?/)) {
            s = substr(name, 1, RLENGTH)
            if (match(s, /^[a-zA-Z]+/)) {
                letters = toupper(substr(s, 1, RLENGTH)); rest = substr(s, RLENGTH + 1)
                print letters rest
            }
        }
    }' | sort -u
}

# ci_show_failures LOG... : print to the error output the report of each failed test of the cargo test logs.
# The report starts at the line "failures:" of the log. The job log of the hosted CI shows only this output.
ci_show_failures() {
    for csf_log in "$@"; do
        [ -f "$csf_log" ] || continue
        sed 's/^[^|]*| *//' "$csf_log" | awk '/^failures:$/ { on = 1 } on { print; n++ } n >= 80 { exit }' >&2
    done
}

# ci_gate_evaluate JOB LOG RUN_STATUS : the verdict of a job with gate cases.
# Fail when a required case failed or did not run, or when the run failed with no failed case.
# Other results are for information only. Returns 0 or 1.
ci_gate_evaluate() {
    ci_job=$1
    ci_logf=$2
    ci_status=$3
    mkdir -p "$ROOT/target"
    # A file for each call: a job can call this function for two versions at the same time.
    ci_tokens=$(mktemp "$ROOT/target/ci-gate-$ci_job.XXXXXX")
    ci_gate_cases "$ci_job" >"$ci_tokens"
    ci_failed=$(ci_cases_in_log "$ci_logf" FAILED)
    ci_passed=$(ci_cases_in_log "$ci_logf" ok)
    ci_bad=0
    for ci_c in $ci_failed; do
        if [ "$(ci_case_listed "$ci_c" <"$ci_tokens")" = yes ]; then
            echo "GATE FAIL: required case $ci_c failed"
            ci_bad=1
        else
            echo "info: case $ci_c failed (not in the gate list of $(cat "$ROOT/tests/ci/milestone"))"
        fi
    done
    # A required case that did not run: only exact ids and ranges of the log can be tested.
    while read -r ci_tok; do
        case $ci_tok in '' | '-' | '!'* | '*' | *'*') continue ;; esac
        case $ci_tok in
        *..*)
            ci_p=${ci_tok%%..*}
            ci_q=${ci_tok##*..}
            ci_pp=$(printf '%s' "$ci_p" | sed 's/[0-9]*$//')
            ci_lo=$(printf '%s' "$ci_p" | sed 's/^[^0-9]*//')
            ci_hi=$(printf '%s' "$ci_q" | sed 's/^[^0-9]*//')
            ci_n=$(printf '%s' "$ci_lo" | sed 's/^0*\([0-9]\)/\1/')
            ci_hi=$(printf '%s' "$ci_hi" | sed 's/^0*\([0-9]\)/\1/')
            ;;
        *) ci_n=0 ci_hi=0 ci_pp= ci_lo= ;;
        esac
        if [ -n "$ci_pp" ]; then
            ci_width=${#ci_lo}
            while [ "$ci_n" -le "$ci_hi" ]; do
                ci_id=$(printf '%s%0*d' "$ci_pp" "$ci_width" "$ci_n")
                if ! printf '%s\n%s\n' "$ci_passed" "$ci_failed" | grep -qx "$ci_id"; then
                    echo "GATE FAIL: required case $ci_id did not run"
                    ci_bad=1
                fi
                ci_n=$((ci_n + 1))
            done
        else
            if ! printf '%s\n%s\n' "$ci_passed" "$ci_failed" | grep -qx "$ci_tok"; then
                echo "GATE FAIL: required case $ci_tok did not run"
                ci_bad=1
            fi
        fi
    done <"$ci_tokens"
    if [ "$ci_status" -ne 0 ] && [ -z "$ci_failed" ]; then
        echo "GATE FAIL: the run failed with no failed case (build or infrastructure error)"
        ci_bad=1
    fi
    if [ "$ci_bad" -eq 0 ] && [ "$ci_status" -ne 0 ]; then
        echo "info: the run has failed cases, none of them required by the gate"
    fi
    rm -f "$ci_tokens"
    return "$ci_bad"
}
