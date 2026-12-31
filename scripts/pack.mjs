/**
 * Makes what people download for macOS and Linux out of what rust/build.mjs has built, on the system it is for:
 *
 *   node scripts/pack.mjs [--out=folder]
 *
 * macOS: a .zip that updates come from. scripts/universal.mjs makes one disk image out of both.
 * Linux: scripts/linux-installer.mjs makes one installer, which gets one of these: a .deb (Debian, Ubuntu, Mint), an .rpm (Fedora, openSUSE), a package for Arch, an AppImage, which is one
 * file that runs almost everywhere, and a .tar.gz for whatever is left. Needs dpkg-deb, rpmbuild, mksquashfs and zstd.
 * Beside them goes files-<platform>.json with their fingerprints, for latest.json.
 *
 * macOS signing: set APPLE_IDENTITY to a "Developer ID Application" name. Without it the app is only sealed,
 * and macOS asks for its permissions once more after every update.
 */
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { makeIcons } from './icons.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const { version, productName: name, description, updates } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const { platform } = process, arch = process.env.GLYPHS_ARCH || process.arch;
if (!['darwin', 'linux'].includes(platform)) throw new Error('This is for macOS and Linux. For Windows there is scripts/windows.mjs.');
/** From https://github.com/AppImage/type2-runtime. */
const STARTER = { x64: { url: 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64', sha256: '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d' }, arm64: { url: 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-aarch64', sha256: '00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444' } };
const given = (key) => process.argv.find((a) => a.startsWith(`--${key}=`))?.slice(key.length + 3);
const out = resolve(given('out') ?? join(root, 'release', 'publish')), making = join(out, 'making'), icons = join(making, 'icons');
rmSync(making, { recursive: true, force: true });
mkdirSync(icons, { recursive: true });
await makeIcons(icons);
const run = (program, args, options = {}) => execFileSync(program, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });

const built = join(root, 'rust', 'panel', 'target', 'release'), program = join(built, 'glyphs-panel'), licenses = join(built, 'LICENSES.txt');
if (!existsSync(licenses)) throw new Error('Run node rust/build.mjs first.');

const files = {};
/** Notes the fingerprint of one that updates come from. */
function note(key, file) {
  const data = readFileSync(join(out, file));
  files[key] = { name: file, size: data.length, sha256: createHash('sha256').update(data).digest('hex') };
}

if (platform === 'darwin') {
  const bundle = join(making, `${name}.app`), inside = join(bundle, 'Contents');
  for (const d of ['MacOS', 'Resources']) mkdirSync(join(inside, d), { recursive: true });
  cpSync(program, join(inside, 'MacOS', name));
  chmodSync(join(inside, 'MacOS', name), 0o755);
  cpSync(join(icons, 'icon.icns'), join(inside, 'Resources', 'icon.icns'));
  cpSync(licenses, join(inside, 'Resources', 'THIRD-PARTY-LICENSES.txt'));
  writeFileSync(join(inside, 'PkgInfo'), 'APPL????');
  const about = {
    CFBundleDevelopmentRegion: 'en', CFBundleDisplayName: name, CFBundleExecutable: name, CFBundleIconFile: 'icon.icns', CFBundleIdentifier: 'app.glyphs.desktop',
    CFBundleInfoDictionaryVersion: '6.0', CFBundleName: name, CFBundlePackageType: 'APPL', CFBundleShortVersionString: version, CFBundleVersion: version,
    LSApplicationCategoryType: 'public.app-category.productivity', LSMinimumSystemVersion: '13.0', LSUIElement: true, NSHighResolutionCapable: true,
    NSMicrophoneUsageDescription: 'To hear you while you hold the key to talk, and “Hey Glyphs” while it waits in the menu bar.',
    NSScreenCaptureUsageDescription: 'To see your screen while a task is running.',
  };
  const lines = Object.entries(about).map(([k, v]) => `  <key>${k}</key>${v === true ? '<true/>' : `<string>${v}</string>`}`);
  writeFileSync(join(inside, 'Info.plist'), `<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0">\n<dict>\n${lines.join('\n')}\n</dict>\n</plist>\n`);
  // Without a certificate from Apple it is only sealed: that shows damage, but not who made it.
  const identity = process.env.APPLE_IDENTITY;
  run('codesign', ['--force', ...(identity ? ['--options', 'runtime', '--timestamp', '--entitlements', join(root, 'scripts', 'entitlements.plist'), '--sign', identity] : ['--sign', '-']), bundle]);
  run('codesign', ['--verify', '--deep', '--strict', bundle]);
  const base = `${name}-mac-${arch}`;
  rmSync(join(out, `${base}.zip`), { force: true });
  run('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', bundle, join(out, `${base}.zip`)]);
  note(`mac-${arch}`, `${base}.zip`);
} else {
  const icon = join(icons, 'icon.png');
  const entry = (exec) => `[Desktop Entry]\nType=Application\nName=${name}\nComment=${description}\nExec=${exec}\nIcon=glyphs\nStartupWMClass=${name}\nCategories=Utility;\nTerminal=false\n`;

  // ---- .deb ------------------------------------------------------------------------------
  const deb = join(making, 'deb'), home = join(deb, 'opt', name), put = (path, data, mode = 0o644) => {
    mkdirSync(dirname(join(deb, path)), { recursive: true });
    writeFileSync(join(deb, path), data);
    chmodSync(join(deb, path), mode);
  };
  put(`opt/${name}/${name}`, readFileSync(program), 0o755);
  // Not every desktop has what tells the keyboard of an X server. These are only taken where it is missing.
  const there = execFileSync('/sbin/ldconfig', ['-p'], { encoding: 'utf8' }), libs = { 'libxkbcommon.so.0': 'libxkbcommon0', 'libxkbcommon-x11.so.0': 'libxkbcommon-x11-0', 'libxcb-xkb.so.1': 'libxcb-xkb1' };
  let words = readFileSync(licenses, 'utf8');
  for (const [lib, from] of Object.entries(libs)) {
    const at = there.split('\n').find((l) => l.trim().startsWith(`${lib} `))?.split('=> ')[1];
    if (!at) throw new Error(`${from} is not installed here.`);
    put(`opt/${name}/lib/${lib}`, readFileSync(at));
    words += `\n${'-'.repeat(72)}\n\n${lib}\n${readFileSync(`/usr/share/doc/${from}/copyright`, 'utf8').trim()}\n`;
  }
  put(`opt/${name}/THIRD-PARTY-LICENSES.txt`, words);
  put('usr/bin/glyphs', `#!/bin/sh\nexec /opt/${name}/${name} "$@"\n`, 0o755);
  put('usr/share/applications/glyphs.desktop', entry('/usr/bin/glyphs'));
  put('usr/share/icons/hicolor/512x512/apps/glyphs.png', readFileSync(icon));
  // Everybody on the computer may start it, and nobody but the system may change it.
  run('chmod', ['-R', 'u=rwX,go=rX', deb]);
  const size = Number(execFileSync('du', ['-sk', deb], { encoding: 'utf8' }).split('\t')[0]);
  /** The app finds out from this how it was installed, for updates. */
  const mark = (kind) => put(`opt/${name}/package.txt`, `${kind}\n`);
  mark('deb');
  // It asks for the other libraries at the moment it needs them, and does without those that are missing.
  put('DEBIAN/control', [
    'Package: glyphs', `Version: ${version}`, `Architecture: ${arch === 'x64' ? 'amd64' : arch}`, `Maintainer: ${name} <${updates.split('/')[0]}@users.noreply.github.com>`, `Homepage: https://github.com/${updates}`,
    'Section: utils', 'Priority: optional', `Installed-Size: ${size}`,
    'Depends: libc6 (>= 2.35), libgcc-s1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, at-spi2-core, xdg-utils, tar',
    'Recommends: libgtk-3-0 | libgtk-3-0t64, libasound2 | libasound2t64, pulseaudio-utils, libpipewire-0.3-0 | libpipewire-0.3-0t64, xwayland, xclip | wl-clipboard, libglib2.0-bin', `Description: ${description}`, '',
  ].join('\n'));
  const debFile = `${name}-linux-${arch}.deb`;
  run('dpkg-deb', ['--root-owner-group', '-Zxz', '--build', deb, join(out, debFile)]);
  note(`linux-${arch}-deb`, debFile);

  // ---- .rpm ------------------------------------------------------------------------------------
  // The same files. Its list of what it needs names libraries, because packages have other names in every distribution.
  rmSync(join(deb, 'DEBIAN'), { recursive: true });
  mark('rpm');
  const machine = { x64: 'x86_64', arm64: 'aarch64' }[arch], spec = join(making, 'glyphs.spec');
  writeFileSync(spec, `Name: glyphs
Version: ${version}
Release: 1
Summary: ${description}
License: MIT
URL: https://github.com/${updates}
AutoReqProv: no
Requires: libgcc_s.so.1()(64bit)
Requires: libX11.so.6()(64bit)
Requires: libX11-xcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit)
Requires: libXi.so.6()(64bit)
Requires: libxkbcommon.so.0()(64bit)
Requires: at-spi2-core
Requires: tar
Recommends: libgtk-3.so.0()(64bit)
Recommends: libasound.so.2()(64bit)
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
      ...['glibc', 'gcc-libs', 'libx11', 'libxcursor', 'libxi', 'libxkbcommon', 'xdg-utils', 'at-spi2-core', 'tar'].map((d) => `depend = ${d}`),
      'optdepend = gtk3: for screen readers and to choose files', 'optdepend = alsa-lib: for sound without PipeWire', 'optdepend = xorg-xwayland: for Wayland desktops', 'optdepend = pipewire: for Wayland desktops', '',
    ].join('\n'));
    const archFile = `${name}-linux-${arch}.pkg.tar.zst`;
    run('tar', ['--owner=0', '--group=0', '--numeric-owner', '-C', deb, '-I', 'zstd -12 -T0', '-cf', join(out, archFile), '.PKGINFO', 'opt', 'usr']);
    rmSync(join(deb, '.PKGINFO'));
    note(`linux-${arch}-pacman`, archFile);
  }
  rmSync(join(home, 'package.txt'));

  // ---- AppImage ------------------------------------------------------------------------------
  const dir = join(making, 'AppDir');
  renameSync(home, dir);
  writeFileSync(join(dir, 'glyphs.desktop'), entry('AppRun'));
  cpSync(icon, join(dir, 'glyphs.png'));
  symlinkSync('glyphs.png', join(dir, '.DirIcon'));
  symlinkSync(name, join(dir, 'AppRun'));
  // The small program at the front of the file that makes it run by itself, from one fixed version.
  const { url, sha256 } = STARTER[arch], starter = Buffer.from(await (await fetch(url)).arrayBuffer());
  if (createHash('sha256').update(starter).digest('hex') !== sha256) throw new Error('The start of the AppImage is not the file it should be.');
  const packed = join(making, 'packed'), image = `${name}-linux-${arch}.AppImage`;
  run('mksquashfs', [dir, packed, '-root-owned', '-noappend', '-quiet', '-no-progress', '-comp', 'zstd', '-Xcompression-level', '19', '-b', '256K']);
  writeFileSync(join(out, image), Buffer.concat([starter, readFileSync(packed)]));
  chmodSync(join(out, image), 0o755);
  note(`linux-${arch}-appimage`, image);

  // ---- .tar.gz ------------------------------------------------------------------------------------
  // One folder that can lie anywhere. It is started with the file "glyphs" in it, and updates itself.
  for (const f of ['AppRun', '.DirIcon', 'glyphs.desktop']) rmSync(join(dir, f));
  writeFileSync(join(dir, 'package.txt'), 'folder\n');
  writeFileSync(join(dir, 'glyphs'), `#!/bin/sh\nexec "$(dirname "$(readlink -f "$0")")/${name}" "$@"\n`);
  chmodSync(join(dir, 'glyphs'), 0o755);
  const folder = join(making, name), archive = `${name}-linux-${arch}.tar.gz`;
  renameSync(dir, folder);
  run('tar', ['--owner=0', '--group=0', '-C', making, '-czf', join(out, archive), name]);
  note(`linux-${arch}-folder`, archive);
}

rmSync(making, { recursive: true, force: true });
writeFileSync(join(out, `files-${platform}-${arch}.json`), `${JSON.stringify(files, null, 2)}\n`);
for (const [key, f] of Object.entries(files)) console.log(`${key}: ${f.name}, ${(statSync(join(out, f.name)).size / 1e6).toFixed(1)} MB`);
