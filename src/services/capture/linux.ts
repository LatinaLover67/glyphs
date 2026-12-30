import { nativeImage, utilityProcess, type UtilityProcess } from 'electron';
import type { ScreenSource } from '../input/driver.ts';
import type { Rect } from '../input/protocol.ts';
import type { CaptureCalls, EyesRequest } from './protocol.ts';

type Unnumbered<T> = T extends { id: number } ? Omit<T, 'id'> : never;
const PATIENCE_MS = 15_000;

export interface LinuxCaptureOptions {
  path: string;
  /** The X windows that are not to be seen. */
  own: () => number[];
  /** Where they are drawn, for a system that cannot leave them out. */
  covers?: () => Rect[];
  onGone: () => void;
  /** Where the picture comes from in a Wayland session. Asks the user, if it has to. */
  source?: () => Promise<ScreenSource>;
  /** It is not needed anymore. */
  closed?: () => void;
}

/** The main process' side of eyes-host.ts. */
export class LinuxCapture implements CaptureCalls {
  private host: UtilityProcess | null = null;
  private seq = 0;
  private readonly waiting = new Map<number, { done: (v: unknown) => void; failed: (e: Error) => void }>();
  private readonly o: LinuxCaptureOptions;

  constructor(o: LinuxCaptureOptions) {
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

  start: CaptureCalls['start'] = async ({ area }) => this.ask<void>({ t: 'start', area, source: await this.o.source?.() });
  stop: CaptureCalls['stop'] = async () => { if (this.host) await this.ask<void>({ t: 'stop' }).finally(() => this.o.closed?.()); };
  settle: CaptureCalls['settle'] = (o) => this.ask<boolean>({ t: 'settle', ...o, covers: this.o.covers?.() });
  drift: CaptureCalls['drift'] = (o) => this.ask<number>({ t: 'drift', ...o, covers: this.o.covers?.() });

  grab: CaptureCalls['grab'] = async ({ region, hide, frame, quality, passing }) => {
    const t0 = Date.now(), p = await this.ask<{ data: Uint8Array; width: number; height: number }>({ t: 'grab', region, hide, passing, own: this.o.own(), covers: this.o.covers?.() });
    let image = nativeImage.createFromBitmap(Buffer.from(p.data.buffer, p.data.byteOffset, p.data.byteLength), { width: p.width, height: p.height });
    if (p.width !== frame.width || p.height !== frame.height) image = image.resize({ ...frame, quality: 'best' });
    return { jpeg: image.toJPEG(Math.round(quality * 100)), ...frame, tookMs: Date.now() - t0 };
  };

  dispose(): void {
    this.host?.kill();
  }
}
