/**
 * Makes what people download for macOS and Linux, on the system it is for:
 *
 *   node scripts/pack.mjs [--app=folder] [--out=folder]
 *
 * macOS: a disk image to install from, and a .zip that updates come from.
 * Linux: a .deb, and an AppImage, which is one file that runs almost everywhere.
 * Beside them goes files-<platform>.json with their fingerprints, for latest.json.
 */
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const { version, productName: name, description, updates } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const { platform, arch } = process;
if (!['darwin', 'linux'].includes(platform)) throw new Error('This is for macOS and Linux. For Windows there is scripts/installer.mjs.');
/** From https://github.com/AppImage/type2-runtime. */
const STARTER = { x64: { url: 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64', sha256: '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d' } };
const given = (key) => process.argv.find((a) => a.startsWith(`--${key}=`))?.slice(key.length + 3);
const out = resolve(given('out') ?? join(root, 'release', 'publish')), making = join(out, 'making');
rmSync(making, { recursive: true, force: true });
mkdirSync(making, { recursive: true });
const run = (program, args, options = {}) => execFileSync(program, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });

const app = given('app') ?? join(making, `${name}-${platform}-${arch}`);
if (!given('app')) run(process.execPath, [join(root, 'scripts', 'package.mjs'), `--out=${making}`]);

const files = {};
/** Notes the fingerprint of one that updates come from. */
function note(key, file) {
  const data = readFileSync(join(out, file));
  files[key] = { name: file, size: data.length, sha256: createHash('sha256').update(data).digest('hex') };
}

if (platform === 'darwin') {
  const bundle = join(app, `${name}.app`);
  // Without a certificate from Apple it is only sealed: that shows damage, but not who made it.
  if (!process.env.APPLE_IDENTITY) run('codesign', ['--force', '--deep', '--sign', '-', bundle]);
  run('codesign', ['--verify', '--deep', '--strict', bundle]);
  const base = `${name}-mac-${arch}`, disk = join(making, 'disk');
  for (const ext of ['zip', 'dmg']) rmSync(join(out, `${base}.${ext}`), { force: true });
  run('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', bundle, join(out, `${base}.zip`)]);
  mkdirSync(disk);
  run('ditto', [bundle, join(disk, `${name}.app`)]);
  symlinkSync('/Applications', join(disk, 'Applications'));
  run('hdiutil', ['create', '-quiet', '-volname', name, '-srcfolder', disk, '-fs', 'HFS+', '-format', 'ULFO', join(out, `${base}.dmg`)]);
  note(`mac-${arch}`, `${base}.zip`);
} else {
  const icon = join(making, 'icon.png');
  // The app has it inside of its archive, where no menu can read it.
  const { makeIcons } = await import('./icons.mjs');
  const icons = join(making, 'icons');
  mkdirSync(icons);
  await makeIcons(icons);
  cpSync(join(icons, 'icon.png'), icon);
  const entry = (exec) => `[Desktop Entry]\nType=Application\nName=${name}\nComment=${description}\nExec=${exec}\nIcon=glyphs\nStartupWMClass=${name}\nCategories=Utility;\nTerminal=false\n`;

  // ---- .deb ------------------------------------------------------------------------------
  const deb = join(making, 'deb'), put = (path, text, mode = 0o644) => {
    mkdirSync(dirname(join(deb, path)), { recursive: true });
    writeFileSync(join(deb, path), text);
    chmodSync(join(deb, path), mode);
  };
  mkdirSync(join(deb, 'opt'), { recursive: true });
  cpSync(app, join(deb, 'opt', name), { recursive: true, verbatimSymlinks: true });
  // Everybody on the computer may start it, and nobody but the system may change it.
  run('chmod', ['-R', 'u=rwX,go=rX', deb]);
  // The part that shuts web pages in needs this where the system does not let programs do it on their own.
  chmodSync(join(deb, 'opt', name, 'chrome-sandbox'), 0o4755);
  put('usr/bin/glyphs', `#!/bin/sh\n# Glyphs works with X11, also where the desktop would offer something else.\nexec /opt/${name}/${name} --ozone-platform=x11 "$@"\n`, 0o755);
  put('usr/share/applications/glyphs.desktop', entry('/usr/bin/glyphs'));
  put('usr/share/icons/hicolor/512x512/apps/glyphs.png', readFileSync(icon));
  const size = Number(execFileSync('du', ['-sk', deb], { encoding: 'utf8' }).split('\t')[0]);
  put('DEBIAN/control', [
    'Package: glyphs', `Version: ${version}`, `Architecture: ${arch === 'x64' ? 'amd64' : arch}`, `Maintainer: ${name} <${updates.split('/')[0]}@users.noreply.github.com>`, `Homepage: https://github.com/${updates}`,
    'Section: utils', 'Priority: optional', `Installed-Size: ${size}`,
    'Depends: libgtk-3-0 | libgtk-3-0t64, libnss3, libasound2 | libasound2t64, libgbm1, libx11-6, libxext6, libxi6, libxtst6, libglib2.0-0 | libglib2.0-0t64, libnotify4, xdg-utils, at-spi2-core, tar',
    'Recommends: pulseaudio-utils, libayatana-appindicator3-1', `Description: ${description}`, '',
  ].join('\n'));
  const debFile = `${name}-linux-${arch}.deb`;
  run('dpkg-deb', ['--root-owner-group', '-Zxz', '--build', deb, join(out, debFile)]);
  note(`linux-${arch}-deb`, debFile);

  // ---- AppImage ------------------------------------------------------------------------------
  const dir = join(making, 'AppDir');
  renameSync(join(deb, 'opt', name), dir);
  chmodSync(join(dir, 'chrome-sandbox'), 0o755);
  writeFileSync(join(dir, 'glyphs.desktop'), entry('AppRun'));
  cpSync(icon, join(dir, 'glyphs.png'));
  symlinkSync('glyphs.png', join(dir, '.DirIcon'));
  writeFileSync(join(dir, 'AppRun'), `#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
read_or() { cat "$1" 2> /dev/null || echo "$2"; }
# Glyphs shuts its pages in, like every browser. Some systems only allow that to programs that were installed.
if [ "$(read_or /proc/sys/kernel/apparmor_restrict_unprivileged_userns 0)" = 1 ] || [ "$(read_or /proc/sys/kernel/unprivileged_userns_clone 1)" = 0 ]; then
  text="This system only lets installed programs protect themselves the way ${name} does. Please install the .deb file from https://getglyphs.vercel.app instead."
  echo "$text" >&2
  if command -v zenity > /dev/null; then zenity --info --title=${name} --text="$text"
  elif command -v kdialog > /dev/null; then kdialog --title ${name} --msgbox "$text"
  elif command -v notify-send > /dev/null; then notify-send ${name} "$text"; fi
  exit 1
fi
exec "$here/${name}" --ozone-platform=x11 "$@"
`);
  chmodSync(join(dir, 'AppRun'), 0o755);
  // The small program at the front of the file that makes it run by itself, from one fixed version.
  const starter = given('starter') ?? join(making, 'starter');
  if (!existsSync(starter)) {
    const { url, sha256 } = STARTER[arch];
    const data = Buffer.from(await (await fetch(url)).arrayBuffer());
    if (createHash('sha256').update(data).digest('hex') !== sha256) throw new Error('The start of the AppImage is not the file it should be.');
    writeFileSync(starter, data);
  }
  const packed = join(making, 'packed'), image = `${name}-linux-${arch}.AppImage`;
  run('mksquashfs', [dir, packed, '-root-owned', '-noappend', '-quiet', '-no-progress', '-comp', 'zstd', '-Xcompression-level', '19', '-b', '256K']);
  writeFileSync(join(out, image), Buffer.concat([readFileSync(starter), readFileSync(packed)]));
  chmodSync(join(out, image), 0o755);
  note(`linux-${arch}-appimage`, image);
}

rmSync(making, { recursive: true, force: true });
writeFileSync(join(out, `files-${platform}-${arch}.json`), `${JSON.stringify(files, null, 2)}\n`);
for (const [key, f] of Object.entries(files)) console.log(`${key}: ${f.name}, ${(statSync(join(out, f.name)).size / 1e6).toFixed(0)} MB`);
