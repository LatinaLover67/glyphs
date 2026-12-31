// What macOS wrote down about programs of Glyphs that crashed: node test/ci/crashes.mjs
import { readdirSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const folder = join(homedir(), 'Library/Logs/DiagnosticReports'), said = new Set();
let all = [];
try { all = readdirSync(folder).filter((f) => /glyphs/i.test(f) && f.endsWith('.ips')); } catch { /* none */ }
for (const f of all) {
  const text = readFileSync(join(folder, f), 'utf8'), r = JSON.parse(text.slice(text.indexOf('\n')));
  const t = r.threads?.find((x) => x.triggered) ?? {}, frames = (t.frames ?? []).slice(0, 22).map((x) => `${r.usedImages?.[x.imageIndex]?.name ?? '?'} ${x.symbol ?? x.imageOffset}`);
  const what = `crash: ${JSON.stringify(r.exception)} ${JSON.stringify(r.termination)} ${JSON.stringify(r.asi ?? '')}\n  ${frames.join('\n  ')}`;
  if (!said.has(what) && said.size < 3) console.log(what);
  said.add(what);
}
console.log(`${all.length} crashes`);
