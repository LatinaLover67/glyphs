import type { ScreenSource } from '../input/driver.ts';
import type { Rect } from '../input/protocol.ts';
import type { Settling } from './rest.ts';

/** Region and mask rectangles are fractions of the display, 0 to 1. */
export interface GrabOptions {
  quality: number;
  region: Rect;
  /** Exact size of the picture. The region has the same shape, and what lies outside the screen stays black. */
  frame: { width: number; height: number };
  hide: Rect[];
  /** Taken on the way. What the next clicks are compared with stays the picture before. */
  passing?: boolean;
}

export interface GrabResult {
  jpeg: Uint8Array;
  width: number;
  height: number;
  /** Milliseconds spent scaling and encoding. */
  tookMs: number;
}

export interface CaptureCalls {
  /** `area` is where the screen lies among all of them, in native coordinates. Only Linux needs it. */
  start(o: { sourceId: string; rate: number; width: number; height: number; area?: Rect }): Promise<void>;
  stop(): Promise<void>;
  grab(o: GrabOptions): Promise<GrabResult>;
  /** `since` is a time of day, because the action happened in another process. */
  settle(o: Settling): Promise<boolean>;
  drift(o: { fx: number; fy: number }): Promise<number>;
}

/** To the process that looks at the screen on Linux. `own` are the windows of Glyphs, which are left out. Wayland cannot do that, so `covers` says what of them is to be painted over, in native coordinates. */
export type EyesRequest = { id: number } & (
  | { t: 'start'; area?: Rect; source?: ScreenSource }
  | { t: 'stop' }
  | { t: 'grab'; region: Rect; hide: Rect[]; own: number[]; covers?: Rect[]; passing?: boolean }
  | { t: 'settle'; covers?: Rect[] } & Settling
  | { t: 'drift'; fx: number; fy: number; covers?: Rect[] });
