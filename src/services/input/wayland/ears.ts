import type { Point, UserEvent } from '../driver.ts';

/** Something happened this long after our own last action, or later: then it was not that action. */
export const OURS_MS = 60;
/** A movement and the news that somebody is there come on different ways, one after the other. */
const TOGETHER_MS = 60;
/** The pointer trembles by less. */
const STEADY_PX = 3;

/**
 * Tells what the user does from what Glyphs does, in a session that keeps the
 * user's keys and clicks to itself, as Wayland does.
 *
 * Two things are known there: that somebody has just used the mouse or the
 * keyboard, and mostly where the pointer is. If something was used and it was
 * not Glyphs, it was the user. If the pointer has moved as well, it was the
 * mouse. If not, it was a key or a button, and that means taking over.
 */
export class Ears {
  private on: ((e: UserEvent) => void) | null = null;
  /** When our last action had arrived. */
  private acted = -Infinity;
  /** Actions that are on their way. */
  private under = 0;
  private pointer: Point | null = null;
  private moved = -Infinity;
  private waiting = 0;
  private readonly now: () => number;

  constructor(now: () => number = Date.now) {
    this.now = now;
  }

  start(on: (e: UserEvent) => void): void {
    this.on = on;
    this.waiting = 0;
  }
  stop(): void {
    this.on = null;
    this.waiting = 0;
  }

  /** Glyphs is about to do something. */
  acting(to?: Point): void {
    this.under++;
    if (to) this.pointer = to;
  }
  /** It has arrived. */
  done(): void {
    this.under = Math.max(0, this.under - 1);
    this.acted = this.now();
  }

  get busy(): boolean {
    return this.under > 0;
  }
  get lastActed(): number {
    return this.under ? this.now() : this.acted;
  }
  get where(): Point | null {
    return this.pointer;
  }

  /** Something was used just now, and it is not known yet whether that was the mouse. */
  get wondering(): boolean {
    return this.waiting > 0;
  }

  /** The pointer is here now. `sure`: this news comes in the same line as what we do, so nothing of ours can be late. */
  at(p: Point, sure = false): void {
    const before = this.pointer, t = this.now();
    if (this.under || (!sure && t - this.acted < OURS_MS)) return;
    this.pointer = p;
    if (!before || Math.hypot(p.x - before.x, p.y - before.y) < STEADY_PX) return;
    this.moved = t;
    this.waiting = 0;
    this.on?.({ kind: 'move', ...p, from: before });
  }

  /** Somebody used the mouse or the keyboard, at this time. */
  used(at = this.now(), sure = false): void {
    if (this.under || (!sure && at - this.acted < OURS_MS) || at - this.moved < TOGETHER_MS) return;
    this.waiting ||= this.now();
  }

  /** Has to be called often. */
  tick(): void {
    if (!this.waiting || this.now() - this.waiting < TOGETHER_MS) return;
    this.waiting = 0;
    if (this.now() - this.moved < 2 * TOGETHER_MS) return;
    this.on?.({ kind: 'some', x: this.pointer?.x ?? NaN, y: this.pointer?.y ?? NaN });
  }
}
