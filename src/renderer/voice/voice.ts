import type { Clip, VoiceCalls, VoiceEvent } from '../../services/voice/service.ts';
import { VOICE_RATE } from '../../services/voice/aloud.ts';
import { serve } from '../serve.ts';
import { createEar, createPause, volume } from './ear.ts';
import { inputsNow, NOTHING, openLine, spares, type Line } from './line.ts';

/**
 * Hidden voice window: the microphone, and what is spoken. It cannot reach
 * the network; it hands recordings to the main process, which has them written
 * down on this computer. The microphone is open between `start` and `finish`,
 * and everything it hears in between is kept. It is also open between `attend`
 * and `ignore`, and then only what somebody says is handed over, to see whether
 * it begins with "Hey Glyphs". When the chosen microphone gives nothing but
 * perfect silence, another one listens as well.
 */
const RATE = 16_000;
const FRAME = 512;
const PER_SECOND = RATE / FRAME;
/** Most people let go of the key while the last word is still on its way. */
const TAIL_MS = 250;
const FIRST_CAPTION = Math.round(1.3 * PER_SECOND), CAPTION_EVERY = Math.round(1.6 * PER_SECOND);
/** Of a longer recording only the last part is shown, and it is written down once, when it is complete. All of it would take too long each time. */
const CAPTION_FRAMES = Math.round(12 * PER_SECOND);
/** "Hey Glyphs" is said within this time. */
const HEAD_FRAMES = Math.round(2.2 * PER_SECOND);
/** So that quiet voices can be read as well as loud ones. */
const LOUDNESS = 0.1, MOST_GAIN = 8;
/** So long without any sound arriving, and the line is dead. */
const DEAD_MS = 3000;
/** So long nothing but perfect silence, and another microphone helps out. With the key held somebody is speaking right now. */
const SILENT_MS = 4000, SILENT_KEY_MS = 250;
/** When none of them hears anything, it does not go on trying all the time. Nor is one that works given up sooner. */
const REST_MS = 60_000;

const emit = (e: VoiceEvent): void => window.worker.emit(e);

/** What one microphone heard while the key was held. */
interface Side { line: Line; frames: Float32Array[]; heard: boolean }

/** One time the key is held. The second side is only there when the first one hears nothing. */
interface Take {
  sides: Side[];
  captions: boolean;
  pause: ReturnType<typeof createPause>;
  /** How many pauses there were. */
  pauses: number;
  close: () => void;
}

/** While it waits for its name. */
interface Wait {
  as: string;
  lines: Line[];
  /** Stops watching over the lines, and leaves them open. */
  leave: () => void;
}

let context: Promise<AudioContext> | null = null;
let take: Take | null = null;
let wait: Wait | null = null;
/** Counts up, so that a wait that is just being opened can tell whether it is still wanted. */
let waits = 0;
/** Whether the user should see that it hears them while it waits. */
let metered = false;
/** Microphones that gave nothing the last time. */
const mute = new Set<string>();
/** Ends the wait for the last word, because the next recording begins. */
let hurry = (): void => {};
let lastLevel = 0;

/** How loud the speaker is: the loudest fifth of a second, so that "stop" counts as much as a long sentence. */
function loudness(frames: Float32Array[]): number {
  const top = frames.map(volume).sort((a, b) => b - a).slice(0, 6);
  return top.reduce((s, v) => s + v, 0) / (top.length || 1);
}

function clip(frames: Float32Array[]): Clip {
  const loud = loudness(frames);
  return { wav: toWav(frames, Math.max(1, Math.min(MOST_GAIN, LOUDNESS / loud))), loud, seconds: frames.length / PER_SECOND };
}

function toWav(frames: Float32Array[], gain: number): Uint8Array {
  const n = frames.length * FRAME;
  const view = new DataView(new ArrayBuffer(44 + n * 2));
  const ascii = (o: number, s: string): void => { for (let i = 0; i < s.length; i++) view.setUint8(o + i, s.charCodeAt(i)); };
  ascii(0, 'RIFF'); view.setUint32(4, 36 + n * 2, true); ascii(8, 'WAVEfmt ');
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, 1, true);
  view.setUint32(24, RATE, true); view.setUint32(28, RATE * 2, true); view.setUint16(32, 2, true); view.setUint16(34, 16, true);
  ascii(36, 'data'); view.setUint32(40, n * 2, true);
  let o = 44;
  for (const f of frames) for (const s of f) { view.setInt16(o, Math.max(-1, Math.min(1, s * gain)) * 32767, true); o += 2; }
  return new Uint8Array(view.buffer);
}

function level(frame: Float32Array): void {
  const now = performance.now();
  if (now - lastLevel <= 45) return;
  lastLevel = now;
  emit({ t: 'level', value: Math.min(1, volume(frame) * 9) });
}

/** The chosen microphone, unless only the other one hears anything. */
const best = (t: Take): Side => t.sides.find((s) => s.heard) ?? t.sides[0]!;

function onFrame(t: Take, side: Side, frame: Float32Array): void {
  side.frames.push(frame);
  side.heard ||= volume(frame) > NOTHING;
  if (side !== best(t)) return;
  level(frame);
  t.pause.hear(frame);
  const n = side.frames.length;
  if (t.captions && n >= FIRST_CAPTION && (n - FIRST_CAPTION) % CAPTION_EVERY === 0) emit({ t: 'so-far', wav: clip(side.frames.slice(-CAPTION_FRAMES)).wav, whole: n <= CAPTION_FRAMES });
}

/** Opens the first of the others that can be opened. */
async function openSpare(c: AudioContext, besides: string[], noise: boolean): Promise<Line | null> {
  for (const id of await spares(besides)) {
    try {
      const line = await openLine(c, id, noise);
      if (besides.includes(line.device)) line.close();
      else return line;
    } catch { /* The next one, then. */ }
  }
  return null;
}

/** Listens for its name with a line, and helps out with another one while it hears nothing. */
function waitWith(c: AudioContext, first: Line, noise: boolean, as: string): Wait {
  const tried = new Set<string>();
  let helping = false, restUntil = 0;
  /** It has given sound before. Some headsets are perfectly silent between words, and need no help. */
  let lively = false;
  const mine: Wait = { as, lines: [first], leave: () => clearInterval(timer) };
  const listen = (line: Line): void => {
    const ear = createEar((frames) =>
      emit({ t: 'heard', head: clip(frames.slice(0, HEAD_FRAMES)).wav, all: frames.length > HEAD_FRAMES ? clip(frames).wav : null }),
    (on) => emit({ t: 'stir', on }));
    line.hear = (frame) => {
      ear(frame);
      const sounds = line !== first || volume(frame) > NOTHING;
      if (metered && sounds) level(frame);
      if (line !== first || !sounds) return;
      lively = true;
      if (mine.lines.length > 1) drop();
    };
  };
  /** The chosen one is back. */
  const drop = (): void => {
    for (const l of mine.lines.splice(1)) l.close();
    mute.delete(first.device);
    tried.clear();
  };
  const dead = (): void => {
    if (wait !== mine) return;
    // It may be the sound system that has stopped, so all of it is made anew.
    void letGo(true);
    emit({ t: 'deaf' });
  };
  const timer = setInterval(() => {
    const now = performance.now(), last = mine.lines.at(-1)!;
    if (now - first.cameAt > DEAD_MS) return dead();
    if (now - last.soundAt < SILENT_MS || now - first.soundAt < (lively ? REST_MS : SILENT_MS) || helping || now < restUntil) return;
    mute.add(last.device);
    tried.add(last.device);
    helping = true;
    void openSpare(c, [...tried, first.device], noise).then((line) => {
      if (wait !== mine || now < first.soundAt) return line?.close();
      if (last !== first) mine.lines.splice(1).forEach((l) => l.close());
      if (line) {
        mine.lines.push(line);
        return listen(line);
      }
      tried.clear();
      restUntil = performance.now() + REST_MS;
    }).catch(() => {}).finally(() => { helping = false; });
  }, 1000);
  first.onEnd = dead;
  listen(first);
  return mine;
}

/** Closes the microphone that waits. */
async function letGo(anew = false): Promise<void> {
  waits++;
  const { lines = [], leave } = wait ?? {};
  wait = null;
  leave?.();
  for (const l of lines) l.close();
  if (take) return;
  const c = await context?.catch(() => null);
  if (!c || take || wait) return;
  if (!anew) return c.suspend();
  context = null;
  void c.close().catch(() => {});
}

/** Another microphone was plugged in, or became the usual one. */
let known = '';
navigator.mediaDevices.addEventListener('devicechange', () => void inputsNow().then((now) => {
  if (now === known) return;
  known = now;
  mute.clear();
  if (wait) emit({ t: 'deaf', soon: true });
}).catch(() => {}));

// ---- Reading out -------------------------------------------------------------------------------

/** One text of the natural voice. Its parts follow each other without a gap, as long as they come in time. */
interface Reading { id: number; mine: number; sound: AudioContext; until: number; left: number; last: boolean; rung: Promise<boolean> }
let reading: Reading | null = null;
/** Parts of this text, or of an older one, are not wanted anymore. */
let over = 0;

function endReading(): void {
  if (!reading) return;
  over = Math.max(over, reading.id);
  void reading.sound.close().catch(() => {});
  reading = null;
}

function finished(r: Reading): void {
  if (reading !== r) return;
  endReading();
  if (r.mine === said) emit({ t: 'speaking', on: false });
}

function queue(r: Reading, pcm: Uint8Array): void {
  const from = new Int16Array(pcm.slice().buffer), buffer = r.sound.createBuffer(1, from.length, VOICE_RATE), to = buffer.getChannelData(0);
  for (let i = 0; i < from.length; i++) to[i] = from[i]! / 32_768;
  const node = new AudioBufferSourceNode(r.sound, { buffer }), at = Math.max(r.sound.currentTime + 0.03, r.until);
  node.connect(r.sound.destination);
  node.onended = () => { if (!--r.left && r.last) finished(r); };
  if (!r.until) emit({ t: 'speaking', on: true });
  r.until = at + buffer.duration;
  r.left++;
  node.start(at);
}

// ---- Ringing -----------------------------------------------------------------------------------

let quiet = (): void => {};
/** Counts what is rung or spoken. Only the newest may say that it is over. */
let said = 0;

/** Two soft notes like glass, again and again. False when the user wanted quiet before it was over. */
async function ring(times: number): Promise<boolean> {
  const c = new AudioContext(), end = c.currentTime + 0.05 + times * 1.3;
  for (let i = 0; i < times; i++) {
    for (const [n, hz] of [[0, 1046.5], [0.16, 1568]] as const) {
      const from = c.currentTime + 0.05 + i * 1.3 + n;
      for (const [part, loud] of [[1, 0.16], [2.76, 0.035]] as const) {
        const tone = new OscillatorNode(c, { frequency: hz * part }), level = new GainNode(c, { gain: 0 });
        level.gain.setValueAtTime(0, from);
        level.gain.linearRampToValueAtTime(loud, from + 0.008);
        level.gain.exponentialRampToValueAtTime(0.0001, from + 1 / part);
        tone.connect(level).connect(c.destination);
        tone.start(from);
        tone.stop(from + 1.05);
      }
    }
  }
  return new Promise((done) => {
    const over = (whole: boolean) => (): void => {
      clearTimeout(timer);
      quiet = () => {};
      void c.close();
      done(whole);
    };
    const timer = setTimeout(over(true), (end - c.currentTime) * 1000);
    quiet = over(false);
  });
}

const calls: VoiceCalls = {
  async prepare() {
    context ??= (async () => {
      const c = new AudioContext({ sampleRate: RATE, sinkId: { type: 'none' } } as AudioContextOptions);
      await c.audioWorklet.addModule('./tap.js');
      await c.suspend();
      return c;
    })();
    context.catch(() => { context = null; });
    await context;
    known ||= await inputsNow().catch(() => '');
  },

  async start({ deviceId, captions, noise }) {
    hurry();
    await calls.cancel();
    const sides: Side[] = [];
    const add = (line: Line, before: Float32Array[] = []): Side => {
      const side: Side = { line, frames: [...before], heard: before.some((f) => volume(f) > NOTHING) };
      sides.push(side);
      return side;
    };
    let gone = false;
    const mine: Take = {
      sides, captions,
      pause: createPause(() => {
        const { frames } = best(mine);
        mine.pauses++;
        if (frames.length <= CAPTION_FRAMES) emit({ t: 'paused', n: mine.pauses, wav: clip(frames).wav });
      }),
      pauses: 0,
      close: () => {
        gone = true;
        clearTimeout(help);
        for (const s of sides) s.line.close();
        if (take === mine) {
          take = null;
          void context?.then((c) => (take || wait ? undefined : c.suspend())).catch(() => {});
        }
        emit({ t: 'level', value: 0 });
      },
    };
    let help: ReturnType<typeof setTimeout> | undefined;
    const listen = (side: Side): void => {
      side.line.hear = (frame) => onFrame(mine, side, frame);
    };

    // It is listening already: then not even the first word is lost.
    if (wait?.as === JSON.stringify([deviceId, noise]) && performance.now() - wait.lines[0]!.cameAt < 500) {
      const { lines, leave } = wait;
      waits++;
      wait = null;
      leave();
      for (const l of lines) listen(add(l, l.recent));
    } else {
      await letGo();
      await calls.prepare();
      const c = (await context)!;
      const [line] = await Promise.all([openLine(c, deviceId, noise).catch(async (err: unknown) => {
        // Another program may keep it to itself.
        const other = /NotReadable|Abort/.test((err as Error).name) ? await openSpare(c, [], noise) : null;
        if (!other) throw err;
        return other;
      }), c.resume()]);
      listen(add(line));
    }
    take = mine;
    const [{ line }] = sides as [Side];
    line.onEnd = () => emit({ t: 'error', message: 'The device was disconnected.' });
    const c = (await context)!;
    const helpOut = (): void => {
      if (gone || sides.length > 1 || sides[0]!.heard) return;
      mute.add(line.device);
      void openSpare(c, [line.device], noise).then((l) => {
        if (!l) return;
        if (gone) l.close();
        else listen(add(l));
      }).catch(() => {});
    };
    if (mute.has(line.device)) helpOut();
    else help = setTimeout(helpOut, SILENT_KEY_MS);
    try {
      await line.arrives;
    } catch (err) {
      if (sides.length > 1) return;
      mine.close();
      throw err;
    }
  },

  async finish() {
    const t = take;
    if (!t) throw new Error('The microphone was not open.');
    // After a pause there is no last word to wait for.
    if (!t.pause.over) {
      await new Promise<void>((resolve) => {
        hurry = resolve;
        setTimeout(resolve, TAIL_MS);
      });
    }
    const { over } = t.pause, side = best(t), [first] = t.sides as [Side];
    t.close();
    if (first.heard) mute.delete(first.line.device);
    return { ...clip(side.frames), ...(over && { pause: t.pauses }), ...(side !== first && { instead: { silent: first.line.label, used: side.line.label } }) };
  },

  async cancel() {
    take?.close();
  },

  async attend({ deviceId, noise }) {
    await letGo();
    if (take) return false;
    const mine = waits;
    await calls.prepare();
    const c = (await context)!, line = await openLine(c, deviceId, noise);
    if (mine !== waits) {
      line.close();
      return false;
    }
    const now = (wait = waitWith(c, line, noise, JSON.stringify([deviceId, noise])));
    await c.resume();
    try {
      await line.arrives;
    } catch (err) {
      if (wait !== now) return false;
      await letGo(true);
      throw err;
    }
    return wait === now;
  },

  async ignore() {
    await letGo();
  },

  async meter({ on }) {
    metered = on;
    if (!on) emit({ t: 'level', value: 0 });
  },

  async speak({ text, rate, rings = 0 }) {
    endReading();
    quiet();
    const mine = ++said;
    speechSynthesis.cancel();
    if (rings) {
      emit({ t: 'speaking', on: true });
      if (!(await ring(rings))) return;
      if (!text) return emit({ t: 'speaking', on: false });
    }
    const u = new SpeechSynthesisUtterance(text);
    u.rate = rate;
    // The end of one that was cut short comes when the next has begun already.
    u.onend = u.onerror = () => { if (mine === said) emit({ t: 'speaking', on: false }); };
    emit({ t: 'speaking', on: true });
    speechSynthesis.speak(u);
  },

  async play({ id, pcm, last = false, rings = 0 }) {
    if (id <= over) return;
    if (reading?.id !== id) {
      endReading();
      quiet();
      speechSynthesis.cancel();
      const mine = ++said;
      if (rings) emit({ t: 'speaking', on: true });
      reading = { id, mine, sound: new AudioContext({ sampleRate: VOICE_RATE }), until: 0, left: 0, last: false, rung: rings ? ring(rings) : Promise.resolve(true) };
    }
    const r = reading;
    if (!(await r.rung) || reading !== r) return;
    if (pcm?.byteLength) queue(r, pcm);
    r.last ||= last;
    if (r.last && !r.left) finished(r);
  },

  async hush() {
    endReading();
    quiet();
    speechSynthesis.cancel();
    emit({ t: 'speaking', on: false });
  },
};

serve({ ...calls, nameOf: async ({ id }: { id: string }) => (await navigator.mediaDevices.enumerateDevices()).find((d) => d.deviceId === id)?.label ?? '' });
