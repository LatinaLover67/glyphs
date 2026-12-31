/**
 * Makes Glyphs for Windows out of what rust/build.mjs and native/build.ps1 have built:
 *
 *   node scripts/windows.mjs [app] [installer] [--app=folder] [--out=folder]
 *
 * "app" puts it together in release/Glyphs-win32-x64: Glyphs.exe, helper.exe and the
 * licences. "installer" makes the one file that other people download, release/Glyphs.exe.
 * That is the same program with those three in it, and so it installs them. Both are made
 * unless one is named. In between, the two programs can be signed.
 */
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Data, NtExecutable, NtExecutableResource, Resource } from 'resedit';
import { makeIcons } from './icons.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const option = (name, usual) => process.argv.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3) ?? usual;
const app = option('app', join(root, 'release', 'Glyphs-win32-x64')), out = option('out', join(root, 'release'));
const wanted = ['app', 'installer'].filter((s) => process.argv.includes(s)), both = !wanted.length;
const { version } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const built = join(root, 'rust', 'panel', 'target', 'release'), program = join(built, 'glyphs-panel.exe'), helper = join(root, 'native', 'helper.exe');
for (const [file, how] of [[program, 'node rust/build.mjs'], [helper, 'native/build.ps1']]) if (!existsSync(file)) throw new Error(`${file} is not there. Run ${how} first.`);

const work = mkdtempSync(join(tmpdir(), 'glyphs-windows-'));
await makeIcons(work);
/** Windows shows the name, the version and the picture of a program. */
const dress = (from, to, name, parcel) => {
  const exe = NtExecutable.from(readFileSync(from)), res = NtExecutableResource.from(exe);
  const info = Resource.VersionInfo.createEmpty(), numbers = [...version.split('.').map(Number), 0], lang = { lang: 1033, codepage: 1200 };
  info.setFileVersion(...numbers, lang.lang);
  info.setProductVersion(...numbers, lang.lang);
  info.setStringValues(lang, { CompanyName: 'Glyphs', FileDescription: name, ProductName: 'Glyphs', OriginalFilename: 'Glyphs.exe', FileVersion: version, ProductVersion: version });
  info.outputToResourceEntries(res.entries);
  Resource.IconGroupEntry.replaceIconsForResource(res.entries, 1, lang.lang, Data.IconFile.from(readFileSync(join(work, 'icon.ico'))).icons.map((i) => i.data));
  if (parcel) res.entries.push({ type: 10, id: 'PARCEL', lang: 0, codepage: 0, bin: new Uint8Array(parcel).buffer });
  res.outputResource(exe);
  writeFileSync(to, Buffer.from(exe.generate()));
};

try {
  if (both || wanted.includes('app')) {
    rmSync(app, { recursive: true, force: true });
    mkdirSync(app, { recursive: true });
    dress(program, join(app, 'Glyphs.exe'), 'Glyphs');
    copyFileSync(helper, join(app, 'helper.exe'));
    writeFileSync(join(app, 'THIRD-PARTY-LICENSES.txt'), [join(root, 'native'), built].map((d) => readFileSync(join(d, 'LICENSES.txt'), 'utf8')).join(`\n${'-'.repeat(72)}\n\n`));
    console.log(`App: ${app}`);
  }
  if (both || wanted.includes('installer')) {
    mkdirSync(out, { recursive: true });
    const parcel = join(work, 'parcel'), to = join(out, 'Glyphs.exe');
    execFileSync(program, ['pack', app, version, parcel], { stdio: 'inherit' });
    dress(program, to, 'Glyphs', readFileSync(parcel));
    console.log(`Installer: ${to} (${(statSync(to).size / 2 ** 20).toFixed(1)} MB)`);
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
