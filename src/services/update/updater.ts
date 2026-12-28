import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { z } from 'zod';
import type { UpdateState } from '../../shared/state.ts';
import { download, DownloadError } from '../local/download.ts';

/** What scripts/release.mjs writes beside the installer. */
const print = { size: z.number().int().min(1).max(2e9), sha256: z.string().regex(/^[0-9a-f]{64}$/) };
const latest = z.object({
  version: z.string().regex(/^\d{1,5}\.\d{1,5}\.\d{1,5}$/),
  /** The installer for Windows. */
  ...print,
  /** The ones for macOS and Linux, by what they are for. */
  files: z.record(z.string(), z.object({ name: z.string().regex(/^Glyphs[\w.-]{0,80}$/), ...print })).optional(),
});
type Latest = z.infer<typeof latest> & { name: string };

export interface UpdaterOptions {
  /** "owner/repository" on GitHub. Empty: this copy does not update itself. */
  repo: string;
  /** The version that is running. */
  version: string;
  /** Which of the files is for this computer. Without it, the installer for Windows. */
  file?: string;
  /** The system asks for a password, so it only happens when the user presses the button. */
  byHand?: boolean;
  dir: string;
  fetch: typeof fetch;
  onState: (s: UpdateState) => void;
  /** The user wants it to happen by itself. */
  auto: () => boolean;
  /** Nothing would be interrupted. */
  free: () => boolean;
  /** Nobody would even notice. */
  calm: () => boolean;
  /** The panel is on the screen, so it has to be there again afterwards. */
  visible?: () => boolean;
  /** Runs the installer, which closes this app. Only when that fails, it comes back, with what went wrong. */
  run: (installer: string, o: { shown: boolean; log: string }) => Promise<void>;
  /** How often it looks for a new version, and whether it is a good moment. */
  every?: number;
  watch?: number;
  first?: number;
}

const MINUTE = 60_000;
/** It asks for a file of 127 bytes, so it may ask often. */
const EVERY = 10 * MINUTE;
/** When the user comes back to Glyphs it looks again, but not each time. */
const LATELY = MINUTE;
/** After a download that failed. The next one could be another hundred megabytes for nothing. */
const REST = 30 * MINUTE;
const FAILED = 'The update did not work. Press Update now to try again.';

export function newer(a: string, b: string): boolean {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number)) as [number[], number[]];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

/**
 * Keeps Glyphs up to date. It looks for a new version on GitHub, fetches the
 * installer, checks its fingerprint, and runs it without a window while Glyphs is
 * not in use. When that fails once, it leaves that version to the user, who has a
 * button for it in Settings.
 */
export class Updater {
  private readonly o: UpdaterOptions;
  private state_: UpdateState;
  private next: Latest | null = null;
  /** Did not work by itself. It is not tried again unless the user asks. */
  private failed = '';
  /** The user pressed the button. */
  private asked = false;
  private busy = false;
  private looked = 0;
  private restUntil = 0;
  private stopped = new AbortController();
  private timers: NodeJS.Timeout[] = [];

  constructor(options: UpdaterOptions) {
    this.o = options;
    const on = /^[\w.-]+\/[\w.-]+$/.test(options.repo);
    this.state_ = { status: on ? 'idle' : 'off', version: options.version, next: '', done: 0, total: 0, error: '', checked: 0, byHand: options.byHand === true };
    if (on) this.lookBack();
  }

  get state(): UpdateState { return this.state_; }

  start(): void {
    if (this.state_.status === 'off') return;
    const { first = 15_000, every = EVERY, watch = 10_000 } = this.o;
    this.timers = [setTimeout(() => void this.check(), first), setInterval(() => void this.check(), every), setInterval(() => void this.settle(), watch)];
    for (const t of this.timers) t.unref();
  }

  /** The user is there, or the computer is awake again: has anything come out meanwhile? */
  look(): void {
    if (this.timers.length && Date.now() - this.looked > LATELY) void this.check();
  }

  stop(): void {
    for (const t of this.timers) clearTimeout(t);
    this.stopped.abort();
  }

  /** `asked` when the user pressed the button. Otherwise it says nothing when it cannot look. */
  async check(asked = false): Promise<void> {
    if (this.busy || this.state_.status === 'off') return;
    this.busy = true;
    this.looked = Date.now();
    const before = this.state_;
    if (asked) this.show({ status: 'checking', error: '' });
    try {
      const found = await this.ask();
      // The button was pressed meanwhile, and the installer is at work.
      if ((this.state_.status as UpdateState['status']) === 'installing') return;
      if (!newer(found.version, this.o.version)) {
        this.next = null;
        this.tidy();
        this.show({ status: 'idle', next: '', error: '', checked: Date.now() });
      } else if (before.status === 'ready' && before.next === found.version) this.show({ ...before, checked: Date.now() });
      else {
        this.next = found;
        const rests = Date.now() < this.restUntil && !this.asked;
        this.show({ status: 'found', next: found.version, done: 0, total: found.size, error: this.failed === found.version ? before.error || FAILED : rests ? before.error : '', checked: Date.now() });
        if ((this.asked || this.willful()) && !rests) await this.get();
      }
    } catch (err) {
      if (!this.stopped.signal.aborted && this.state_.status !== 'installing') this.show({ ...before, error: asked ? (err instanceof DownloadError ? err.message : 'GitHub cannot be reached. Check your connection.') : before.error });
    } finally {
      this.busy = false;
    }
  }

  /** The user's button: fetches it if need be, and installs it as soon as no task is running. */
  async install(): Promise<void> {
    if (!this.next || this.state_.status === 'installing') return;
    this.asked = true;
    this.show({ error: '' });
    if (!this.busy && this.state_.status === 'found') {
      this.busy = true;
      try { await this.get(); } finally { this.busy = false; }
    }
    await this.settle();
  }

  /** The switch in Settings was used. */
  async changed(): Promise<void> {
    if (this.busy || this.state_.status !== 'found' || !this.willful()) return;
    this.busy = true;
    try { await this.get(); } finally { this.busy = false; }
  }

  private willful(): boolean { return this.asked || (!this.o.byHand && this.o.auto() && this.failed !== this.next?.version); }
  private file(v: string): string { return join(this.o.dir, this.o.file ? `Glyphs-${v}.${this.o.file.split('-').at(-1)}` : `Glyphs-Setup-${v}.exe`); }
  private get note(): string { return join(this.o.dir, 'pending.json'); }
  private get log(): string { return join(this.o.dir, 'error.txt'); }

  private async ask(): Promise<Latest> {
    const res = await this.o.fetch(`${this.base}/latest.json`, { cache: 'no-store', signal: AbortSignal.any([this.stopped.signal, AbortSignal.timeout(20_000)]) });
    if (res.status === 404) throw new DownloadError('No version has been published yet.');
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const read = latest.safeParse(await res.json().catch(() => null));
    if (!read.success) throw new DownloadError('What was published there is not a version of Glyphs.');
    if (!this.o.file) return { ...read.data, name: 'Glyphs.exe' };
    const mine = read.data.files?.[this.o.file];
    // A version that came out for other systems only is none for this one.
    return mine ? { ...read.data, ...mine } : { ...read.data, name: '', version: this.o.version };
  }
  private get base(): string { return `https://github.com/${this.o.repo}/releases/latest/download`; }

  private async get(): Promise<void> {
    const { version, name, size, sha256 } = this.next!;
    const to = this.file(version);
    let shown = 0;
    this.show({ status: 'loading', done: 0, total: size, error: '' });
    try {
      mkdirSync(this.o.dir, { recursive: true });
      this.tidy(to);
      await download({ name: 'The update', url: `${this.base}/${name}`, size, sha256 }, to, {
        fetch: this.o.fetch, signal: this.stopped.signal,
        onBytes: (done) => { if (Date.now() - shown > 250) { shown = Date.now(); this.show({ done }); } },
      });
      this.show({ status: 'ready', done: size });
    } catch (err) {
      this.asked = false;
      this.restUntil = Date.now() + REST;
      if (!this.stopped.signal.aborted) this.show({ status: 'found', error: err instanceof DownloadError ? err.message : 'The update could not be downloaded.' });
    }
  }

  /** Installs what is ready, if this is a good moment. */
  private async settle(): Promise<void> {
    const { status, next } = this.state_;
    if (status !== 'ready' || !(this.asked ? this.o.free() : this.willful() && this.o.calm())) return;
    const shown = this.asked || Boolean(this.o.visible?.());
    this.show({ status: 'installing', error: '' });
    let problem = FAILED;
    try {
      rmSync(this.log, { force: true });
      // Read at the next start, to know whether it worked.
      writeFileSync(this.note, JSON.stringify({ version: next }));
      await this.o.run(this.file(next), { shown, log: this.log });
    } catch { /* said below */ }
    if (this.stopped.signal.aborted) return;
    // Still here, so it did not work.
    problem = this.reason() || problem;
    this.asked = false;
    this.failed = next;
    this.show({ status: 'ready', error: problem });
  }

  private reason(): string {
    try { return readFileSync(this.log, 'utf8').split(/\r?\n/)[0]!.replace(/^\uFEFF/, '').slice(0, 300); } catch { return ''; }
  }

  /** What became of the last update. */
  private lookBack(): void {
    let version = '';
    try { version = latest.shape.version.parse(JSON.parse(readFileSync(this.note, 'utf8')).version); } catch { return; }
    if (newer(version, this.o.version)) {
      this.failed = version;
      this.state_ = { ...this.state_, error: this.reason() || FAILED };
    } else this.tidy();
  }

  /** Installers that are done with. */
  private tidy(except = ''): void {
    if (!existsSync(this.o.dir)) return;
    for (const f of readdirSync(this.o.dir)) {
      const path = join(this.o.dir, f);
      if (/^(Glyphs-Setup-[\d.]+\.exe(\.part)?|Glyphs-[\d.]+\.(arm64|x64|appimage|deb)(\.part)?|pending\.json|error\.txt)$/.test(f) && !(except && path.startsWith(except))) try { rmSync(path); } catch { /* next time */ }
    }
  }

  private show(change: Partial<UpdateState>): void {
    this.state_ = { ...this.state_, ...change };
    this.o.onState(this.state_);
  }
}
