/** Whether the speech model understands what the microphone part hands over, in a quiet and in a noisy room: understood.ts <glyphs-panel.exe> <folder> */
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { join, resolve } from 'node:path';
import { LocalModel } from '../../src/services/local/model.ts';

const program = resolve(process.argv[2]!), dir = resolve(process.argv[3]!), RATE = 48_000;
mkdirSync(dir, { recursive: true });
const sentences = ['Hey Glyphs, wake up.', 'Open my email and find the last one from the bank.', 'Search YouTube for lofi music and play the first one.', 'What is the weather like in Chicago tomorrow?', 'Close this window and turn the volume down.', 'Write a short reply that says I will be late.', 'Remind me in ten minutes to check the oven.', 'Scroll down and click on the blue button.'];
const plain = (s: string): string => s.toLowerCase().replace(/[^a-z0-9 ]/g, '').replace(/^(hay|hey) (glyphs|glyfs|gliffs|cliffs)/, 'hey glyphs').replace(/\bten\b/, '10').replace('lofi', 'lo fi').replace(/\s+/g, ' ').trim();
const wav = (s: Float32Array, rate = RATE): Buffer => {
  const b = Buffer.alloc(44 + s.length * 2);
  b.write('RIFF'); b.writeUInt32LE(36 + s.length * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(s.length * 2, 40);
  s.forEach((v, i) => b.writeInt16LE(Math.round(Math.max(-1, Math.min(1, v)) * 32767), 44 + i * 2));
  return b;
};

/** A fan, and somebody typing. */
function room(n: number, fan: number, keys: number, seed: number): Float32Array {
  const out = new Float32Array(n);
  let low = 0, x = seed;
  const chance = (): number => (x = (Math.imul(x, 1_664_525) + 1_013_904_223) >>> 0) / 2 ** 32 * 2 - 1;
  for (let i = 0, click = 0; i < n; i++) {
    low = low * 0.985 + chance() * 0.12;
    if (i % 9600 === 0) click = 1;
    click *= 0.997;
    out[i] = low * fan * 1.2 + Math.sin(i / RATE * 2 * Math.PI * 120) * fan * 0.4 + chance() * click * keys;
  }
  return out;
}

const said = sentences.map((text, i) => {
  const file = join(dir, `${i}.wav`);
  execFileSync('powershell', ['-NoProfile', '-Command', `Add-Type -A System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $v=@($s.GetInstalledVoices() | %{ $_.VoiceInfo.Name }); $s.SelectVoice($v[${i} % $v.Count]); $s.SetOutputToWaveFile('${file}', (New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000,'Sixteen','Mono'))); $s.Speak('${text}'); $s.Dispose()`]);
  const b = readFileSync(file).subarray(44), pad = RATE * 0.7;
  const out = new Float32Array(pad * 2 + (b.length >> 1));
  for (let k = 0; k < b.length >> 1; k++) out[pad + k] = b.readInt16LE(k * 2) / 32768;
  return out;
});

type News = { t?: string; id?: number; value?: { wav: string; voice: number }; on?: boolean };
/** Through the part in Rust, as if somebody spoke into the microphone. */
function through(file: string, noise: boolean, ms: number, how: 'start' | 'attend'): Promise<{ wav: Buffer | null; voice: number; news: News[] }> {
  return new Promise((done) => {
    const p = spawn(program, ['hear', file], { stdio: ['pipe', 'pipe', 'ignore'] }), news: News[] = [];
    const ask = (id: number, t: string): void => void p.stdin.write(`${JSON.stringify({ id, t, deviceId: '', captions: false, noise })}\n`);
    createInterface({ input: p.stdout }).on('line', (l) => {
      const m = JSON.parse(l) as News;
      news.push(m);
      // Many of them start at once, so the time counts from when it listens.
      if (m.id === 1) setTimeout(() => ask(2, how === 'start' ? 'finish' : 'ignore'), ms);
      if (m.id === 2) { p.stdin.end(); done({ wav: how === 'start' ? Buffer.from(m.value!.wav, 'base64') : null, voice: m.value?.voice ?? 0, news }); }
    });
    ask(1, how);
  });
}

const rooms: Record<string, (s: Float32Array, i: number) => Float32Array> = {
  'a quiet room': (s) => s,
  'a quiet microphone': (s) => s.map((v) => v * 0.04),
  'a loud fan': (s, i) => room(s.length, 0.07, 0, i + 1).map((v, k) => v + s[k]! * 0.5),
  'a fan and typing': (s, i) => room(s.length, 0.03, 0.12, i + 1).map((v, k) => v + s[k]! * 0.5),
};
const model = new LocalModel({ dir: join(dir, 'models'), fetch, onState: () => {} });
const clip = (name: string, sound: Float32Array): { file: string; sound: Float32Array; ms: number } => {
  const file = join(dir, `${name.replaceAll(' ', '-')}.wav`);
  writeFileSync(file, wav(sound));
  return { file, sound, ms: sound.length / RATE * 1000 + 250 };
};
const spoken = Object.entries(rooms).flatMap(([name, make]) => [0, 40, 80].flatMap((seed) => said.map((s, i) => ({ name, i, ...clip(`${name} ${seed} ${i}`, make(s, i + seed)) }))));
// The key is held, and nobody says anything.
const empty = [0, 0.03, 0.07].flatMap((fan) => [0, 0.12].flatMap((keys) => [1.5, 2.5, 4].map((seconds, i) => ({ name: `fan ${fan}, keys ${keys}`, seconds, ...clip(`none ${fan} ${keys} ${i}`, room(RATE * seconds, fan, keys, 7 + i)) }))));
/** Not more than the machine can take, or sound would go missing. */
async function some<T, R>(all: T[], n: number, go: (x: T) => Promise<R>): Promise<R[]> {
  const out: R[] = [];
  let at = 0;
  await Promise.all(Array.from({ length: n }, async () => { while (at < all.length) { const k = at++; out[k] = await go(all[k]!); } }));
  return out;
}
const [heard, nobody] = await Promise.all([
  some(spoken, 40, async (c) => ({ ...c, ...await through(c.file, true, c.ms, 'start') })),
  some(empty, 18, async (c) => ({ ...c, ...await through(c.file, true, c.ms, 'start') })),
  model.install(),
]);
if (!model.state.hears) throw new Error(model.state.error);
let bad = 0;
const fail = (what: string): void => { bad++; console.log(`BAD  ${what}`); };
for (const name of Object.keys(rooms)) {
  const score = { directly: 0, 'through the microphone part': 0 }, voices: number[] = [];
  let all = 0, none = 0;
  for (const h of heard.filter((x) => x.name === name)) {
    all++;
    voices.push(h.voice);
    const s = h.sound, direct = wav(s.slice(0, Math.floor(s.length / 3)).map((_, k) => (s[k * 3]! + s[k * 3 + 1]! + s[k * 3 + 2]!) / 3), 16_000);
    const right = plain(sentences[h.i]!), got = await model.transcribe(h.wav!, 'en');
    score.directly += Number(plain(await model.transcribe(direct, 'en')) === right);
    score['through the microphone part'] += Number(plain(got) === right);
    if (!got) none++;
    if (plain(got) !== right) console.log(`     ${name}: "${sentences[h.i]}" became "${got}"`);
  }
  for (const [k, n] of Object.entries(score)) console.log(`${name}, ${k}: ${n} of ${all}`);
  console.log(`     pieces like a voice: ${Math.min(...voices)} to ${Math.max(...voices)}`);
  if (none) fail(`${name}: nothing at all was understood ${none} times`);
  if (score['through the microphone part'] < score.directly - 2) fail(`${name}: the microphone part does harm`);
}
for (const n of nobody) {
  const got = await model.transcribe(n.wav!, 'en');
  console.log(`${got ? '     ' : 'ok   '}nobody speaks, ${n.name}, ${n.seconds} s: "${got}", ${n.voice} pieces like a voice`);
  if (got) fail('words were made up');
}

// Nobody speaks. Then the model must not be woken up.
const none = join(dir, 'nobody.wav');
writeFileSync(none, wav(room(RATE * 14, 0.05, 0, 9)));
for (const { news } of await Promise.all([true, false].map((n) => through(none, n, 13_000, 'attend')))) {
  // It gets used to a fan that was on before it began to listen. That may cost one look, and no more.
  const n = news.filter((m) => m.t === 'heard').length;
  if (n > 1) bad++;
  console.log(`${n > 1 ? 'BAD ' : 'ok  '} a fan alone: ${n} times mistaken for a voice`);
}
if (process.platform === 'win32') console.log('speech program:', execFileSync('powershell', ['-NoProfile', '-Command', "Get-Process llama-server | % { '{0:N0} MB in memory, {1:N0} MB reserved' -f ($_.WorkingSet64/1MB), ($_.PrivateMemorySize64/1MB) }"], { encoding: 'utf8' }).trim());
model.stop();
console.log(bad ? `${bad} BAD` : 'ALL GOOD');
process.exit(bad ? 1 : 0);
