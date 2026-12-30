import { execFile } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, renameSync, rmSync } from 'node:fs';
import { statfs } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';
import type { LocalState } from '../../shared/state.ts';
import { download, DownloadError, present } from './download.ts';
import { ModelError } from './errors.ts';
import { LocalServer } from './server.ts';
import { isQuiet, split } from './sound.ts';
import { filesFor, HEARING_ARGS, type ModelFiles, type RemoteFile } from './spec.ts';

const run = promisify(execFile);
const SPARE_BYTES = 1e9;

export interface LocalModelOptions {
  dir: string;
  fetch: typeof fetch;
  onState: (s: LocalState) => void;
  platform?: string;
  arch?: string;
  /** Only tests change what is fetched and how it is unpacked. */
  files?: ModelFiles;
  unpack?: (archive: string, into: string) => Promise<unknown>;
}

/** Every system brings a `tar`. The ones of Windows and macOS open .zip as well as .tar.gz. By its full path, so that no other program of that name is started. */
export const systemTar = (archive: string, into: string): Promise<unknown> =>
  run(process.platform === 'win32' ? join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'tar.exe') : '/usr/bin/tar', ['-xf', archive, '-C', into], { windowsHide: true });

/** What writes down speech on this computer: getting it, removing it and asking it. */
export class LocalModel {
  private readonly o: Required<Omit<LocalModelOptions, 'files'>>;
  private readonly f: ModelFiles;
  private readonly hearing: LocalServer;
  private job: AbortController | null = null;
  private error = '';
  private shownAt = 0;

  constructor(o: LocalModelOptions) {
    this.o = { platform: process.platform, arch: process.arch, unpack: systemTar, ...o };
    this.f = o.files ?? filesFor(this.o.platform, this.o.arch);
    this.hearing = new LocalServer({
      command: () => {
        const exe = this.program(), pair = this.pair;
        if (!exe || !pair) throw new ModelError('missing');
        return { exe, args: ['--model', this.path(pair.speech), '--mmproj', this.path(pair.ears), ...HEARING_ARGS] };
      },
    });
  }

  // ---- What is here ------------------------------------------------------------------

  private path = (f: RemoteFile): string => join(this.o.dir, f.name);

  /** The small one comes first: it shows soonest whether downloads work here at all. */
  private get files(): RemoteFile[] {
    const { runner, ears, speech } = this.f;
    return [...(runner ? [runner] : []), ears, speech];
  }

  private has = ({ speech, ears }: { speech: RemoteFile; ears: RemoteFile }): boolean => existsSync(this.path(speech)) && existsSync(this.path(ears));

  /** The two halves of the model that can be used now. */
  private get pair(): { speech: RemoteFile; ears: RemoteFile } | null {
    return this.has(this.f) ? this.f : this.f.before && this.has(this.f.before) ? this.f.before : null;
  }

  private get unpacked(): string {
    return join(this.o.dir, (this.f.runner?.name ?? 'runner').replace(/\.(zip|tar\.gz)$/, ''));
  }

  /** The program that runs models. Archives differ in whether everything sits in a folder of its own. */
  program(): string | null {
    if (!existsSync(this.unpacked)) return null;
    const name = this.o.platform === 'win32' ? 'llama-server.exe' : 'llama-server';
    const found = readdirSync(this.unpacked, { recursive: true, encoding: 'utf8' }).find((f) => f.split(/[\\/]/).at(-1) === name);
    return found ? join(this.unpacked, found) : null;
  }

  get state(): LocalState {
    const total = this.files.reduce((n, f) => n + f.size, 0);
    if (!this.f.runner) return { status: 'unsupported', hears: false, done: 0, total, error: '' };
    const runs = this.program() !== null;
    if (runs && this.pair) return { status: 'ready', hears: true, done: total, total, error: '' };
    const done = this.files.reduce((n, f) => n + (f === this.f.runner && runs ? f.size : present(f, this.path(f))), 0);
    return { status: this.job ? 'downloading' : 'absent', hears: false, done, total, error: this.error };
  }

  private show(done?: number): void {
    this.shownAt = Date.now();
    this.o.onState(done === undefined ? this.state : { ...this.state, done });
  }

  // ---- Getting and removing it --------------------------------------------------------

  async install(): Promise<void> {
    const { runner } = this.f;
    if (this.job || !runner || this.state.status === 'ready') return this.show();
    const job = (this.job = new AbortController());
    this.error = '';
    try {
      mkdirSync(this.o.dir, { recursive: true });
      this.show();
      const { bavail, bsize } = await statfs(this.o.dir);
      const { done, total } = this.state;
      if (bavail * bsize < total - done + SPARE_BYTES) throw new DownloadError(`This needs ${((total - done + SPARE_BYTES) / 1e9).toFixed(1)} GB of free disk space.`);
      await this.fetchRunner(runner, job.signal);
      for (const f of this.files) {
        if (f === runner) continue;
        await this.fetch(f, job.signal);
        this.show();
      }
    } catch (err) {
      if (!job.signal.aborted) this.error = err instanceof DownloadError ? err.message : `The download did not work. ${(err as Error).message}`;
    } finally {
      this.job = null;
      this.show();
    }
  }

  /**
   * After an update of Glyphs that brought another model: gets it quietly, while the one from before
   * goes on working, and clears that away the next time. If it does not work now, it does another time.
   */
  async renew(): Promise<void> {
    const { before, ears, speech } = this.f;
    if (!before || this.job || this.state.status !== 'ready') return;
    if (this.has(this.f)) {
      for (const f of [before.speech, before.ears]) rmSync(this.path(f), { force: true });
      return;
    }
    const job = (this.job = new AbortController());
    try {
      const { bavail, bsize } = await statfs(this.o.dir);
      if (bavail * bsize < ears.size + speech.size + SPARE_BYTES) return;
      for (const f of [ears, speech]) await download(f, this.path(f), { fetch: this.o.fetch, signal: job.signal, onBytes: () => {} });
    } catch { /* another time */ } finally {
      this.job = null;
    }
  }

  /** What has arrived so far stays, so that it can go on from there. */
  pause(): void {
    this.job?.abort();
  }

  remove(): void {
    this.stop();
    this.error = '';
    // Only what this class put there.
    const { before } = this.f;
    for (const f of [...this.files, ...(before ? [before.speech, before.ears] : [])]) for (const p of [this.path(f), `${this.path(f)}.part`]) rmSync(p, { force: true });
    for (const p of [this.unpacked, `${this.unpacked}.part`]) rmSync(p, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    this.show();
  }

  private async fetch(f: RemoteFile, signal: AbortSignal): Promise<void> {
    const others = this.state.done - present(f, this.path(f));
    await download(f, this.path(f), {
      fetch: this.o.fetch, signal,
      onBytes: (have) => { if (Date.now() - this.shownAt > 250) this.show(others + have); },
    });
  }

  private async fetchRunner(f: RemoteFile, signal: AbortSignal): Promise<void> {
    if (this.program()) return;
    await this.fetch(f, signal);
    const into = `${this.unpacked}.part`;
    rmSync(into, { recursive: true, force: true });
    mkdirSync(into, { recursive: true });
    await this.o.unpack(this.path(f), into);
    rmSync(this.unpacked, { recursive: true, force: true });
    renameSync(into, this.unpacked);
    if (!this.program()) throw new DownloadError('The program that runs the model could not be unpacked.');
    rmSync(this.path(f), { force: true });
  }

  // ---- Asking it --------------------------------------------------------------------------

  /** Writes down what is said in a recording. Nothing, if nothing is said. */
  async transcribe(wav: Uint8Array, language: string, signal?: AbortSignal): Promise<string> {
    if (isQuiet(wav)) return '';
    return this.hearing.use(async (c) => {
      const said: string[] = [];
      for (const part of split(wav)) said.push(await c.transcribe(part, language, signal));
      return said.filter(Boolean).join(' ');
    }, signal);
  }

  /** Loads it, while the user is still speaking. */
  wake(): void {
    if (this.state.hears) this.hearing.use(async () => {}).catch(() => {});
  }

  stop(): void {
    this.pause();
    this.hearing.stop();
  }
}
