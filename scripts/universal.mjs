/**
 * Makes Glyphs-mac.dmg, the one file for every Mac, out of the two apps for the two kinds of chips:
 *
 *   node scripts/universal.mjs --x64=Glyphs-mac-x64.zip --arm64=Glyphs-mac-arm64.zip [--out=folder]
 *
 * Runs on either kind of Mac. An update later brings only the half that this Mac needs.
 */
import { makeUniversalApp } from '@electron/universal';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const { productName: name } = JSON.parse(readFileSync(join(dirname(fileURLToPath(import.meta.url)), '..', 'package.json'), 'utf8'));
const given = (key) => process.argv.find((a) => a.startsWith(`--${key}=`))?.slice(key.length + 3);
const out = resolve(given('out') ?? 'release/publish'), making = mkdtempSync(join(tmpdir(), 'glyphs-both-'));
const run = (program, args) => execFileSync(program, args, { stdio: ['ignore', 'inherit', 'inherit'] });

for (const arch of ['x64', 'arm64']) {
  run('ditto', ['-x', '-k', resolve(given(arch)), join(making, arch)]);
  // The seals of the two differ and would not be true any more. The whole gets a new one below.
  run('find', [join(making, arch), '-type', 'd', '-name', '_CodeSignature', '-prune', '-exec', 'rm', '-rf', '{}', '+']);
}
const disk = join(making, 'disk'), app = join(disk, `${name}.app`);
mkdirSync(disk);
await makeUniversalApp({
  x64AppPath: join(making, 'x64', `${name}.app`), arm64AppPath: join(making, 'arm64', `${name}.app`), outAppPath: app,
  mergeASARs: true,
  // The bridge to the system comes once for each chip, in a folder of its own.
  singleArchFiles: '**/@koromix/koffi-darwin-*{,/**}',
});
if (process.env.APPLE_IDENTITY) throw new Error('With a certificate, the app has to be signed again here.');
run('codesign', ['--force', '--deep', '--sign', '-', app]);
run('codesign', ['--verify', '--deep', '--strict', app]);
run('lipo', [join(app, 'Contents', 'MacOS', name), '-verify_arch', 'x86_64', 'arm64']);
symlinkSync('/Applications', join(disk, 'Applications'));
mkdirSync(out, { recursive: true });
const file = join(out, `${name}-mac.dmg`);
rmSync(file, { force: true });
run('hdiutil', ['create', '-quiet', '-volname', name, '-srcfolder', disk, '-fs', 'HFS+', '-format', 'ULFO', file]);
rmSync(making, { recursive: true, force: true });
console.log(`${name}-mac.dmg: ${(statSync(file).size / 1e6).toFixed(0)} MB`);
