/**
 * Fetches what Glyphs downloads for this system, with the app's own code, and tries it:
 * the natural voice says a sentence, the speech model writes it down, and Claude Code
 * starts, without an account. Usage: node test/ci/brains.ts
 */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Claude } from '../../src/services/claude/claude.ts';
import { packageFor } from '../../src/services/claude/spec.ts';
import { LocalModel } from '../../src/services/local/model.ts';
import { silence } from '../../src/services/local/sound.ts';
import { Speaker } from '../../src/services/local/speaker.ts';

const dir = mkdtempSync(join(tmpdir(), 'glyphs-brains-'));
const timed = async <T>(what: string, job: () => Promise<T>): Promise<T> => {
  const at = performance.now(), out = await job();
  console.log(`${what}: ${((performance.now() - at) / 1000).toFixed(1)} s`);
  return out;
};

const model = new LocalModel({ dir: join(dir, 'models'), fetch, onState: () => {} });
const speaker = new Speaker({ dir: join(dir, 'models'), fetch, program: () => model.program(), onState: () => {} });
const claude = new Claude({ dir: join(dir, 'claude'), fetch, onState: () => {}, open: () => {} } as never);
let bad = false;
/** What the voice makes has 24,000 values a second, and what is written down has 16,000. */
function recording(spoken: Uint8Array): Uint8Array {
  const from = new Int16Array(spoken.slice().buffer, 0, spoken.length >> 1), n = Math.floor((from.length * 2) / 3), wav = Buffer.from(silence(n / 16_000));
  for (let i = 0; i < n; i++) {
    const at = i * 1.5, low = Math.floor(at);
    wav.writeInt16LE(Math.round(from[low]! + ((from[low + 1] ?? from[low]!) - from[low]!) * (at - low)), wav.length - (n - i) * 2);
  }
  return new Uint8Array(wav);
}
const say = async (text: string): Promise<Uint8Array[]> => {
  const at = performance.now(), out: Uint8Array[] = [];
  for await (const part of speaker.say(text, 'af_heart', 1, new AbortController().signal)) {
    out.push(recording(part));
    if (out.length === 1) console.log(`  the first of it after ${((performance.now() - at) / 1000).toFixed(1)} s`);
  }
  return out;
};
const step = (name: string, job: () => Promise<void>): Promise<void> => job().catch((err: Error) => { bad = true; console.log(`FAIL ${name}: ${err.stack}`); });

await step('voice', async () => {
  if (model.state.status === 'unsupported') return console.log('No voice for this kind of computer.');
  await timed('fetching what listens and speaks', () => Promise.all([model.install(), speaker.install()]));
  assert.deepEqual([model.state.error, speaker.state.error, model.state.status, speaker.state.status], ['', '', 'ready', 'ready']);
  const said = 'Open my notes and write that the meeting starts at five.';
  const sound = await timed('first sentence spoken', () => say(said));
  await timed('the next one', () => say('The folder is on your desktop now.'));
  const write = async (): Promise<string> => { const all: string[] = []; for (const s of sound) all.push(await model.transcribe(s, 'en')); return all.join(' '); };
  const heard = await timed('first one written down', write);
  await timed('and again', write);
  console.log('heard:', heard);
  // Where it hears a pause is a matter of taste.
  assert.match(heard.replace(/[^\w ]/g, '').toLowerCase(), /open my notes and write that the meeting starts at (five|5)/);
});
await step('claude', async () => {
  const inside = claude as unknown as { install(file: unknown, signal: AbortSignal): Promise<void>; program(): { exe: string } | null; folder: string };
  const { mkdirSync } = await import('node:fs');
  mkdirSync(join(dir, 'claude'), { recursive: true });
  await timed('fetching Claude Code', () => inside.install(packageFor(process.platform, process.arch), new AbortController().signal));
  console.log('Claude Code', execFileSync(inside.program()!.exe, ['--version'], { encoding: 'utf8', timeout: 60_000 }).trim());
  await timed('looking whether somebody is signed in', () => claude.refresh());
  assert.equal(claude.state.status, 'signed-out');
});
model.stop();
speaker.stop();
process.exit(bad ? 1 : 0);
