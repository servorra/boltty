#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 1 || $1 != /* ]]; then
    echo 'Usage: vendor-tarball.sh /absolute/path/boltty-0.3.3.tar.gz' >&2
    exit 2
fi
output=$1
root=$(git rev-parse --show-toplevel)
cd "$root"
version=0.3.3
build=/tmp/boltty-pkg
export CARGO_HOME=/tmp/boltty-cargo
export CARGO_TARGET_DIR="$build/target"
export CARGO_NET_OFFLINE=true
mkdir -p "$build"
work=$(mktemp -d "$build/vendor.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/boltty-$version"
git archive HEAD | tar -x -C "$work/boltty-$version"
cd "$work/boltty-$version"
mkdir -p .cargo
cargo vendor --locked --offline vendor > .cargo/config.toml
mkdir -p "$(dirname "$output")"
tar -czf "$output" -C "$work" "boltty-$version"
