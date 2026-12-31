import { nativeTheme, screen, systemPreferences } from 'electron';
import { spawn, type ChildProcess } from 'node:child_process';
import koffi from 'koffi';
import type { Settings } from '../shared/settings.ts';
import { clock, type AppState } from '../shared/state.ts';
import { talkKey, talkKeyName } from '../shared/talk.ts';
import type { Point } from '../services/input/driver.ts';
import type { Undo } from '../services/input/controller.ts';
import type { Rect } from '../services/input/protocol.ts';

/** Scanners sometimes hold back a program they do not know. */
const START_MS = 8000;
/** How often it has to show that it is alive, and how many times in a row it may fail to. */
const PULSE_MS = 3000, MISSES = 4;
/** So long it may take to step aside. After that a click would land on it. */
const ASIDE_MS = 600;
/** It ends with this when somebody has the screen read to them, because it is drawn and says nothing. */
const READER = 3;
/** One that ends this often within a minute is given up. */
const TOO_OFTEN = 3;

export interface PanelHooks {
  state: () => AppState;
  settings: () => Settings;
  /** The same calls the app's own windows make. */
  call: (channel: string, args: unknown[]) => void;
  /** A file as it is, or why it could not be read. */
  onFile: (name: string, kind: string, data: string) => void;
  onFiles: (count: number) => void;
  onLayout: (rects: Rect[], focused: boolean) => void;
  onGlass: (glass: boolean) => void;
  /** It does not work here, so another panel has to. */
  onEnd: (why: string) => void;
}

/** Only what the panel shows. The rest is nobody's business there, and would only cost time. */
export function forPanel(s: AppState, now = Date.now()): object {
  const { status, done, total, error, until, models, model } = s.claude, u = s.update;
  return {
    phase: s.phase, status: s.status, files: s.files, plan: s.plan, approval: s.approval, question: s.question, task: s.task && { steps: s.task.steps },
    messages: s.messages.map(({ id, role, text, files, fix }) => ({ id, role, text, files, fix })),
    voice: { status: s.voice.status, speaking: s.voice.speaking, caption: s.voice.caption },
    claude: { status, done, total, error, limit: until > now ? clock(until, now) : '', models: models.map((m) => ({ id: m.id, name: m.name, older: m.older })), model },
    update: { status: u.status, next: u.next, done: u.done, total: u.total, error: u.error },
  };
}

/** Windows only lets a program take the keyboard when the one that has it agrees. */
let allow: ((pid: number) => boolean) | null = null;
export function letForward(pid: number | undefined): void {
  allow ??= koffi.load('user32.dll').func('bool __stdcall AllowSetForegroundWindow(uint32_t pid)') as unknown as (pid: number) => boolean;
  if (pid) allow(pid);
}

/**
 * The panel as a program of its own, written in Rust (rust/panel). It draws itself, so there is
 * no browser page for it. It is told what to show and says what was pressed, in lines of JSON.
 */
export class RustPanel {
  private child: ChildProcess | null = null;
  private isReady = false;
  private stopped = false;
  private on = false;
  private front = false;
  private boxes: Rect[] = [];
  private aside = 0;
  private stepped: (() => void)[] = [];
  private answers: ((v: unknown) => void)[] = [];
  private misses = 0;
  private ended: number[] = [];
  private told = '';
  private due: NodeJS.Immediate | null = null;
  private timer: NodeJS.Timeout | undefined;
  private readonly pulse: NodeJS.Timeout;
  private readonly path: string;
  private readonly d: PanelHooks;
  private ok: () => void = () => {};
  readonly ready: Promise<void> = new Promise((r) => { this.ok = r; });
  hasGlass = false;
  onVisible: () => void = () => {};

  constructor(path: string, d: PanelHooks) {
    this.path = path;
    this.d = d;
    this.pulse = setInterval(() => this.beat(), PULSE_MS);
    this.start();
  }

  get pid(): number | undefined {
    return this.child?.pid;
  }
  get visible(): boolean {
    return this.on;
  }
  get focused(): boolean {
    return this.on && this.front;
  }
  /** Where it is, in desktop coordinates. */
  get rects(): Rect[] {
    return this.on ? this.boxes : [];
  }

  // ---- The program ---------------------------------------------------------------------
  private start(): void {
    this.isReady = false;
    [this.front, this.boxes, this.told, this.misses] = [false, [], '', 0];
    let p: ChildProcess;
    try {
      p = spawn(this.path, [], { stdio: ['pipe', 'pipe', 'inherit'] });
    } catch (err) {
      // A damaged file, or one that a scanner holds, is refused on the spot.
      return this.giveUp(err instanceof Error ? err.message : String(err));
    }
    this.child = p;
    let over = false, rest = '';
    const end = (code: number | null, why = `ended (${code})`): void => {
      if (over) return;
      over = true;
      clearTimeout(this.timer);
      for (const f of this.stepped.splice(0)) f();
      for (const f of this.answers.splice(0)) f(undefined);
      if (this.stopped) return;
      if (code === READER) return this.giveUp('a screen reader is on');
      if (!this.isReady) return this.giveUp(why);
      console.error(`panel: ${why}`);
      this.ended = [...this.ended.filter((t) => Date.now() - t < 60_000), Date.now()];
      if (this.ended.length > TOO_OFTEN) return this.giveUp('it ended too often');
      this.start();
      this.report();
    };
    this.timer = setTimeout(() => {
      end(null, 'did not start in time');
      p.kill();
    }, START_MS);
    p.on('error', (err) => end(null, err.message));
    p.once('exit', (code) => end(code));
    // Its end is told above.
    p.stdin!.on('error', () => {});
    p.stdout!.setEncoding('utf8').on('data', (chunk: string) => {
      if (over) return;
      const lines = (rest + chunk).split('\n');
      rest = lines.pop()!;
      for (const l of lines) this.hear(l);
    });
    this.look();
    this.protect(!this.d.settings().privacy.visibleInRecordings);
    this.send();
    if (this.on) this.tell({ shown: true });
    if (this.aside) this.tell({ aside: true });
  }

  private giveUp(why: string): void {
    if (this.stopped) return;
    this.stop();
    this.d.onEnd(why);
  }

  stop(): void {
    this.stopped = true;
    clearInterval(this.pulse);
    clearTimeout(this.timer);
    if (this.due) clearImmediate(this.due);
    const p = this.child;
    if (!p || p.exitCode !== null) return;
    // It ends by itself when nobody talks to it anymore.
    p.stdin?.end();
    setTimeout(() => p.kill(), 700).unref();
  }

  private beat(): void {
    if (!this.isReady) return;
    if (++this.misses > MISSES) {
      this.misses = 0;
      this.child?.kill();
    } else this.tell({ ping: 1 });
  }

  private tell(m: object): void {
    // Half a letter, as a cut text may end with, is not valid there.
    if (this.child?.stdin?.writable) this.child.stdin.write(`${JSON.stringify(m, (_, v: unknown) => (typeof v === 'string' ? v.toWellFormed() : v))}\n`);
  }

  private hear(line: string): void {
    let what: string, args: unknown[];
    try {
      const m = JSON.parse(line) as { do: string; with: unknown[] };
      [what, args] = [String(m.do), Array.isArray(m.with) ? m.with : []];
    } catch {
      return;
    }
    switch (what) {
      case 'ready':
        this.isReady = true;
        clearTimeout(this.timer);
        this.hasGlass = args[0] === true;
        this.d.onGlass(this.hasGlass);
        this.ok();
        return;
      case 'at': {
        const [boxes, front] = args as [number[][], boolean];
        this.boxes = boxes.map(([x, y, width, height]) => screen.screenToDipRect(null, { x: x!, y: y!, width: width!, height: height! }));
        this.front = front === true;
        return this.report();
      }
      case 'pong':
        this.misses = 0;
        return;
      case 'aside':
        return this.stepped.shift()?.();
      case 'protect':
        // Whoever records the screen would see it, and the user was promised otherwise.
        if (args[0] === true && args[1] !== true) this.giveUp('it could not be kept out of recordings');
        return;
      case 'test':
        return this.answers.shift()?.(args[0]);
      case 'files:raw':
        return this.d.onFile(String(args[0]), String(args[1]), String(args[2] ?? ''));
      case 'files:end':
        return this.d.onFiles(Number(args[0]) || 0);
      default:
        this.d.call(what, args);
    }
  }

  private report(): void {
    this.d.onLayout(this.rects, this.focused);
  }

  // ---- What it shows ----------------------------------------------------------------------
  /** Many things change at once, so it hears about them together. */
  state(): void {
    this.due ??= setImmediate(() => this.send());
  }

  private send(): void {
    this.due = null;
    const now = JSON.stringify(forPanel(this.d.state()));
    if (now === this.told || this.stopped) return;
    this.told = now;
    this.tell({ state: JSON.parse(now) as object });
  }

  look(): void {
    const s = this.d.settings();
    this.tell({ look: {
      dark: nativeTheme.shouldUseDarkColors, ink: s.ink, key: talkKeyName(talkKey(s.voice.key, false), false),
      still: s.motion === 'off' || (s.motion === 'system' && systemPreferences.getAnimationSettings().prefersReducedMotion),
      solid: nativeTheme.prefersReducedTransparency || nativeTheme.shouldUseHighContrastColors,
    } });
  }

  level(v: number): void {
    if (this.on) this.tell({ level: v });
  }

  protect(on: boolean): void {
    this.tell({ protect: on });
  }

  // ---- Coming and going ------------------------------------------------------------------------
  show(focus: boolean): void {
    const arriving = !this.on;
    this.on = true;
    if (focus) letForward(this.pid);
    this.tell({ shown: true, focus });
    if (arriving) this.onVisible();
  }

  hide(): void {
    if (!this.on) return;
    [this.on, this.front] = [false, false];
    this.tell({ shown: false });
    this.report();
    this.onVisible();
  }

  /** Fades for one action of the agent, and lets it through. See PanelWindow.stepAside. */
  async stepAside(points: Point[]): Promise<Undo> {
    const hit = points.some((p) => this.rects.some((r) => p.x >= r.x - 4 && p.y >= r.y - 4 && p.x <= r.x + r.width + 4 && p.y <= r.y + r.height + 4));
    if (!hit) return () => {};
    this.aside++;
    const child = this.child;
    await new Promise<void>((done) => {
      const late = setTimeout(() => {
        // It would take the click, so it has to go. It is back a moment later.
        child?.kill();
        done();
      }, ASIDE_MS);
      this.stepped.push(() => { clearTimeout(late); done(); });
      this.tell({ aside: true });
    });
    return () => {
      setTimeout(() => {
        if (!--this.aside) this.tell({ aside: false });
      }, 220);
    };
  }

  /** For the app's own tests: where something is, what it says, or to press something. */
  ask<T>(...test: string[]): Promise<T> {
    return new Promise((r) => {
      this.answers.push(r as (v: unknown) => void);
      this.tell({ test });
    });
  }
}
