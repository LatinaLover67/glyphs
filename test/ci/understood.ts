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

type News = { t?: string; id?: number; value?: { wav: string }; on?: boolean };
/** Through the part in Rust, as if somebody spoke into the microphone. */
function through(file: string, noise: boolean, ms: number, how: 'start' | 'attend'): Promise<{ wav: Buffer | null; news: News[] }> {
  return new Promise((done) => {
    const p = spawn(program, ['hear', file], { stdio: ['pipe', 'pipe', 'ignore'] }), news: News[] = [];
    const ask = (id: number, t: string): void => void p.stdin.write(`${JSON.stringify({ id, t, deviceId: '', captions: false, noise })}\n`);
    createInterface({ input: p.stdout }).on('line', (l) => {
      const m = JSON.parse(l) as News;
      news.push(m);
      // Many of them start at once, so the time counts from when it listens.
      if (m.id === 1) setTimeout(() => ask(2, how === 'start' ? 'finish' : 'ignore'), ms);
      if (m.id === 2) { p.stdin.end(); done({ wav: how === 'start' ? Buffer.from(m.value!.wav, 'base64') : null, news }); }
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
const jobs = Object.entries(rooms).flatMap(([name, make]) => said.map((s, i) => ({ name, i, file: join(dir, `${name.replaceAll(' ', '-')}-${i}.wav`), sound: make(s, i) })));
for (const j of jobs) writeFileSync(j.file, wav(j.sound));
// All at once: it plays as fast as somebody speaks, and hardly takes a moment of the processor.
const [heard] = await Promise.all([
  Promise.all(jobs.flatMap((j) => [true, false].map(async (noise) => ({ ...j, how: noise ? 'filtered' : 'as it is', ...await through(j.file, noise, j.sound.length / RATE * 1000 + 250, 'start') })))),
  model.install(),
]);
if (!model.state.hears) throw new Error(model.state.error);
const score: Record<string, number> = {};
let bad = 0;
for (const h of [...jobs.map((j) => ({ ...j, how: 'directly', wav: wav(j.sound.slice(0, Math.floor(j.sound.length / 3)).map((_, k) => (j.sound[k * 3]! + j.sound[k * 3 + 1]! + j.sound[k * 3 + 2]!) / 3), 16_000) })), ...heard]) {
  const got = await model.transcribe(h.wav!, 'en'), key = `${h.name}, ${h.how}`, right = plain(got) === plain(sentences[h.i]!);
  score[key] = (score[key] ?? 0) + Number(right);
  if (!right && h.how !== 'directly') console.log(`     ${key}: "${sentences[h.i]}" became "${got}"`);
}
for (const [k, n] of Object.entries(score)) console.log(`${k}: ${n} of ${sentences.length}`);
for (const name of Object.keys(rooms)) if (score[`${name}, filtered`]! < Math.min(score[`${name}, directly`]!, sentences.length) - 1) { bad++; console.log(`BAD  ${name}: the filter does harm`); }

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
