import type { Rect } from '../input/protocol.ts';

/** Region and mask rectangles are fractions of the display, 0 to 1. */
export interface GrabOptions {
  quality: number;
  region: Rect;
  /** Exact size of the picture. The region has the same shape, and what lies outside the screen stays black. */
  frame: { width: number; height: number };
  hide: Rect[];
}

export interface GrabResult {
  jpeg: Uint8Array;
  width: number;
  height: number;
  /** Milliseconds spent scaling and encoding. */
  tookMs: number;
}

export interface CaptureCalls {
  start(o: { sourceId: string; rate: number; width: number; height: number }): Promise<void>;
  stop(): Promise<void>;
  grab(o: GrabOptions): Promise<GrabResult>;
  /** `since` is a time of day, because the action happened in another process. */
  settle(o: { since: number; quietMs: number; maxMs: number }): Promise<boolean>;
  drift(o: { fx: number; fy: number }): Promise<number>;
}
