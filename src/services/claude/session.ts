import { spawn, type ChildProcess } from 'node:child_process';
import type { Turn } from '../agent/conversation.ts';
import { ModelError, type ErrorKind } from '../local/errors.ts';
import type { Content } from './talk.ts';

/** How much of the plan is used, as the program reports it now and then. */
export interface Limits {
  status?: string;
  resetsAt?: number;
  /** Which limit this is about, such as "five_hour" or "seven_day_opus". */
  rateLimitType?: string;
  isUsingOverage?: boolean;
  unifiedWindows?: Record<string, { utilization?: number; resetsAt?: number }>;
}

interface Event {
  type?: string;
  subtype?: string;
  attempt?: number;
  is_error?: boolean;
  result?: unknown;
  /** On an assistant message: why there is no real answer. */
  error?: unknown;
  event?: { delta?: { type?: string; text?: string } };
  rate_limit_info?: Limits;
}

export interface SessionOptions {
  /** Which model and effort this is. A conversation keeps both until its end. */
  as?: string;
  exe: string;
  args: string[];
  cwd: string;
  env: NodeJS.ProcessEnv;
  onLimits?: (l: Limits) => void;
  /** Silence for this long means that the line is dead. */
  silenceMs?: number;
}

/** From the program's own words to the few cases that call for something different. */
export function reason(said: string): ErrorKind {
  if (/rate_limit|\blimit\b|billing|credit/i.test(said)) return 'limit';
  if (/authenticat|oauth|\/login|log ?in|unauthori[sz]ed|\b40[13]\b|api key/i.test(said)) return 'signed-out';
  if (/connect|network|offline|ENOTFOUND|ECONN|ETIMEDOUT|EAI_AGAIN|fetch failed|timed? ?out|overloaded|server_error|\b5\d\d\b/i.test(said)) return 'offline';
  return 'stopped';
}

/**
 * One conversation with Claude: Claude Code, started without any tools of its own
 * and kept open, so that each question is on its way at once. It can only answer
 * in words. Nothing of it is written to the disk.
 */
export class Session {
  /** What it was already told. */
  readonly told = new Set<Turn>();
  pictures = 0;
  readonly as: string;
  private readonly o: Required<SessionOptions>;
  private readonly child: ChildProcess;
  private buffer = '';
  private hear: ((e: Event) => void) | null = null;
  private lastWords = '';
  private over = false;

  constructor(o: SessionOptions) {
    this.o = { as: '', onLimits: () => {}, silenceMs: 15_000, ...o };
    this.as = this.o.as;
    this.child = spawn(o.exe, o.args, { cwd: o.cwd, env: o.env, windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] });
    this.child.stdout!.setEncoding('utf8').on('data', (d: string) => this.read(d));
    this.child.stderr!.setEncoding('utf8').on('data', (d: string) => { this.lastWords = d.trim().slice(-400) || this.lastWords; });
    // Writing to a program that has just ended is reported here and by "exit". The latter is enough.
    this.child.stdin!.on('error', () => {});
    const leave = (why: string): void => {
      this.over = true;
      this.hear?.({ type: 'result', is_error: true, result: this.lastWords || why });
    };
    this.child.once('error', (err) => leave(err.message));
    this.child.once('exit', (code) => leave(`It ended with code ${code}.`));
  }

  get ended(): boolean {
    return this.over;
  }

  /** At once: an answer nobody waits for would still count towards the limit. */
  stop(): void {
    this.over = true;
    this.child.kill();
  }

  private read(d: string): void {
    this.buffer += d;
    for (let end; (end = this.buffer.indexOf('\n')) >= 0; this.buffer = this.buffer.slice(end + 1)) {
      const line = this.buffer.slice(0, end).trim();
      if (!line) continue;
      let e: Event;
      try {
        e = JSON.parse(line) as Event;
      } catch {
        continue;
      }
      if (e.type === 'rate_limit_event' && e.rate_limit_info) this.o.onLimits(e.rate_limit_info);
      this.hear?.(e);
    }
  }

  /** Resolves with the whole answer. A question that was cut off ends the conversation: the next one starts anew. */
  async ask(content: Content[], onText: (delta: string) => void, signal: AbortSignal): Promise<string> {
    if (this.over) throw new ModelError('stopped', this.lastWords);
    let timer: NodeJS.Timeout | undefined, cancel = (): void => {}, why = '';
    try {
      return await new Promise<string>((resolve, reject) => {
        const question = `${JSON.stringify({ type: 'user', message: { role: 'user', content } })}\n`;
        // Big files take a while to get there and to be read: 10 s for every million characters.
        let extra = Math.max(0, question.length - 1_000_000) / 100;
        const arm = (): void => {
          clearTimeout(timer);
          timer = setTimeout(() => reject(new ModelError('offline', 'No answer came.')), this.o.silenceMs + extra);
          extra = 0;
        };
        cancel = () => reject(new ModelError('aborted'));
        if (signal.aborted) return cancel();
        signal.addEventListener('abort', cancel, { once: true });
        this.hear = (e) => {
          if (e.type === 'stream_event') arm();
          if (e.event?.delta?.type === 'text_delta' && e.event.delta.text) onText(e.event.delta.text);
          if (e.type === 'assistant' && e.error) why = String(e.error);
          // Left alone it tries for minutes. Better to say so soon.
          if (e.subtype === 'api_retry' && (e.attempt ?? 1) >= 2) reject(new ModelError('offline', String(e.error ?? '')));
          if (e.type !== 'result') return;
          const said = typeof e.result === 'string' ? e.result : '';
          if (e.is_error) reject(new ModelError(reason(`${why} ${said}`), said));
          else resolve(said);
        };
        arm();
        this.child.stdin!.write(question);
      });
    } catch (err) {
      this.stop();
      throw err;
    } finally {
      clearTimeout(timer);
      signal.removeEventListener('abort', cancel);
      this.hear = null;
    }
  }
}
