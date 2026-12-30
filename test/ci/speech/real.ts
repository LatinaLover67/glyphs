/** The real speech model, the way Glyphs gets and uses it, moving over from the one before: real.ts <folder> */
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { LocalModel } from '../../../src/services/local/model.ts';
import { filesFor } from '../../../src/services/local/spec.ts';

const dir = resolve(process.argv[2]!), clips = join(dir, 'clips'), models = join(dir, 'models');
const here = filesFor(process.platform, process.arch), old = { ...here, ...here.before!, before: undefined };
const list = (): string => readdirSync(models).filter((f) => /cohere/.test(f)).sort().join(', ');
const make = (files = here): LocalModel => new LocalModel({ dir: models, files, fetch, onState: () => {} });
const must = (yes: boolean, what: string): void => { console.log(yes ? 'ok  ' : 'BAD ', what); if (!yes) process.exitCode = 1; };

// Making the recordings brought the new one along.
for (const f of [here.speech, here.ears]) rmSync(join(models, f.name), { force: true });
const first = make(old);
await first.install();
must(first.state.status === 'ready' && !list().includes('Q4'), `the one from before is here: ${list()}`);
const moving = make();
must(moving.state.hears, 'after the update it still hears');
const said = JSON.parse(readFileSync(join(clips, 'ask.json'), 'utf8')) as { file: string; text: string }[];
const plain = (s: string): string => s.toLowerCase().replace(/[^a-z0-9 ]/g, '').replace('hay glyphs', 'hey glyphs').replace(/\bthirty\b/, '30').replace(/\bten\b/, '10').replace(/\btwenty\b/, '20').trim();
const listen = async (m: LocalModel, n: number): Promise<number> => {
  let right = 0;
  for (const c of said.slice(0, n)) {
    const got = await m.transcribe(readFileSync(join(clips, c.file)), 'en');
    if (plain(got) === plain(c.text)) right++;
    else console.log(`     "${c.text}" became "${got}"`);
  }
  return right;
};
const [heard] = await Promise.all([listen(moving, 4), moving.renew()]);
must(heard === 4, `${heard} of 4 while the new one comes`);
moving.stop();
const now = make();
await now.renew();
must(!list().includes('Q8_0') && list().includes('Q4_0'), `now there is only the new one: ${list()}`);
const at = Date.now(), right = await listen(now, said.length);
must(right >= said.length - 3, `${right} of ${said.length} sentences right, ${Math.round((Date.now() - at) / said.length)} ms each`);
if (process.platform === 'win32') console.log('     memory:', execFileSync('powershell', ['-NoProfile', '-Command', "(Get-Process llama-server | % { '{0:N0} MB' -f ($_.WorkingSet64/1MB) }) -join ', '"], { encoding: 'utf8' }).trim());
now.stop();
