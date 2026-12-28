/**
 * Puts what a run on GitHub found where it can be read without an account: into
 * the notes of the run. Usage: node test/ci/report.mjs <title> <text file> [picture...]
 */
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [title, log, ...pictures] = process.argv.slice(2);
const say = (name, text) => console.log(`::notice title=${name}::${text.replace(/%/g, '%25').replace(/\r/g, '').replace(/\n/g, '%0A')}`);
say(title, existsSync(log) ? readFileSync(log, 'utf8').slice(-30_000) || '(empty)' : '(no log)');

const PIECE = 60_000, dir = mkdtempSync(join(tmpdir(), 'pictures-'));
let room = 8;
for (const [i, file] of pictures.entries()) {
  if (!existsSync(file)) continue;
  const small = join(dir, `${i}.jpg`);
  if (process.platform === 'darwin') execFileSync('sips', ['-s', 'format', 'jpeg', '-s', 'formatOptions', '55', '-Z', '1100', file, '--out', small], { stdio: 'ignore' });
  else execFileSync('convert', [file, '-background', '#808080', '-flatten', '-resize', '1100x1100>', '-quality', '55', small]);
  const data = readFileSync(small).toString('base64'), parts = Math.ceil(data.length / PIECE);
  if (parts > room) continue;
  room -= parts;
  for (let p = 0; p < parts; p++) say(`${title} picture ${i} ${p + 1}/${parts} ${file.split('/').at(-1)}`, data.slice(p * PIECE, (p + 1) * PIECE));
}
