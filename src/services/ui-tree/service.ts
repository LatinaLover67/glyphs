import { utilityProcess, type UtilityProcess } from 'electron';
import type { UiElement, UiSnapshot, WindowRef } from './types.ts';
import type { UiRequest } from './host.ts';

type Unnumbered<T> = T extends { id: number } ? Omit<T, 'id'> : never;
const refOf = ({ id, pid, title, bounds, loose }: WindowRef): WindowRef => ({ id, pid, title, bounds, loose });

/**
 * Reads controls from the front window. Always optional: when an app is slow or
 * exposes nothing, callers get an empty answer within the time limit and the
 * agent works from the picture alone.
 */
export class UiTreeService {
  /** Each process with its own open questions: one that was replaced may end long after the next has started. */
  private host: { process: UtilityProcess; waiting: Map<number, (v: unknown) => void> } | null = null;
  private seq = 0;
  private readonly hostPath: string;

  constructor(hostPath: string) {
    this.hostPath = hostPath;
  }

  start(): void {
    if (this.host) return;
    const waiting = new Map<number, (v: unknown) => void>();
    const host = { process: utilityProcess.fork(this.hostPath, [String(process.pid)], { serviceName: 'Accessibility reader', stdio: 'inherit' }), waiting };
    this.host = host;
    host.process.on('message', (m: { id: number; value?: unknown }) => {
      waiting.get(m.id)?.(m.value ?? null);
      waiting.delete(m.id);
    });
    host.process.once('exit', () => {
      if (this.host === host) this.host = null;
      for (const resolve of waiting.values()) resolve(null);
      waiting.clear();
    });
  }

  private ask<T>(req: Unnumbered<UiRequest>, timeoutMs: number): Promise<T | null> {
    this.start();
    const id = ++this.seq, host = this.host!;
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        if (process.env.GLYPHS_TRACE) console.error('controls: no answer in time', req.t);
        // The target app is hanging the call. Replace the process so the next read is not queued behind it.
        host.process.kill();
        if (this.host === host) this.host = null;
        host.waiting.delete(id);
        resolve(null);
      }, timeoutMs);
      host.waiting.set(id, (v) => {
        clearTimeout(timer);
        resolve(v as T | null);
      });
      host.process.postMessage({ ...req, id });
    });
  }

  async read(window: WindowRef, limit: number): Promise<UiSnapshot> {
    const read = await this.ask<UiSnapshot>({ t: 'read', window: refOf(window), limit }, 2500);
    if (process.env.GLYPHS_TRACE) console.error('controls: read', read?.elements.length ?? 'nothing');
    return read ?? { elements: [], truncated: false };
  }

  /** `window` is only needed where the reader cannot find out by itself which one it is. */
  focused(window?: WindowRef): Promise<UiElement | null> {
    return this.ask<UiElement>({ t: 'focused', window: window && refOf(window) }, 900);
  }

  at(x: number, y: number, window?: WindowRef): Promise<UiElement | null> {
    return this.ask<UiElement>({ t: 'at', x, y, window: window && refOf(window) }, 900);
  }

  stop(): void {
    this.host?.process.kill();
    this.host = null;
  }
}
