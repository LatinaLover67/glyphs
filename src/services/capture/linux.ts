import { nativeImage, utilityProcess, type UtilityProcess } from 'electron';
import type { CaptureCalls, EyesRequest } from './protocol.ts';

type Unnumbered<T> = T extends { id: number } ? Omit<T, 'id'> : never;
const PATIENCE_MS = 15_000;

/** The main process' side of eyes-host.ts. `own` are the X windows that are not to be seen. */
export class LinuxCapture implements CaptureCalls {
  private host: UtilityProcess | null = null;
  private seq = 0;
  private readonly waiting = new Map<number, { done: (v: unknown) => void; failed: (e: Error) => void }>();
  private readonly o: { path: string; own: () => number[]; onGone: () => void };

  constructor(o: { path: string; own: () => number[]; onGone: () => void }) {
    this.o = o;
  }

  private open(): UtilityProcess {
    if (this.host) return this.host;
    const host = this.host = utilityProcess.fork(this.o.path, [], { serviceName: 'Screen capture', stdio: 'inherit' });
    host.on('message', (m: { id: number; value?: unknown; error?: string }) => {
      const w = this.waiting.get(m.id);
      this.waiting.delete(m.id);
      if (m.error) w?.failed(new Error(m.error));
      else w?.done(m.value);
    });
    host.once('exit', () => {
      if (this.host === host) this.host = null;
      for (const w of this.waiting.values()) w.failed(new Error('The part that looks at the screen has stopped.'));
      this.waiting.clear();
      this.o.onGone();
    });
    return host;
  }

  private ask<T>(req: Unnumbered<EyesRequest>): Promise<T> {
    const host = this.open(), id = ++this.seq;
    return new Promise<T>((done, failed) => {
      const timer = setTimeout(() => host.kill(), PATIENCE_MS);
      this.waiting.set(id, { done: (v) => { clearTimeout(timer); done(v as T); }, failed: (e) => { clearTimeout(timer); failed(e); } });
      host.postMessage({ ...req, id });
    });
  }

  prepare(): this {
    this.open();
    return this;
  }

  start: CaptureCalls['start'] = ({ area }) => this.ask<void>({ t: 'start', area });
  stop: CaptureCalls['stop'] = async () => { if (this.host) await this.ask<void>({ t: 'stop' }); };
  settle: CaptureCalls['settle'] = (o) => this.ask<boolean>({ t: 'settle', ...o });
  drift: CaptureCalls['drift'] = (o) => this.ask<number>({ t: 'drift', ...o });

  grab: CaptureCalls['grab'] = async ({ region, hide, frame, quality }) => {
    const t0 = Date.now(), p = await this.ask<{ data: Uint8Array; width: number; height: number }>({ t: 'grab', region, hide, own: this.o.own() });
    let image = nativeImage.createFromBitmap(Buffer.from(p.data.buffer, p.data.byteOffset, p.data.byteLength), { width: p.width, height: p.height });
    if (p.width !== frame.width || p.height !== frame.height) image = image.resize({ ...frame, quality: 'best' });
    return { jpeg: image.toJPEG(Math.round(quality * 100)), ...frame, tookMs: Date.now() - t0 };
  };

  dispose(): void {
    this.host?.kill();
  }
}
