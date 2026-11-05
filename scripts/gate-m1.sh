#!/bin/sh
set -eu
. "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/gate-render-env.sh"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/boltty}"
export CARGO_HOME="${CARGO_HOME:-/tmp/boltty-cargo}"
exec python3 "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/gate-m1.py" "$@"
