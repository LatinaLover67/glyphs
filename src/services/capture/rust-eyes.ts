import { RustPart } from '../native/rust.ts';
import type { CaptureCalls, GrabResult } from './protocol.ts';

/** Between a glance and the task there is only a moment. */
const LINGER_MS = 20_000;

/** Looks at the screen on Windows (rust/panel/src/see.rs). Between two tasks there is nothing of it left in memory. */
export class RustEyes implements CaptureCalls {
  private readonly part: RustPart;
  private timer: NodeJS.Timeout | undefined;

  constructor(path: string | string[], onGone: () => void) {
    this.part = new RustPart(path, { args: ['see'], onGone });
  }

  get works(): boolean {
    return !this.part.broken;
  }

  /** Starts it, without looking at anything yet. */
  async prepare(): Promise<this> {
    if (!this.part.runs) this.linger();
    await this.part.open();
    return this;
  }

  private linger(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.part.end(), LINGER_MS).unref();
  }

  start: CaptureCalls['start'] = async ({ area }) => {
    clearTimeout(this.timer);
    await this.part.ask<void>('start', { area }).catch((err: Error) => {
      // It has tried every way it knows.
      if (/No picture/.test(err.message)) this.part.giveUp(err.message);
      throw err;
    });
  };
  stop: CaptureCalls['stop'] = async () => {
    if (!this.part.runs) return;
    this.linger();
    await this.part.ask<void>('stop');
  };
  settle: CaptureCalls['settle'] = (o) => this.part.ask<boolean>('settle', o);
  drift: CaptureCalls['drift'] = (o) => this.part.ask<number>('drift', o);
  grab: CaptureCalls['grab'] = async (o) => {
    const { jpeg, ...rest } = await this.part.ask<Omit<GrabResult, 'jpeg'> & { jpeg: string }>('grab', o);
    return { ...rest, jpeg: Buffer.from(jpeg, 'base64') };
  };

  dispose(): void {
    clearTimeout(this.timer);
    this.part.end();
  }
}
