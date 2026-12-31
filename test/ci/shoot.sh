#!/usr/bin/env bash
# A picture of the whole screen, taken by the desktop itself and not by Glyphs. Usage: test/ci/shoot.sh <file.png>
case ${DESK:-} in
  gnome)
    # It says so before the picture is written, and now and then none comes.
    for _ in 1 2 3; do
      rm -f "$1"; gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.gnome.Shell.Eval "const {Shell, Gio} = imports.gi; const f = Gio.File.new_for_path('$1').replace(null, false, 0, null); const s = global.shot = new Shell.Screenshot(); s.screenshot(true, f, (o, r) => { try { o.screenshot_finish(r); } catch (e) { f.write(String(e), null); } f.close(null); });"
      for _ in $(seq 30); do tail -c 12 "$1" 2> /dev/null | grep -aq IEND && break 2; sleep 0.1; done
    done ;;
  kde) spectacle -b -n -f -o "$1" ;;
  *) grim "$1" ;;
esac > /tmp/shoot.txt 2>&1 || { code=$?; tail -5 /tmp/shoot.txt; exit $code; }
