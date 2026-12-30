/**
 * Makes Glyphs-linux.run, the one file that installs Glyphs on every Linux:
 *
 *   node scripts/linux-installer.mjs --x64=<glyphs-install> --arm64=<glyphs-install> [--licenses=<LICENSES.txt>] [--out=folder]
 *
 * It is a small script that everybody can read, with the installer for both kinds of chips behind it (rust/install).
 */
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

const given = (key) => process.argv.find((a) => a.startsWith(`--${key}=`))?.slice(key.length + 3);
const out = resolve(given('out') ?? 'release/publish');
const [x64, arm64, licenses] = ['x64', 'arm64', 'licenses'].map((a) => gzipSync(given(a) ? readFileSync(given(a)) : '', { level: 9 }));

const head = (from) => `#!/bin/sh
# Installs Glyphs on this Linux: https://getglyphs.vercel.app
# Run it with a double click, or with: sh Glyphs-linux.run
# Behind this script is the installer, once for each kind of chip. It is made from rust/install in
# https://github.com/LatinaLover67/glyphs. "--text" installs in the terminal, "--yes" without asking.
# "--licenses" shows the licences of what is in it.
if [ "$1" = --licenses ]; then tail -c ${licenses.length} "$0" | gzip -dc; exit; fi
case $(uname -m) in
  x86_64 | amd64) from='${from[0]}' size='${x64.length}' ;;
  aarch64 | arm64) from='${from[1]}' size='${arm64.length}' ;;
  *) echo "Glyphs needs a 64-bit computer. This one is $(uname -m)." >&2; exit 1 ;;
esac
umask 077
# Some systems let no program start from the folder for temporary files.
for place in "\${TMPDIR:-/tmp}" "\${XDG_CACHE_HOME:-$HOME/.cache}"; do
  mkdir -p "$place" 2> /dev/null
  dir=$(mktemp -d "$place/glyphs-XXXXXX" 2> /dev/null) || continue
  trap 'rm -rf "$dir"' EXIT
  trap 'exit 1' HUP INT TERM
  tail -c "+$((from))" "$0" 2> /dev/null | head -c "$((size))" | gzip -dc > "$dir/glyphs-install" && chmod 700 "$dir/glyphs-install"
  if "$dir/glyphs-install" --works 2> /dev/null; then
    "$dir/glyphs-install" "$@"
    exit $?
  fi
  rm -rf "$dir"
done
echo "The installer does not start here. Glyphs needs a Linux with glibc 2.35 or newer, from 2022 on." >&2
exit 1
`;
// The numbers always take the same room, so the script is as long before as after they are known.
const room = Buffer.byteLength(head(['0'.padStart(9), '0'.padStart(9)]));
const script = head([room + 1, room + x64.length + 1].map((n) => String(n).padStart(9)));
if (Buffer.byteLength(script) !== room) throw new Error('The script changed its length.');
mkdirSync(out, { recursive: true });
const file = join(out, 'Glyphs-linux.run');
writeFileSync(file, Buffer.concat([Buffer.from(script), x64, arm64, licenses]));
chmodSync(file, 0o755);
console.log(`Glyphs-linux.run: ${((room + x64.length + arm64.length) / 1e6).toFixed(1)} MB`);
