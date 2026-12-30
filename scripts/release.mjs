/**
 * Makes a new version that every installed Glyphs updates to.
 *
 *   node scripts/release.mjs [1.2.3]
 *
 * It raises the version (the last number, unless one is given), runs the checks,
 * builds the app and the installer, and puts the files into release/publish. Then
 * commit and push: GitHub does the same once more and publishes the result
 * (.github/workflows/release.yml). Glyphs finds it there within four hours.
 *
 * GitHub calls this with --as-is, which keeps the number, and one step at a time,
 * so that files can be signed in between (docs/SIGNING.md):
 *
 *   --step=programs   checks, and makes making/programs: the two programs of the app
 *   --step=installer  packs them, and makes making/installer
 *   --step=finish     takes the installer, and writes latest.json with its fingerprint
 *
 * The place on GitHub is "updates" in package.json, as "owner/repository". That
 * repository has to be public, and needs nothing in it but these releases.
 */
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..'), manifest = join(root, 'package.json');
const before = readFileSync(manifest, 'utf8'), { version: old, updates: repo } = JSON.parse(before);
if (!/^[\w.-]+\/[\w.-]+$/.test(repo ?? '')) throw new Error('Write the place on GitHub into package.json first: "updates": "owner/repository".');

const asIs = process.argv.includes('--as-is'), only = process.argv.find((a) => a.startsWith('--step='))?.slice(7);
if (only && !(asIs && ['programs', 'installer', 'finish'].includes(only))) throw new Error('The steps are programs, installer and finish, and go with --as-is.');
const parts = old.split('.').map(Number);
const version = asIs ? old : process.argv.slice(2).find((a) => !a.startsWith('--')) ?? `${parts[0]}.${parts[1]}.${parts[2] + 1}`;
const wanted = version.split('.').map(Number), first = wanted.findIndex((n, i) => n !== parts[i]);
if (!asIs && (!/^\d+\.\d+\.\d+$/.test(version) || first < 0 || wanted[first] < parts[first])) throw new Error(`The new version has to be higher than ${old}, for example ${parts[0]}.${parts[1] + 1}.0.`);

const run = (...args) => new Promise((done, failed) => spawn(process.execPath, args, { cwd: root, stdio: 'inherit' })
  .on('error', failed).on('exit', (code) => (code === 0 ? done() : failed(new Error(`${args[0]} failed.`)))));
const work = join(root, 'release', 'publish'), making = join(work, 'making');
const app = join(making, 'Glyphs-win32-x64'), programs = join(making, 'programs'), installer = join(making, 'installer');

const steps = {
  async programs() {
    await Promise.all([run('node_modules/typescript/bin/tsc', '-p', '.'), run('--test', 'test/unit/*.test.ts')]);
    rmSync(work, { recursive: true, force: true });
    mkdirSync(programs, { recursive: true });
    await Promise.all([run('scripts/package.mjs', `--out=${making}`), run('scripts/installer.mjs', '--only-remover', `--out=${programs}`)]);
    cpSync(join(app, 'Glyphs.exe'), join(programs, 'Glyphs.exe'));
  },
  async installer() {
    cpSync(join(programs, 'Glyphs.exe'), join(app, 'Glyphs.exe'));
    await run('scripts/installer.mjs', `--app=${app}`, `--remover=${join(programs, 'Uninstall Glyphs.exe')}`, `--out=${installer}`);
  },
  finish() {
    const file = join(work, 'Glyphs.exe');
    renameSync(join(installer, 'Glyphs.exe'), file);
    rmSync(making, { recursive: true, force: true });
    const data = readFileSync(file);
    writeFileSync(join(work, 'latest.json'), `${JSON.stringify({ version, size: data.length, sha256: createHash('sha256').update(data).digest('hex') }, null, 2)}\n`);
    console.log(`\nGlyphs ${version} is ready in ${work}`);
  },
};

/** The other places it is written in. */
const also = asIs ? [] : ['package-lock.json', 'native/package.blood'].map((f) => join(root, f)).map((f) => [f, readFileSync(f, 'utf8')]);
if (!asIs) writeFileSync(manifest, before.replace(`"version": "${old}"`, `"version": "${version}"`));
for (const [f, text] of also) writeFileSync(f, text.replace(/("?version"?: ")[\d.]+(?=")/, `$1${version}`).replace(/("": \{\s+"name": "glyphs",\s+"version": ")[\d.]+/, `$1${version}`));
try {
  for (const name of only ? [only] : Object.keys(steps)) await steps[name]();
} catch (err) {
  // The number is only used up when there is something with it.
  if (!asIs) writeFileSync(manifest, before);
  for (const [f, text] of also) writeFileSync(f, text);
  throw err;
}
if (!asIs) console.log(`\nCommit and push it, and GitHub builds and publishes it for everybody:\nhttps://github.com/${repo}/actions\n`);
