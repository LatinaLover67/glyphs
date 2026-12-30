import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import type { LocalState, SpeakerState } from '../../src/shared/state.ts';
import { ModelClient } from '../../src/services/local/client.ts';
import { download, DownloadError } from '../../src/services/local/download.ts';
import { ModelError } from '../../src/services/local/errors.ts';
import { LocalModel } from '../../src/services/local/model.ts';
import { Speaker } from '../../src/services/local/speaker.ts';
import { LocalServer } from '../../src/services/local/server.ts';
import { isQuiet, silence, split } from '../../src/services/local/sound.ts';
import { filesFor, HEARING_ARGS, VOICE_FILES, type RemoteFile } from '../../src/services/local/spec.ts';

const temp = mkdtempSync(join(tmpdir(), 'glyphs-local-'));
after(() => rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
const fake = join(import.meta.dirname, 'fake-runner.mjs');

// ---- Getting it ---------------------------------------------------------------------------------

test('every file is pinned to one version and one fingerprint', () => {
  const seen = new Set<string>();
  for (const [platform, arch] of [['win32', 'x64'], ['win32', 'arm64'], ['darwin', 'arm64'], ['linux', 'x64'], ['linux', 'arm64']] as const) {
    const { before, ...now } = filesFor(platform, arch);
    for (const f of [...Object.values(now), ...Object.values(before!), ...VOICE_FILES] as RemoteFile[]) {
      seen.add(f.sha256);
      assert.match(f.sha256, /^[0-9a-f]{64}$/);
      assert.match(f.url, /^https:\/\/(huggingface\.co\/ggml-org\/.*\/resolve\/[0-9a-f]{40}\/|github\.com\/(ggml-org\/llama\.cpp|LatinaLover67\/glyphs)\/releases\/download\/(b|speech-)\d+\/)/);
      assert.ok(f.size > 1e7);
    }
  }
  assert.equal(seen.size, 11, 'no fingerprint stands for two files');
  assert.equal(filesFor('darwin', 'x64').runner, undefined);
});

const file = (name: string, data: Buffer): RemoteFile => ({ name, url: `https://files.test/${name}`, size: data.length, sha256: createHash('sha256').update(data).digest('hex') });
/** Serves files, understands ranges, and hangs up early `cuts` times. */
function shop(files: Record<string, Buffer>, cuts = 0) {
  const ranges: (string | null)[] = [];
  const fetch = (async (url: string, init: RequestInit = {}) => {
    const range = new Headers(init.headers).get('range');
    ranges.push(range);
    const data = files[url.split('/').at(-1)!]!;
    const from = range ? Number(/\d+/.exec(range)![0]) : 0;
    const part = data.subarray(from, cuts-- > 0 ? from + 1000 : undefined);
    return new Response(new Uint8Array(part), { status: range ? 206 : 200 });
  }) as unknown as typeof globalThis.fetch;
  return { fetch, ranges };
}

test('a download carries on where it broke off, and only the right file gets its name', async () => {
  const data = Buffer.alloc(5000, 7);
  const f = file('a.bin', data);
  const to = join(temp, 'a.bin');
  const seen: number[] = [];
  const s = shop({ 'a.bin': data }, 2);
  const o = { signal: new AbortController().signal, onBytes: (n: number) => seen.push(n), sleep: async () => {} };
  await download(f, to, { ...o, fetch: s.fetch });
  assert.deepEqual(s.ranges, [null, 'bytes=1000-', 'bytes=2000-']);
  assert.ok(readFileSync(to).equals(data) && !existsSync(`${to}.part`) && seen.at(-1) === 5000);

  const wrong = join(temp, 'b.bin');
  await assert.rejects(download({ ...f, name: 'b.bin', url: 'https://files.test/b.bin' }, wrong, { ...o, fetch: shop({ 'b.bin': Buffer.alloc(5000, 8) }).fetch }), (e) => e instanceof DownloadError && /not the file it should be/.test(e.message));
  assert.ok(!existsSync(wrong) && !existsSync(`${wrong}.part`));
});

const until = async (what: string, probe: () => boolean, ms = 5000): Promise<void> => {
  for (const end = Date.now() + ms; !probe();) {
    if (Date.now() > end) throw new Error(`Timed out: ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
};

test('installing: progress, a pause that keeps what is there, and removing everything again', async () => {
  const dir = join(temp, 'models');
  const data = { 's.gguf': Buffer.alloc(4000, 1), 'e.gguf': Buffer.alloc(300, 2), 'run.zip': Buffer.alloc(200, 3) };
  const files = { speech: file('s.gguf', data['s.gguf']), ears: file('e.gguf', data['e.gguf']), runner: file('run.zip', data['run.zip']) };
  const states: LocalState[] = [];
  let hang = true;
  const s = shop(data);
  const fetch = (async (url: string, init: RequestInit) => {
    if (!hang || !url.endsWith('s.gguf')) return s.fetch(url, init);
    return new Response(new ReadableStream({
      start(c) {
        c.enqueue(new Uint8Array(data['s.gguf'].subarray(0, 1500)));
        init.signal!.addEventListener('abort', () => c.error(new Error('cut')));
      },
    }));
  }) as unknown as typeof globalThis.fetch;
  const m = new LocalModel({
    dir, fetch, files, platform: 'win32', arch: 'x64', onState: (x) => states.push(x),
    unpack: async (_archive, into) => { mkdirSync(join(into, 'inner')); cpSync(fake, join(into, 'inner', 'llama-server.exe')); },
  });
  assert.deepEqual(m.state, { status: 'absent', hears: false, done: 0, total: 4500, error: '' });
  await assert.rejects(m.transcribe(recording([1, 0.3]), ''), (e) => e instanceof ModelError && e.kind === 'missing');

  const first = m.install();
  await until('1500 bytes', () => existsSync(join(dir, 's.gguf.part')) && statSync(join(dir, 's.gguf.part')).size === 1500);
  assert.equal(m.state.status, 'downloading');
  m.pause();
  await first;
  assert.deepEqual(m.state, { status: 'absent', hears: false, done: 2000, total: 4500, error: '' });

  hang = false;
  await m.install();
  assert.equal(states.at(-1)!.status, 'ready');
  assert.ok(s.ranges.includes('bytes=1500-'));
  assert.ok(!existsSync(join(dir, 'run.zip')), 'the archive is not kept');
  writeFileSync(join(dir, 'not-ours.txt'), 'x');
  m.remove();
  assert.equal(states.at(-1)!.status, 'absent');
  assert.ok(existsSync(join(dir, 'not-ours.txt')) && !existsSync(join(dir, 's.gguf')) && !existsSync(join(dir, 'run')));
});

test('another model after an update: the old one goes on working until the new one is here', async () => {
  const dir = join(temp, 'renewed');
  const data = { 's.gguf': Buffer.alloc(400, 1), 'e.gguf': Buffer.alloc(300, 2), 'old-s.gguf': Buffer.alloc(900, 3), 'old-e.gguf': Buffer.alloc(800, 4), 'run.zip': Buffer.alloc(200, 5) };
  const f = (n: keyof typeof data): RemoteFile => file(n, data[n]);
  const old = { speech: f('old-s.gguf'), ears: f('old-e.gguf'), runner: f('run.zip') };
  const unpack = async (_archive: string, into: string): Promise<void> => { mkdirSync(join(into, 'inner')); writeFileSync(join(into, 'inner', 'llama-server.exe'), ''); };
  const s = shop(data), make = (files: object, fetch = s.fetch): LocalModel => new LocalModel({ dir, fetch, files: files as typeof old, platform: 'win32', arch: 'x64', onState: () => {}, unpack });
  await make(old).install();
  const now = { speech: f('s.gguf'), ears: f('e.gguf'), runner: old.runner, before: old };
  const here = (): string[] => readdirSync(dir).filter((n) => n.endsWith('.gguf')).sort();

  const offline = make(now, (async () => { throw new Error('no network'); }) as unknown as typeof globalThis.fetch);
  assert.ok(offline.state.hears, 'it still hears with the old one');
  const late = offline.renew();
  offline.pause();
  await late;
  assert.deepEqual([offline.state.status, offline.state.error, here()], ['ready', '', ['old-e.gguf', 'old-s.gguf']]);

  await make(now).renew();
  assert.equal(here().length, 4, 'the old one may be in use right now');
  const next = make(now);
  await next.renew();
  assert.deepEqual(here(), ['e.gguf', 's.gguf']);
  assert.ok(next.state.hears);
  next.remove();
  assert.deepEqual(here(), []);
  await next.renew();
  assert.deepEqual(here(), [], 'nothing comes back that the user removed');
});

test('the natural voice comes by itself, speaks part by part, and goes again', async () => {
  const dir = join(temp, 'speaking'), data = { 'k.gguf': Buffer.alloc(3000, 4), 'm.gguf': Buffer.alloc(1500, 5) };
  const s = shop(data, 1), states: SpeakerState[] = [];
  let here: string | null = null;
  const v = new Speaker({ dir, fetch: s.fetch, files: Object.entries(data).map(([n, d]) => file(n, d)), program: () => here, onState: (x) => states.push(x) });
  assert.deepEqual(v.state, { status: 'absent', done: 0, total: 4500, error: '' });
  const never = new AbortController().signal, all = async (text: string, signal = never): Promise<number[]> => { const out = []; for await (const p of v.say(text, 'af_heart', 1, signal)) out.push(p.length / 200); return out; };
  await assert.rejects(all('Hi.'), (e) => e instanceof ModelError && e.kind === 'missing');
  await Promise.all([v.install(), v.install()]);
  assert.deepEqual([v.state.status, states[0]!.status, states.at(-1)!.done], ['ready', 'downloading', 4500]);
  await v.install();
  assert.equal(s.ranges.length, 3, 'what is here is not fetched again');

  // The stand-in for the program is a script, so it is started by a small one that is a program.
  here = process.execPath;
  (v as unknown as { server: LocalServer }).server.stop();
  Object.assign(v, { server: new LocalServer({ command: () => ({ exe: process.execPath, args: [fake] }) }) });
  try {
    assert.deepEqual(await all('Done.'), [5]);
    assert.deepEqual(await all('It is warm today. Tomorrow it will rain in the morning, and later on the sun comes out again for a while.'), [17, 37, 49]);
    const stop = new AbortController();
    stop.abort();
    await assert.rejects(all('Done.', stop.signal));
  } finally {
    v.stop();
  }
  v.remove();
  assert.deepEqual([v.state.status, readdirSync(dir)], ['absent', []]);
});

// ---- Running it -------------------------------------------------------------------------------------

const wav = Buffer.from('RIFF....WAVE');

test('running: starts with the first recording, in the chosen language or in whichever it is, and leaves the memory when idle', async () => {
  const s = new LocalServer({ command: () => ({ exe: process.execPath, args: [fake] }), idleMs: 60 });
  assert.equal(s.running, false);
  const both = await Promise.all([s.use((c) => c.transcribe(wav, 'de')), s.use((c) => c.transcribe(wav, ''))]);
  assert.deepEqual(both, ['Open the calculator. (de, sound)', 'Open the calculator. (none, sound)']);
  assert.equal(s.running, true);
  await until('it to stop', () => !s.running);
  assert.ok(HEARING_ARGS.join(' ').includes('--n-gpu-layers 0'), 'games keep the graphics card');
});

test('running: a crash and a full memory are told apart, and it starts again', async () => {
  const s = new LocalServer({ command: () => ({ exe: process.execPath, args: [fake] }) });
  try {
    await assert.rejects(s.use((c) => c.transcribe(Buffer.from('CRASH'), '')), (e) => e instanceof ModelError && e.kind === 'stopped');
    await until('it to be gone', () => !s.running);
    assert.match(await s.use((c) => c.transcribe(wav, '')), /calculator/);
    const stopped = new AbortController();
    stopped.abort();
    await assert.rejects(s.use((c) => c.transcribe(wav, '', stopped.signal), stopped.signal), (e) => e instanceof ModelError && e.kind === 'aborted');
  } finally {
    s.stop();
  }
  const broken = new LocalServer({ command: () => ({ exe: process.execPath, args: [fake, '--broken'] }) });
  await assert.rejects(broken.use((c) => c.transcribe(wav, '')), (e) => e instanceof ModelError && e.kind === 'memory');
  const nothing = new LocalServer({ command: () => ({ exe: join(temp, 'no-such-program.exe'), args: [] }) });
  await assert.rejects(nothing.use((c) => c.transcribe(wav, '')), (e) => e instanceof ModelError && e.kind === 'stopped');
});

test('running: refusals, silence and being cut off are told apart', async () => {
  const client = (f: unknown, over = {}): ModelClient => new ModelClient({ baseUrl: 'http://127.0.0.1:1/v1', key: 'k', fetch: f as typeof fetch, ...over });
  const answers = (status: number) => async () => new Response('{"error":{"message":"no"}}', { status });
  await assert.rejects(client(answers(400)).transcribe(wav, ''), (e) => e instanceof ModelError && e.kind === 'rejected' && e.detail === 'no');
  await assert.rejects(client(answers(500)).transcribe(wav, ''), (e) => e instanceof ModelError && e.kind === 'stopped');
  const silent = (_: string, i: RequestInit) => new Promise((_r, reject) => i.signal!.addEventListener('abort', () => reject(new Error('aborted'))));
  // A timer of its own keeps the test alive, the one inside does not.
  const alive = setTimeout(() => {}, 5000);
  await assert.rejects(client(silent, { timeoutMs: 30 }).transcribe(wav, ''), (e) => e instanceof ModelError && e.kind === 'timeout');
  clearTimeout(alive);
  const stop = new AbortController();
  setTimeout(() => stop.abort(), 20);
  await assert.rejects(client(silent).transcribe(wav, '', stop.signal), (e) => e instanceof ModelError && e.kind === 'aborted');
});

// ---- What it gets to hear -------------------------------------------------------------------------

/** A recording from pieces of [seconds, volume from 0 to 1]. */
function recording(...pieces: [number, number][]): Uint8Array {
  const s = pieces.flatMap(([seconds, volume]) => Array.from({ length: Math.round(seconds * 16_000) }, (_, i) => Math.round(Math.sin(i / 7) * volume * 32_000)));
  const wav = Buffer.alloc(44 + s.length * 2);
  wav.write('RIFF', 0);
  wav.writeUInt32LE(wav.length - 8, 4);
  wav.write('data', 36);
  wav.writeUInt32LE(s.length * 2, 40);
  s.forEach((v, i) => wav.writeInt16LE(v, 44 + i * 2));
  return new Uint8Array(wav);
}

test('silence, hiss and a click never reach the speech model, which would make up words', () => {
  for (const nothing of [new Uint8Array(0), recording(), recording([1, 0]), recording([3, 0.003]), recording([1, 0], [0.04, 0.9], [1, 0])]) assert.equal(isQuiet(nothing), true);
  for (const speech of [recording([0.3, 0.2]), recording([1, 0], [0.4, 0.02], [1, 0])]) assert.equal(isQuiet(speech), false);
});

test('a long recording is cut where the speaker pauses, and nothing gets lost', () => {
  const short = recording([20, 0.3]);
  assert.deepEqual(split(short), [short]);
  const long = recording([21, 0.3], [0.6, 0], [22, 0.3], [0.6, 0], [15, 0.3]);
  const parts = split(long);
  const seconds = parts.map((p) => (p.length - 44) / 32_000);
  assert.equal(parts.length, 3);
  assert.ok(Math.abs(seconds[0]! - 21.3) < 0.31 && Math.abs(seconds[1]! - 22.6) < 0.61, JSON.stringify(seconds));
  assert.ok(Buffer.concat(parts.map((p) => p.subarray(44))).equals(Buffer.from(long.subarray(44))));
  for (const p of parts) {
    const head = Buffer.from(p.subarray(0, 44));
    assert.deepEqual([head.toString('latin1', 0, 4), head.readUInt32LE(4), head.readUInt32LE(40)], ['RIFF', p.length - 8, p.length - 44]);
  }
  assert.ok(split(recording([60, 0.3])).every((p) => p.length <= 44 + 28 * 32_000), 'without any pause it is cut all the same');
});
