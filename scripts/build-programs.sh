#!/usr/bin/env bash
# Builds Boltty's three programs: the window (boltty), then boltty-cli and boltty-server in a cargo run of their own
# (built in one run with the window they would link its graphics libraries). The script takes the build lock for the
# whole build. A release build first cleans the release build of every workspace crate: cargo names a workspace
# crate's output by its path inside the workspace, so checkouts building into one CARGO_TARGET_DIR overwrite each
# other's crates, and a crate last built from another checkout can count as up to date.
#
# Usage: scripts/build-programs.sh [--faults] [--static] [CARGO_ARG...]  (the two options may stand anywhere)
#   --faults  with the control-faults feature, which behaves as a release build until a gate plants a fault
#   --static  only boltty-server and boltty-cli, for x86_64-unknown-linux-musl: statically linked, with no shared
#             library needed, for a VPS or any Linux (the window needs the system's graphics libraries, so it has no
#             static build). Needs `rustup target add x86_64-unknown-linux-musl` and a C compiler for that target:
#             musl-gcc (Arch: musl, Debian: musl-tools) or the one CC_x86_64_unknown_linux_musl names. The programs
#             are in target/x86_64-unknown-linux-musl/ (below CARGO_TARGET_DIR when it is set).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
lock=${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}
faults=false
static=false
# Cleans the release build of every workspace member (cargo metadata names them), for the target the build uses.
clean_workspace() {
    local members package clean=(--release)
    members=$(cargo metadata --no-deps --format-version 1 --offline |
        grep -oE '"name":"[^"]+","version":"[^"]*","id":"path\+file' | cut -d'"' -f4)
    if [[ -z $members ]]; then
        echo "build-programs.sh: cargo metadata names no workspace crate to clean" >&2
        return 1
    fi
    for package in $members; do
        clean+=(-p "$package")
    done
    if $static; then
        clean+=(--target "$musl")
    fi
    cargo clean --offline "${clean[@]}"
}

cargo_args=()
for arg in "$@"; do
    case $arg in
        --faults) faults=true ;;
        --static) static=true ;;
        *) cargo_args+=("$arg") ;;
    esac
done
set -- "${cargo_args[@]}"
musl=x86_64-unknown-linux-musl
exec 9> "$lock"
flock 9
if $static; then
    if [[ -z ${CC_x86_64_unknown_linux_musl:-} ]]; then
        if ! command -v musl-gcc > /dev/null; then
            echo "build-programs.sh: --static needs a C compiler for $musl: install musl (musl-gcc) or set" \
                "CC_x86_64_unknown_linux_musl" >&2
            exit 1
        fi
        export CC_x86_64_unknown_linux_musl=musl-gcc
    fi
    set -- --target "$musl" "$@"
fi
# A release build writes the paths of the machine it was built on into its panic and assertion messages: the registry
# crates and git checkouts below the cargo home, the source folder, and a cargo target folder outside it. Mapping them
# to /cargo, /boltty and /target lets a release binary be published. Rust code takes rustc's flag; the C and C++ code
# some crates compile (the tree-sitter parsers, for one) takes the compiler's, through the cc crate's CFLAGS and
# CXXFLAGS. Debug and test builds keep the real paths.
if [[ " $* " == *" --release "* ]]; then
    cargo_home=${CARGO_HOME:-$HOME/.cargo}
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$PWD=/boltty"
    export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$PWD=/boltty"
    export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$PWD=/boltty"
    if [[ ${CARGO_TARGET_DIR:-} == /* ]]; then
        export RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$CARGO_TARGET_DIR=/target"
        export CFLAGS="$CFLAGS -ffile-prefix-map=$CARGO_TARGET_DIR=/target"
        export CXXFLAGS="$CXXFLAGS -ffile-prefix-map=$CARGO_TARGET_DIR=/target"
    fi
fi
if [[ " $* " == *" --release "* ]]; then
    clean_workspace "$@"
fi
window=()
others=()
if $faults; then
    window=(--features boltty/control-faults)
    others=(--features "boltty-cli/control-faults,boltty-server/control-faults")
fi
if ! $static; then
    cargo build -j 8 -p boltty "${window[@]}" "$@"
fi
cargo build -j 8 -p boltty-cli --bin boltty-cli -p boltty-server --bin boltty-server "${others[@]}" "$@"
