import { execFile, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, renameSync, rmSync } from 'node:fs';
import { statfs } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';
import type { ClaudeState } from '../../shared/state.ts';
import type { ToolCall, Turn } from '../agent/conversation.ts';
import { download, DownloadError, present } from '../local/download.ts';
import { ModelError } from '../local/errors.ts';
import { systemTar } from '../local/model.ts';
import type { RemoteFile } from '../local/spec.ts';
import { listModels } from './models.ts';
import { Session, type Limits } from './session.ts';
import { EFFORTS, familyOf, included, KNOWN, ONLY_WORDS, packageFor, SILENCE_MS, VERSION, type Choice, type Model } from './spec.ts';
import { announcedBy, instructions, Moves, readClaude, tell, type Reply } from './talk.ts';

const run = promisify(execFile);
const IDLE_MS = 10 * 60_000;
/** One that has waited for so long is replaced by a fresh one. */
const STALE_MS = 3 * 3600_000;
/** Every picture stays in the conversation. Beyond this many it starts anew, with the story so far in words. */
const PICTURES = 40;
/** Glyphs never runs into use that costs extra, so it stops a hair before the end. */
const FULL = 0.99;
/** New models turn up while Glyphs runs for weeks. */
const DAY_MS = 24 * 3600_000;
/** What feels slow for the first move of an answer, and of how many answers that is judged. */
const SLOW_MS = 2500, ENOUGH = 4;

export interface ClaudeOptions {
  dir: string;
  fetch: typeof fetch;
  onState: (s: ClaudeState) => void;
  /** Which Claude, and how hard it thinks. */
  choice?: () => Choice;
  /** Whether one is kept ready even while nobody asks for anything. Otherwise it is closed after a while. */
  stay?: () => boolean;
  online?: () => boolean;
  platform?: NodeJS.Platform;
  arch?: string;
  /** Only tests are in such a hurry, and replace the package and the program. */
  idleMs?: number;
  file?: RemoteFile;
  unpack?: (archive: string, into: string) => Promise<unknown>;
  program?: { exe: string; args: string[] };
}

/** Settings and keys for Claude that happen to be set on this computer are not meant for us. A key would even cost money. */
const environment = (account: string): NodeJS.ProcessEnv => ({
  ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(ANTHROPIC|CLAUDE|MAX_THINKING)/i.test(k))),
  CLAUDE_CONFIG_DIR: account, DISABLE_AUTOUPDATER: '1', CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
});

/**
 * Claude as the brain behind Glyphs, through the user's own Claude plan. The
 * unchanged Claude Code from Anthropic does the talking, in the background, and
 * the user signs in on Anthropic's own page. Glyphs never sees a password or key.
 */
export class Claude {
  private readonly o: Required<Omit<ClaudeOptions, 'file' | 'program'>> & Pick<ClaudeOptions, 'program'>;
  private readonly file: RemoteFile | undefined;
  private job: AbortController | null = null;
  private signingIn = false;
  private plan = '';
  private signedIn = false;
  /** Being found out. */
  private asking: Promise<void> | null = null;
  private error = '';
  private until = 0;
  /** Set when only this model is at its limit, not the whole plan. */
  private heldFor: string | null = null;
  /** Every model Claude Code knows of, once it has said so. */
  private found: Model[] = [];
  private foundAt = 0;
  private shownAt = 0;
  /** The conversation of the running task, and one that is ready for the next. */
  private session: Session | null = null;
  private spare: Session | null = null;
  private spareSince = 0;
  private idle: NodeJS.Timeout | undefined;
  /** How long the first move of each of the last answers took, with the model and effort in use. */
  private pace: { as: string; ms: number[] } = { as: '', ms: [] };
  /** Tells the interface when the limit is over. */
  private again: NodeJS.Timeout | undefined;

  constructor(o: ClaudeOptions) {
    this.o = { choice: () => ({ model: 'sonnet', effort: 'low' }), stay: () => false, idleMs: IDLE_MS, online: () => true, platform: process.platform, arch: process.arch, unpack: systemTar, ...o };
    this.file = o.file ?? packageFor(this.o.platform, this.o.arch);
  }

  // ---- What is here ------------------------------------------------------------------

  private get folder(): string { return join(this.o.dir, `claude-${VERSION}`); }
  private get archive(): string { return join(this.o.dir, this.file?.name ?? 'none'); }
  private get account(): string { return join(this.o.dir, 'account'); }

  private program(): { exe: string; args: string[] } | null {
    if (this.o.program) return this.o.program;
    if (!existsSync(this.folder)) return null;
    const name = this.o.platform === 'win32' ? 'claude.exe' : 'claude';
    const found = readdirSync(this.folder, { recursive: true, encoding: 'utf8' }).find((f) => f.split(/[\\/]/).at(-1) === name);
    return found ? { exe: join(this.folder, found), args: [] } : null;
  }

  get state(): ClaudeState {
    const total = this.file?.size ?? 0;
    const status: ClaudeState['status'] = !this.file ? 'unsupported'
      : this.signingIn ? 'signing-in'
      : this.job ? 'installing'
      : !this.program() ? 'absent'
      : this.signedIn ? 'ready' : this.asking ? 'checking' : 'signed-out';
    return { status, plan: this.plan, done: this.file ? present(this.file, this.archive) : 0, total, error: this.error, until: this.until,
      models: this.models.map(({ id, name, older, efforts }) => ({ id, name, older, efforts })), model: this.model.id };
  }

  /** What the plan includes, and nothing that would cost extra. */
  private get models(): Model[] {
    return (this.found.length ? this.found : KNOWN).filter((m) => included(m.id, this.plan));
  }

  /** The chosen one. If it is not there (anymore), the newest of its kind, or else Opus. */
  private get model(): Model {
    const { models } = this, { model } = this.o.choice();
    const one = (id: string): Model | undefined => models.find((m) => m.id === id);
    return one(model) ?? one(familyOf(model)) ?? one('opus') ?? models[0] ?? KNOWN[0]!;
  }

  /** What to choose instead when the chosen one keeps the user waiting. Null while it is quick, and when there is nothing quicker. */
  get quicker(): { as: string; now: string; seconds: number; name: string } | null {
    const { ms, as } = this.pace, best = this.quickest;
    if (as !== this.as || ms.length < ENOUGH || !best || as === `${best.is}/low`) return null;
    const usual = ms.toSorted((a, b) => a - b)[ms.length >> 1]!;
    return usual < SLOW_MS ? null : { as, now: this.model.name, seconds: Math.round(usual / 1000), name: best.name };
  }

  /** The one that makes its first move soonest, with low effort. Measured, and not the smallest: that one thinks for longer first. */
  get quickest(): Model | undefined {
    return ['opus', 'sonnet'].map((id) => this.models.find((m) => m.id === id)).find((m) => m?.efforts.includes('low'));
  }

  /** The chosen effort, or the next lower one this model has. */
  private get effort(): Choice['effort'] | undefined {
    const { effort } = this.o.choice(), { efforts } = this.model;
    return efforts.findLast((e) => EFFORTS.indexOf(e) <= EFFORTS.indexOf(effort)) ?? efforts[0];
  }

  /** Tells the interface. */
  private show(done?: number): void {
    this.shownAt = Date.now();
    const { state } = this;
    this.o.onState(done === undefined ? state : { ...state, done });
  }

  /** The user chose another model or effort. A running task goes on with it from its next step. */
  changed(): void {
    if (this.heldFor && this.heldFor !== familyOf(this.model.id)) {
      this.until = 0;
      this.heldFor = null;
    }
    if (this.spare && this.spare.as !== this.as) {
      this.spare.stop();
      this.spare = null;
      this.wake();
    }
    this.show();
  }

  // ---- Connecting ------------------------------------------------------------------------

  /** Finds out whether somebody is signed in. */
  refresh(): Promise<void> {
    this.signedIn = false;
    this.asking ??= this.ask().finally(() => {
      this.asking = null;
      this.show();
    });
    this.show();
    return this.asking;
  }

  /** Once it is known whether somebody is signed in. */
  async settled(): Promise<void> {
    await this.asking;
  }

  private async ask(): Promise<void> {
    const p = this.program();
    if (p) {
      try {
        const { stdout } = await run(p.exe, [...p.args, 'auth', 'status'], { env: environment(this.account), windowsHide: true, timeout: 20_000 })
          // Signed out is reported as a failure, with the same answer.
          .catch((err: { stdout?: string }) => ({ stdout: err.stdout ?? '' }));
        const s = JSON.parse(stdout) as { loggedIn?: boolean; authMethod?: string; subscriptionType?: string };
        this.signedIn = s.loggedIn === true && s.authMethod === 'claude.ai';
        this.plan = this.signedIn ? s.subscriptionType ?? '' : '';
        if (this.signedIn) void this.find();
      } catch { /* no answer: nobody is signed in */ }
    }
  }

  /** Looks which models there are. Until that is known, and when it fails, the usual ones are offered. */
  private async find(): Promise<void> {
    const p = this.program();
    if (!p || Date.now() - this.foundAt < DAY_MS) return;
    this.foundAt = Date.now();
    try {
      // Only then does it fetch the list from Anthropic. Otherwise it knows no more than when it was made.
      const { CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: _, ...env } = environment(this.account);
      const found = await listModels(p, this.nowhere(), { ...env, DISABLE_ERROR_REPORTING: '1' });
      if (!found.length || !this.signedIn) return;
      this.found = found;
      this.changed();
    } catch {
      this.foundAt = Date.now() - DAY_MS + IDLE_MS; // soon again
    }
  }

  /** An empty folder to work in: there is nothing it could pick up. */
  private nowhere(): string {
    const cwd = join(this.o.dir, 'empty');
    mkdirSync(cwd, { recursive: true });
    return cwd;
  }

  /** Fetches Claude Code if it is not here, then opens Anthropic's page to sign in. */
  async connect(): Promise<void> {
    if (this.job || !this.file || this.signedIn) return this.show();
    const job = (this.job = new AbortController());
    this.error = '';
    this.show();
    try {
      mkdirSync(this.account, { recursive: true });
      if (!this.program()) await this.install(this.file, job.signal);
      this.signingIn = true;
      this.show();
      await this.login(job.signal);
      await this.refresh();
      if (!this.signedIn) this.error = 'The sign-in was not finished. Try again.';
    } catch (err) {
      if (!job.signal.aborted) this.error = err instanceof DownloadError ? err.message : `Connecting did not work. ${(err as Error).message}`;
    } finally {
      this.signingIn = false;
      this.job = null;
      this.show();
    }
  }

  cancel(): void {
    this.job?.abort();
  }

  /** Signs out and removes everything this class put there. */
  async disconnect(): Promise<void> {
    this.cancel();
    this.stop();
    const p = this.program();
    if (p) await run(p.exe, [...p.args, 'auth', 'logout'], { env: environment(this.account), windowsHide: true, timeout: 20_000 }).catch(() => {});
    for (const path of [this.folder, `${this.folder}.part`, this.account, this.archive, `${this.archive}.part`]) rmSync(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    // Nothing is ever in this one. A program that is just closing can hold it a little longer, and then it may stay.
    try { rmSync(join(this.o.dir, 'empty'), { recursive: true, force: true }); } catch { /* it is empty */ }
    Object.assign(this, { signedIn: false, plan: '', error: '', until: 0, heldFor: null, found: [], foundAt: 0 });
    this.show();
  }

  private async install(file: RemoteFile, signal: AbortSignal): Promise<void> {
    const { bavail, bsize } = await statfs(this.o.dir);
    if (bavail * bsize < 1.5e9) throw new DownloadError('This needs 1.5 GB of free disk space.');
    await download(file, this.archive, { fetch: this.o.fetch, signal, onBytes: (have) => { if (Date.now() - this.shownAt > 250) this.show(have); } });
    const into = `${this.folder}.part`;
    rmSync(into, { recursive: true, force: true });
    mkdirSync(into, { recursive: true });
    await this.o.unpack(this.archive, into);
    rmSync(this.folder, { recursive: true, force: true });
    renameSync(into, this.folder);
    if (!this.program()) throw new DownloadError('Claude Code could not be unpacked.');
    rmSync(this.archive, { force: true });
  }

  /** The program opens the browser itself and ends when the user is done there. */
  private login(signal: AbortSignal): Promise<void> {
    const p = this.program()!;
    return new Promise((resolve, reject) => {
      const child = spawn(p.exe, [...p.args, 'auth', 'login', '--claudeai'], { env: environment(this.account), windowsHide: true, stdio: ['pipe', 'ignore', 'ignore'], signal, timeout: 5 * 60_000 });
      child.once('error', reject);
      child.once('exit', () => resolve());
    });
  }

  // ---- Asking ----------------------------------------------------------------------------------

  private get as(): string {
    return `${this.model.is}/${this.effort ?? ''}`;
  }

  private open(): Session {
    const p = this.program();
    if (!p) throw new ModelError('signed-out');
    const { model, effort } = this;
    return new Session({
      as: this.as, silenceMs: SILENCE_MS[effort ?? 'high'], exe: p.exe, cwd: this.nowhere(), env: environment(this.account), onLimits: (l) => this.limits(l),
      args: [...p.args, '-p', ...ONLY_WORDS, '--include-partial-messages', '--model', model.is, ...(effort ? ['--effort', effort] : []), '--system-prompt', instructions(this.o.platform)],
    });
  }

  private limits(l: Limits): void {
    // The plan has limits for other models too. Those say nothing about this one.
    const family = familyOf(this.model.id);
    const own = [`five_hour_${family}`, `seven_day_${family}`, ...(family === 'fable' ? ['seven_day_overage_included'] : [])];
    const [name = l.rateLimitType ?? '', full] = Object.entries(l.unifiedWindows ?? {}).find(([n, w]) => ['five_hour', 'seven_day', ...own].includes(n) && (w.utilization ?? 0) >= FULL) ?? [];
    if (l.status !== 'rejected' && !l.isUsingOverage && !full) return;
    const resets = (full?.resetsAt ?? l.resetsAt ?? 0) * 1000;
    this.until = resets > Date.now() ? resets : Date.now() + 15 * 60_000;
    this.heldFor = own.includes(name) ? family : null;
    clearTimeout(this.again);
    this.again = setTimeout(() => this.show(), this.until - Date.now() + 500);
    this.again.unref();
    this.show();
  }

  /** What to do next. `turns` is the whole conversation; Claude is told only what is new to it. `onMove` gets each move while the answer is still being written. */
  async next(o: { turns: Turn[]; taught?: string[] }, onNext: (what: string) => void, signal: AbortSignal, onMove: (move: ToolCall) => void = () => {}): Promise<Reply> {
    if (this.until > Date.now()) throw new ModelError('limit');
    if (!this.o.online()) throw new ModelError('offline');
    clearTimeout(this.idle);
    if (!this.session || this.session.ended || this.session.as !== this.as || this.session.pictures >= PICTURES) {
      this.session?.stop();
      this.session = this.ready ?? this.open();
      this.spare = null;
    }
    const { session } = this, fresh = !session.told.size;
    const content = tell(o.turns.filter((t) => !session.told.has(t)), { fresh, taught: fresh ? o.taught : [] });
    for (const t of o.turns) session.told.add(t);
    session.pictures += content.filter((c) => c.type !== 'text').length;
    let heard = '', shown = false, first = 0;
    const moves = new Moves(), asked = Date.now(), { as } = session;
    try {
      const reply = readClaude(await session.ask(content, (delta) => {
        heard += delta;
        const what = shown ? '' : announcedBy(heard);
        if (what) {
          shown = true;
          onNext(what);
        }
        const fresh = moves.hear(delta);
        if (fresh.length) first ||= Date.now() - asked;
        fresh.forEach(onMove);
      }, signal));
      this.pace = { as, ms: [...(this.pace.as === as ? this.pace.ms : []), first || Date.now() - asked].slice(-8) };
      // The ones that were handed over already keep their names.
      return { ...reply, calls: [...moves.calls, ...reply.calls.slice(moves.calls.length)] };
    } catch (err) {
      if (err instanceof ModelError && err.kind === 'limit' && this.until <= Date.now()) this.limits({ status: 'rejected' });
      if (err instanceof ModelError && err.kind === 'signed-out') {
        this.signedIn = false;
        this.show();
      }
      throw err;
    }
  }

  /** The one that was started ahead, if it is still what the user wants. */
  private get ready(): Session | null {
    if (this.spare && !this.spare.ended && this.spare.as === this.as) return this.spare;
    this.spare?.stop();
    return null;
  }

  /** Starts it while the user is still typing or taking a breath. */
  wake(): void {
    if (this.state.status !== 'ready' || this.session) return;
    void this.find();
    if (!this.ready) {
      this.spare = this.open();
      this.spareSince = Date.now();
    }
    this.rested();
  }

  /** Closes the one that is ready when nobody has needed it for long, or keeps it fresh. */
  private rested(): void {
    clearTimeout(this.idle);
    this.idle = setTimeout(() => {
      if (!this.o.stay()) return this.stop();
      if (Date.now() - this.spareSince > STALE_MS) this.renew();
      else this.wake();
    }, this.o.idleMs);
    this.idle.unref();
  }

  /** The one that is ready may have lost its connection, for example because the computer has slept. */
  renew(): void {
    if (!this.spare) return;
    this.spare.stop();
    this.spare = null;
    this.wake();
  }

  /** The task is over. The next one gets a conversation of its own, which keeps the use of the plan low. */
  rest(): void {
    if (!this.session) return;
    this.session.stop();
    this.session = null;
    this.wake();
  }

  stop(): void {
    clearTimeout(this.idle);
    this.session?.stop();
    this.spare?.stop();
    this.session = this.spare = null;
  }
}
