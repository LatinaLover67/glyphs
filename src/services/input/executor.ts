import type { InputDriver, MouseButton, Point, UserEvent } from './driver.ts';
import type { FailureCode, HostMessage, InputOp, Rect } from './protocol.ts';
import type { Modifier } from './keys.ts';

export class OpError extends Error {
  readonly code: FailureCode;
  readonly typed?: number;
  constructor(code: FailureCode, message: string, typed?: number) {
    super(message);
    this.code = code;
    this.typed = typed;
  }
}

const NUDGE_PX = 10;
const NUDGE_WINDOW_MS = 250;
const DOUBLE_ESC_MS = 500;
/** Ops arriving this soon after user movement are refused, closing the race with the main process. */
const HOT_MS = 120;

/**
 * Runs input operations and holds the kill switch.
 *
 * The latch lives in the same process, on the same thread, as the code that
 * injects input. When the user acts, the hook flips `armed` before the next
 * event can be sent. No message has to reach the main process first, so the
 * stop still works if the rest of the app is busy or hung.
 */
export class InputExecutor {
  private armed = false;
  private watching = false;
  private abort: OpError | null = null;
  private running = false;
  private heldButton: MouseButton | null = null;
  private readonly heldKeys = new Set<string>();
  private zones: Rect[] = [];
  private ownFocus = false;
  private nudge = { x: 0, y: 0, at: 0, moved: false };
  private lastEscape = 0;
  /** Pressing this one means talking to the agent, not taking over. */
  talkKey = -1;
  private lastUserAt = 0;
  private readonly driver: InputDriver;
  private readonly emit: (m: HostMessage) => void;
  private readonly now: () => number;

  constructor(driver: InputDriver, emit: (m: HostMessage) => void, now: () => number = Date.now) {
    this.driver = driver;
    this.emit = emit;
    this.now = now;
  }

  get isWatching(): boolean {
    return this.watching;
  }

  arm(): void {
    if (!this.watching) {
      this.driver.startMonitor((e) => this.onUserEvent(e));
      this.watching = true;
    }
    this.abort = null;
    this.armed = true;
  }

  disarm(reason = new OpError('disarmed', 'The agent is not allowed to act right now.')): void {
    this.armed = false;
    if (this.running) this.abort = reason;
    this.releaseAll();
  }

  sleep(): void {
    this.disarm();
    if (this.watching) this.driver.stopMonitor();
    this.watching = false;
  }

  setZones(rects: Rect[], focused: boolean): void {
    this.zones = rects;
    this.ownFocus = focused;
  }

  onUserEvent(e: UserEvent): void {
    const t = this.now();
    if (e.kind === 'key' && e.code === this.talkKey) return;
    if (e.kind === 'key' && e.escape) {
      if (t - this.lastEscape < DOUBLE_ESC_MS) {
        this.disarm(new OpError('user', 'Stopped with Esc Esc.'));
        this.lastEscape = 0;
        this.emit({ t: 'panic' });
        return;
      }
      this.lastEscape = t;
    }
    if (!this.armed) return;

    const inZone = this.zones.some((z) => e.x >= z.x && e.y >= z.y && e.x < z.x + z.width && e.y < z.y + z.height);
    const ours = e.kind === 'key' ? this.ownFocus : e.kind === 'some' ? this.ownFocus || inZone : inZone;

    // One Esc alone only makes the agent give way; the second one stops it.
    if ((e.kind === 'button' || e.kind === 'some' || (e.kind === 'key' && !e.escape)) && !ours) {
      this.disarm(new OpError('user', 'The user took over.'));
      this.emit({ t: 'takeover', by: e.kind === 'button' ? 'mouse' : 'keyboard' });
      return;
    }

    if (e.kind === 'move') {
      if (t - this.nudge.at > NUDGE_WINDOW_MS) this.nudge = { x: e.from?.x ?? e.x, y: e.from?.y ?? e.y, at: t, moved: false };
      const far = Math.hypot(e.x - this.nudge.x, e.y - this.nudge.y) >= NUDGE_PX;
      if (!far && !this.nudge.moved) return; // jitter from a bumped desk is not a request
      this.nudge = { x: e.x, y: e.y, at: t, moved: true };
    }
    this.lastUserAt = t;
    if (this.running) this.abort = new OpError('user', 'Paused because the user moved.');
    this.releaseAll();
    this.emit({ t: 'yield', ...(e.kind === 'wheel' && { scrolled: true }) });
  }

  async run(op: InputOp): Promise<void> {
    if (!this.armed) throw new OpError('disarmed', 'The agent is not allowed to act right now.');
    if (this.running) throw new OpError('failed', 'Another action is still running.');
    if (this.now() - this.lastUserAt < HOT_MS) throw new OpError('user', 'Paused because the user moved.');
    this.running = true;
    this.abort = null;
    try {
      await this.execute(op);
    } catch (err) {
      if (err instanceof OpError) throw err;
      throw new OpError('blocked', err instanceof Error ? err.message : String(err));
    } finally {
      this.running = false;
      this.releaseAll();
    }
  }

  private async execute(op: InputOp): Promise<void> {
    const d = this.driver;
    switch (op.kind) {
      case 'move':
        d.moveTo(op.at);
        await this.pause(15);
        return;

      case 'click': {
        this.holdModifiers(op.modifiers);
        d.moveTo(op.at);
        await this.pause(25); // lets hover states and hit-testing catch up
        // On Wayland a nudge of the user in that time is only told later. The click still goes where it belongs.
        if (d.rest) d.moveTo(op.at);
        for (let i = 1; i <= op.count; i++) {
          this.press(op.button, op.at, i);
          await this.pause(22);
          this.lift(op.at, i);
          if (i < op.count) await this.pause(45);
        }
        return;
      }

      case 'drag': {
        d.moveTo(op.from);
        await this.pause(40);
        this.press('left', op.from, 1);
        await this.pause(60);
        const steps = Math.max(8, Math.round(op.durationMs / 12));
        for (let i = 1; i <= steps; i++) {
          const t = i / steps;
          const e = t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2;
          d.moveTo({ x: op.from.x + (op.to.x - op.from.x) * e, y: op.from.y + (op.to.y - op.from.y) * e });
          await this.pause(12);
        }
        await this.pause(60);
        this.lift(op.to, 1);
        return;
      }

      case 'scroll': {
        // Such a desktop needs a moment to see what is under the mouse now.
        if (d.rest) { d.moveTo(op.at); await this.pause(25); }
        const ticks = Math.max(1, Math.ceil(Math.max(Math.abs(op.dx), Math.abs(op.dy))));
        for (let i = 0; i < ticks; i++) {
          d.wheel(op.dx / ticks, op.dy / ticks, op.at);
          await this.pause(14);
        }
        return;
      }

      case 'type': {
        const chars = [...op.text.replace(/\r\n?/g, '\n')];
        let owed = 0;
        for (let i = 0; i < chars.length; i++) {
          try {
            const ch = chars[i]!;
            if (ch === '\n') this.tap('enter');
            else if (ch === '\t') this.tap('tab');
            else d.character(ch);
            if (!d.bursts) await this.pause(op.delayMs);
            else {
              // The same speed, but with all the pauses in one piece, in which the user can be heard.
              owed += op.delayMs;
              const rest = Math.max(d.rest!(true), owed >= 100 ? owed : 0);
              await this.pause(rest || 1, rest);
              if (rest) owed = 0;
            }
          } catch (err) {
            if (err instanceof OpError) throw new OpError(err.code, err.message, i + 1);
            throw err;
          }
        }
        return;
      }

      case 'keys':
        for (const [i, combo] of op.combos.entries()) {
          this.holdModifiers(combo.modifiers);
          this.tap(combo.key);
          await this.pause(12);
          this.releaseAll();
          if (i < op.combos.length - 1) await this.pause(op.delayMs);
        }
        return;
    }
  }

  private holdModifiers(modifiers: Modifier[]): void {
    for (const m of modifiers) {
      this.heldKeys.add(m);
      this.driver.key(m, true);
    }
  }

  private tap(key: string): void {
    this.driver.key(key, true);
    this.driver.key(key, false);
  }

  private press(button: MouseButton, at: Point, count: number): void {
    this.heldButton = button;
    this.driver.button(button, true, at, count);
  }

  private lift(at: Point, count: number): void {
    if (!this.heldButton) return;
    const b = this.heldButton;
    this.heldButton = null;
    this.driver.button(b, false, at, count);
  }

  /** Never leave a button or modifier stuck down on the user's machine. */
  private releaseAll(): void {
    if (this.heldButton) {
      const b = this.heldButton;
      this.heldButton = null;
      try {
        this.driver.button(b, false, this.driver.cursor(), 1);
      } catch { /* nothing more we can do */ }
    }
    for (const k of this.heldKeys) {
      try {
        this.driver.key(k, false);
      } catch { /* nothing more we can do */ }
    }
    this.heldKeys.clear();
  }

  /** Waits while still servicing hooks and messages, then checks the kill switch. */
  private async pause(ms: number, rest = this.driver.rest?.() ?? 0): Promise<void> {
    const end = this.now() + Math.max(ms, rest);
    do {
      this.driver.pump(Math.min(4, Math.max(0, end - this.now())));
      await new Promise<void>((r) => setImmediate(r));
      if (this.abort) throw this.abort;
    } while (this.now() < end || (rest > 0 && this.driver.unsure && this.now() < end + 1000));
  }
}
