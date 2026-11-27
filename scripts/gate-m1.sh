#!/bin/sh
set -eu
. "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/gate-render-env.sh"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)/target}"
exec python3 "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/gate-m1.py" "$@"
