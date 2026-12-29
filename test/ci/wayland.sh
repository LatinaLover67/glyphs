#!/usr/bin/env bash
# A Wayland desktop of its own on a computer without a screen. Usage: test/ci/wayland.sh <gnome|kde|sway|hyprland|labwc> <command...>
set -u
desk=$1; shift
export XDG_RUNTIME_DIR; XDG_RUNTIME_DIR=$(mktemp -d /tmp/run-XXXXXX); chmod 700 "$XDG_RUNTIME_DIR"
export LANG=C.UTF-8 XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=0
unset DISPLAY WAYLAND_DISPLAY
# What an earlier one has left behind would be taken for this one.
rm -f /tmp/.X11-unix/X* /tmp/.X*-lock 2> /dev/null
case $desk in gnome) XDG_CURRENT_DESKTOP=GNOME ;; kde) XDG_CURRENT_DESKTOP=KDE; export KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 ;; sway) XDG_CURRENT_DESKTOP=sway ;; hyprland) XDG_CURRENT_DESKTOP=Hyprland ;; *) XDG_CURRENT_DESKTOP=wlroots ;; esac
export XDG_CURRENT_DESKTOP DESK=$desk
# What a real computer has before anybody signs in: a system bus, and somebody on it who knows about sessions.
if [ ! -S /run/dbus/system_bus_socket ]; then sudo -n mkdir -p /run/dbus; sudo -n dbus-daemon --system --fork > /tmp/system-bus.txt 2>&1; fi
if [ "$desk" = gnome ] && ! gdbus call --system --dest org.freedesktop.login1 --object-path /org/freedesktop/login1 --method org.freedesktop.DBus.Peer.Ping > /dev/null 2>&1; then
  sudo -n python3 -m dbusmock --system --template logind > /tmp/logind.txt 2>&1 & sleep 2
fi
exec dbus-run-session -- bash -c '
  todo=("$@")
  log=/tmp/desk-$DESK.txt
  (pipewire & sleep 0.5; wireplumber & command -v pipewire-pulse > /dev/null && pipewire-pulse) > /tmp/pipewire.txt 2>&1 &
  export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman WLR_RENDERER_ALLOW_SOFTWARE=1
  case $DESK in
    gnome) if gnome-shell --help 2>&1 | grep -q -- --wayland; then w=--wayland; else w=; fi
      # It is found at the start only. A person logs out and in again for it.
      [ -n "${EXTENSION:-}" ] && node -e "import(process.cwd() + \"/src/main/wayland/extension.ts\").then((m) => m.addExtension()).then(() => console.log(\"the extension is there\"), (e) => console.log(e))"
      gnome-shell --headless --unsafe-mode $w --virtual-monitor 1920x1080 > $log 2>&1 & ;;
    kde) export QT_LOGGING_RULES="kwin_libeis.debug=true"
      set -- kwin_wayland --virtual --width 1920 --height 1080 --xwayland --socket wayland-0
      # Says where it was when it breaks down.
      command -v gdb > /dev/null && set -- gdb -q -batch -ex "set debuginfod enabled off" -ex "handle SIGPIPE SIGUSR1 SIGUSR2 nostop noprint pass" -ex run -ex "bt 30" --args "$@"
      "$@" > $log 2>&1 & ;;
    sway) printf "output HEADLESS-1 resolution 1920x1080\nxwayland force\ndefault_border none\n" > /tmp/sway.conf; sway -c /tmp/sway.conf > $log 2>&1 & ;;
    hyprland) printf "hl.config({ debug = { disable_logs = false, enable_stdout_logs = true }, animations = { enabled = false } })\nhl.monitor({ output = \"\", mode = \"1920x1080@60\", position = \"0x0\", scale = 1 })\n" > /tmp/hypr.lua; card=$(for c in /sys/class/drm/card[0-9]; do readlink -f $c | grep -q vkms && echo /dev/dri/${c##*/}; done | head -1)
      sudo -n env SEATD_VTBOUND=0 seatd -u tester > /tmp/seatd.txt 2>&1 & sleep 1; export LIBSEAT_BACKEND=seatd AQ_DRM_DEVICES=$card; echo "screen of $card"
      AQ_TRACE=1 HYPRLAND_TRACE=1 Hyprland -c /tmp/hypr.lua > $log 2>&1 & ;;
    labwc) labwc > $log 2>&1 & ;;
  esac
  desktop=$!
  for _ in $(seq 300); do
    s=$(ls "$XDG_RUNTIME_DIR" | grep -E "^wayland-[0-9]+$" | head -1); [ -n "$s" ] && break
    kill -0 $desktop 2> /dev/null || break; sleep 0.1
  done
  [ -n "${s:-}" ] || { echo "The desktop did not start:"; grep -avE "Creating the|rlimit" $log | tail -40; tail -5 /tmp/seatd.txt 2> /dev/null; exit 1; }
  export WAYLAND_DISPLAY=$s
  for _ in $(seq 60); do [ -n "$(ls /tmp/.X11-unix 2> /dev/null)" ] && break; sleep 0.1; done
  # Those that make X safe need the key to it.
  a=$(ls -t "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* "$XDG_RUNTIME_DIR"/xauth_* 2> /dev/null | head -1); [ -n "$a" ] && export XAUTHORITY=$a
  # Some open a second one for themselves, which answers nobody else.
  for x in $(ls /tmp/.X11-unix | sed s/^X// | sort -n); do export DISPLAY=:$x; timeout 5 xdpyinfo > /dev/null 2>&1 && break; echo "X :$x does not answer"; done
  h=$(ls "$XDG_RUNTIME_DIR/hypr" 2> /dev/null | head -1); [ -n "$h" ] && export HYPRLAND_INSTANCE_SIGNATURE=$h
  w=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.* 2> /dev/null | head -1); [ -n "$w" ] && export SWAYSOCK=$w
  echo "The desktop is there after $SECONDS s: $s, X $DISPLAY"
  timeout 10 dbus-update-activation-environment --all > /dev/null 2>&1 || echo "no activation environment"
  sleep 3
  # After signing in, GNOME shows its overview, which takes all keys.
  [ $DESK = gnome ] && gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.gnome.Shell.Eval "Main.overview.hide()"
  [ $DESK = labwc ] && wlr-randr --output HEADLESS-1 --custom-mode 1920x1080
  sleep 1
  "${todo[@]}"; code=$?; echo "It ended with $code after $SECONDS s"
  kill $desktop 2> /dev/null; exit $code
' _ "$@"
