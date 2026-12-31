#!/usr/bin/env bash
# A picture of the whole screen, taken by the desktop itself and not by Glyphs. Usage: test/ci/shoot.sh <file.png>
case ${DESK:-} in
  gnome) rm -f "$1"; gdbus call --session --dest org.gnome.Shell.Screenshot --object-path /org/gnome/Shell/Screenshot --method org.gnome.Shell.Screenshot.Screenshot true false "$1" ;;
  kde) spectacle -b -n -f -o "$1" ;;
  *) grim "$1" ;;
esac > /tmp/shoot.txt 2>&1 || { code=$?; tail -5 /tmp/shoot.txt; exit $code; }
