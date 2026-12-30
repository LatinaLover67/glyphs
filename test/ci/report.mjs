/**
 * Puts what a run on GitHub found where it can be read without an account: into
 * the notes of the run, which hold 4096 letters each and ten of a kind per step.
 * A job has room for fifty.
 * Usage: node test/ci/report.mjs <title> <text file or picture> [notes for the picture]
 */
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [title, file, room] = process.argv.slice(2), ROOM = Number(room ?? 12);
let said = 0;
const say = (name, text) => console.log(`::${said++ < 10 ? 'notice' : 'warning'} title=${name}::${text.replace(/%/g, '%25').replace(/\r/g, '').replace(/\n/g, '%0A')}`);
if (!file || !existsSync(file)) say(title, `(there is no ${file})`);
else if (/\.(png|jpe?g)$/.test(file)) {
  const small = join(mkdtempSync(join(tmpdir(), 'pictures-')), 'small.jpg');
  let data = '';
  // As good as it fits.
  // Windows has nothing at hand to make it smaller, so there it has to be small already.
  if (process.platform === 'win32') data = readFileSync(file).toString('base64');
  else for (const [width, quality] of [[1200, 60], [1200, 40], [1000, 40], [1000, 25], [800, 25], [700, 20], [600, 18]]) {
    if (process.platform === 'darwin') execFileSync('sips', ['-s', 'format', 'jpeg', '-s', 'formatOptions', String(quality), '-Z', String(width), file, '--out', small], { stdio: 'ignore' });
    else execFileSync('convert', [file, '-background', '#808080', '-flatten', '-resize', `${width}x${width}>`, '-quality', String(quality), small]);
    data = readFileSync(small).toString('base64');
    if (data.length <= ROOM * 4000) break;
  }
  const parts = Math.min(ROOM, Math.ceil(data.length / 4000));
  for (let p = 0; p < parts; p++) say(`${title} picture 0 ${p + 1}/${parts} ${file.split('/').at(-1)}`, data.slice(p * 4000, (p + 1) * 4000));
} else {
  const text = readFileSync(file, 'utf8').split('\n').filter((l) => !/dbus-daemon\[|Fontconfig|GLib-GIO/.test(l)).map((l) => l.slice(0, 600));
  let piece = '', n = 0;
  const pieces = [];
  for (const l of text) {
    // Counted in bytes, and lines are marked with three of them.
    if (Buffer.byteLength(piece) + Buffer.byteLength(l) + 3 * piece.split('\n').length > 3600) { pieces.push(piece); piece = ''; }
    piece += `${l}\n`;
  }
  pieces.push(piece);
  // What went wrong is mostly said at the end.
  for (const p of pieces.slice(-8)) say(`${title} text ${++n}`, p || '(empty)');
}
