#!/usr/bin/env bash
# Sourced by the gate wrappers.
#
# start_private_xvfb GEOMETRY [LOG] starts a private Xvfb on a free display from :100 up (never :0 to :99, the
# desktop) and sets xvfb_pid and xvfb_number in the calling shell. Run it directly, not in $(...), so the caller can
# stop the server by its process ID. It is safe while other gates start displays at the same moment: a number that
# looks free is only a guess, since another gate may pick it before either server runs. Started with -displayfd, the
# X server writes no lock file; it claims its number by binding the abstract socket @/tmp/.X11-unix/X<N>, which fails
# while another server holds it, and writes the number to -displayfd only once it listens. So a number counts as ours
# only when our Xvfb wrote it; an Xvfb that lost the number exits without writing, and the next number is tried.
# Waiting for the socket file instead would take another gate's server as ours.
#
# run_on_private_display GEOMETRY COMMAND [ARGS...] runs COMMAND with DISPLAY set to such a private Xvfb, then stops
# that Xvfb and waits for it to be gone, so its socket and lock are removed before this returns. Returns COMMAND's
# status. (Not `xvfb-run -a`: it kills its server without waiting, and the next start could pick the number while the
# old server still removes its socket.)

start_private_xvfb() {
  local geometry=$1 log=${2:-/dev/null} number reply waited
  reply=$(mktemp)
  for ((number = 100; number < 200; number++)); do
    [[ -e /tmp/.X11-unix/X$number || -e /tmp/.X11-unix/X${number}_ || -e /tmp/.X$number-lock ]] && continue
    grep -q "@/tmp/.X11-unix/X$number\$" /proc/net/unix && continue
    : >"$reply"
    Xvfb ":$number" -displayfd 3 -screen 0 "$geometry" -nolisten tcp 3>"$reply" >"$log" 2>&1 9>&- &
    xvfb_pid=$!
    waited=0
    while [[ ! -s $reply ]] && kill -0 "$xvfb_pid" 2>/dev/null && ((waited < 200)); do
      sleep 0.1
      waited=$((waited + 1))
    done
    if [[ $(tr -d '[:space:]' <"$reply") == "$number" ]]; then
      xvfb_number=$number
      rm -f "$reply"
      return 0
    fi
    kill "$xvfb_pid" 2>/dev/null || true
    wait "$xvfb_pid" 2>/dev/null || true
  done
  rm -f "$reply"
  echo "private-display: no X display between :100 and :199 could be started" >&2
  return 1
}

run_on_private_display() {
  local geometry=$1 status=0 xvfb_pid xvfb_number
  shift
  start_private_xvfb "$geometry" || return 1
  env DISPLAY=":$xvfb_number" "$@" || status=$?
  kill "$xvfb_pid" 2>/dev/null || true
  wait "$xvfb_pid" 2>/dev/null || true
  return "$status"
}
