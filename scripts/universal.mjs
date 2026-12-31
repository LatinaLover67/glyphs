/**
 * Makes Glyphs-mac.dmg, the one file for every Mac, out of the two apps for the two kinds of chips:
 *
 *   node scripts/universal.mjs --x64=Glyphs-mac-x64.zip --arm64=Glyphs-mac-arm64.zip [--out=folder]
 *
 * Runs on either kind of Mac. An update later brings only the half that this Mac needs.
 */
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, statSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const given = (key) => process.argv.find((a) => a.startsWith(`--${key}=`))?.slice(key.length + 3);
const out = resolve(given('out') ?? 'release/publish'), making = mkdtempSync(join(tmpdir(), 'glyphs-both-'));
const run = (program, args) => execFileSync(program, args, { stdio: ['ignore', 'inherit', 'inherit'] });
if (process.env.APPLE_IDENTITY) throw new Error('With a certificate, the app has to be signed again here.');

const program = (dir) => join(dir, 'Glyphs.app', 'Contents', 'MacOS', 'Glyphs'), disk = join(making, 'disk'), app = join(disk, 'Glyphs.app');
for (const arch of ['x64', 'arm64']) run('ditto', ['-x', '-k', resolve(given(arch)), join(making, arch)]);
mkdirSync(disk);
// Only the program differs.
run('ditto', [join(making, 'arm64', 'Glyphs.app'), app]);
run('lipo', ['-create', program(join(making, 'x64')), program(join(making, 'arm64')), '-output', program(disk)]);
run('codesign', ['--force', '--sign', '-', app]);
run('codesign', ['--verify', '--deep', '--strict', app]);
run('lipo', [program(disk), '-verify_arch', 'x86_64', 'arm64']);
symlinkSync('/Applications', join(disk, 'Applications'));
mkdirSync(out, { recursive: true });
const file = join(out, 'Glyphs-mac.dmg');
rmSync(file, { force: true });
run('hdiutil', ['create', '-quiet', '-volname', 'Glyphs', '-srcfolder', disk, '-fs', 'HFS+', '-format', 'ULFO', file]);
rmSync(making, { recursive: true, force: true });
console.log(`Glyphs-mac.dmg: ${(statSync(file).size / 1e6).toFixed(1)} MB`);
