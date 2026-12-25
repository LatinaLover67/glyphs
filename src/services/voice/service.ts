import type { Settings } from '../../shared/settings.ts';
import type { AppState, ChatMessage, VoiceState } from '../../shared/state.ts';
import type { SpeechPort } from '../agent/ports.ts';
import { ModelError } from '../local/errors.ts';
import type { LocalModel } from '../local/model.ts';
import { dropName, isPhantom, readIntent, wakes, type Intent } from './intents.ts';

/** Everything between pressing the key and letting go. 16 kHz mono WAV. `loud` is how loud it was at the microphone. */
export interface Clip {
  wav: Uint8Array;
  loud: number;
  seconds: number;
  /** The pause since which nothing was heard anymore. What was handed over then is all of it. */
  pause?: number;
  /** The chosen microphone gave nothing, so another one was used. */
  instead?: { silent: string; used: string };
}

/** Implemented by the hidden voice window. */
export interface VoiceCalls {
  /** Everything but the microphone, so that this opens in an instant later. */
  prepare(): Promise<void>;
  /** Opens the microphone. Done when sound arrives. */
  start(o: { deviceId: string; captions: boolean; noise: boolean }): Promise<void>;
  /** Closes it and gives back all of what it heard. */
  finish(): Promise<Clip>;
  /** Closes it and forgets what it heard. */
  cancel(): Promise<void>;
  /** Opens the microphone to wait for "Hey Glyphs". False when something else came first. */
  attend(o: { deviceId: string; noise: boolean }): Promise<boolean>;
  /** Closes it, if it is open for that. */
  ignore(): Promise<void>;
  /** Whether it says how loud it is while it waits. */
  meter(o: { on: boolean }): Promise<void>;
  /** Rings first when it should, and may have nothing to say. */
  speak(o: { text: string; rate: number; rings?: number }): Promise<void>;
  /** Sound of the natural voice, one part after the other. All parts of a text have the same `id`, and a higher one than the text before. */
  play(o: { id: number; pcm?: Uint8Array; last?: boolean; rings?: number }): Promise<void>;
  hush(): Promise<void>;
}

export type VoiceEvent =
  | { t: 'level'; value: number }
  /** What was said so far, or the last part of it when that is long. */
  | { t: 'so-far'; wav: Uint8Array; whole: boolean }
  /** Whoever holds the key has paused: all that was said until then. */
  | { t: 'paused'; n: number; wav: Uint8Array }
  /** Somebody spoke while it waited: how that began, and all of it when that is more. */
  | { t: 'heard'; head: Uint8Array; all: Uint8Array | null }
  /** While it waited, somebody begins to speak, or it was nothing after all. */
  | { t: 'stir'; on: boolean }
  /** The microphone it waits with is gone, or `soon` another one may be the right one. */
  | { t: 'deaf'; soon?: boolean }
  | { t: 'speaking'; on: boolean }
  | { t: 'error'; message: string };

export interface VoiceDeps {
  settings: () => Settings;
  state: () => AppState;
  update: (patch: Partial<AppState>) => void;
  /** `load` gets what writes down speech, `wake` Claude as well. */
  model: Pick<LocalModel, 'transcribe'> & { load: () => void; wake: () => void };
  /** The natural voice. `fits` when it is here, chosen, and can speak this. */
  natural?: { fits: (text: string) => boolean; say: (text: string, signal: AbortSignal) => AsyncIterable<Uint8Array> };
  worker: () => Promise<VoiceCalls>;
  ensureMicrophone: () => Promise<boolean>;
  hold: (on: boolean) => void;
  /** A request is on its way, so everything for it can be made ready. Or it was none after all. */
  expect: (on: boolean) => void;
  /** Nothing of it is on the screen, it is only in the tray. */
  hidden: () => boolean;
  /** The user has begun to talk to it, or called it. */
  onCall: () => void;
  onIntent: (intent: Exclude<Intent, null>) => boolean;
  onMessage: (text: string) => void;
  notice: (text: string, fix?: ChatMessage['fix']) => void;
}

/** Whoever lets go this soon has only touched the key. */
const TOUCH_MS = 300;
/** The panel comes a little later than the recording begins, so that a touch does not make it flash. */
const SHOW_MS = 150;
/** Then it ends by itself: something may be lying on the keyboard. */
const MOST_MS = 120_000;
/** How long it waits until it tries again to open a microphone that would not open. */
const RETRY_MS = 10_000;
/** So long after it has come at a "Hey Glyphs" the request may begin. */
const FOLLOW_MS = 5000;
/** What was heard while waiting. `at` is when it was over. */
interface Piece { head: Uint8Array; all: Uint8Array | null; at: number }
/** Below this the microphone gave nothing at all. */
const DEAD = 0.0015;

interface Turn {
  since: number;
  /** Whether the microphone could be opened. */
  open: Promise<boolean>;
  timers: NodeJS.Timeout[];
  /** What was said until the last pause, being written down already. */
  early?: { n: number; job: AbortController; text: Promise<string> };
}

/**
 * Talking to it. While the key is held everything the microphone hears is
 * recorded, with nothing in between that decides what counts as speech; when it
 * is let go, a small model on this computer turns all of it into words. While
 * Glyphs is only in the tray it waits for "Hey Glyphs", and forgets all else it
 * hears. The microphone is closed the rest of the time. The answers are
 * read by a natural voice made on this computer, or by the one of the system.
 */
export class VoiceService implements SpeechPort {
  private readonly d: VoiceDeps;
  private turn: Turn | null = null;
  /** One recording is written down after the other, in the order they were spoken. */
  private queue: Promise<void> = Promise.resolve();
  private job = new AbortController();
  private pending = 0;
  private caption: AbortController | null = null;
  private holding: NodeJS.Timeout | undefined;
  /** The microphone it waits with, as it was opened. Empty when it does not wait. */
  private ear = '';
  /** What is open does not work anymore, so it has to be opened anew, or closed. */
  private stale = false;
  /** Counts up whenever the key takes the microphone, so that a wait that is just being opened is not mistaken for an open one. */
  private taken = 0;
  private switching: Promise<void> = Promise.resolve();
  private retry: NodeJS.Timeout | undefined;
  /** What was heard while waiting is looked at one after the other. */
  private looking = false;
  private pieces: Piece[] = [];
  /** Somebody is speaking right now. */
  private stirs = false;
  /** When it came because it was called, without a request so far. What is said right after that is the request, and until then it keeps listening. */
  private called = 0;
  private metered = false;
  /** Microphones the user was told about. */
  private readonly told = new Set<string>();
  private patience: NodeJS.Timeout | undefined;
  /** The last request was spoken, so the answer may be, too. */
  private talked = false;
  /** What is being read out by the natural voice. */
  private reading: AbortController | null = null;
  private readings = 0;

  private readonly followMs: number;

  /** Only tests change how long it listens on. */
  constructor(deps: VoiceDeps, followMs = FOLLOW_MS) {
    this.d = deps;
    this.followMs = followMs;
  }

  private set(patch: Partial<VoiceState>): void {
    this.d.update({ voice: { ...this.d.state().voice, ...patch } });
  }

  private hold(on: boolean, most = MOST_MS): void {
    clearTimeout(this.holding);
    if (on) this.holding = setTimeout(() => this.d.hold(false), most).unref(); // never leave the agent waiting forever
    this.d.hold(on);
  }

  /** At the start and when the part for voice has come or gone. */
  refresh(): void {
    if (this.d.state().local.hears) void this.d.worker().then((w) => w.prepare()).catch(() => {});
    this.attend();
  }

  /** The user has typed. Whoever types is not talked at. */
  typed(): void {
    this.talked = false;
  }

  // ---- Recording --------------------------------------------------------------------

  /** The button in the panel: once to begin, once more when done. */
  toggle(): void {
    if (this.turn) void this.release();
    else this.press();
  }

  press(): void {
    if (this.turn) return;
    const { local } = this.d.state();
    if (!local.hears) {
      this.d.onCall();
      return this.d.notice(local.status === 'downloading' ? 'Voice is still downloading. Typing works already.' : 'Voice needs one small download. Typing works without it.', 'voice');
    }
    this.hush();
    this.hold(true);
    this.set({ status: 'starting', caption: '' });
    const turn: Turn = {
      since: Date.now(), open: Promise.resolve(false),
      timers: [setTimeout(() => {
        this.d.onCall();
        this.d.expect(true);
      }, SHOW_MS), setTimeout(() => void this.release(), MOST_MS).unref()],
    };
    this.turn = turn;
    // The key takes the microphone over, so there is nothing left to close.
    this.taken++;
    this.ear = '';
    this.stale = false;
    this.forget();
    turn.open = this.open(turn);
    // Both load while the user speaks.
    this.d.model.wake();
  }

  private async open(turn: Turn): Promise<boolean> {
    try {
      const { microphone, liveCaptions, noise } = this.d.settings().voice;
      if (!(await this.d.ensureMicrophone())) throw new Error('Microphone access is off for this app.');
      const worker = await this.d.worker();
      if (this.turn !== turn) return false;
      await worker.start({ deviceId: microphone, captions: liveCaptions, noise });
      if (this.turn === turn) this.set({ status: 'listening' });
      return true;
    } catch (err) {
      if (this.turn === turn) this.end();
      this.rest();
      const { message } = err as Error, denied = /denied|access is off|NotAllowed/i.test(message);
      this.d.onCall();
      this.d.notice(denied ? 'Allow microphone access to use voice.' : `Could not start the microphone. ${message}`, denied ? 'permissions' : 'voice');
      return false;
    }
  }

  /** The key is up again: what was said is complete. */
  async release(): Promise<void> {
    const { turn } = this;
    if (!turn) return;
    if (Date.now() - turn.since < TOUCH_MS) return this.cancel();
    this.end();
    this.pending++;
    this.set({ status: 'transcribing' }); // the caption stays until the sentence is there
    this.hold(true, 30_000);
    const { signal } = this.job;
    const clip = turn.open.then(async (open) => (open ? (await this.d.worker()).finish() : null));
    clip.catch(() => {});
    this.queue = this.queue.then(() => this.write(clip, turn, signal));
    return this.queue;
  }

  /** It was not meant for us. Nothing of it is written down. */
  cancel(): void {
    const { turn } = this;
    if (!turn) return;
    this.end();
    turn.early?.job.abort();
    this.d.expect(false);
    this.rest();
    void turn.open.then(async (open) => { if (open && !this.turn) await (await this.d.worker()).cancel(); }).catch(() => {});
  }

  private end(): void {
    for (const t of this.turn?.timers ?? []) clearTimeout(t);
    this.turn = null;
    this.caption?.abort();
  }

  /** Back to how things were, unless the user is talking or something is still to be written down. */
  private rest(): void {
    if (this.turn || this.pending) return;
    this.hold(false);
    this.set({ status: this.called ? 'listening' : 'off', caption: '' });
    this.meter(this.called > 0);
    this.attend();
  }

  /** While it listens on after a call, the user sees that it hears them. */
  private meter(on: boolean): void {
    if (this.metered === on) return;
    this.metered = on;
    void this.d.worker().then((w) => w.meter({ on })).catch(() => {});
  }

  /** The user wants quiet, and nothing of what was just said. */
  stop(): void {
    this.talked = false;
    this.hush();
    this.job.abort();
    this.job = new AbortController();
    this.cancel();
  }

  // ---- Waiting to be called --------------------------------------------------------------

  /** What the microphone should be opened with to wait. Empty when it should not be open. */
  private get wanted(): string {
    const { wake, microphone, noise } = this.d.settings().voice;
    return wake && (this.called || (this.d.hidden() && !this.pending)) && this.d.state().local.hears && !this.turn ? JSON.stringify([microphone, noise]) : '';
  }

  /** Opens or closes the microphone for "Hey Glyphs". To be called whenever that may have changed. */
  attend(): void {
    this.switching = this.switching.then(() => this.change()).catch(() => {
      // Nobody asked for anything just now, so nobody is bothered with it.
      this.retry = setTimeout(() => this.attend(), RETRY_MS).unref();
    });
  }

  private async change(): Promise<void> {
    clearTimeout(this.retry);
    const { wanted, taken } = this;
    if (wanted !== this.ear || this.stale) {
      const worker = await this.d.worker();
      if (!wanted) {
        this.ear = '';
        await worker.ignore();
        this.stale = false;
      } else {
        const { microphone, noise } = this.d.settings().voice;
        if (!(await this.d.ensureMicrophone())) throw new Error('no access');
        if (this.taken !== taken) return;
        if ((await worker.attend({ deviceId: microphone, noise })) && this.taken === taken) {
          this.ear = wanted;
          this.stale = false;
          // Most calls come soon, and loading it takes a moment.
          this.d.model.load();
        }
      }
    }
    if (this.d.state().voice.waiting !== Boolean(this.ear)) this.set({ waiting: Boolean(this.ear) });
  }

  /** Opens the microphone it waits with anew: after the computer has slept, or when another one was plugged in. */
  renew(inMs = 0): void {
    if (this.turn) return;
    this.ear = '';
    this.stale = true;
    // A call that was just made still counts.
    const { called } = this;
    this.forget();
    this.called = called;
    this.settle();
    this.set({ waiting: false });
    clearTimeout(this.retry);
    this.retry = setTimeout(() => this.attend(), inMs).unref();
  }

  /** The window with the microphone has crashed. The next one that is needed is a new one. */
  gone(): void {
    this.metered = false;
    if (this.turn) this.onEvent({ t: 'error', message: 'It had to be started anew.' });
    this.renew(1000);
  }

  /** Whatever was heard while waiting does not count anymore. */
  private forget(): void {
    clearTimeout(this.patience);
    this.pieces = [];
    this.stirs = false;
    this.called = 0;
  }

  private async look(piece: Piece): Promise<void> {
    // The first one may have to wait until the model is loaded. Until then nobody speaks for long.
    this.pieces = [...this.pieces, piece].slice(-6);
    if (this.looking) return;
    this.looking = true;
    clearTimeout(this.patience); // it goes on once it is known what was said
    try {
      for (let next = this.pieces.shift(); next && this.ear; next = this.pieces.shift()) await (this.called ? this.follow(next) : this.check(next));
    } catch { /* It could not be written down, so nobody was called. */ } finally {
      this.looking = false;
      this.settle();
    }
  }

  /** Is it a call? Only the beginning is written down to find out. The rest is nobody's business, and it saves work. */
  private async check({ head, all }: Piece): Promise<void> {
    let rest = wakes(await this.d.model.transcribe(head, this.d.settings().voice.language));
    // The user came first, with the key or by opening it.
    if (rest === null || !this.ear) return;
    const asks = (): boolean => Boolean(rest) && !isPhantom(rest!);
    // Without a request it listens on, from the moment the user can see that it has come.
    if (all || !asks()) this.called = Date.now();
    this.d.onCall();
    this.d.model.wake();
    this.d.expect(true);
    if (all) rest = wakes(await this.whole(all)) ?? '';
    if (asks()) {
      this.called = 0;
      this.rest();
      return this.hear(rest);
    }
    this.called = Date.now();
    this.rest();
  }

  /** "Hey Glyphs", a breath, and then the request. */
  private async follow({ head, all, at }: Piece): Promise<void> {
    const wav = all ?? head, began = at - wav.length / 32;
    if (began - this.called > this.followMs) {
      this.called = 0;
      return this.rest();
    }
    const said = await this.whole(wav), again = wakes(said);
    // Whoever was not sure to be heard says it a second time, and some take a breath before "wake up".
    const text = (again ?? dropName(said)).replace(/^\W*wake[\s-]*up\W*$/i, '');
    if (!this.called) return;
    const asks = text && !isPhantom(text);
    this.called = asks ? 0 : again === null ? this.called : Date.now();
    this.rest();
    if (asks) this.hear(text);
  }

  private async whole(wav: Uint8Array): Promise<string> {
    this.pending++;
    this.set({ status: 'transcribing' });
    try {
      return await this.d.model.transcribe(wav, this.d.settings().voice.language, this.job.signal);
    } catch (err) {
      this.called = 0;
      throw err;
    } finally {
      this.pending--;
      // Whoever asked for it says how it goes on.
      if (!this.called) this.rest();
    }
  }

  /** After a call it listens on for a moment, and longer only if somebody has begun to speak. */
  private settle(): void {
    clearTimeout(this.patience);
    if (!this.called || this.looking || this.stirs) return;
    this.patience = setTimeout(() => {
      this.called = 0;
      this.d.expect(false);
      this.rest();
    }, Math.max(0, this.called + this.followMs - Date.now()));
  }

  // ---- Writing down -------------------------------------------------------------------

  private async write(recorded: Promise<Clip | null>, turn: Turn, signal: AbortSignal): Promise<void> {
    let said = '';
    try {
      const clip = await recorded, { early } = turn;
      const same = early && clip?.pause === early.n;
      if (!same) early?.job.abort();
      if (!clip || signal.aborted) return;
      const text = (same && (await early.text)) || await this.d.model.transcribe(clip.wav, this.d.settings().voice.language, signal);
      if (signal.aborted) return;
      if (clip.instead && text && !this.told.has(clip.instead.silent)) {
        this.told.add(clip.instead.silent);
        this.d.notice(`“${clip.instead.silent}” gives no sound, so I listened with “${clip.instead.used}”.`, 'voice');
      }
      if (!text) return this.d.notice(clip.loud < DEAD ? 'Nothing came from the microphone. Is the right one chosen?' : 'No words were heard. Hold the key for as long as you speak.', 'voice');
      // Whoever holds the key and still calls it by its name only wants it to come, and it has.
      if (!isPhantom(text)) said = wakes(text) ?? dropName(text);
    } catch (err) {
      if (signal.aborted || (err instanceof ModelError && err.kind === 'aborted')) return;
      this.d.notice(`Could not write down what you said. ${(err as Error).message}`, 'voice');
    } finally {
      this.pending--;
      this.rest();
      if (said) this.hear(said);
      else if (!this.turn) this.d.expect(false);
    }
  }

  private hear(text: string): void {
    this.talked = true;
    const intent = readIntent(text);
    if (!intent || !this.d.onIntent(intent)) return this.d.onMessage(text);
    this.d.expect(false);
  }

  onEvent(e: VoiceEvent): void {
    switch (e.t) {
      case 'so-far':
        return void this.show(e.wav, e.whole);
      case 'paused': {
        const { turn } = this;
        if (!turn) return;
        turn.early?.job.abort();
        this.caption?.abort();
        const job = new AbortController();
        // If this does not work, it is done again when the key is let go.
        const text = this.d.model.transcribe(e.wav, this.d.settings().voice.language, job.signal).catch(() => '');
        turn.early = { n: e.n, job, text };
        void text.then((t) => { if (this.turn === turn && t && !isPhantom(t) && this.d.settings().voice.liveCaptions) this.set({ caption: dropName(t) }); });
        return;
      }
      case 'heard':
        // What it says itself is no call.
        this.stirs = false;
        if (this.ear && !this.d.state().voice.speaking) void this.look({ ...e, at: Date.now() });
        return;
      case 'stir':
        this.stirs = e.on;
        if (e.on) this.d.model.load();
        this.settle();
        return;
      case 'deaf':
        return this.renew(e.soon ? 300 : 3000);
      case 'speaking':
        return this.set({ speaking: e.on });
      case 'error':
        if (!this.turn) return;
        this.cancel();
        this.d.notice(`The microphone stopped. ${e.message}`, 'voice');
    }
  }

  /** The words so far, while the user is still speaking. One at a time. */
  private async show(wav: Uint8Array, whole: boolean): Promise<void> {
    const { turn } = this;
    if (!turn || this.caption || this.pending) return;
    const job = (this.caption = new AbortController());
    try {
      const text = await this.d.model.transcribe(wav, this.d.settings().voice.language, job.signal);
      if (this.turn === turn && !isPhantom(text)) this.set({ caption: whole ? dropName(text) : `… ${text.replace(/^[^\p{L}\p{N}]+/u, '')}` });
    } catch { /* The finished sentence is what counts. */ } finally {
      if (this.caption === job) this.caption = null;
    }
  }

  // ---- Speaking ------------------------------------------------------------------

  say(text: string, kind: 'answer' | 'narration' | 'prompt'): void {
    const { speak } = this.d.settings().voice;
    // Typing users did not ask to be talked at, and nobody wants to be talked over.
    if (!this.talked || this.turn || speak === 'off' || (kind === 'narration' && speak !== 'everything')) return;
    const clean = text.replace(/[*_`#>]+/g, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').trim();
    if (!clean) return;
    this.hush();
    void this.read(clean);
  }

  /** Its time has come. It rings also when answers are not spoken, but never into what the user is saying. */
  announce(text: string, rings: number): void {
    if (!this.turn) void this.read(this.d.settings().voice.speak === 'off' ? '' : text, rings);
  }

  /** A few words of the chosen voice, so that the user can pick one. */
  sample(): void {
    if (this.turn) return;
    this.hush();
    void this.read('Hi, I am Glyphs. This is how I sound.');
  }

  private async read(text: string, rings = 0): Promise<void> {
    this.reading?.abort();
    const job = (this.reading = new AbortController()), { signal } = job, { rate } = this.d.settings().voice, { natural } = this.d;
    try {
      const w = await this.d.worker();
      if (signal.aborted) return;
      if (!text || !natural?.fits(text)) return await w.speak({ text, rate, rings });
      const id = ++this.readings;
      if (rings) void w.play({ id, rings }).catch(() => {});
      let begun = false;
      try {
        for await (const pcm of natural.say(text, signal)) {
          if (signal.aborted) return;
          begun = true;
          await w.play({ id, pcm });
        }
        if (!signal.aborted) await w.play({ id, last: true });
      } catch {
        if (signal.aborted) return;
        // Nobody should be left without an answer because of the voice.
        await (begun ? w.play({ id, last: true }) : w.speak({ text, rate, rings }));
      }
    } catch { /* The answer is on the screen as well. */ } finally {
      if (this.reading === job) this.reading = null;
    }
  }

  hush(): void {
    const busy = this.reading !== null;
    this.reading?.abort();
    this.reading = null;
    if (!busy && !this.d.state().voice.speaking) return;
    void this.d.worker().then((w) => w.hush()).catch(() => {});
  }
}
