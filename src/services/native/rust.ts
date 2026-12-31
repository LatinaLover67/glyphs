import { spawn, type ChildProcess } from 'node:child_process';

/** Scanners sometimes hold back a program they do not know. */
const START_MS = 8000;
/** Longer than this no answer takes. */
const PATIENCE_MS = 15_000;
/** One that ends this often within a minute is given up. */
const TOO_OFTEN = 3;

export interface RustPartOptions {
  /** What of it is to run, and with what. */
  args: string[];
  onEvent?: (event: { t: string }) => void;
  /** It ended without being asked to. */
  onGone: () => void;
}

/**
 * A part of Glyphs without a window, written in Rust (rust/panel): it is asked in lines of JSON
 * and answers in the same way. It runs from the first question until it is ended.
 */
export class RustPart {
  /** It does not work on this computer, so the hidden page has to do it. */
  broken = false;
  private child: ChildProcess | null = null;
  private ready: Promise<void> | null = null;
  private seq = 0;
  private readonly waiting = new Map<number, { done: (v: unknown) => void; failed: (e: Error) => void }>();
  private ended: number[] = [];
  private readonly path: string[];
  private readonly o: RustPartOptions;

  /** Only tests start another program with it. */
  constructor(path: string | string[], o: RustPartOptions) {
    this.path = [path].flat();
    this.o = o;
  }

  get runs(): boolean {
    return this.child !== null;
  }
  get pid(): number | undefined {
    return this.child?.pid;
  }

  open(): Promise<void> {
    return this.ready ??= new Promise((ok, no) => {
      let over = false, isReady = false, rest = '';
      let p: ChildProcess;
      try {
        p = this.child = spawn(this.path[0]!, [...this.path.slice(1), ...this.o.args], { stdio: ['pipe', 'pipe', 'inherit'] });
      } catch (err) {
        // A damaged file, or one that a scanner holds, is refused on the spot.
        no(err);
        setImmediate(() => {
          this.giveUp(err instanceof Error ? err.message : String(err));
          this.o.onGone();
        });
        return;
      }
      const end = (why: string): void => {
        if (over) return;
        over = true;
        clearTimeout(timer);
        // One that was ended on purpose has been let go of already.
        const mine = this.child === p;
        if (mine) this.child = this.ready = null;
        const err = new Error(`The part for this has stopped: ${why}`);
        no(err);
        if (!mine) return;
        this.fail(err);
        this.ended = [...this.ended.filter((t) => Date.now() - t < 60_000), Date.now()];
        if (!isReady || this.ended.length >= TOO_OFTEN) this.giveUp(why);
        this.o.onGone();
      };
      const timer = setTimeout(() => {
        end('it did not start in time');
        p.kill();
      }, START_MS);
      p.on('error', (err) => end(err.message));
      p.once('exit', (code) => end(`it ended (${code})`));
      // Its end is told above.
      p.stdin!.on('error', () => {});
      p.stdout!.setEncoding('utf8').on('data', (chunk: string) => {
        const lines = (rest + chunk).split('\n');
        rest = lines.pop()!;
        for (const l of lines) {
          if (over || this.child !== p) return;
          let m: { id?: number; t?: string; value?: unknown; error?: string };
          try { m = JSON.parse(l) as typeof m; } catch { continue; }
          if (m.id) {
            const w = this.waiting.get(m.id);
            this.waiting.delete(m.id);
            if (m.error === undefined) w?.done(m.value);
            else w?.failed(new Error(m.error));
          } else if (m.t === 'ready') {
            isReady = true;
            clearTimeout(timer);
            ok();
          } else this.o.onEvent?.(m as { t: string });
        }
      });
    });
  }

  private fail(err: Error): void {
    for (const w of this.waiting.values()) w.failed(err);
    this.waiting.clear();
  }

  giveUp(why: string): void {
    if (this.broken) return;
    this.broken = true;
    console.error(`${this.o.args[0]}: ${why}. The page takes over.`);
    this.end();
  }

  async ask<T>(t: string, o: object = {}): Promise<T> {
    await this.open();
    const p = this.child;
    if (!p?.stdin?.writable) throw new Error('The part for this has stopped.');
    const id = ++this.seq;
    return new Promise<T>((done, failed) => {
      // Whoever does not answer for so long never will.
      const timer = setTimeout(() => p.kill(), PATIENCE_MS);
      this.waiting.set(id, { done: (v) => { clearTimeout(timer); done(v as T); }, failed: (e) => { clearTimeout(timer); failed(e); } });
      p.stdin!.write(`${JSON.stringify({ ...o, id, t }, (_, v: unknown) => (typeof v === 'string' ? v.toWellFormed() : v))}\n`);
    });
  }

  /** The next question starts it anew. */
  end(): void {
    const p = this.child;
    this.child = this.ready = null;
    this.fail(new Error('It was closed.'));
    if (!p || p.exitCode !== null) return;
    // It ends by itself when nobody talks to it anymore.
    p.stdin?.end();
    setTimeout(() => p.kill(), 700).unref();
  }
}
