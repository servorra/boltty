#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 1 || $1 != /* ]]; then
    echo 'Usage: vendor-tarball.sh /absolute/path/boltty-VERSION.tar.gz' >&2
    exit 2
fi
output=$1
root=$(git rev-parse --show-toplevel)
cd "$root"
version=$(python3 scripts/packaging-version.py --check --tarball "$output")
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
archive_version=$(python3 scripts/packaging-version.py --check --tarball "$output")
[[ $archive_version == "$version" ]] || { echo "FAIL: committed Cargo version $archive_version differs from workspace $version" >&2; exit 1; }
mkdir -p .cargo
cargo vendor --locked --offline vendor > .cargo/config.toml
mkdir -p "$(dirname "$output")"
tar -czf "$output" -C "$work" "boltty-$version"
