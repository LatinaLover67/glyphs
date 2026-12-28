#!/usr/bin/env bash
# A desktop of its own for the end-to-end test, on a computer without a screen. Usage: test/ci/linux.sh <window manager> <command...>
set -eu
wm=$1; shift
export DISPLAY=:99 XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=XFCE
unset WAYLAND_DISPLAY
Xvfb :99 -screen 0 1920x1080x24 +extension Composite > /dev/null 2>&1 & server=$!
trap 'kill $server 2> /dev/null || true' EXIT
for _ in $(seq 50); do xdpyinfo > /dev/null 2>&1 && break; sleep 0.1; done
dbus-run-session -- bash -c '
  wm=$1; shift
  case $wm in xfwm4) xfwm4 --compositor=on > /dev/null 2>&1 & ;; *) $wm > /dev/null 2>&1 & ;; esac
  sleep 2
  "$@"
' _ "$wm" "$@"
