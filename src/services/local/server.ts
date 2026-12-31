import { spawn, type ChildProcess } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { dirname, join } from 'node:path';
import { ModelClient } from './client.ts';
import { ModelError } from './errors.ts';

export interface ServerOptions {
  /** The program and what it is started with. Throws when it is not here yet. */
  command: () => { exe: string; args: string[] };
  /** How long the model stays in memory after the last answer. It takes more than all the rest of Glyphs, and is ready again while somebody is still speaking. */
  idleMs?: number;
  startMs?: number;
}

const freePort = (): Promise<number> => new Promise((resolve, reject) => {
  const s = createServer();
  s.once('error', reject);
  s.listen(0, '127.0.0.1', () => {
    const { port } = s.address() as { port: number };
    s.close(() => resolve(port));
  });
});

/** Settings for llama.cpp that happen to be set on this computer are not meant for us. */
const environment = (key: string): NodeJS.ProcessEnv => ({
  ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(LLAMA|GGML|MTMD)_/i.test(k))),
  LLAMA_API_KEY: key,
});

/**
 * Runs a model as a program of its own and talks to it over this computer's
 * internal address. A random key, new for every start, keeps other programs out.
 * It starts when it is needed and leaves the memory some time after the last answer.
 */
export class LocalServer {
  private readonly o: Required<ServerOptions>;
  private child: ChildProcess | null = null;
  private client: Promise<ModelClient> | null = null;
  private lines: string[] = [];
  private busy = 0;
  private idle: NodeJS.Timeout | undefined;

  constructor(o: ServerOptions) {
    this.o = { idleMs: 2 * 60_000, startMs: 180_000, ...o };
  }

  get running(): boolean {
    return this.child !== null;
  }

  /** Lends the model to one job, and starts it for that if need be. */
  async use<T>(job: (client: ModelClient) => Promise<T>, signal?: AbortSignal): Promise<T> {
    clearTimeout(this.idle);
    this.busy++;
    try {
      return await job(await this.ready(signal));
    } catch (err) {
      throw this.explain(err);
    } finally {
      if (!--this.busy && this.child) {
        this.idle = setTimeout(() => this.stop(), this.o.idleMs);
        this.idle.unref();
      }
    }
  }

  stop(): void {
    clearTimeout(this.idle);
    const { child } = this;
    this.child = null;
    this.client = null;
    child?.kill();
  }

  private async ready(signal?: AbortSignal): Promise<ModelClient> {
    const start = (this.client ??= this.start());
    start.catch(() => { if (this.client === start) this.client = null; });
    if (!signal) return start;
    // Someone who stops waiting does not stop the start: the next question will want it.
    let cancel!: () => void;
    const cut = new Promise<never>((_, reject) => {
      cancel = () => reject(new ModelError('aborted'));
      if (signal.aborted) cancel();
      signal.addEventListener('abort', cancel, { once: true });
    });
    return Promise.race([start, cut]).finally(() => signal.removeEventListener('abort', cancel));
  }

  private async start(): Promise<ModelClient> {
    const { exe, args } = this.o.command();
    // It would load this and the driver of the graphics card, although all of it runs on the processor.
    if (process.platform === 'win32') try { rmSync(join(dirname(exe), 'ggml-vulkan.dll'), { force: true }); } catch { /* Another one is using it. */ }
    const port = await freePort();
    const key = randomBytes(24).toString('hex');
    const child = spawn(exe, [...args, '--host', '127.0.0.1', '--port', String(port)], {
      cwd: dirname(exe), windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'], env: environment(key),
    });
    this.child = child;
    this.lines = [];
    const keep = (d: Buffer): void => { this.lines = [...this.lines, ...d.toString().split(/\r?\n/).filter(Boolean)].slice(-60); };
    child.stdout.on('data', keep);
    child.stderr.on('data', keep);
    let gone = '';
    const leave = (why: string): void => {
      gone ||= why;
      if (this.child !== child) return;
      this.child = null;
      this.client = null;
    };
    child.once('error', (err) => leave(err.message));
    child.once('exit', (code) => leave(`It ended with code ${code}.`));

    const base = `http://127.0.0.1:${port}`;
    const end = Date.now() + this.o.startMs;
    for (;;) {
      if (gone) throw new Error(gone);
      const ok = await fetch(`${base}/health`, { signal: AbortSignal.timeout(2000) }).then((r) => r.ok, () => false);
      if (ok && !gone) break;
      if (Date.now() > end) {
        child.kill();
        throw new ModelError('timeout');
      }
      await new Promise((r) => setTimeout(r, 30));
    }
    return new ModelClient({ key, baseUrl: `${base}/v1` });
  }

  /** What went wrong often stands in the program's own output. */
  private explain(err: unknown): unknown {
    if (err instanceof ModelError && err.kind !== 'stopped' && err.kind !== 'rejected') return err;
    const detail = err instanceof ModelError ? err.detail : (err as Error).message;
    if (/out of (device )?memory|OutOfDeviceMemory|failed to allocate|unable to allocate/i.test(`${detail}\n${this.lines.join('\n')}`)) return new ModelError('memory', detail);
    if (err instanceof ModelError && err.kind === 'rejected') return err;
    const last = this.lines.findLast((l) => /error|failed|fatal/i.test(l)) ?? '';
    return new ModelError('stopped', [detail, last].filter(Boolean).join(' '));
  }
}
