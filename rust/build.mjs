/**
 * Builds a program in Rust: node rust/build.mjs [install] [--only-font]
 *
 * That is Glyphs, or with "install" the installer for Linux. It needs Rust, and on Windows the
 * C++ build tools. With GLYPHS_ARCH=x64 or arm64 a Mac builds it for the other kind of Mac, too.
 */
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const rust = dirname(fileURLToPath(import.meta.url)), installer = process.argv.includes('install');
const panel = join(rust, installer ? 'install' : 'panel'), program = installer ? 'the installer for Linux' : 'glyphs-panel.exe';

/** The typeface of Glyphs, Instrument Sans (SIL Open Font License 1.1), as one file that can be thick and thin. */
const from = 'https://raw.githubusercontent.com/google/fonts/830874326c27dfb33a81dc98b5476bd05a961fe6/ofl/instrumentsans';
for (const [name, there, sum] of [
  ['font.ttf', 'InstrumentSans%5Bwdth,wght%5D.ttf', 'b24f1812584816958afcf22e22d08e44318c5e51651e25d2438efdde389b33b1'],
  ['OFL.txt', 'OFL.txt', '9e27a72ed30eb49a08678f6a5d6ed98ec7ba5368f541637ee0683ec9134ef966'],
]) {
  const file = join(panel, name);
  if (!existsSync(file)) {
    const r = await fetch(`${from}/${there}`);
    if (!r.ok) throw new Error(`${name}: ${r.status}`);
    const data = Buffer.from(await r.arrayBuffer());
    if (createHash('sha256').update(data).digest('hex') !== sum) throw new Error(`${name} is not the file it should be.`);
    writeFileSync(file, data);
  }
}
// Their picture is drawn by the same program as all the others.
const { makeIcons } = await import('../scripts/icons.mjs');
const icons = mkdtempSync(join(tmpdir(), 'glyphs-icons-'));
await makeIcons(icons);
copyFileSync(join(icons, 'icon.png'), join(panel, 'icon.png'));
rmSync(icons, { recursive: true });
if (!installer) {
  const { policy } = await import('../scripts/policy.mjs');
  writeFileSync(join(panel, 'privacy.txt'), policy(join(rust, '..')));
}
if (process.argv.includes('--only-font')) process.exit();

const about = JSON.parse(readFileSync(join(rust, '..', 'package.json'), 'utf8'));
const cargo = (args, more = {}) => execFileSync('cargo', args, { cwd: panel, encoding: 'utf8', maxBuffer: 1e8, ...more });
/** Then it needs nothing on the computer that Windows does not come with. */
const flags = process.platform === 'win32' ? '-C target-feature=+crt-static' : '';
const arch = process.env.GLYPHS_ARCH || process.arch;
const other = process.platform === 'darwin' && arch !== process.arch ? { x64: 'x86_64-apple-darwin', arm64: 'aarch64-apple-darwin' }[arch] : '';
if (other) execFileSync('rustup', ['target', 'add', other], { stdio: 'inherit' });
cargo(['build', '--release', '--locked', ...(other ? ['--target', other] : [])], { stdio: 'inherit', env: { ...process.env, GLYPHS_REPO: about.updates, GLYPHS_VERSION: about.version, RUSTFLAGS: process.env.RUSTFLAGS ?? flags } });

// ---- The licences of what is in it ------------------------------------------------------
if (other) {
  mkdirSync(join(panel, 'target', 'release'), { recursive: true });
  copyFileSync(join(panel, 'target', other, 'release', 'glyphs-panel'), join(panel, 'target', 'release', 'glyphs-panel'));
}
const host = other || /^host: (.*)$/m.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1];
const { packages, resolve } = JSON.parse(cargo(['metadata', '--format-version', '1', '--locked', '--filter-platform', host]));
const node = new Map(resolve.nodes.map((n) => [n.id, n])), used = new Set();
(function follow(id) {
  if (used.has(id)) return;
  used.add(id);
  for (const d of node.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) follow(d.pkg);
})(resolve.root);
const texts = packages.filter((p) => used.has(p.id) && p.id !== resolve.root).sort((a, b) => a.name.localeCompare(b.name)).map((p) => {
  const dir = dirname(p.manifest_path), files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|unlicense|notice)/i.test(f));
  // Of two that may be chosen from, the shorter one.
  const mit = files.find((f) => /mit/i.test(f)), say = mit ? [mit] : files;
  const text = say.map((f) => { try { return readFileSync(join(dir, f), 'utf8').trim(); } catch { return ''; } }).filter(Boolean).join('\n\n');
  return `${p.name} ${p.version} (${p.license})\n${text || `By ${p.authors.join(', ') || 'its authors'}. It comes without a licence file. Its text is published at ${p.repository}`}\n`;
});
const line = `\n${'-'.repeat(72)}\n\n`;
const std = 'The standard library of Rust, which is part of ' + program + ' (MIT or Apache-2.0)\nCopyright (c) The Rust Project Contributors. Its text is published at https://github.com/rust-lang/rust\n';
writeFileSync(join(panel, 'target', 'release', 'LICENSES.txt'), [std, `Instrument Sans in ${program}\n${readFileSync(join(panel, 'OFL.txt'), 'utf8').trim()}\n`, ...texts].join(line));
console.log(`licences of ${texts.length} parts`);
