import { startHelper, type Helper } from '../native/helper.ts';
import { portions } from './portions.ts';
import { EventEmitter } from 'node:events';
import type { DesktopOp, InputPort, OpResult } from '../agent/ports.ts';
import type { Settings } from '../../shared/settings.ts';
import type { Access, Granted, MouseButton, Point, ScreenSource, WindowInfo } from './driver.ts';
import type { FailureCode, HostMessage, HostRequest, InputOp, Rect } from './protocol.ts';
import type { Desktop } from '../../main/desktop.ts';

const QUIET_MS = 450;

const SPEED = { slow: 2.2, natural: 1, fast: 0.45, instant: 0 } as const;

/** Glide time grows gently with distance, like a hand does. */
export function glideMs(distance: number, speed: keyof typeof SPEED): number {
  if (SPEED[speed] === 0 || distance < 4) return 0;
  return Math.round(Math.min(620, 150 + 14 * Math.sqrt(distance)) * SPEED[speed]);
}

interface Events {
  /** Waiting for the user's hand to come to rest. */
  yield: [boolean];
  takeover: [];
  panic: [];
  crashed: [string];
}

export type Undo = (() => void) & { past?: Point };
export interface ControllerDeps {
  settings: () => Settings;
  desktop: Desktop;
  hostPath: string;
  /** The same in Blood, where there is one. */
  helperPath?: string;
  onGlide: (to: Point, ms: number, label: string) => void;
  onPress: (at: Point, count: number, button: MouseButton) => void;
  /** Which of our windows the question of the desktop belongs to. Without one it may end up behind them. */
  over?: () => string;
  /** Makes our own panel ignore the mouse if it covers a target. Returns an undo, and by which place the mouse has to go so that the desktop notices. */
  stepAside: (points: Point[]) => Promise<Undo>;
  /** Process id of this app, to recognise our own windows. */
  ownPid: number;
  /** The panel may be a program of its own. Its windows count as ours. */
  panelPid?: () => number | undefined;
  /** Where the system asks the user first: what it gave us so that it does not ask every time. */
  token?: { get: () => string; set: (token: string) => void };
  /** Where the system only presses the keys of the user's keyboard, letters that are not on it go through the clipboard. `put` gives back what restores it. */
  clipboard?: { put: (text: string) => Promise<() => Promise<void>> };
}

/** These want Shift for pasting, because Ctrl and V mean something else there. */
const TERMINALS = /term|konsole|ptyxis|kgx|console|kitty|alacritty|foot|wezterm|ghostty|tilix|xterm|terminator|guake|yakuake/i;
/** So long an app gets to fetch what is pasted. */
const PASTE_MS = 300;

/** So long the user may think about a question of the system. */
const THINKING_MS = 130_000;
/** Whoever has just said no is not asked again at once. */
const NO_MS = 4000;

/** Main-process side of the input host: pacing, coordinates and lifecycle. */
export class InputController extends EventEmitter<Events> implements InputPort {
  private host: Helper | null = null;
  private ready: Promise<void> | null = null;
  private seq = 0;
  private readonly waiting = new Map<number, { resolve: (m: Extract<HostMessage, { t: 'result' }>) => void }>();
  private lastUserAt = 0;
  /** When the user last scrolled, which moves what was seen. */
  private scrolledAt = 0;
  private pointer: Point | null = null;
  private lastExternal: string | null = null;
  private zones: Rect[] = [];
  private zoneFocus = false;
  private talkKey = -1;
  /** The app in front fills the screen and lies over our own panel. */
  covered = false;
  private armFault: string | null = null;
  private refused: { at: number; answer: Granted } | null = null;
  private readonly d: ControllerDeps;

  constructor(deps: ControllerDeps) {
    super();
    this.d = deps;
  }

  private start(): Promise<void> {
    if (this.ready) return this.ready;
    const host = startHelper({ job: 'act', path: this.d.helperPath, hostPath: this.d.hostPath, args: [String(this.d.ownPid)], serviceName: 'Input control' });
    this.host = host;
    this.ready = new Promise<void>((resolve, reject) => {
      host.onMessage((message) => {
        const m = message as HostMessage;
        if (m.t === 'ready') resolve();
        this.onMessage(m);
      });
      host.onExit((code) => {
        this.host = null;
        this.ready = null;
        for (const w of this.waiting.values()) w.resolve({ t: 'result', id: 0, ok: false, code: 'failed', message: 'Input control stopped.' });
        this.waiting.clear();
        reject(new Error(`Input control could not start (code ${code}).`));
        this.emit('crashed', `Input control stopped (code ${code}).`);
      });
    });
    this.ready.catch(() => {});
    return this.ready;
  }

  private onMessage(m: HostMessage): void {
    switch (m.t) {
      case 'result':
        this.waiting.get(m.id)?.resolve(m);
        this.waiting.delete(m.id);
        return;
      case 'yield':
        this.lastUserAt = Date.now();
        if (m.scrolled) this.scrolledAt = this.lastUserAt;
        return;
      case 'takeover':
        this.lastUserAt = Date.now();
        this.emit('takeover');
        return;
      case 'panic':
        this.emit('panic');
        return;
      case 'fault':
        this.armFault = m.message;
    }
  }

  private post(m: HostRequest): void {
    this.host?.post(m);
  }

  private async ask<T>(m: Extract<HostRequest, { id: number }> extends infer R ? (R extends { id: number } ? Omit<R, 'id'> : never) : never, timeoutMs: number): Promise<{ ok: true; value: T } | { ok: false; code: FailureCode; message: string; typed?: number }> {
    await this.start();
    const id = ++this.seq;
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        this.waiting.delete(id);
        // An unresponsive host must not keep acting later. Killing it is the safe choice.
        this.host?.kill();
        resolve({ ok: false, code: 'failed', message: 'Input control did not respond and was restarted.' });
      }, timeoutMs);
      this.waiting.set(id, {
        resolve: (r) => {
          clearTimeout(timer);
          resolve(r.ok ? { ok: true, value: r.value as T } : r);
        },
      });
      this.post({ ...m, id } as HostRequest);
    });
  }

  /** Starts the process that will need it soon. */
  prepare(): void {
    void this.start().catch(() => {});
  }

  // ---- InputPort -------------------------------------------------------------

  /** What the desktop lets us do. Only told where that differs. */
  async access(): Promise<Access | null> {
    const r = await this.ask<Access | undefined>({ t: 'access' }, 10_000);
    return r.ok ? r.value ?? null : { way: 'none', ready: false, places: false, why: r.message };
  }

  /** Gets the consent of the system, which may bring up its question if `ask` says so. */
  async connect(ask: boolean): Promise<Granted> {
    if (!this.d.token) return { ok: true };
    if (this.refused && Date.now() - this.refused.at < NO_MS) return this.refused.answer;
    this.refused = null;
    const r = await this.ask<Granted>({ t: 'connect', token: this.d.token.get(), ask, over: ask ? this.d.over?.() ?? '' : '' }, THINKING_MS);
    const answer = r.ok ? r.value : { ok: false, why: r.message };
    if (answer.ok && answer.token) this.d.token.set(answer.token);
    if (!answer.ok && ask) this.refused = { at: Date.now(), answer };
    return answer;
  }

  /** Where the picture of the screen comes from. */
  async screen(ask: boolean): Promise<ScreenSource> {
    const got = await this.connect(ask);
    if (!got.ok) throw new Error(got.why ?? 'Glyphs may not look at the screen yet.');
    const r = await this.ask<ScreenSource>({ t: 'screen' }, 4000);
    if (!r.ok) throw new Error(r.message);
    return r.value;
  }
  /** The picture is closed. */
  blind(): void {
    this.post({ t: 'blind' });
  }

  async arm(): Promise<void> {
    await this.start();
    const got = await this.connect(true);
    if (!got.ok) throw new Error(got.why ?? 'The system did not allow it.');
    this.armFault = null;
    this.post({ t: 'arm' });
    this.post({ t: 'zones', rects: this.zones, focused: this.zoneFocus });
    this.post({ t: 'talk-key', code: this.talkKey });
    // Messages are handled in order, so a reply here means arming succeeded or reported a fault.
    await this.ask<Point>({ t: 'cursor' }, 4000);
    if (this.armFault) throw new Error(this.armFault);
  }

  disarm(): void {
    this.post({ t: 'disarm' });
  }

  sleep(): void {
    this.post({ t: 'sleep' });
    this.pointer = null;
  }

  async perform(op: DesktopOp, label: string, signal: AbortSignal): Promise<OpResult> {
    const scrolled = await this.waitForQuiet(signal);
    if (signal.aborted) return { ok: false, code: 'user', message: 'Interrupted.' };
    if (scrolled) return { ok: false, code: 'user', message: 'The user was scrolling.' };

    if (op.kind === 'type' || op.kind === 'keys') await this.restoreFocus();

    const start = op.kind === 'drag' ? op.from : 'at' in op ? op.at : null;
    if (start) {
      const from = this.pointer ?? this.d.desktop.cursor();
      const ms = glideMs(Math.hypot(start.x - from.x, start.y - from.y), this.d.settings().control.cursorSpeed);
      this.d.onGlide(start, ms, label);
      this.pointer = start;
      const begun = Date.now();
      // The visible cursor travels first; the real one only jumps when it is time to act.
      while (Date.now() - begun < ms) {
        await new Promise((r) => setTimeout(r, Math.min(16, ms)));
        if (signal.aborted || this.lastUserAt > begun) return { ok: false, code: 'user', message: 'Interrupted.' };
      }
    }

    const points = op.kind === 'drag' ? [op.from, op.to] : start ? [start] : [];
    const undo: Undo = points.length ? await this.d.stepAside(points) : () => {};
    try {
      if (undo.past) {
        const r = await this.run(this.toNative({ kind: 'move', at: undo.past }, 0), 8000);
        if (!r.ok) return r;
        // Movements within the same picture count as one, and it would not have left.
        await new Promise((ok) => setTimeout(ok, 70));
      }
      if (op.kind === 'drag') {
        const { cursorSpeed } = this.d.settings().control;
        // It starts and ends gently at any speed, and rests before letting go. So nothing is flung.
        const ms = Math.max(cursorSpeed === 'instant' ? 120 : 250, glideMs(Math.hypot(op.to.x - op.from.x, op.to.y - op.from.y), cursorSpeed));
        this.d.onGlide(op.to, ms + 100, label);
        this.pointer = op.to;
        return await this.run(this.toNative(op, ms), ms + 5000);
      }
      if (op.kind === 'click') this.d.onPress(op.at, op.count, op.button);
      if (op.kind === 'type' && this.d.clipboard) return await this.write(op, signal);
      const budget = op.kind === 'type' ? this.typingMs(op.text) : 8000;
      return await this.run(this.toNative(op, 0), budget);
    } finally {
      undo();
    }
  }

  /** At most. On Wayland most of the time goes into listening for the user. */
  private typingMs(text: string): number {
    return 5000 + text.length * (this.d.settings().control.typingDelayMs + (this.d.clipboard ? 90 : 25));
  }

  /** Types, and pastes what the user's keyboard does not have. */
  private async write(op: Extract<DesktopOp, { kind: 'type' }>, signal: AbortSignal): Promise<OpResult> {
    const asked = await this.ask<string[]>({ t: 'missing', text: op.text }, 4000), missing = asked.ok ? asked.value : [];
    let done = 0;
    for (const p of portions(op.text, missing)) {
      if (signal.aborted) return { ok: false, code: 'user', message: 'Interrupted.', typed: done };
      let r: OpResult;
      if (!p.paste) r = await this.run(this.toNative({ ...op, text: p.text }, 0), this.typingMs(p.text));
      else {
        const front = (await this.windows()).find((w) => w.focused), back = await this.d.clipboard!.put(p.text);
        try {
          await new Promise((ok) => setTimeout(ok, 60));
          r = await this.run({ kind: 'keys', combos: [{ modifiers: TERMINALS.test(`${front?.app} ${front?.name}`) ? ['ctrl', 'shift'] : ['ctrl'], key: 'v' }], delayMs: 45 }, 8000);
          if (r.ok) await new Promise((ok) => setTimeout(ok, PASTE_MS));
        } finally {
          await back().catch(() => {});
        }
      }
      if (!r.ok) return { ...r, typed: done + (r.typed ?? 0) };
      done += [...p.text].length;
    }
    return { ok: true };
  }

  private async run(op: InputOp, timeoutMs: number): Promise<OpResult> {
    const r = await this.ask<unknown>({ t: 'op', op }, timeoutMs);
    return r.ok ? { ok: true } : { ok: false, code: r.code, message: r.message, typed: r.typed };
  }

  private toNative(op: DesktopOp, durationMs: number): InputOp {
    const n = (p: Point): Point => this.d.desktop.toNative(p);
    switch (op.kind) {
      case 'click': return { ...op, at: n(op.at) };
      case 'move': return { kind: 'move', at: n(op.at) };
      case 'scroll': return { ...op, at: n(op.at) };
      case 'drag': return { kind: 'drag', from: n(op.from), to: n(op.to), durationMs };
      case 'type': return { kind: 'type', text: op.text, delayMs: this.d.settings().control.typingDelayMs };
      case 'keys': return { kind: 'keys', combos: op.combos, delayMs: this.d.settings().control.cursorSpeed === 'instant' ? 25 : 45 };
    }
  }

  /** Lets the user's hand finish. Returns true if it scrolled meanwhile: then nothing is where it was. Moving the mouse changes nothing. */
  private async waitForQuiet(signal: AbortSignal): Promise<boolean> {
    if (Date.now() - this.lastUserAt >= QUIET_MS) return false;
    const begun = Date.now() - QUIET_MS;
    this.emit('yield', true);
    while (!signal.aborted && Date.now() - this.lastUserAt < QUIET_MS) await new Promise((r) => setTimeout(r, 60));
    this.emit('yield', false);
    return this.scrolledAt >= begun;
  }

  /** Keystrokes go to the front window. If that is our own panel, give focus back first. */
  private async restoreFocus(): Promise<void> {
    const windows = await this.windows();
    const front = windows.find((w) => w.focused);
    if (front && front.pid !== this.d.ownPid) return;
    const target = windows.find((w) => w.id === this.lastExternal) ?? windows.find((w) => w.pid !== this.d.ownPid && !w.minimized);
    if (target) await this.focusWindow(target.id);
  }

  async focusWindow(id: string): Promise<boolean> {
    const r = await this.ask<boolean>({ t: 'focus', window: id }, 4000);
    return r.ok && r.value;
  }

  // ---- Queries -----------------------------------------------------------------

  /** Open windows front to back, in native coordinates, including our own. */
  async windows(): Promise<WindowInfo[]> {
    const r = await this.ask<WindowInfo[]>({ t: 'windows' }, 4000);
    if (!r.ok) return [];
    const panel = this.d.panelPid?.();
    if (panel) for (const w of r.value) if (w.pid === panel) w.pid = this.d.ownPid;
    const front = r.value.find((w) => w.focused);
    this.covered = Boolean(front?.full && front.pid !== this.d.ownPid);
    if (front && front.pid !== this.d.ownPid) this.lastExternal = front.id;
    return r.value;
  }

  /** Tells the host where our own controls are, so using them is not a takeover. */
  setZones(rects: Rect[], focused: boolean): void {
    this.zones = rects.map((r) => this.d.desktop.rectToNative(r));
    this.zoneFocus = focused;
    this.post({ t: 'zones', rects: this.zones, focused });
  }

  setTalkKey(code: number): void {
    this.talkKey = code;
    this.post({ t: 'talk-key', code });
  }

  dispose(): void {
    this.post({ t: 'sleep' });
    this.host?.kill();
  }
}
