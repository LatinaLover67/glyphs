import type { Clip, VoiceCalls, VoiceEvent } from '../../services/voice/service.ts';
import { serve } from '../serve.ts';
import { createEar, volume } from './ear.ts';

/**
 * Hidden voice window: the microphone, and the system's voice. It cannot reach
 * the network; it hands recordings to the main process, which has them written
 * down on this computer. The microphone is open between `start` and `finish`,
 * and everything it hears in between is kept. It is also open between `attend`
 * and `ignore`, and then only what somebody says is handed over, to see whether
 * it begins with "Hey Glyphs".
 */
const RATE = 16_000;
const FRAME = 512;
const PER_SECOND = RATE / FRAME;
/** Most people let go of the key while the last word is still on its way. */
const TAIL_MS = 250;
const FIRST_CAPTION = Math.round(1.3 * PER_SECOND), CAPTION_EVERY = Math.round(1.6 * PER_SECOND);
/** Of a long recording only the last part is shown. All of it would take too long each time. */
const CAPTION_FRAMES = Math.round(12 * PER_SECOND);
/** "Hey Glyphs" is said within this time. */
const HEAD_FRAMES = Math.round(2.2 * PER_SECOND);
/** So that quiet voices can be read as well as loud ones. */
const LOUDNESS = 0.1, MOST_GAIN = 8;

const emit = (e: VoiceEvent): void => window.worker.emit(e);

/** One time the key is held. */
interface Take {
  frames: Float32Array[];
  captions: boolean;
  close: () => void;
}

let context: Promise<AudioContext> | null = null;
let take: Take | null = null;
/** Closes the microphone that waits. The number tells whether a wait that is just being opened is still wanted. */
let ear: (() => void) | null = null;
let waits = 0;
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

function onFrame(t: Take, frame: Float32Array): void {
  t.frames.push(frame);
  const now = performance.now(), n = t.frames.length;
  if (now - lastLevel > 45) {
    lastLevel = now;
    emit({ t: 'level', value: Math.min(1, volume(frame) * 9) });
  }
  if (t.captions && n >= FIRST_CAPTION && (n - FIRST_CAPTION) % CAPTION_EVERY === 0) emit({ t: 'so-far', wav: clip(t.frames.slice(-CAPTION_FRAMES)).wav, whole: n <= CAPTION_FRAMES });
}

async function microphone(deviceId: string, noise: boolean): Promise<MediaStream> {
  const ask = (id: string): Promise<MediaStream> => navigator.mediaDevices.getUserMedia({
    // There is no echo to take out: it falls silent before it listens.
    audio: { echoCancellation: false, noiseSuppression: noise, autoGainControl: true, channelCount: 1, ...(id && { deviceId: { exact: id } }) },
  });
  try {
    return await ask(deviceId);
  } catch (err) {
    // The chosen one is not plugged in. Any other is better than none.
    if (deviceId && /Overconstrained|NotFound/.test((err as Error).name)) return ask('');
    throw err;
  }
}

/** Every sound of the microphone goes to `onFrame`. `arrives` is done with the first. */
function connect(c: AudioContext, stream: MediaStream, onFrame: (f: Float32Array) => void): { arrives: Promise<void>; close: () => void } {
  const source = c.createMediaStreamSource(stream), tap = new AudioWorkletNode(c, 'tap');
  return {
    arrives: new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('It gives no sound.')), 5000);
      tap.port.onmessage = ({ data }: MessageEvent<Float32Array>) => {
        clearTimeout(timer);
        resolve();
        onFrame(data);
      };
      source.connect(tap).connect(c.destination);
    }),
    close: () => {
      tap.port.onmessage = null;
      source.disconnect();
      tap.disconnect();
      // This also puts out the system's microphone sign.
      for (const t of stream.getTracks()) t.stop();
    },
  };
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
  },

  async start({ deviceId, captions, noise }) {
    hurry();
    await calls.ignore();
    await calls.cancel();
    await calls.prepare();
    const c = (await context)!;
    const [stream] = await Promise.all([microphone(deviceId, noise), c.resume()]);
    const wire = connect(c, stream, (f) => onFrame(mine, f));
    const mine: Take = {
      frames: [], captions,
      close: () => {
        wire.close();
        if (take === mine) {
          take = null;
          void c.suspend();
        }
        emit({ t: 'level', value: 0 });
      },
    };
    take = mine;
    stream.getAudioTracks()[0]!.addEventListener('ended', () => emit({ t: 'error', message: 'The device was disconnected.' }));
    try {
      await wire.arrives;
    } catch (err) {
      mine.close();
      throw err;
    }
  },

  async finish() {
    const t = take;
    if (!t) throw new Error('The microphone was not open.');
    await new Promise<void>((resolve) => {
      hurry = resolve;
      setTimeout(resolve, TAIL_MS);
    });
    t.close();
    return clip(t.frames);
  },

  async cancel() {
    take?.close();
  },

  async attend({ deviceId, noise }) {
    await calls.ignore();
    if (take) return false;
    const mine = waits;
    await calls.prepare();
    const c = (await context)!, stream = await microphone(deviceId, noise);
    if (mine !== waits) {
      for (const t of stream.getTracks()) t.stop();
      return false;
    }
    const wire = connect(c, stream, createEar((frames) =>
      emit({ t: 'heard', head: clip(frames.slice(0, HEAD_FRAMES)).wav, all: frames.length > HEAD_FRAMES ? clip(frames).wav : null }),
    (on) => emit({ t: 'stir', on })));
    const close = (ear = () => {
      ear = null;
      wire.close();
      void c.suspend();
    });
    stream.getAudioTracks()[0]!.addEventListener('ended', () => {
      if (ear !== close) return;
      close();
      emit({ t: 'deaf' });
    });
    await c.resume();
    try {
      await wire.arrives;
    } catch (err) {
      if (ear !== close) return false;
      close();
      throw err;
    }
    return ear === close;
  },

  async ignore() {
    waits++;
    ear?.();
  },

  async speak({ text, rate }) {
    speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance(text);
    u.rate = rate;
    u.onend = u.onerror = () => emit({ t: 'speaking', on: false });
    emit({ t: 'speaking', on: true });
    speechSynthesis.speak(u);
  },

  async hush() {
    speechSynthesis.cancel();
    emit({ t: 'speaking', on: false });
  },
};

serve(calls);
