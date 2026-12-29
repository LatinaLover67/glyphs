import type { Bus } from '../../native/gdbus.ts';
import type { Thing, Wayland } from '../../native/wayland.ts';
import type { Ears } from './ears.ts';

/** Tells when somebody last used the mouse or the keyboard. */
export interface Watch {
  start(): void;
  stop(): void;
  pump(): void;
  /** Until when the user would have been heard. */
  readonly heard: number;
  /** It should become quiet any moment, unless somebody is there. */
  readonly unsure?: boolean;
  /** The desktop is that late with everything at the moment. */
  readonly behind?: number;
}

/** After this much quiet the desktop says that nobody is there. The shorter one is for hands whose doings come back in the same line, one after the other. */
const QUIET_MS = 50, QUIET_SURE_MS = 20;
/** It has said so by then, unless somebody is. */
const LATE_MS = 90, LATE_SURE_MS = 70;
/** So long it has to be quiet to say that the user would have been heard. */
const ENOUGH_MS = 40;
/** Once it answers again, it says within this time that nobody is there. */
const AWAKE_MS = 30;

/** Most Wayland desktops say when it has become quiet, and when somebody is back. */
export class IdleNotice implements Watch {
  private readonly wl: Wayland;
  private readonly ears: Ears;
  private thing: Thing | null = null;
  private quiet = false;
  private calm = 0;
  private late = 0;
  /** When a desktop that is late has shown that it is not just standing still. */
  private alive = 0;
  private since = 0;
  heard = 0;
  private readonly sure: boolean;
  private readonly patience: number;

  static able = (wl: Wayland): boolean => wl.offers.has('ext_idle_notifier_v1');

  constructor(wl: Wayland, ears: Ears, sure = false) {
    this.wl = wl;
    this.ears = ears;
    this.sure = sure;
    this.patience = sure ? QUIET_SURE_MS + LATE_SURE_MS : QUIET_MS + LATE_MS;
  }

  get unsure(): boolean {
    return this.thing !== null && !this.quiet && Date.now() - this.ears.lastActed <= this.patience + 10;
  }

  start(): void {
    if (this.thing) return;
    const notifier = this.wl.bind('ext_idle_notifier_v1', 2);
    if (!notifier) throw new Error('This desktop does not tell when you use the mouse or the keyboard, so you could not interrupt the agent.');
    this.quiet = false;
    this.calm = this.heard = Date.now();
    this.thing = this.wl.make('ext_idle_notification_v1', {
      idled: () => { this.quiet = true; this.since = Date.now(); this.alive = 0; },
      resumed: () => {
        if (this.quiet) this.ears.used(Date.now(), this.sure);
        this.quiet = false;
        this.calm = Date.now();
      },
    });
    // The second kind also works while a film keeps the screen on.
    this.wl.ask(notifier, this.wl.version('ext_idle_notifier_v1') > 1 ? 'get_input_idle_notification' : 'get_idle_notification', this.thing, this.sure ? QUIET_SURE_MS : QUIET_MS, this.wl.seat());
  }
  stop(): void {
    if (this.thing) this.wl.ask(this.thing, 'destroy');
    this.thing = null;
  }

  /** We do something ourselves, which counts as well. */
  noise(): void {
    this.quiet = false;
  }

  pump(): void {
    if (!this.thing) return;
    const now = Date.now();
    if (this.quiet) { if (now - this.since >= ENOUGH_MS) this.heard = now; }
    // It should have been quiet by now. Somebody is moving or typing, again and again.
    else if (now - Math.max(this.ears.lastActed, this.calm) > this.patience && now - this.late > 100) {
      // Or the desktop stood still for a moment, and says so as soon as it goes on.
      if (now - this.alive > 300) { if (this.wl.roundtrip(150)) this.alive = Date.now(); return; }
      if (now - this.alive < AWAKE_MS) return;
      this.late = now;
      this.ears.used(now, this.sure);
    }
  }
}

const IDLE = ['org.gnome.Mutter.IdleMonitor', '/org/gnome/Mutter/IdleMonitor/Core', 'org.gnome.Mutter.IdleMonitor', 'GetIdletime'] as const;

/** An answer that took longer says that GNOME is busy, and it counts as that for a while after. More than so much is not allowed for: then rather once too often the user. */
const SLOW_MS = 40, LAG_MS = 600, MOST_MS = 1500, LOST_MS = 800;

/** GNOME says for how long nobody has touched anything. */
export class IdleTime implements Watch {
  private readonly bus: Bus;
  private readonly ears: Ears;
  private on = false;
  private asked = 0;
  private told = 0;
  private slow: { at: number; ms: number }[] = [];
  private waiting = false;
  /** When the oldest question was asked that GNOME has not answered. */
  private since = 0;
  heard = 0;

  static able = (bus: Bus): boolean => bus.ask(...IDLE, '', 3000) !== null;

  constructor(bus: Bus, ears: Ears) {
    this.bus = bus;
    this.ears = ears;
  }

  /** While GNOME lags, what Glyphs did comes to it that much later, too. */
  get behind(): number {
    const now = Date.now();
    this.slow = this.slow.filter((s) => now - s.at < LAG_MS);
    return Math.min(MOST_MS, Math.max(0, ...this.slow.map((s) => s.ms)));
  }
  /** GNOME has not said anything yet about the time after our last action, in which the user can be told from it. */
  get unsure(): boolean {
    return this.on && this.heard < this.ears.lastActed;
  }

  start(): void {
    this.on = true;
    this.asked = this.since = 0;
    this.told = this.heard = Date.now();
  }
  stop(): void {
    this.on = false;
  }

  pump(): void {
    const now = Date.now();
    // One at a time: a busy GNOME should not get more to do. An answer that got lost is not waited for.
    if (!this.on || now - this.asked < (this.waiting ? LOST_MS : 25)) return;
    this.asked = now;
    this.since ||= now;
    this.waiting = true;
    this.bus.call(...IDLE, '', (v) => {
      const t = Date.now(), ms = t - (this.since || now);
      this.waiting = false;
      if (ms > SLOW_MS) this.slow.push({ at: t, ms });
      if (!v || !this.on) return;
      this.since = 0;
      // GNOME looked at some time between the question and the answer.
      const idle = Number((v as [number])[0]), last = now - idle, latest = t - idle, behind = this.behind;
      if (!this.ears.ours(now, now, behind)) this.heard = Math.max(this.heard, now);
      if (last - this.told < 15) return;
      this.told = last;
      if (!this.ears.ours(last, latest, behind)) this.ears.other(last);
    });
  }
}
