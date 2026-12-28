#!/usr/bin/env bash
# Installs what people download, and has the installed app check itself.
set -u
cd "$(dirname "$0")/../.."
out=release/publish bad=0
ls -la "$out"; cat "$out"/files-*.json
if [ "$(uname)" = Darwin ]; then
  hdiutil attach -quiet -nobrowse -mountpoint /tmp/glyphs-disk "$out"/Glyphs-mac-*.dmg || bad=1
  ls -la /tmp/glyphs-disk
  ditto /tmp/glyphs-disk/Glyphs.app /Applications/Glyphs.app || bad=1
  hdiutil detach -quiet /tmp/glyphs-disk
  codesign -dv /Applications/Glyphs.app 2>&1 | head -5
  echo "needs macOS $(plutil -extract LSMinimumSystemVersion raw -o - /Applications/Glyphs.app/Contents/Info.plist)"
  perl -e 'alarm 90; exec @ARGV' /Applications/Glyphs.app/Contents/MacOS/Glyphs --self-check || bad=1
else
  sudo apt-get install -qy ./"$out"/Glyphs-linux-x64.deb > /tmp/apt.txt 2>&1 || { tail -20 /tmp/apt.txt; bad=1; }
  ls -la /opt/Glyphs/chrome-sandbox /usr/bin/glyphs
  echo '--- deb'; timeout 90 bash test/ci/linux.sh "$1" /usr/bin/glyphs --self-check || bad=1
  echo '--- AppImage'
  # Ubuntu lets it run only after this switch, which people would not set. Without it, it has to say so.
  if [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
    timeout 20 "$out"/Glyphs-linux-x64.AppImage --self-check; echo "restricted: $?"
    sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
  fi
  timeout 90 bash test/ci/linux.sh "$1" "$out"/Glyphs-linux-x64.AppImage --self-check || bad=1
  sudo dpkg -r glyphs > /dev/null && test ! -e /opt/Glyphs/Glyphs || bad=1
fi
exit $bad
