#!/usr/bin/env bash
# A Wayland desktop of its own on a computer without a screen. Usage: test/ci/wayland.sh <gnome|kde|sway|hyprland|labwc> <command...>
set -u
desk=$1; shift
export XDG_RUNTIME_DIR; XDG_RUNTIME_DIR=$(mktemp -d /tmp/run-XXXXXX); chmod 700 "$XDG_RUNTIME_DIR"
export XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=0
unset DISPLAY WAYLAND_DISPLAY
case $desk in gnome) XDG_CURRENT_DESKTOP=GNOME ;; kde) XDG_CURRENT_DESKTOP=KDE; export KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 ;; sway) XDG_CURRENT_DESKTOP=sway ;; hyprland) XDG_CURRENT_DESKTOP=Hyprland ;; *) XDG_CURRENT_DESKTOP=wlroots ;; esac
export XDG_CURRENT_DESKTOP DESK=$desk
# What a real computer has before anybody signs in: a system bus, and somebody on it who knows about sessions.
if [ ! -S /run/dbus/system_bus_socket ]; then sudo -n mkdir -p /run/dbus; sudo -n dbus-daemon --system --fork > /tmp/system-bus.txt 2>&1; fi
if [ "$desk" = gnome ] && ! gdbus call --system --dest org.freedesktop.login1 --object-path /org/freedesktop/login1 --method org.freedesktop.DBus.Peer.Ping > /dev/null 2>&1; then
  sudo -n python3 -m dbusmock --system --template logind > /tmp/logind.txt 2>&1 & sleep 2
fi
exec dbus-run-session -- bash -c '
  log=/tmp/desk-$DESK.txt
  (pipewire & sleep 0.5; wireplumber & command -v pipewire-pulse > /dev/null && pipewire-pulse) > /tmp/pipewire.txt 2>&1 &
  export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman WLR_RENDERER_ALLOW_SOFTWARE=1
  case $DESK in
    gnome) if gnome-shell --help 2>&1 | grep -q -- --wayland; then w=--wayland; else w=; fi
      gnome-shell --headless --unsafe-mode $w --virtual-monitor 1920x1080 > $log 2>&1 & ;;
    kde) kwin_wayland --virtual --width 1920 --height 1080 --xwayland --socket wayland-0 > $log 2>&1 & ;;
    sway) printf "output HEADLESS-1 resolution 1920x1080\nxwayland force\ndefault_border none\n" > /tmp/sway.conf; sway -c /tmp/sway.conf > $log 2>&1 & ;;
    hyprland) printf "monitor=,1920x1080@60,0x0,1\nanimations {\n enabled=false\n}\n" > /tmp/hypr.conf; HYPRLAND_HEADLESS_ONLY=1 AQ_BACKENDS=headless Hyprland -c /tmp/hypr.conf > $log 2>&1 & ;;
    labwc) labwc > $log 2>&1 & ;;
  esac
  desktop=$!
  for _ in $(seq 100); do
    s=$(ls "$XDG_RUNTIME_DIR" | grep -E "^wayland-[0-9]+$" | head -1); [ -n "$s" ] && break
    kill -0 $desktop 2> /dev/null || break; sleep 0.1
  done
  [ -n "${s:-}" ] || { echo "The desktop did not start:"; tail -12 $log; tail -n 25 "$XDG_RUNTIME_DIR"/hypr/*/hyprland.log 2> /dev/null; ls /dev/dri 2>&1; exit 1; }
  export WAYLAND_DISPLAY=$s
  for _ in $(seq 60); do
    x=$(ls /tmp/.X11-unix 2> /dev/null | sed s/^X// | sort -n | tail -1); [ -n "$x" ] && break; sleep 0.1
  done
  # Those that make X safe need the key to it.
  export DISPLAY=:${x:-0}
  a=$(ls -t "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* "$XDG_RUNTIME_DIR"/xauth_* 2> /dev/null | head -1); [ -n "$a" ] && export XAUTHORITY=$a
  h=$(ls "$XDG_RUNTIME_DIR/hypr" 2> /dev/null | head -1); [ -n "$h" ] && export HYPRLAND_INSTANCE_SIGNATURE=$h
  w=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.* 2> /dev/null | head -1); [ -n "$w" ] && export SWAYSOCK=$w
  echo "The desktop is there after $SECONDS s: $s, X $DISPLAY"
  timeout 10 dbus-update-activation-environment --all > /dev/null 2>&1 || echo "no activation environment"
  sleep 3
  "$@"; code=$?; echo "It ended with $code after $SECONDS s"
  kill $desktop 2> /dev/null; exit $code
' _ "$@"
