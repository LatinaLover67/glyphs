import { utilityProcess, type UtilityProcess } from 'electron';
import type { UiElement, UiSnapshot } from './types.ts';
import type { UiRequest } from './host.ts';

type Unnumbered<T> = T extends { id: number } ? Omit<T, 'id'> : never;

/**
 * Reads controls from the front window. Always optional: when an app is slow or
 * exposes nothing, callers get an empty answer within the time limit and the
 * agent works from the picture alone.
 */
export class UiTreeService {
  private host: UtilityProcess | null = null;
  private seq = 0;
  private readonly waiting = new Map<number, (v: unknown) => void>();
  private readonly hostPath: string;

  constructor(hostPath: string) {
    this.hostPath = hostPath;
  }

  start(): void {
    if (this.host) return;
    const host = utilityProcess.fork(this.hostPath, [String(process.pid)], { serviceName: 'Accessibility reader', stdio: 'inherit' });
    this.host = host;
    host.on('message', (m: { id: number; value?: unknown }) => {
      this.waiting.get(m.id)?.(m.value ?? null);
      this.waiting.delete(m.id);
    });
    host.once('exit', () => {
      if (this.host === host) this.host = null;
      for (const resolve of this.waiting.values()) resolve(null);
      this.waiting.clear();
    });
  }

  private ask<T>(req: Unnumbered<UiRequest>, timeoutMs: number): Promise<T | null> {
    this.start();
    const id = ++this.seq;
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        if (process.env.GLYPHS_TRACE) console.error('controls: no answer in time', req.t);
        // The target app is hanging the call. Replace the process so the next read is not queued behind it.
        this.host?.kill();
        this.host = null;
        this.waiting.delete(id);
        resolve(null);
      }, timeoutMs);
      this.waiting.set(id, (v) => {
        clearTimeout(timer);
        resolve(v as T | null);
      });
      this.host!.postMessage({ ...req, id });
    });
  }

  async read(window: { id: string; pid: number }, limit: number): Promise<UiSnapshot> {
    return (await this.ask<UiSnapshot>({ t: 'read', window: { id: window.id, pid: window.pid }, limit }, 2500)) ?? { elements: [], truncated: false };
  }

  focused(): Promise<UiElement | null> {
    return this.ask<UiElement>({ t: 'focused' }, 900);
  }

  at(x: number, y: number): Promise<UiElement | null> {
    return this.ask<UiElement>({ t: 'at', x, y }, 900);
  }

  stop(): void {
    this.host?.kill();
    this.host = null;
  }
}
