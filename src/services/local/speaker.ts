import { mkdirSync, rmSync } from 'node:fs';
import { statfs } from 'node:fs/promises';
import { join } from 'node:path';
import type { SpeakerState } from '../../shared/state.ts';
import { parts, spoken, trim } from '../voice/aloud.ts';
import { download, DownloadError, present } from './download.ts';
import { ModelError } from './errors.ts';
import { LocalServer } from './server.ts';
import { SPEAKING_ARGS, VOICE_FILES, type RemoteFile } from './spec.ts';

const SPARE_BYTES = 1e9;
/** Answers like "Done." come again and again. */
const KEEP = 30, SHORT = 60;

export interface SpeakerOptions {
  dir: string;
  fetch: typeof fetch;
  /** The program that runs it. It came with what writes down speech. */
  program: () => string | null;
  onState: (s: SpeakerState) => void;
  /** Only tests change what is fetched. */
  files?: RemoteFile[];
}

/** The natural voice on this computer: getting it, removing it, and letting it speak. */
export class Speaker {
  private readonly o: SpeakerOptions;
  private readonly files: RemoteFile[];
  private readonly server: LocalServer;
  private readonly made = new Map<string, Uint8Array>();
  private job: AbortController | null = null;
  private error = '';
  private shownAt = 0;

  constructor(o: SpeakerOptions) {
    this.o = o;
    this.files = o.files ?? VOICE_FILES;
    this.server = new LocalServer({
      command: () => {
        const exe = o.program();
        if (!exe || this.state.status !== 'ready') throw new ModelError('missing');
        const [model, sound] = this.files as [RemoteFile, RemoteFile];
        return { exe, args: ['--model', this.path(model), '--mmproj', this.path(sound), ...SPEAKING_ARGS] };
      },
    });
  }

  private path = (f: RemoteFile): string => join(this.o.dir, f.name);

  get state(): SpeakerState {
    const total = this.files.reduce((n, f) => n + f.size, 0), done = this.files.reduce((n, f) => n + present(f, this.path(f)), 0);
    return { status: this.job ? 'downloading' : done === total ? 'ready' : 'absent', done, total, error: this.error };
  }

  private show(done?: number): void {
    this.shownAt = Date.now();
    this.o.onState(done === undefined ? this.state : { ...this.state, done });
  }

  async install(): Promise<void> {
    if (this.job || this.state.status === 'ready') return;
    const job = (this.job = new AbortController());
    this.error = '';
    try {
      mkdirSync(this.o.dir, { recursive: true });
      this.show();
      const { bavail, bsize } = await statfs(this.o.dir);
      if (bavail * bsize < this.state.total - this.state.done + SPARE_BYTES) throw new DownloadError('There is not enough free disk space for the natural voice.');
      for (const f of this.files) {
        const others = this.state.done - present(f, this.path(f));
        await download(f, this.path(f), { fetch: this.o.fetch, signal: job.signal, onBytes: (have) => { if (Date.now() - this.shownAt > 250) this.show(others + have); } });
      }
    } catch (err) {
      if (!job.signal.aborted) this.error = err instanceof DownloadError ? err.message : `The download did not work. ${(err as Error).message}`;
    } finally {
      this.job = null;
      this.show();
    }
  }

  remove(): void {
    this.stop();
    this.error = '';
    for (const f of this.files) for (const p of [this.path(f), `${this.path(f)}.part`]) rmSync(p, { force: true, maxRetries: 10, retryDelay: 100 });
    this.show();
  }

  /** Loads it while the user is still speaking, and makes the most usual answer. */
  wake(voice: string, speed: number): void {
    if (this.state.status !== 'ready' || !this.o.program()) return;
    void (async () => { for await (const _ of this.say('Done.', voice, speed, new AbortController().signal)); })().catch(() => {});
  }

  /** The sound of a text, part by part, each as soon as it is made. */
  async *say(text: string, voice: string, speed: number, signal: AbortSignal): AsyncGenerator<Uint8Array> {
    for (const part of parts(spoken(text))) {
      const key = `${voice} ${speed} ${part}`;
      let sound = this.made.get(key);
      if (!sound) {
        sound = trim(await this.server.use((c) => c.speak(part, { voice, speed }, signal), signal), /[.!?]["')]*$/.test(part));
        if (part.length <= SHORT) this.made.set(key, sound);
        if (this.made.size > KEEP) this.made.delete(this.made.keys().next().value!);
      }
      signal.throwIfAborted();
      if (sound.length) yield sound;
    }
  }

  stop(): void {
    this.job?.abort();
    this.server.stop();
  }
}
