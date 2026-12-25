import assert from 'node:assert/strict';
import { test } from 'node:test';
import { keyNumber, TalkKey } from '../../src/main/talk-key.ts';
import { defaultSettings, mergeSettings } from '../../src/shared/settings.ts';
import { initialState, type AppState } from '../../src/shared/state.ts';
import { ModelError } from '../../src/services/local/errors.ts';
import { dropName } from '../../src/services/voice/intents.ts';
import { createEar, createPause } from '../../src/renderer/voice/ear.ts';
import { isEnglish, parts, spoken, trim } from '../../src/services/voice/aloud.ts';
import { VoiceService, type VoiceDeps } from '../../src/services/voice/service.ts';

const READY = { status: 'ready' as const, hears: true, done: 1, total: 1, error: '' };
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/** `answers` is what the model writes down, one after the other; `hang` waits until it is cut off. */
function rig(answers: (string | Error)[], over: { local?: object; settings?: object; microphone?: boolean; broken?: string; loud?: number; openMs?: number; hidden?: boolean; earMs?: number; modelMs?: number; followMs?: number; clip?: object; natural?: VoiceDeps['natural'] } = {}) {
  let state: AppState = { ...initialState(), local: { ...READY, ...over.local } };
  const asked: string[] = [], said: string[] = [], intents: string[] = [], held: boolean[] = [], spoken: string[] = [], played: string[] = [], captions: string[] = [], mic: string[] = [];
  const notices: { text: string; fix?: string }[] = [];
  const woken: boolean[] = [], meter: boolean[] = [], expected: boolean[] = [];
  let cut = 0, calls = 0, hidden = over.hidden ?? false;
  const settings = mergeSettings(defaultSettings(), over.settings ?? {});
  const voice = new VoiceService({
    settings: () => settings, state: () => state,
    update: (p) => { state = { ...state, ...p }; if (p.voice?.caption) captions.push(p.voice.caption); },
    model: {
      load: () => {},
      wake: () => { woken.push(true); },
      transcribe: async (_wav, language, signal) => {
        asked.push(language);
        const a = answers.shift() ?? '';
        if (over.modelMs) await sleep(over.modelMs);
        if (a === 'hang') await new Promise((_, reject) => signal!.addEventListener('abort', () => { cut++; reject(new ModelError('aborted')); }));
        if (a instanceof Error) throw a;
        return a;
      },
    },
    worker: async () => ({
      prepare: async () => { mic.push('ready'); },
      start: async () => { await sleep(over.openMs ?? 0); if (over.broken) throw new Error(over.broken); mic.push('open'); },
      finish: async () => { mic.push('closed'); return { wav: new Uint8Array(60), loud: over.loud ?? 0.1, seconds: 2, ...over.clip }; },
      cancel: async () => { mic.push('dropped'); },
      attend: async () => { await sleep(over.earMs ?? 0); if (over.broken) throw new Error(over.broken); mic.push('waiting'); return true; },
      ignore: async () => { mic.push('not waiting'); },
      meter: async ({ on }) => { meter.push(on); },
      speak: async ({ text }) => { spoken.push(text); }, hush: async () => { played.push('hush'); },
      play: async ({ id, pcm, last, rings }) => { played.push([id, pcm && `${pcm.length}`, last && 'last', rings && `rings ${rings}`].filter(Boolean).join(' ')); },
    }),
    ...(over.natural && { natural: over.natural }),
    ensureMicrophone: async () => over.microphone ?? true, hold: (on) => held.push(on), onCall: () => { calls++; show(true); }, expect: (on) => { expected.push(on); },
    hidden: () => hidden,
    onIntent: (i) => { intents.push(i); return true; }, onMessage: (t) => said.push(t),
    notice: (text, fix) => notices.push({ text, fix }),
  }, over.followMs);
  /** The panel comes or goes, and that is reported as the app does it. */
  const show = (on: boolean): void => {
    if (hidden === !on) return;
    hidden = !on;
    voice.attend();
  };
  return {
    show,
    /** Somebody spoke near the waiting microphone. */
    heard: async (more = false): Promise<void> => { voice.onEvent({ t: 'heard', head: new Uint8Array(60), all: more ? new Uint8Array(90) : null }); await sleep(10); },
    voice, asked, said, notices, intents, meter, expected, held, spoken, played, captions, woken, mic,
    get calls() { return calls; }, get state() { return state; }, get cut() { return cut; },
    soFar: async (whole = true): Promise<void> => { voice.onEvent({ t: 'so-far', wav: new Uint8Array(60), whole }); await sleep(5); },
    /** Holds the key for a moment. */
    talk: async (ms = 320): Promise<void> => { voice.press(); await sleep(ms); await voice.release(); await sleep(5); },
  };
}

test('voice: what is said while the key is held becomes a message, and the microphone is closed again', async () => {
  const r = rig(['Open the calculator.'], { settings: { voice: { language: 'en' } } });
  r.voice.refresh();
  await sleep(5);
  assert.deepEqual(r.mic, ['ready'], 'nothing is opened before the key is pressed');
  r.voice.press();
  r.voice.press();
  assert.deepEqual([r.state.voice.status, r.woken], ['starting', [true]], 'the models load while the user speaks');
  await sleep(320);
  assert.deepEqual([r.state.voice.status, r.calls], ['listening', 1]);
  await r.voice.release();
  assert.deepEqual([r.said, r.asked, r.mic], [['Open the calculator.'], ['en'], ['ready', 'open', 'closed']]);
  assert.deepEqual([r.held[0], r.held.at(-1), r.state.voice.status, r.notices], [true, false, 'off', []], 'the agent waits while the user speaks');
});

test('voice: a touch, or a shortcut with that key, does nothing', async () => {
  const r = rig(['Open Paint.']);
  await r.talk(40);
  r.voice.press();
  await sleep(100);
  r.voice.cancel();
  await sleep(5);
  assert.deepEqual([r.said, r.asked, r.calls, r.notices, r.state.voice.status, r.held.at(-1)], [[], [], 0, [], 'off', false]);
  assert.deepEqual(r.mic, ['open', 'dropped', 'open', 'dropped']);
});

test('voice: letting go before the microphone was open still sends what was said', async () => {
  const r = rig(['Open Paint.'], { openMs: 500 });
  await r.talk(320);
  assert.deepEqual([r.said, r.mic], [['Open Paint.'], ['open', 'closed']]);
});

test('voice: the button begins with one press and ends with the next', async () => {
  const r = rig(['Open Paint.']);
  r.voice.toggle();
  await sleep(320);
  assert.equal(r.state.voice.status, 'listening');
  r.voice.toggle();
  await sleep(20);
  assert.deepEqual(r.said, ['Open Paint.']);
});

test('voice: two in a row are written down in the order they were spoken', async () => {
  const r = rig(['First.', 'Second.']);
  r.voice.press();
  await sleep(310);
  const first = r.voice.release();
  r.voice.press();
  assert.equal(r.state.voice.status, 'starting');
  await first;
  await sleep(20);
  assert.equal(r.state.voice.status, 'listening', 'the first being done does not end the second');
  assert.equal(r.held.at(-1), true);
  await sleep(310);
  await r.voice.release();
  assert.deepEqual([r.said, r.state.voice.status, r.held.at(-1)], [['First.', 'Second.'], 'off', false]);
});

test('voice: captions grow with the sentence, one at a time, and give way to the finished one', async () => {
  const r = rig(['Open the', 'and then the', 'hang', 'Open the calculator.']);
  r.voice.press();
  await sleep(310);
  await r.soFar();
  await r.soFar(false);
  assert.deepEqual(r.captions, ['Open the', '… and then the'], 'of a long one, the last part');
  await r.soFar();
  await r.soFar();
  assert.equal(r.asked.length, 3, 'no second caption while one is being written');
  await r.voice.release();
  assert.deepEqual([r.cut, r.said, r.notices], [1, ['Open the calculator.'], []]);
  await r.soFar();
  assert.equal(r.asked.length, 4, 'a late one is not looked at');
});

test('voice: "stop" works at once, and words made up from silence are ignored', async () => {
  const r = rig(['Stop.', 'Cool.', 'Glyphs, stop.']);
  for (let i = 0; i < 3; i++) await r.talk();
  assert.deepEqual([r.intents, r.said, r.notices], [['stop', 'stop'], [], []]);
});

test('voice: it says so when nothing was heard, and when the microphone gives nothing', async () => {
  const r = rig([]);
  await r.talk();
  assert.match(r.notices[0]!.text, /No words were heard/);
  const dead = rig([], { loud: 0 });
  await dead.talk();
  assert.match(dead.notices[0]!.text, /Is the right one chosen/);
  assert.equal(dead.notices[0]!.fix, 'voice');
});

test('voice: without the download it says so and does not open the microphone', async () => {
  const missing = rig([], { local: { status: 'absent', hears: false } });
  missing.voice.refresh();
  await missing.talk();
  assert.deepEqual([missing.mic, missing.calls, missing.notices.length, missing.notices[0]!.fix], [[], 1, 1, 'voice']);
  assert.match(missing.notices[0]!.text, /one small download/);
  const loading = rig([], { local: { status: 'downloading', hears: false } });
  loading.voice.press();
  assert.match(loading.notices[0]!.text, /still downloading/);
});

test('voice: when it fails, it says why in plain words, and the next time works', async () => {
  const r = rig([new ModelError('memory'), 'Open Paint.']);
  await r.talk();
  assert.match(r.notices[0]!.text, /not enough free memory/);
  await r.talk();
  assert.deepEqual([r.said, r.state.voice.status], [['Open Paint.'], 'off']);
  const denied = rig([], { microphone: false });
  await denied.talk();
  assert.deepEqual([denied.notices.length, denied.notices[0]!.fix, denied.state.voice.status, denied.held.at(-1)], [1, 'permissions', 'off', false]);
  const broken = rig([], { broken: 'NotReadableError: in use' });
  await broken.talk();
  assert.deepEqual([broken.notices.length, broken.notices[0]!.fix, broken.state.voice.status], [1, 'voice', 'off']);
  const pulled = rig(['Open Paint.']);
  pulled.voice.press();
  await sleep(320);
  pulled.voice.onEvent({ t: 'error', message: 'The device was disconnected.' });
  await pulled.voice.release();
  assert.deepEqual([pulled.notices.length, pulled.said, pulled.state.voice.status], [1, [], 'off']);
});

test('voice: closing the panel drops what was just said', async () => {
  const r = rig(['hang', 'Open Paint.']);
  r.voice.press();
  await sleep(310);
  const done = r.voice.release();
  await sleep(10);
  r.voice.stop();
  await done;
  assert.deepEqual([r.cut, r.said, r.notices, r.state.voice.status], [1, [], [], 'off']);
  await r.talk();
  assert.deepEqual(r.said, ['Open Paint.']);
});

test('waiting: in the tray it listens for its name, comes when called, and stops listening then', async () => {
  const r = rig(['What is on tonight?', 'Hey Glyphs, wake up.'], { hidden: true, followMs: 300 });
  r.voice.refresh();
  await sleep(5);
  assert.deepEqual([r.mic, r.state.voice.waiting], [['ready', 'waiting'], true]);
  await r.heard();
  assert.deepEqual([r.calls, r.said, r.captions, r.held, r.state.voice.status], [0, [], [], [], 'off'], 'what is not meant for it leaves no trace');
  await r.heard();
  assert.deepEqual([r.calls, r.said, r.mic.at(-1), r.state.voice.status], [1, [], 'waiting', 'listening'], 'the request may still come');
  assert.deepEqual([r.meter, r.expected], [[true], [true]], 'the user sees that it hears them, and everything is made ready');
  await sleep(320);
  assert.deepEqual([r.meter, r.expected], [[true, false], [true, false]]);
  assert.deepEqual([r.said, r.mic.at(-1), r.state.voice.waiting, r.state.voice.status, r.notices], [[], 'not waiting', false, 'off', []]);
  await r.heard();
  assert.equal(r.asked.length, 2, 'once it is here, it is not listening');
  r.show(false);
  await sleep(5);
  assert.deepEqual([r.mic.at(-1), r.state.voice.waiting], ['waiting', true]);
});

test('waiting: a request in the same breath is done at once, whole', async () => {
  const r = rig(['Hey Glyphs, open', 'Hey Glyphs, open my notes from school.', 'Hey Glyphs. Stop.', 'So I said'], { hidden: true });
  r.voice.refresh();
  await sleep(5);
  await r.heard(true);
  assert.deepEqual([r.said, r.asked.length, r.state.voice.status], [['open my notes from school.'], 2, 'off']);
  r.show(false);
  await sleep(5);
  await r.heard();
  assert.deepEqual([r.intents, r.said.length], [['stop'], 1]);
  r.show(false);
  await sleep(5);
  await r.heard(true);
  assert.equal(r.asked.length, 4, 'only the beginning of what others say is looked at');
});

test('waiting: a breath between the name and the request does not matter', async () => {
  const r = rig(['Hey Glyphs, wake up.', 'Open Paint.'], { hidden: true, followMs: 200 });
  r.voice.refresh();
  await sleep(5);
  await r.heard();
  r.voice.onEvent({ t: 'stir', on: true });
  await sleep(250);
  assert.equal(r.state.voice.status, 'listening', 'who is still speaking is not cut off');
  await r.heard();
  // It took longer than the breath may last, but nobody began late: the sound itself is counted.
  assert.equal(r.asked.length, 1, 'this one began too late');
  const both = rig(['Hey Glyphs, wake up.', 'Open Paint.', 'Never asked for.'], { hidden: true });
  both.voice.refresh();
  await sleep(5);
  // Both were spoken before the first was looked at, as while the model loads.
  void both.heard();
  await both.heard();
  await sleep(20);
  assert.deepEqual([both.said, both.calls, both.mic.at(-1), both.state.voice.status], [['Open Paint.'], 1, 'not waiting', 'off']);
  await both.heard();
  assert.equal(both.asked.length, 2);
});

test('waiting: a second try, and a slow computer, are no reason to miss the request', async () => {
  const again = rig(['Hey Glyphs.', 'Wake up.', 'Hey Glyphs, wake up!', 'Glyphs, open Paint.'], { hidden: true });
  again.voice.refresh();
  await sleep(5);
  for (let i = 0; i < 3; i++) await again.heard();
  assert.deepEqual([again.said, again.calls, again.state.voice.status, again.mic.at(-1)], [[], 1, 'listening', 'waiting'], 'it is still listening');
  await again.heard();
  assert.deepEqual([again.said, again.state.voice.status, again.mic.at(-1)], [['open Paint.'], 'off', 'not waiting']);
  // The time begins when the user sees that it has come, however long it took to understand the call.
  const slow = rig(['Hey Glyphs, wake', 'Hey Glyphs, wake up.', 'Open Paint.'], { hidden: true, followMs: 200, modelMs: 150 });
  slow.voice.refresh();
  await sleep(5);
  await slow.heard(true);
  await sleep(310);
  assert.ok(!slow.mic.includes('not waiting'), 'the microphone stays open while it finds out what was said');
  await sleep(100);
  await slow.heard();
  await sleep(300);
  assert.deepEqual(slow.said, ['Open Paint.']);
});

test('waiting: the microphone is opened anew after the computer has slept, and when it has died', async () => {
  const r = rig(['Hey Glyphs, open Paint.'], { hidden: true });
  r.voice.refresh();
  await sleep(5);
  r.voice.renew(20);
  assert.equal(r.state.voice.waiting, false);
  const opened = async (n: number): Promise<void> => { for (let i = 0; i < 200 && !(r.state.voice.waiting && r.mic.filter((m) => m === 'waiting').length >= n); i++) await sleep(5); };
  await opened(2);
  assert.deepEqual([r.mic, r.state.voice.waiting], [['ready', 'waiting', 'waiting'], true]);
  r.voice.gone();
  r.voice.renew(5);
  await opened(3);
  assert.equal(r.mic.filter((m) => m === 'waiting').length, 3, 'also when the window with it has crashed');
  // The panel comes at that very moment: then the old one must not stay open.
  r.voice.renew(50);
  r.show(true);
  await sleep(70);
  assert.deepEqual([r.mic.at(-1), r.state.voice.waiting], ['not waiting', false]);
});

test('voice: what was said before a pause is written down while the key is still held', async () => {
  const quick = rig(['Open Paint.', 'Never needed.'], { clip: { pause: 1 } });
  quick.voice.press();
  await sleep(320);
  quick.voice.onEvent({ t: 'paused', n: 1, wav: new Uint8Array(60) });
  await sleep(5);
  assert.equal(quick.state.voice.caption, 'Open Paint.');
  await quick.voice.release();
  assert.deepEqual([quick.said, quick.asked.length], [['Open Paint.'], 1]);
  // More was said after it, so all of it is written down once more.
  for (const [clip, answers] of [[{}, ['Open Paint', 'Open Paint and draw a cat.']], [{ pause: 2 }, ['hang', 'Open Paint and draw a cat.']], [{ pause: 1 }, [new ModelError('stopped'), 'Open Paint and draw a cat.']]] as const) {
    const r = rig([...answers], { clip });
    r.voice.press();
    await sleep(320);
    r.voice.onEvent({ t: 'paused', n: 1, wav: new Uint8Array(60) });
    await sleep(5);
    await r.voice.release();
    assert.deepEqual([r.said, r.asked.length], [['Open Paint and draw a cat.'], 2]);
  }
});

test('voice: a microphone that gives nothing is replaced, and the user hears about it once', async () => {
  const r = rig(['Open Paint.', 'Open Word.'], { clip: { instead: { silent: 'Headset', used: 'Desk microphone' } } });
  await r.talk();
  await r.talk();
  assert.deepEqual([r.said, r.notices], [['Open Paint.', 'Open Word.'], [{ text: '“Headset” gives no sound, so I listened with “Desk microphone”.', fix: 'voice' }]]);
});

test('waiting: the key takes the microphone, and gives it back', async () => {
  const r = rig(['Open Paint.'], { hidden: true });
  r.voice.refresh();
  await sleep(5);
  await r.talk(40);
  await sleep(5);
  assert.deepEqual([r.mic, r.state.voice.waiting], [['ready', 'waiting', 'open', 'dropped', 'waiting'], true]);
  await r.talk();
  assert.deepEqual([r.said, r.mic.at(-1), r.state.voice.waiting], [['Open Paint.'], 'closed', false], 'the panel came, so it does not wait');
  // Pressed at the very moment the waiting microphone is being opened.
  const both = rig(['Open Paint.'], { hidden: true, earMs: 60 });
  both.voice.refresh();
  await sleep(20);
  await both.talk();
  await sleep(80);
  assert.deepEqual([both.said, both.state.voice.waiting], [['Open Paint.'], false]);
});

test('waiting: never while the panel is open, when it is switched off, or without the download', async () => {
  for (const over of [{}, { hidden: true, settings: { voice: { wake: false } } }, { hidden: true, local: { hears: false } }]) {
    const r = rig(['Hey Glyphs.'], over);
    r.voice.refresh();
    await sleep(5);
    await r.heard();
    assert.deepEqual([r.mic.includes('waiting'), r.calls, r.asked.length], [false, 0, 0]);
  }
});

test('waiting: nobody is bothered when it cannot', async () => {
  for (const over of [{ microphone: false }, { broken: 'NotReadableError: in use' }]) {
    const r = rig([], { hidden: true, ...over });
    r.voice.refresh();
    await sleep(5);
    assert.deepEqual([r.notices, r.calls, r.state.voice.waiting], [[], 0, false]);
  }
  const r = rig([new ModelError('memory')], { hidden: true });
  r.voice.refresh();
  await sleep(5);
  await r.heard();
  assert.deepEqual([r.notices, r.calls, r.state.voice.waiting], [[], 0, true]);
  r.voice.onEvent({ t: 'deaf' });
  assert.equal(r.state.voice.waiting, false);
});

/** 32 ms of sound each, as the waiting microphone delivers it. */
function pieces(...parts: [seconds: number, volume: number][]): number[] {
  const found: number[] = [], ear = createEar((f) => found.push(f.length));
  for (const [seconds, volume] of parts) for (let i = 0; i < seconds * 31.25; i++) ear(Float32Array.from({ length: 512 }, (_, n) => Math.sin(n / 5) * volume * 1.41));
  return found;
}

test('waiting: only what sounds like somebody speaking is looked at', () => {
  const [call, ...none] = pieces([3, 0.001], [1, 0.05], [2, 0.001]);
  assert.ok(call! > 31 && call! < 55 && !none.length, `one piece with a little before and after it, ${call}`);
  assert.equal(pieces([3, 0.001], [1, 0.01], [2, 0.001]).length, 1, 'a quiet voice in a quiet room');
  assert.equal(pieces([3, 0.001], [1, 0.05], [0.3, 0.001], [1, 0.05], [2, 0.001]).length, 1, 'a short pause does not cut a sentence');
  assert.equal(pieces([3, 0.001], [1, 0.05], [2, 0.001], [1, 0.05], [2, 0.001]).length, 2);
  assert.deepEqual(pieces([3, 0.001], [0.1, 0.3], [2, 0.001]), [], 'a click');
  const music = Array.from({ length: 60 }, (_, i): [number, number] => [0.4, i % 2 ? 0.05 : 0.004]);
  assert.deepEqual(pieces([3, 0.001], ...music, [2, 0.001]), [], 'music that goes on and on');
  assert.deepEqual(pieces([60, 0.004]), [], 'a fan');
  const hum = pieces([3, 0], [40, 0.03]);
  assert.ok(hum.length <= 1, 'a new noise that never lets up is what the room sounds like from then on');
  assert.equal(pieces([600, 0], [4, 0.015], [1, 0.1], [2, 0.015]).length, hum.length + 1, 'so a call is heard over it, even after hours of silence');
  const stirs: boolean[] = [], ear = createEar(() => {}, (on) => stirs.push(on));
  for (const v of [...Array<number>(40).fill(0.001), ...Array<number>(4).fill(0.3), ...Array<number>(40).fill(0.001)]) ear(new Float32Array(512).fill(v));
  assert.deepEqual(stirs, [true, false], 'a click only stirs it');
});

test('voice: a pause is noticed, and so is every word after it, however quiet', () => {
  const run = (...parts: [seconds: number, volume: number][]): [pauses: number, over: boolean] => {
    let pauses = 0;
    const p = createPause(() => { pauses++; });
    for (const [seconds, volume] of parts) for (let i = 0; i < seconds * 31.25; i++) p.hear(new Float32Array(512).fill(volume));
    return [pauses, p.over];
  };
  assert.deepEqual(run([1, 0.0005]), [0, false], 'nothing has been said yet');
  assert.deepEqual(run([1, 0.05], [0.1, 0.0005]), [0, false], 'too short');
  assert.deepEqual(run([1, 0.05], [2, 0.0005]), [1, true]);
  assert.deepEqual(run([1, 0.05], [0.5, 0.0005], [0.04, 0.0015]), [1, false], 'a whisper');
  assert.deepEqual(run([1, 0.05], [0.5, 0.0005], [1, 0.05], [0.5, 0.0005]), [2, true]);
});

test('voice: a spoken request gets a spoken answer, a typed one does not, and nobody is talked over', async () => {
  const r = rig(['What are you?', 'And now?']);
  r.voice.say('Hello.', 'answer');
  await r.talk();
  r.voice.say('I am **Glyphs**.', 'answer');
  r.voice.say('Click Save', 'narration');
  await sleep(5);
  assert.deepEqual(r.spoken, ['I am Glyphs.']);
  r.voice.press();
  r.voice.say('One more thing.', 'answer');
  await sleep(310);
  await r.voice.release();
  r.voice.typed();
  r.voice.say('Midnight.', 'answer');
  await sleep(5);
  assert.equal(r.spoken.length, 1);
});

test('natural voice: part by part, cut off when somebody talks, and the voice of the system when it fails', async () => {
  let fail = 0, gate = Promise.resolve();
  const cuts: boolean[] = [];
  const natural: VoiceDeps['natural'] = {
    fits: (t) => !/[äöü]/.test(t),
    say: async function* (text, signal) {
      for (const [i] of parts(text).entries()) {
        await gate;
        if (signal.aborted) { cuts.push(true); return; }
        if (fail && i >= fail - 1) throw new ModelError('memory');
        yield new Uint8Array(10 * (i + 1));
      }
    },
  };
  const r = rig(['Hi.'], { natural });
  await r.talk();
  r.played.length = 0;
  r.voice.say('It is 65 degrees. Tomorrow it will rain in the morning.', 'answer');
  await sleep(10);
  assert.deepEqual([r.played, r.spoken], [['1 10', '1 20', '1 last'], []]);

  r.voice.say('Schöne Grüße.', 'answer');
  await sleep(5);
  assert.deepEqual(r.spoken, ['Schöne Grüße.'], 'it only knows English');

  // Pressing the key stops it, even while the first part is still being made.
  let open = (): void => {};
  gate = new Promise((ok) => { open = ok; });
  r.played.length = 0;
  r.voice.say('Done.', 'answer');
  await sleep(5);
  r.voice.press();
  await sleep(5);
  open();
  await sleep(320);
  await r.voice.release();
  await sleep(5);
  assert.deepEqual([r.played, cuts], [['hush'], [true]]);

  [fail, gate] = [1, Promise.resolve()];
  r.voice.say('Now it breaks.', 'answer');
  await sleep(5);
  assert.equal(r.spoken.at(-1), 'Now it breaks.', 'nothing was heard yet, so the other voice says all of it');
  fail = 2;
  r.played.length = 0;
  r.voice.say('This is the first one. And this is the second one, which is quite a bit longer than the first one was.', 'answer');
  await sleep(5);
  assert.deepEqual([r.played, r.spoken.length], [['4 10', '4 last'], 2], 'nothing is said twice');
  fail = 0;
  r.played.length = 0;
  r.voice.announce('Your tea is ready.', 3);
  await sleep(5);
  assert.deepEqual(r.played, ['5 rings 3', '5 10', '5 last']);
});

test('natural voice: how a text is read', () => {
  for (const [written, said] of [
    ['12 × 5.5 = 66', '12 times 5.5 is 66'], ['It is in “summary.txt”.', 'It is in "summary dot txt".'], ['See https://www.nike.com/w?q=1 now.', 'See nike.com now.'], ['It is 21 °C.', 'It is 21 degrees Celsius.'],
    ['Done 🎉', 'Done'], ['Press Ctrl+Shift+N.', 'Press Control Shift N.'], ['1+1', '1+1'], ['One.\nTwo', 'One. Two'], ['Mount Everest is 8,849 m high.', 'Mount Everest is 8,849 meters high.'], ['Look at this:\n- one', 'Look at this: - one'],
  ]) assert.equal(spoken(written!).replace('nike dot com', 'nike.com'), said);
  assert.ok(['Done.', 'Looked up “red lamp” on YouTube.', 'Beyoncé was born in Houston.', 'The word is “naïve”.'].every(isEnglish));
  assert.ok(!['Привет, как дела?', 'Das Fenster ist jetzt offen und der Text steht drin.', '…', '15'].some(isEnglish));
  const long = 'The highest mountain in Africa is Kilimanjaro, which stands in Tanzania, and it is about 5,895 meters high. It has three volcanic cones. Many people climb it every year.';
  assert.equal(parts(long).join(' '), long);
  assert.ok(parts(long)[0]!.length <= 60 && parts(long).length <= 6 && parts(long).slice(1).every((p, i) => p.length <= [60, 80, 110, 160][Math.min(i, 3)]!), JSON.stringify(parts(long)));
  assert.deepEqual([parts('Done.'), parts(''), parts('Call Dr. Smith at 9 a.m. on Friday. Then rest.')], [['Done.'], [], ['Call Dr. Smith at 9 a.m. on Friday.', 'Then rest.']]);
});

test('natural voice: silence goes off both ends, and a quiet voice gets louder', () => {
  const at = 24_000, sound = new Int16Array(at * 2);
  for (let i = at * 0.3; i < at * 1.3; i++) sound[i] = Math.sin(i / 9) * 12_000;
  const out = trim(new Uint8Array(sound.buffer), true), v = new Int16Array(out.buffer);
  assert.ok(Math.abs(v.length / at - 1.285) < 0.01, `${v.length / at}`);
  assert.ok(Math.abs(Math.max(...v) - 23_592) < 50);
  assert.equal(trim(new Uint8Array(1001), true).length, 0);
});

test('voice: its name is left out where it is only an address, and everything else stays', () => {
  for (const [t, rest] of [
    ['Glyphs, open YouTube.', 'open YouTube.'], ['Hey Glyphs, open YouTube.', 'open YouTube.'], ['Hey glips open YouTube', 'open YouTube'], ['Open YouTube, Glyphs.', 'Open YouTube'], ['Glyphs.', ''],
    ['Open the glyphs settings.', 'Open the glyphs settings.'], ['I am eating. Open Paint.', 'I am eating. Open Paint.'], ['Hey, can you open Paint?', 'Hey, can you open Paint?'], ['Show me the cliffs.', 'Show me the cliffs.'], ['Quit Glyphs', 'Quit Glyphs'],
  ]) assert.equal(dropName(t!), rest, t);
});

function keyRig(start = 'ControlRight') {
  const down = new Set<number>(), log: string[] = [];
  let name = start, now = 0;
  const CTRL = 0xa2, C = 0x43, W = 0x57;
  const talk = new TalkKey({
    keys: { isDown: (k) => down.has(k), number: (n) => keyNumber(n, 'win32'), others: [C, W, 0x77], modifiers: [CTRL, 0xa3, 0xa4] },
    key: () => name, onPress: () => log.push('press'), onRelease: () => log.push('release'), onCancel: () => log.push('cancel'),
  });
  const at = (t: number, ...keys: number[]): void => { down.clear(); for (const k of keys) down.add(k); talk.look(now += t); };
  at(0);
  return { log, at, CTRL, C, W, KEY: keyNumber(start, 'win32'), set name(n: string) { name = n; } };
}

test('talk key: held and let go, whatever else is typed meanwhile', () => {
  const k = keyRig();
  k.at(15, k.W);
  k.at(15, k.W, k.KEY);
  k.at(15, k.W, k.KEY);
  k.at(500, k.KEY);
  k.at(15, k.KEY, k.C);
  assert.deepEqual(k.log, ['press'], 'playing or typing while talking does not end it');
  k.at(15);
  k.at(15);
  assert.deepEqual(k.log, ['press', 'release']);
});

test('talk key: a shortcut is not talking', () => {
  const k = keyRig();
  k.at(15, k.KEY);
  k.at(100, k.KEY, k.C);
  k.at(900, k.KEY);
  k.at(15);
  assert.deepEqual(k.log, ['press', 'cancel']);
  const f = keyRig('F4');
  f.at(15, 0xa4);
  f.at(15, 0xa4, f.KEY);
  f.at(15, f.KEY);
  f.at(15);
  assert.deepEqual(f.log, [], 'Alt and F4 closes a window');
  f.at(15, f.KEY);
  assert.deepEqual(f.log, ['press']);
});

test('talk key: a newly chosen key counts after it was let go', () => {
  const k = keyRig();
  const F8 = keyNumber('F8', 'win32');
  k.at(15, F8);
  k.name = 'F8';
  k.at(15, F8);
  k.at(500, F8);
  k.at(15);
  assert.deepEqual(k.log, []);
  k.at(15, F8);
  assert.deepEqual(k.log, ['press']);
});

test('talk key: only keys that type nothing can be chosen, and each has a number', () => {
  for (const key of ['ControlRight', 'F1', 'F24', 'Insert', 'Pause', 'ScrollLock', '']) assert.equal(mergeSettings(defaultSettings(), { voice: { key } }).voice.key, key);
  for (const key of ['KeyA', 'Space', 'F25', 'ControlLeft', 'Enter']) assert.throws(() => mergeSettings(defaultSettings(), { voice: { key } }), key);
  assert.deepEqual(['ControlRight', 'F1', 'F24', 'Insert', 'Pause', 'ScrollLock'].map((k) => keyNumber(k, 'win32')), [0xa3, 0x70, 0x87, 0x2d, 0x13, 0x91]);
  assert.deepEqual([keyNumber('AltRight', 'darwin'), keyNumber('F1', 'darwin')], [61, 122]);
});
