# shellcheck shell=bash
# Shared by scripts/gate-ai-help.sh and scripts/gate-editor.sh: runs a list of gates, then the older gates that must
# still pass, or with --faults every planted fault on the check it is aimed at. Sourced, never run.
#
# The caller sets, before `full_gate_main "$@"`:
#   NAME     what the summary calls the gate set ("AI help", "editor")
#   GATES    "step:path:binary:speed" each: the gate's script; binary is what it is pointed at ("app" for --app,
#            "probe=ENV=DEFAULT" for --probe from $ENV else DEFAULT, "app+probe=ENV=DEFAULT" for both, "-" for
#            nothing); speed is "speed" for a gate with timing checks, which waits for a quiet machine first
#   FAULTS   "path:fault:check" each
#   NO_ONLY  paths of gates without --only (a fault runs the whole gate; the named check must still fail)
#   OLDER    older gate scripts that must still pass (not run with --faults)
#
# Binaries are pinned: BOLTTY_BIN (else target/release/boltty) and every probe are copied into a private
# folder first, so a build by someone else during the run changes nothing. Nothing is built here; a missing binary is a
# FAIL naming the command that builds it. A gate that starts a window or a server runs under the gate lock
# (BOLTTY_GATE_LOCK, else boltty-gate.lock in BOLTTY_GATE_TMP or TMPDIR), with no display or session bus of the
# caller's, and is told so by BOLTTY_GATE_LOCK_HELD=1: a gate that takes that lock itself must then not take it again.
# Prints one "ok:", "CAUGHT:" or "FAIL:" line per step, then "PASS: ..." or "FAIL: ...", with the time taken.

GATE_TMP=${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}
GATE_LOCK=${BOLTTY_GATE_LOCK:-$GATE_TMP/boltty-gate.lock}
# The longest a speed gate waits for the machine to quieten, and what quiet means (load average per CPU).
QUIET_WAIT_S=${BOLTTY_QUIET_WAIT_S:-600}
QUIET_LOAD=${BOLTTY_QUIET_LOAD:-0.5}

failed=0
started=$(date +%s)
ok() { echo "ok: $*"; }
fail() {
  echo "FAIL: $*"
  failed=1
}
summary() { grep '^FAIL' <<<"$1" | head -n 3 | tr '\n' ';' || true; }
took() {
  local seconds=$(($(date +%s) - started))
  printf '%dm%02ds' $((seconds / 60)) $((seconds % 60))
}

# pin VAR PATH BUILD: copies the binary at PATH into the pin folder and sets VAR to the copy's path; FAIL when it is
# missing (VAR then names the missing path, so the gates report it too).
# shellcheck disable=SC2034 # `into` is a nameref: the caller reads what it is set to
pin() {
  local -n into=$1
  local file
  file=$(realpath -m "$2")
  if [[ ! -x $file ]]; then
    fail "no binary at $file (build it with \`$3\`)"
    into=$file
    return
  fi
  cp "$file" "$PIN_DIR/$(basename "$file")"
  into="$PIN_DIR/$(basename "$file")"
}

# wait_quiet: until the 1-minute load average per CPU is at most QUIET_LOAD, at most QUIET_WAIT_S seconds.
wait_quiet() {
  local cpus deadline load
  cpus=$(nproc)
  deadline=$(($(date +%s) + QUIET_WAIT_S))
  while :; do
    load=$(cut -d' ' -f1 /proc/loadavg)
    if awk -v l="$load" -v c="$cpus" -v q="$QUIET_LOAD" 'BEGIN { exit !(l / c <= q) }'; then
      return 0
    fi
    if (($(date +%s) >= deadline)); then
      echo "note: load $load on $cpus CPUs after ${QUIET_WAIT_S}s; the speed checks run anyway"
      return 0
    fi
    sleep 10
  done
}

# The arguments that point a gate at the pinned binaries, from its GATES entry's binary field.
paths_for() {
  local binary=$1 out=() spec env default probe
  [[ $binary == app || $binary == app+* ]] && out+=(--app "$APP")
  if [[ $binary == *probe=* ]]; then
    spec=${binary#*probe=}
    env=${spec%%=*}
    default=${spec#*=}
    probe=${PROBES[$env]:-}
    [[ -z $probe ]] && probe=$(realpath -m "${!env:-$default}")
    out+=(--probe "$probe")
  fi
  echo "${out[@]}"
}

# run_gate PATH BINARY ARGS...: one gate under the gate lock, pointed at the pinned binaries; sets output and status.
run_gate() {
  local path=$1 binary=$2
  shift 2
  local paths
  read -r -a paths <<<"$(paths_for "$binary")"
  status=0
  # BOLTTY_GATE_LOCK_HELD is set for this gate alone: the older gates run later without the lock and take it themselves.
  output=$(env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS BOLTTY_BIN="$APP" \
    BOLTTY_GATE_LOCK_HELD=1 flock "$GATE_LOCK" python3 "$path" "${paths[@]}" "$@" 2>&1) || status=$?
}

binary_of() {
  local entry listed binary
  for entry in "${GATES[@]}"; do
    IFS=: read -r _ listed binary _ <<<"$entry"
    [[ $listed == "$1" ]] && echo "$binary" && return
  done
  echo -
}

full_gate_main() {
  PIN_DIR=$(mktemp -d "$GATE_TMP/boltty-full-gate-pin.XXXXXX")
  trap 'rm -rf "$PIN_DIR"' EXIT
  pin APP "${BOLTTY_BIN:-target/release/boltty}" \
    "scripts/build-programs.sh --faults --release"
  # The window starts the server beside it, and gates call the commands there.
  local sibling pinned_sibling
  for sibling in boltty-server boltty-cli; do
    pin pinned_sibling "$(dirname "$(realpath -m "${BOLTTY_BIN:-target/release/boltty}")")/$sibling" \
      "scripts/build-programs.sh --faults --release"
  done
  declare -gA PROBES=()
  local entry step path binary speed spec env default
  for entry in "${GATES[@]}"; do
    IFS=: read -r _ _ binary _ <<<"$entry"
    [[ $binary == *probe=* ]] || continue
    spec=${binary#*probe=}
    env=${spec%%=*}
    default=${spec#*=}
    [[ -n ${PROBES[$env]:-} ]] && continue
    local pinned
    pin pinned "${!env:-$default}" "the cargo build its gate's docstring names"
    PROBES[$env]=$pinned
  done
  ((failed)) || ok "binaries pinned in $PIN_DIR"

  for entry in "${GATES[@]}"; do
    IFS=: read -r step path binary speed <<<"$entry"
    [[ $speed == speed ]] && wait_quiet
    run_gate "$path" "$binary"
    if ((status == 0)) && [[ $(tail -n 1 <<<"$output") == PASS ]]; then
      ok "$step $(basename "$path"): $(grep -c '^PASS ' <<<"$output") checks pass"
    else
      fail "$step $(basename "$path") (exit $status): $(summary "$output")"
    fi
  done

  if [[ ${1:-} == --faults ]]; then
    local caught=0 fault check only whole
    for entry in "${FAULTS[@]}"; do
      IFS=: read -r path fault check <<<"$entry"
      only=(--only "$check")
      for whole in "${NO_ONLY[@]}"; do [[ $path == "$whole" ]] && only=(); done
      run_gate "$path" "$(binary_of "$path")" --fault "$fault" "${only[@]}"
      if ((status != 0)) && grep -q "^FAIL $check " <<<"$output"; then
        echo "CAUGHT: $fault by $check ($(basename "$path"))"
        caught=$((caught + 1))
      else
        fail "planted fault $fault was not caught by $check in $(basename "$path") (exit $status): $(summary "$output")"
      fi
    done
    if ((failed == 0 && caught == ${#FAULTS[@]})); then
      echo "PASS: $NAME gates pass and catch all $caught planted faults, in $(took)"
      exit 0
    fi
    echo "FAIL: $NAME gates caught $caught of ${#FAULTS[@]} planted faults, in $(took)"
    exit 1
  fi

  local gate
  for gate in "${OLDER[@]}"; do
    status=0
    output=$(BOLTTY_BIN=$APP bash "$gate" 2>&1) || status=$?
    if ((status == 0)); then ok "$gate: $(tail -n 1 <<<"$output")"; else fail "$gate (exit $status): $(summary "$output")"; fi
  done

  if ((failed)); then
    echo "FAIL: $NAME, in $(took)"
    exit 1
  fi
  echo "PASS: $NAME, in $(took)"
}
