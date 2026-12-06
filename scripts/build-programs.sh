#!/usr/bin/env bash
# Builds Boltty's three programs: the window (boltty), then boltty-cli and boltty-server in a cargo run of their own
# (built in one run with the window they would link its graphics libraries). Both runs take the build lock.
#
# Usage: scripts/build-programs.sh [--faults] [CARGO_ARG...]
#   --faults  with the control-faults feature, which behaves as a release build until a gate plants a fault
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
lock=${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}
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
window=()
others=()
if [[ ${1:-} == --faults ]]; then
    shift
    window=(--features boltty/control-faults)
    others=(--features "boltty-cli/control-faults,boltty-server/control-faults")
fi
flock "$lock" cargo build -j 8 -p boltty "${window[@]}" "$@"
flock "$lock" cargo build -j 8 -p boltty-cli --bin boltty-cli -p boltty-server --bin boltty-server "${others[@]}" "$@"
