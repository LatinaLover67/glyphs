/**
 * Makes what people download for macOS and Linux, on the system it is for:
 *
 *   node scripts/pack.mjs [--app=folder] [--out=folder]
 *
 * macOS: a disk image to install from, and a .zip that updates come from.
 * Linux: a .deb (Debian, Ubuntu, Mint), an .rpm (Fedora, openSUSE), a package for Arch, an AppImage, which is one
 * file that runs almost everywhere, and a .tar.gz for whatever is left. Needs dpkg-deb, rpmbuild, mksquashfs and zstd.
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
const STARTER = { x64: { url: 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64', sha256: '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d' }, arm64: { url: 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-aarch64', sha256: '00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444' } };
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

  // Glyphs decides itself where its windows are, which only X11 allows. Wayland desktops can show those as well.
  const X11 = '# Only X11 lets a program decide where its windows are, and Wayland desktops show those as well.\n[ -n "$DISPLAY" ] && set -- --ozone-platform=x11 "$@"\n';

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
  put('usr/bin/glyphs', `#!/bin/sh\n${X11}exec /opt/${name}/${name} "$@"\n`, 0o755);
  put('usr/share/applications/glyphs.desktop', entry('/usr/bin/glyphs'));
  put('usr/share/icons/hicolor/512x512/apps/glyphs.png', readFileSync(icon));
  const size = Number(execFileSync('du', ['-sk', deb], { encoding: 'utf8' }).split('\t')[0]);
  /** The app finds out from this how it was installed, for updates. */
  const mark = (kind) => put(`opt/${name}/package.txt`, `${kind}\n`);
  mark('deb');
  put('DEBIAN/control', [
    'Package: glyphs', `Version: ${version}`, `Architecture: ${arch === 'x64' ? 'amd64' : arch}`, `Maintainer: ${name} <${updates.split('/')[0]}@users.noreply.github.com>`, `Homepage: https://github.com/${updates}`,
    'Section: utils', 'Priority: optional', `Installed-Size: ${size}`,
    'Depends: libgtk-3-0 | libgtk-3-0t64, libnss3, libasound2 | libasound2t64, libgbm1, libx11-6, libxext6, libxi6, libxtst6, libglib2.0-0 | libglib2.0-0t64, libnotify4, xdg-utils, at-spi2-core, tar',
    'Recommends: pulseaudio-utils, libayatana-appindicator3-1, libpipewire-0.3-0 | libpipewire-0.3-0t64, xwayland', `Description: ${description}`, '',
  ].join('\n'));
  const debFile = `${name}-linux-${arch}.deb`;
  run('dpkg-deb', ['--root-owner-group', '-Zxz', '--build', deb, join(out, debFile)]);
  note(`linux-${arch}-deb`, debFile);

  // ---- .rpm ------------------------------------------------------------------------------------
  // The same files. Its list of what it needs names libraries, because packages have other names in every distribution.
  rmSync(join(deb, 'DEBIAN'), { recursive: true });
  mark('rpm');
  const machine = { x64: 'x86_64', arm64: 'aarch64' }[arch], spec = join(making, 'glyphs.spec');
  const needs = ['libgtk-3.so.0', 'libnss3.so', 'libasound.so.2', 'libgbm.so.1', 'libX11.so.6', 'libXext.so.6', 'libXi.so.6', 'libXtst.so.6', 'libgio-2.0.so.0'];
  writeFileSync(spec, `Name: glyphs
Version: ${version}
Release: 1
Summary: ${description}
License: MIT
URL: https://github.com/${updates}
AutoReqProv: no
${needs.map((lib) => `Requires: ${lib}()(64bit)`).join('\n')}
Requires: at-spi2-core
Requires: tar
Recommends: libpipewire-0.3.so.0()(64bit)

%define _build_id_links none
%global debug_package %{nil}
%global __os_install_post %{nil}
%define _binary_payload w3.zstdio

%description
${description}

%install
cp -a ${deb}/. %{buildroot}/

%files
%defattr(-,root,root,-)
/opt/${name}
/usr/bin/glyphs
/usr/share/applications/glyphs.desktop
/usr/share/icons/hicolor/512x512/apps/glyphs.png
`);
  run('rpmbuild', ['-bb', '--quiet', '--target', machine, '--define', `_topdir ${join(making, 'rpm')}`, '--define', `_rpmdir ${making}`, '--define', '_rpmfilename glyphs.rpm', spec]);
  const rpmFile = `${name}-linux-${arch}.rpm`;
  cpSync(join(making, 'glyphs.rpm'), join(out, rpmFile));
  note(`linux-${arch}-rpm`, rpmFile);

  // ---- Arch ------------------------------------------------------------------------------------
  if (arch === 'x64') {
    mark('pacman');
    const bytes = Number(execFileSync('du', ['-sb', deb], { encoding: 'utf8' }).split('\t')[0]);
    put('.PKGINFO', [
      'pkgname = glyphs', 'pkgbase = glyphs', `pkgver = ${version}-1`, `pkgdesc = ${description}`, `url = https://github.com/${updates}`,
      `builddate = ${Math.floor(Date.now() / 1000)}`, `packager = ${name}`, `size = ${bytes}`, `arch = ${machine}`, 'license = MIT',
      ...['gtk3', 'nss', 'alsa-lib', 'mesa', 'libx11', 'libxext', 'libxi', 'libxtst', 'glib2', 'libnotify', 'xdg-utils', 'at-spi2-core', 'tar'].map((d) => `depend = ${d}`),
      'optdepend = xorg-xwayland: for Wayland desktops', 'optdepend = pipewire: for Wayland desktops', '',
    ].join('\n'));
    const archFile = `${name}-linux-${arch}.pkg.tar.zst`;
    run('tar', ['--owner=0', '--group=0', '--numeric-owner', '-C', deb, '-I', 'zstd -12 -T0', '-cf', join(out, archFile), '.PKGINFO', 'opt', 'usr']);
    rmSync(join(deb, '.PKGINFO'));
    note(`linux-${arch}-pacman`, archFile);
  }
  rmSync(join(deb, 'opt', name, 'package.txt'));

  // ---- AppImage ------------------------------------------------------------------------------
  const dir = join(making, 'AppDir');
  renameSync(join(deb, 'opt', name), dir);
  chmodSync(join(dir, 'chrome-sandbox'), 0o755);
  writeFileSync(join(dir, 'glyphs.desktop'), entry('AppRun'));
  cpSync(icon, join(dir, 'glyphs.png'));
  symlinkSync('glyphs.png', join(dir, '.DirIcon'));
  const starts = (say) => `#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
read_or() { cat "$1" 2> /dev/null || echo "$2"; }
# Glyphs shuts its pages in, like every browser. Some systems only allow that to programs that were installed.
if [ "$(read_or /proc/sys/kernel/apparmor_restrict_unprivileged_userns 0)" = 1 ] || [ "$(read_or /proc/sys/kernel/unprivileged_userns_clone 1)" = 0 ]; then
  text="${say}"
  echo "$text" >&2
  if command -v zenity > /dev/null; then zenity --info --title=${name} --text="$text"
  elif command -v kdialog > /dev/null; then kdialog --title ${name} --msgbox "$text"
  elif command -v notify-send > /dev/null; then notify-send ${name} "$text"; fi
  exit 1
fi
${X11}exec "$here/${name}" "$@"
`;
  writeFileSync(join(dir, 'AppRun'), starts(`This system only lets installed programs protect themselves the way ${name} does. Please install the package for your system from https://getglyphs.vercel.app instead.`));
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

  // ---- .tar.gz ------------------------------------------------------------------------------------
  // One folder that can lie anywhere. It is started with the file "glyphs" in it, and updates itself.
  for (const f of ['AppRun', '.DirIcon', 'glyphs.desktop']) rmSync(join(dir, f));
  writeFileSync(join(dir, 'package.txt'), 'folder\n');
  writeFileSync(join(dir, 'glyphs'), starts(`This system does not let ${name} protect itself. Run this once in a terminal, in the folder of ${name}: sudo chown root chrome-sandbox && sudo chmod 4755 chrome-sandbox`).replace('if [ "$(read_or', 'if [ ! -u "$here/chrome-sandbox" ] && { [ "$(read_or').replace(' = 0 ]; then', ' = 0 ]; }; then'));
  chmodSync(join(dir, 'glyphs'), 0o755);
  const folder = join(making, name), archive = `${name}-linux-${arch}.tar.gz`;
  renameSync(dir, folder);
  run('tar', ['--owner=0', '--group=0', '-C', making, '-czf', join(out, archive), name]);
  note(`linux-${arch}-folder`, archive);
}

rmSync(making, { recursive: true, force: true });
writeFileSync(join(out, `files-${platform}-${arch}.json`), `${JSON.stringify(files, null, 2)}\n`);
for (const [key, f] of Object.entries(files)) console.log(`${key}: ${f.name}, ${(statSync(join(out, f.name)).size / 1e6).toFixed(0)} MB`);
