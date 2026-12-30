import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { utilityProcess } from 'electron';

/** A process of its own that does one job and talks in messages. */
export interface Helper {
  post(m: object): void;
  kill(): void;
  onMessage(f: (m: unknown) => void): void;
  onExit(f: (code: number) => void): void;
}
interface Job {
  job: 'read' | 'act';
  /** The program written in Blood (see native/), where there is one. */
  path?: string;
  /** What does the same job with Node.js: everywhere else, and wherever that program fails. */
  hostPath: string;
  args: string[];
  serviceName: string;
}

/** Scanners sometimes hold back a program they do not know. */
const START_MS = 5000;
/** What has failed once is not tried again until the app starts anew. */
const failed = new Set<string>();

/**
 * Starts the Blood program for a job. Should it not start, the other process takes over at once
 * and gets everything that was asked so far. Should it end later, whoever asked hears so, and the
 * next start is the other process.
 */
export function startHelper(j: Job): Helper {
  let tell = (_: unknown): void => {}, bye = (_: number): void => {};
  let to: { post: (m: object) => void; kill: () => void };
  let killed = false;

  const node = (): typeof to => {
    const p = utilityProcess.fork(j.hostPath, j.args, { serviceName: j.serviceName, stdio: 'inherit' });
    p.on('message', (m) => tell(m));
    p.once('exit', (code) => bye(code));
    return { post: (m) => p.postMessage(m), kill: () => void p.kill() };
  };

  const blood = (path: string): typeof to => {
    let ready = false, ended = false, rest = '';
    const asked: object[] = [];
    const p = spawn(path, [j.job], { stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true });
    const end = (code: number): void => {
      if (ended) return;
      ended = true;
      clearTimeout(timer);
      if (!killed) {
        failed.add(j.job);
        console.error(`helper: ${j.job} ended (${code})${ready ? '' : ' before it was ready'}`);
      }
      if (ready || killed) return bye(code);
      to = node();
      for (const m of asked) to.post(m);
    };
    const timer = setTimeout(() => {
      p.kill();
      end(-1);
    }, START_MS);
    p.on('error', () => end(-1));
    p.once('exit', (code) => end(code ?? -1));
    // Its end is told above.
    p.stdin.on('error', () => {});
    p.stdout.setEncoding('utf8').on('data', (chunk: string) => {
      if (ended) return;
      const lines = (rest + chunk).split('\n');
      rest = lines.pop()!;
      for (const l of lines) {
        if (!ready) {
          ready = true;
          clearTimeout(timer);
          if (process.env.GLYPHS_TRACE) console.error(`helper: ${j.job} in Blood`);
        }
        tell(JSON.parse(l));
      }
    });
    return {
      post: (m) => {
        if (!ready) asked.push(m);
        // Half a letter, as a cut text may end with, is not valid there.
        p.stdin.write(`${JSON.stringify(m, (_, v: unknown) => (typeof v === 'string' ? v.toWellFormed() : v))}\n`);
      },
      kill: () => void p.kill(),
    };
  };

  const start = (): typeof to => {
    if (!j.path || process.platform !== 'win32' || process.env.GLYPHS_HELPER === 'node' || failed.has(j.job) || !existsSync(j.path)) return node();
    try {
      return blood(j.path);
    } catch (err) {
      // A damaged file, or one that a scanner holds, is refused on the spot.
      failed.add(j.job);
      console.error(`helper: ${j.job} ended before it was ready:`, err instanceof Error ? err.message : err);
      return node();
    }
  };

  to = start();
  return {
    post: (m) => to.post(m),
    kill: () => {
      killed = true;
      to.kill();
    },
    onMessage: (f) => { tell = f; },
    onExit: (f) => { bye = f; },
  };
}
