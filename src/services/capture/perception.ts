import { desktopCapturer, type Display } from 'electron';
import type { Settings } from '../../shared/settings.ts';
import type { AppState } from '../../shared/state.ts';
import type { Desktop } from '../../main/desktop.ts';
import type { Observation, Perception } from '../agent/ports.ts';
import type { Point, WindowInfo } from '../input/driver.ts';
import type { InputController } from '../input/controller.ts';
import type { Rect } from '../input/protocol.ts';
import type { UiElement, UiSnapshot } from '../ui-tree/types.ts';
import type { UiTreeService } from '../ui-tree/service.ts';
import { isHiddenApp, OWN } from './hidden.ts';
import type { CaptureCalls, GrabResult } from './protocol.ts';
import type { Settling } from './rest.ts';
import { isCoarse, viewOf } from './view.ts';

const MAX_ELEMENTS = 110;
/** Squeezed harder, small print would blur, and that is what Claude reads. */
const QUALITY = 0.92;
/** So long Claude waits for the names of the controls, where it may not be able to read them in the picture. */
const NAMES_MS = 150;
/** So long after a glance the task has to begin, or the picture is closed again. */
const GLANCE_MS = 30_000;

const dataUrl = (g: GrabResult): string => `data:image/jpeg;base64,${Buffer.from(g.jpeg).toString('base64')}`;
/** A desktop rectangle as fractions of a screen. */
const fraction = (r: Rect, screen: Rect): Rect =>
  ({ x: (r.x - screen.x) / screen.width, y: (r.y - screen.y) / screen.height, width: r.width / screen.width, height: r.height / screen.height });

export interface PerceptionDeps {
  settings: () => Settings;
  desktop: Desktop;
  input: InputController;
  uiTree: UiTreeService;
  /** Opens (or reuses) the hidden capture window. */
  worker: () => Promise<CaptureCalls>;
  /** Whether the worker finds the screen by its place, so that nothing has to be chosen among the sources that Electron lists. */
  direct: () => boolean;
  /** The reader of the controls has to be told which window is meant. */
  tellWindow?: boolean;
  onWatching: (w: AppState['watching']) => void;
  ownPid: number;
  /** Where the picture cannot be taken without our own panel: whether it is in the way there, and how to make it vanish for a moment. Gives back what brings it back. */
  cover?: { on: (b: Rect) => boolean; lift: () => Promise<() => void> };
}

/** Combines the picture, the window list and the control tree into one observation. */
export class PerceptionService implements Perception {
  private readonly d: PerceptionDeps;
  private display: Display | null = null;
  private pinned: string | null = null;
  private elementSeq = 0;
  /** A task is going on. */
  private busy = false;
  /** The picture that is being opened, so that nobody opens it a second time. */
  private opening: { id: number; done: Promise<CaptureCalls> } | null = null;
  /** Counts up when it is closed, so that one that was still being opened is closed as well. */
  private closed = 0;
  private glancing: NodeJS.Timeout | undefined;
  /** The answer only changes with the screens. */
  private sources: { key: string; list: ReturnType<typeof desktopCapturer.getSources> } | null = null;

  constructor(deps: PerceptionDeps) {
    this.d = deps;
  }

  /** A task is going on, so the user expects questions. */
  get working(): boolean {
    return this.busy;
  }

  /** Gets everything ready while the user is still typing or speaking. Nothing is watched yet. */
  prepare(): void {
    this.d.uiTree.start();
    void this.d.worker().catch(() => {});
  }

  /**
   * Opens the picture while the user is still telling what to do, so that the first look takes no time.
   * It stays on this computer. Nobody sees it before a task begins, and without one it is closed again.
   */
  glance(on: boolean): void {
    clearTimeout(this.glancing);
    if (this.busy) return;
    if (!on) return this.close();
    this.glancing = setTimeout(() => this.glance(false), GLANCE_MS);
    this.glancing.unref();
    const { closed } = this;
    void this.frontWindow().then((front) => {
      if (!this.busy && closed === this.closed) return this.watch(this.pick(front, this.d.desktop.displays()));
    }).catch(() => {});
  }

  /** The window that takes the pictures has crashed. */
  gone(): void {
    this.closed++;
    this.opening = this.display = null;
    this.d.onWatching({ active: false, screen: '' });
  }

  /** Holds up the whole app for almost half a second, so this is done while nobody is waiting for anything. */
  findScreens(): void {
    if (!this.d.direct()) void this.screens().catch(() => {});
  }

  private screens(): ReturnType<typeof desktopCapturer.getSources> {
    const key = this.d.desktop.displays().map((d) => [d.id, d.scaleFactor, ...Object.values(d.bounds)].join()).join(';');
    if (this.sources?.key !== key) {
      const list = desktopCapturer.getSources({ types: ['screen'], thumbnailSize: { width: 0, height: 0 } });
      this.sources = { key, list };
      list.then((l) => { if (!l.length) this.sources = null; }, () => { this.sources = null; });
    }
    return this.sources!.list;
  }

  async start(): Promise<void> {
    this.busy = true;
    clearTimeout(this.glancing);
    this.pinned = null;
    this.elementSeq = 0;
    this.d.uiTree.start();
    // The stream itself opens on the first observation, when the right screen is known.
  }

  stop(): void {
    this.busy = false;
    this.close();
    this.d.uiTree.stop();
  }

  private close(): void {
    const had = this.display;
    this.closed++;
    this.opening = this.display = null;
    if (had) void this.d.worker().then((w) => w.stop()).catch(() => {});
    this.d.onWatching({ active: false, screen: '' });
  }

  private pick(front: WindowInfo | null, displays: Display[]): Display {
    const chosen = this.pinned ?? this.d.settings().capture.display;
    const fixed = displays.find((d) => String(d.id) === chosen);
    if (fixed) return fixed;
    if (front && !front.loose) {
      const r = this.d.desktop.rectFromNative(front.bounds);
      return this.d.desktop.displayAt({ x: r.x + r.width / 2, y: r.y + r.height / 2 });
    }
    return this.d.desktop.displayAt(this.d.desktop.cursor());
  }

  private watch(display: Display): Promise<CaptureCalls> {
    if (this.opening?.id === display.id) return this.opening.done;
    if (this.display?.id === display.id && !this.opening) return this.d.worker();
    const before = this.opening?.done, done = (before ? before.catch(() => {}) : Promise.resolve()).then(() => this.open(display)).finally(() => {
      if (this.opening?.done === done) this.opening = null;
    });
    this.opening = { id: display.id, done };
    return done;
  }

  private async open(display: Display): Promise<CaptureCalls> {
    const { closed } = this, worker = await this.d.worker(), direct = this.d.direct(), sources = direct ? [] : await this.screens();
    const all = this.d.desktop.displays();
    const source = sources.find((s) => s.display_id === String(display.id)) ?? (all.length === 1 ? sources[0] : undefined);
    if (!source && !direct) {
      this.sources = null;
      throw new Error('This screen cannot be captured. Allow screen recording for this app in your system settings.');
    }
    try {
      await worker.start({
        sourceId: source?.id ?? '', area: this.d.desktop.rectToNative(display.bounds),
        rate: this.d.settings().capture.rate,
        width: Math.round(display.size.width * display.scaleFactor),
        height: Math.round(display.size.height * display.scaleFactor),
      });
    } catch (err) {
      this.sources = null; // Asked again next time, in case it was out of date.
      // The program for it does not work here. Then the hidden page does it.
      if (direct && !this.d.direct()) return this.open(display);
      throw err;
    }
    if (closed !== this.closed) {
      // Unless somebody else has opened it since, nobody wants it anymore.
      if (!this.opening && !this.display) await worker.stop();
      throw new Error('The picture was closed again.');
    }
    this.display = display;
    this.d.onWatching({ active: true, screen: this.d.desktop.label(display) });
    return worker;
  }

  async observe(o: { frame: { width: number; height: number }; screen?: number; behind?: boolean; passing?: boolean }, signal: AbortSignal): Promise<Observation> {
    const settings = this.d.settings();
    const displays = this.d.desktop.displays();
    if (o.screen && settings.capture.display === 'auto') {
      const d = displays[o.screen - 1];
      if (d) this.pinned = String(d.id);
    }

    const windows = await this.d.input.windows();
    const all = windows.filter((w) => w.pid !== this.d.ownPid);
    const front = all.find((w) => w.focused) ?? all.find((w) => !w.minimized) ?? null;
    const display = this.pick(front, displays);
    const worker = await this.watch(display);
    signal.throwIfAborted();

    const b = display.bounds;
    const { hide, names } = this.masks(all, b);
    const lower = o.behind && this.d.cover?.on(b) ? await this.d.cover.lift() : null;
    if (!lower && this.d.cover?.on(b)) names.push(OWN);
    // When something has the keyboard that is not in the list, such as an open menu of the system, it could be anywhere.
    const around = front && !front.loose && windows.some((w) => w.focused) ? this.d.desktop.rectFromNative(front.bounds) : null;
    const view = viewOf(b, around, o.frame);
    const nothing = { elements: [], truncated: false }, reading = o.passing ? null : this.tree(front).catch(() => nothing);
    const full = await worker.grab({ quality: QUALITY, hide, frame: o.frame, region: fraction(view, b), passing: o.passing }).finally(() => lower?.());
    signal.throwIfAborted();
    const seen: Observation = { ...this.scene(nothing, all, front, display, MAX_ELEMENTS), view, image: { width: full.width, height: full.height }, images: [dataUrl(full)], hidden: names };
    if (!reading) return seen;
    // A large page takes a fifth of a second to read. They are needed for the first click, and that takes Claude longer.
    seen.ready = reading.then((tree) => {
      const { elements, truncated } = this.scene(tree, all, front, display, MAX_ELEMENTS);
      for (const [id, e] of elements) seen.elements.set(id, e);
      seen.truncated = truncated;
    });
    if (isCoarse(view, seen.image)) await Promise.race([seen.ready, new Promise((r) => setTimeout(r, NAMES_MS))]);
    signal.throwIfAborted();
    return seen;
  }

  async controls(signal: AbortSignal): Promise<Observation> {
    const all = (await this.d.input.windows()).filter((w) => w.pid !== this.d.ownPid);
    const front = all.find((w) => w.focused) ?? all.find((w) => !w.minimized) ?? null;
    const display = this.pick(front, this.d.desktop.displays()), tree = await this.tree(front);
    signal.throwIfAborted();
    return { ...this.scene(tree, all, front, display, Infinity), view: display.bounds, image: { width: 0, height: 0 }, images: [], hidden: [] };
  }

  private async tree(front: WindowInfo | null): Promise<UiSnapshot> {
    const { capture, privacy } = this.d.settings();
    return capture.readControls && front && !front.protected && !isHiddenApp(front, privacy.hiddenApps) ? this.d.uiTree.read(front, 400) : { elements: [], truncated: false };
  }

  /** What is on the screen besides the picture. */
  private scene(tree: UiSnapshot, all: WindowInfo[], front: WindowInfo | null, display: Display, most: number): Omit<Observation, 'view' | 'image' | 'images' | 'hidden'> {
    const { hiddenApps } = this.d.settings().privacy, displays = this.d.desktop.displays(), b = display.bounds;
    const elements = new Map<string, UiElement>();
    let dropped = false;
    for (const e of tree.elements) {
      const bounds = this.d.desktop.rectFromNative(e.bounds);
      const cx = bounds.x + bounds.width / 2, cy = bounds.y + bounds.height / 2;
      if (cx < b.x || cy < b.y || cx > b.x + b.width || cy > b.y + b.height) continue;
      if (elements.size >= most) {
        dropped = true;
        break;
      }
      elements.set(`e${++this.elementSeq}`, { ...e, bounds });
    }

    return {
      screen: { id: String(display.id), index: displays.findIndex((d) => d.id === display.id) + 1, count: displays.length, label: this.d.desktop.label(display), bounds: b },
      elements,
      truncated: tree.truncated || dropped,
      windows: new Map(all.map((w, i) => [`w${i + 1}`, isHiddenApp(w, hiddenApps) ? { ...w, title: 'Private' } : w])),
      front,
    };
  }

  /** Where the windows of private apps are, to be painted over. */
  private masks(windows: WindowInfo[], b: Rect): { hide: Rect[]; names: string[] } {
    const names = new Set<string>();
    const hide: Rect[] = [];
    for (const w of windows) {
      const name = isHiddenApp(w, this.d.settings().privacy.hiddenApps);
      if (!name || w.minimized) continue;
      names.add(name);
      hide.push(fraction(this.d.desktop.rectFromNative(w.bounds), b));
    }
    return { hide, names: [...names] };
  }

  async settle(o: Settling, signal: AbortSignal): Promise<boolean> {
    // Something was opened before the first look.
    const worker = this.display ? await this.d.worker() : await this.watch(this.pick(await this.frontWindow(), this.d.desktop.displays()));
    if (signal.aborted) return false;
    return worker.settle(o).catch(() => true);
  }

  async drift(at: Point): Promise<number> {
    if (!this.display) return 0;
    const b = this.display.bounds;
    return (await this.d.worker()).drift({ fx: (at.x - b.x) / b.width, fy: (at.y - b.y) / b.height }).catch(() => 0);
  }

  private fromNative(e: UiElement | null): UiElement | null {
    return e && { ...e, bounds: this.d.desktop.rectFromNative(e.bounds), ...(e.within && { within: this.fromNative(e.within)! }) };
  }

  async controlAt(at: Point): Promise<UiElement | null> {
    const p = this.d.desktop.toNative(at);
    let window: WindowInfo | undefined;
    if (this.d.tellWindow) {
      window = (await this.d.input.windows()).find(({ pid, minimized, loose, bounds: b }) => pid !== this.d.ownPid && !minimized && !loose && p.x >= b.x && p.y >= b.y && p.x < b.x + b.width && p.y < b.y + b.height);
      if (!window) return null;
    }
    return this.fromNative(await this.d.uiTree.at(p.x, p.y, window));
  }

  async focusedControl(): Promise<UiElement | null> {
    return this.fromNative(await this.d.uiTree.focused((this.d.tellWindow && await this.frontWindow()) || undefined));
  }

  async frontWindow(): Promise<WindowInfo | null> {
    const windows = await this.d.input.windows();
    return windows.find((w) => w.focused && w.pid !== this.d.ownPid) ?? windows.find((w) => w.pid !== this.d.ownPid && !w.minimized) ?? null;
  }
}
