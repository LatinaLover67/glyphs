#!/usr/bin/env bash
# Installs what people download the way their distribution does it, has the installed app check itself, and removes it
# again. Runs as root in a container. Usage: test/ci/install.sh <deb|rpm|pacman|AppImage|folder> <x64|arm64>
set -u
cd "$(dirname "$0")/../.."
kind=$1 arch=$2 out=$PWD/release/publish bad=0
. /etc/os-release; echo "$PRETTY_NAME, $(uname -m), $kind"
id tester > /dev/null 2>&1 || useradd -m tester
try() { # As somebody who is not root, on a desktop without a screen.
  su tester -c "PATH=/usr/local/bin:/usr/bin:/bin timeout 90 bash test/ci/linux.sh openbox $*" 2>&1 | grep -avE 'dbus-daemon|dconf|^$' | tail -25
  [ "${PIPESTATUS[0]}" = 0 ] || { echo "FAIL  it does not run"; bad=1; }
}
gone() { [ ! -e /opt/Glyphs/Glyphs ] && [ ! -e /usr/bin/glyphs ] && echo 'ok    removed' || { echo 'FAIL  it is still there'; bad=1; }; }
# The one file that everybody downloads finds out by itself what to do. It is checked where it comes to the same as asked for.
what=$(sh "$out/Glyphs-linux.run" --what | tail -1); echo "the installer says: $(sh "$out/Glyphs-linux.run" --what | tr '\n' ' ')"
one() { sh "$out/Glyphs-linux.run" --yes --from="$out"; }
case $kind in
  deb|rpm|pacman)
    [ "$what" = "linux-$arch-$kind" ] || { echo "FAIL  it should be linux-$arch-$kind"; bad=1; }
    one > /tmp/in.txt 2>&1 && tail -2 /tmp/in.txt || { echo 'FAIL  the installer'; tail -15 /tmp/in.txt; bad=1; } ;;
esac
case $kind in
  deb|rpm|pacman)
    ls -l /opt/Glyphs /usr/bin/glyphs; cat /opt/Glyphs/package.txt
    try /usr/bin/glyphs --self-check
    # What the updater does: the same version once more, and then away with it.
    case $kind in
      deb) dpkg -i "$out/Glyphs-linux-$arch.deb" > /tmp/up.txt 2>&1 ;;
      rpm) rpm -U --nosignature --force "$out/Glyphs-linux-$arch.rpm" > /tmp/up.txt 2>&1 ;;
      pacman) pacman -U --noconfirm "$out/Glyphs-linux-$arch.pkg.tar.zst" > /tmp/up.txt 2>&1 ;;
    esac && echo 'ok    updated' || { cat /tmp/up.txt; bad=1; }
    case $kind in deb) dpkg -r glyphs ;; rpm) rpm -e glyphs ;; pacman) pacman -R --noconfirm glyphs ;; esac > /tmp/away.txt 2>&1 || { cat /tmp/away.txt; bad=1; }
    gone
    # The version with Electron updates itself like this, without anything that would be fetched.
    if ls release/before.* > /dev/null 2>&1; then
      { case $kind in
        deb) apt-get install -qy --no-install-recommends ./release/before.deb && dpkg -i "$out/Glyphs-linux-$arch.deb" ;;
        rpm) { command -v dnf > /dev/null && dnf install -qy --nogpgcheck ./release/before.rpm || zypper -nq install --allow-unsigned-rpm ./release/before.rpm; } && rpm -U --nosignature --force "$out/Glyphs-linux-$arch.rpm" ;;
        pacman) pacman -U --noconfirm release/before.pkg.tar.zst && pacman -U --noconfirm "$out/Glyphs-linux-$arch.pkg.tar.zst" ;;
      esac; } > /tmp/over.txt 2>&1 && echo 'ok    updated from the one with Electron' || { echo 'FAIL  the update from the one with Electron'; tail -15 /tmp/over.txt; bad=1; }
      echo "left in the folder: $(ls /opt/Glyphs | tr '\n' ' ')"
      try /usr/bin/glyphs --self-check
    fi ;;
  AppImage) cp "$out/Glyphs-linux-$arch.AppImage" /home/tester/Glyphs.AppImage; chown tester /home/tester/Glyphs.AppImage; chmod 755 /home/tester/Glyphs.AppImage
    try /home/tester/Glyphs.AppImage --self-check ;;
  folder) if [ "$what" = "linux-$arch-folder" ]; then
      su tester -c "sh '$out/Glyphs-linux.run' --yes --from='$out'" 2>&1 | tail -3
      try /home/tester/.local/opt/Glyphs/glyphs --self-check
      exit $bad
    fi
    su tester -c "tar -xzf '$out/Glyphs-linux-$arch.tar.gz' -C /home/tester"; ls /home/tester/Glyphs | head -50 | tr '\n' ' '; echo
    try /home/tester/Glyphs/glyphs --self-check ;;
esac
exit $bad
