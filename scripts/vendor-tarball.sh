#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 1 || $1 != /* ]]; then
    echo 'Usage: vendor-tarball.sh /absolute/path/boltty-VERSION.tar.gz' >&2
    exit 2
fi
output=$1
root=$(git rev-parse --show-toplevel)
cd "$root"
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
build="${BOLTTY_PACKAGE_BUILD_DIR:-${CARGO_TARGET_DIR:-$root/target}/packaging}"
: "${CARGO_HOME:?set CARGO_HOME}"
lock="${BOLTTY_BUILD_LOCK:-${CARGO_TARGET_DIR:-$root/target}/.build.lock}"
export CARGO_TARGET_DIR="$build/target"
export CARGO_NET_OFFLINE=true
mkdir -p "$build"
work=$(mktemp -d "$build/vendor.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/boltty-$version"
git archive HEAD | tar -x -C "$work/boltty-$version"
cd "$work/boltty-$version"
mkdir -p .cargo
flock "$lock" cargo vendor --locked --offline vendor > .cargo/config.toml
mkdir -p "$(dirname "$output")"
tar -czf "$output" -C "$work" "boltty-$version"
