/**
 * Makes a new version that every installed Glyphs updates to.
 *
 *   node scripts/release.mjs [1.2.3] [--no-open]
 *
 * It raises the version (the last number, unless one is given), runs the checks,
 * builds the app and the installer, and puts two files into release/publish. Then
 * it opens that folder and the page on GitHub: drag both files there and press
 * "Publish release". Glyphs finds them there within four hours.
 *
 * The place on GitHub is "updates" in package.json, as "owner/repository". That
 * repository has to be public, and needs nothing in it but these releases.
 */
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..'), manifest = join(root, 'package.json');
const before = readFileSync(manifest, 'utf8'), { version: old, updates: repo } = JSON.parse(before);
if (!/^[\w.-]+\/[\w.-]+$/.test(repo ?? '')) throw new Error('Write the place on GitHub into package.json first: "updates": "owner/repository".');

const parts = old.split('.').map(Number);
const version = process.argv.slice(2).find((a) => !a.startsWith('--')) ?? `${parts[0]}.${parts[1]}.${parts[2] + 1}`;
const wanted = version.split('.').map(Number), first = wanted.findIndex((n, i) => n !== parts[i]);
if (!/^\d+\.\d+\.\d+$/.test(version) || first < 0 || wanted[first] < parts[first]) throw new Error(`The new version has to be higher than ${old}, for example ${parts[0]}.${parts[1] + 1}.0.`);

const run = (...args) => execFileSync(process.execPath, args, { cwd: root, stdio: 'inherit' });
const work = join(root, 'release', 'publish'), making = join(work, '.making');
writeFileSync(manifest, before.replace(`"version": "${old}"`, `"version": "${version}"`));
try {
  run('node_modules/typescript/bin/tsc', '-p', '.');
  run('--test', 'test/unit/*.test.ts');
  rmSync(work, { recursive: true, force: true });
  mkdirSync(making, { recursive: true });
  run('scripts/package.mjs', `--out=${making}`);
  run('scripts/installer.mjs', `--app=${join(making, 'Glyphs-win32-x64')}`, `--out=${making}`);
} catch (err) {
  // The number is only used up when there is something with it.
  writeFileSync(manifest, before);
  throw err;
}
const file = join(work, 'Glyphs-Setup.exe');
renameSync(join(making, 'Glyphs Setup.exe'), file);
rmSync(making, { recursive: true, force: true });
const data = readFileSync(file);
writeFileSync(join(work, 'latest.json'), `${JSON.stringify({ version, size: data.length, sha256: createHash('sha256').update(data).digest('hex') }, null, 2)}\n`);

const page = `https://github.com/${repo}/releases/new?tag=v${version}&title=Glyphs%20${version}`;
console.log(`\nGlyphs ${version} is ready in ${work}\n\nDrag both files, Glyphs-Setup.exe and latest.json, onto this page and press "Publish release":\n${page}\n`);
if (!process.argv.includes('--no-open')) for (const what of [work, page]) spawn('explorer.exe', [what], { detached: true, stdio: 'ignore' }).unref();
