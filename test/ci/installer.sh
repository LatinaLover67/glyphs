#!/usr/bin/env bash
# The installer for Linux in its window, on a desktop without a screen: it finds the system, installs a small package that
# stands for Glyphs, with the system's own way to become root, and opens it. Usage: test/ci/installer.sh <x64|arm64>
set -u
arch=$1 bad=0 from=$PWD/fake file=$PWD/one/Glyphs-linux.run
check() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: \"$2\", not \"$3\""; bad=1; fi; }
. /etc/os-release
check 'it knows this system' "$(sh "$file" --what | tr '\n' ' ')" "$PRETTY_NAME linux-$arch-deb "

rm -rf "$from" pack /tmp/opened-by-installer; mkdir -p "$from" pack/DEBIAN pack/usr/bin
printf '#!/bin/sh\necho "$(id -un)" > /tmp/opened-by-installer; sleep 3; echo still >> /tmp/opened-by-installer\n' > pack/usr/bin/glyphs; chmod 755 pack/usr/bin/glyphs
printf 'Package: glyphs\nVersion: 9.9\nArchitecture: all\nMaintainer: Test <test@example.com>\nDepends: sh | dash\nDescription: stands for Glyphs\n' > pack/DEBIAN/control
name=Glyphs-linux-$arch.deb
dpkg-deb --root-owner-group --build pack "$from/$name" > /dev/null
list() { printf '{"version":"9.9","files":{"linux-%s-deb":{"name":"%s","size":%s,"sha256":"%s"}}}' "$arch" "$name" "$(stat -c %s "$from/$name")" "$1" > "$from/latest.json"; }
right=$(sha256sum "$from/$name" | cut -d ' ' -f 1)
list "$right"
# Nobody is there to type a password, so the system is told not to ask for one.
sudo mkdir -p /etc/polkit-1/localauthority/50-local.d
printf '[test]\nIdentity=unix-user:*\nAction=org.freedesktop.policykit.exec\nResultAny=yes\nResultInactive=yes\nResultActive=yes\n' | sudo tee /etc/polkit-1/localauthority/50-local.d/test.pkla > /dev/null

export DISPLAY=:97; unset WAYLAND_DISPLAY
Xvfb :97 -screen 0 1280x900x24 > /dev/null 2>&1 & server=$!
trap 'kill $server 2> /dev/null' EXIT
sleep 1.5; openbox > /dev/null 2>&1 & sleep 1
xsetroot -solid '#7d93ad' 2> /dev/null
start() { sh "$file" --from="$from" > window.txt 2>&1 & run=$!; id=; for _ in $(seq 40); do id=$(xdotool search --name '^Install Glyphs$' 2> /dev/null | head -1); [ -n "$id" ] && break; sleep 0.2; done; sleep 1.2; }
press() { eval "$(xdotool getwindowgeometry --shell "$id")"; xdotool mousemove $((X + $1)) $((Y + $2)); sleep 0.3; xdotool click 1; }

list "$(printf '0%.0s' $(seq 64))"; start
[ -n "$id" ] || { echo 'FAIL  no window'; cat window.txt; exit 1; }
check 'its size' "$(xdotool getwindowgeometry "$id" | grep -o '[0-9]*x[0-9]*')" 440x520
import -window root seen1.png
press 220 415; sleep 2; import -window root seen2.png
check 'a file that is not the right one is refused' "$(dpkg-query -W -f '${Version}' glyphs 2> /dev/null)" ''
list "$right"; press 220 415; sleep 3.2; import -window root seen3.png
check 'after another try it is installed' "$(dpkg-query -W -f '${Version}' glyphs 2> /dev/null)" 9.9
for _ in $(seq 25); do kill -0 $run 2> /dev/null || break; sleep 0.4; done
kill -0 $run 2> /dev/null && { echo 'FAIL  the window stays'; import -window root seen3.png; bad=1; kill $run; } || echo 'ok    the window closes by itself'
sleep 4
check 'it opened Glyphs, which stays open' "$(tr '\n' ' ' < /tmp/opened-by-installer 2> /dev/null)" "$(id -un) still "
check 'nothing is left behind' "$(ls -d /tmp/glyphs-?????? ~/.cache/glyphs-* 2> /dev/null)" ''
start; press 394 44; sleep 1
kill -0 $run 2> /dev/null && { echo 'FAIL  close does not close'; bad=1; kill $run; } || echo 'ok    close closes'
sudo dpkg -r glyphs > /dev/null
check 'it installs in a terminal, too' "$(sh "$file" --yes --from="$from" 2>&1 | tail -1)" 'Glyphs is installed. Open it from your apps, or run /usr/bin/glyphs'
sudo dpkg -r glyphs > /dev/null
for i in 1 2 3; do convert seen$i.png -gravity center -crop 520x600+0+0 +repage part$i.png; done
convert part1.png part2.png part3.png +append seen.png
cat window.txt | tail -5
[ $bad = 0 ] && echo 'ALL GOOD'
exit $bad
