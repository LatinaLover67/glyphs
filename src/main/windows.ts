import { app, BrowserWindow, nativeTheme, screen } from 'electron';
import type { Settings } from '../shared/settings.ts';
import type { OverlayEvent } from '../shared/state.ts';
import { APP_NAME } from '../shared/brand.ts';
import type { Point } from '../services/input/driver.ts';
import type { Undo } from '../services/input/controller.ts';
import type { Rect } from '../services/input/protocol.ts';
import type { OverlayPort } from '../services/agent/ports.ts';
import type { Desktop } from './desktop.ts';
import { createGlass, type Glass } from './glass.ts';
import { isWayland } from '../services/native/x11.ts';
import { bare, clicksOnly, frameToo, letThrough, seeThrough, swallows } from './linux.ts';
import { plainInHypr } from './wayland/hypr.ts';
import { placeInSway } from './wayland/sway.ts';

export const ORIGIN = 'app://glyphs';

export type Role = 'panel' | 'overlay' | 'settings' | 'capture' | 'voice' | 'reader';
/** Hidden pages that do one job for the app. */
export type WorkerRole = 'capture' | 'voice' | 'reader';

export interface WindowPaths {
  uiPreload: string;
  workerPreload: string;
}

/** Knows which web contents belongs to which part of the app; IPC checks against it. */
export class Roles {
  private readonly map = new Map<number, Role>();

  register(win: BrowserWindow, role: Role): void {
    const { id } = win.webContents;
    this.map.set(id, role);
    win.once('closed', () => this.map.delete(id));
  }

  of(contentsId: number): Role | undefined {
    return this.map.get(contentsId);
  }
}

function create(paths: WindowPaths, roles: Roles, role: Role, options: Electron.BrowserWindowConstructorOptions, hash = ''): BrowserWindow {
  const worker = role === 'capture' || role === 'voice' || role === 'reader';
  const win = new BrowserWindow({
    show: false,
    ...options,
    webPreferences: {
      preload: worker ? paths.workerPreload : paths.uiPreload,
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
      backgroundThrottling: false,
      spellcheck: false,
      // The voice window records and speaks without ever being clicked.
      ...(role === 'voice' && { autoplayPolicy: 'no-user-gesture-required' as const }),
    },
  });
  roles.register(win, role);
  void win.loadURL(`${ORIGIN}/${role}.html${hash && `#${encodeURIComponent(hash)}`}`);
  return win;
}

export function createWorkerWindow(paths: WindowPaths, roles: Roles, role: WorkerRole): BrowserWindow {
  return create(paths, roles, role, { width: 320, height: 200, skipTaskbar: true });
}

const PANEL = { width: 508, height: 680, margin: 14 };
/** A little longer than the "leave" animation in panel.css. */
const LEAVE_MS = 150;
/** How often it is checked whether the mouse is on the panel. */
const WATCH_MS = 25;
/** Desktops that put windows side by side leave this kind alone, and so do all others. */
const TILING = process.platform === 'linux' && (Boolean(process.env.SWAYSOCK || process.env.HYPRLAND_INSTANCE_SIGNATURE || process.env.I3SOCK || process.env.NIRI_SOCKET) || /river|bspwm|awesome|qtile|xmonad|dwm/i.test(process.env.XDG_CURRENT_DESKTOP ?? ''));
const kind = process.platform === 'darwin' ? { type: 'panel' as const } : TILING ? { type: 'toolbar' as const } : {};
/** The window for the drawings. On Wayland anything but a message would be given the keyboard as soon as it appears. */
const drawn = process.platform === 'linux' && isWayland() ? { type: 'notification' as const } : kind;
/** How often the page has to show that it is alive, and how many times in a row it may fail to. */
const PULSE_MS = 3000, MISSES = 4;

/** After so long without a task the windows for the drawings are closed. */
const UNUSED_MS = 90_000;

/** When a window comes back, some window managers on Linux put a new frame around it that takes every click. So it is told again. */
const AGAIN_MS = [60, 300, 1000], AGAIN_TICKS = 4;
/** The corners of the panel, as in panel.css. */
const CORNER = 27;

/** A box with round corners, put together from rows, for windows that cannot be see-through. */
export function rounded(r: Rect, radius = CORNER): Rect[] {
  const x = Math.floor(r.x), y = Math.floor(r.y), width = Math.ceil(r.width), height = Math.ceil(r.height), round = Math.min(radius, width >> 1, height >> 1);
  const rows = Array.from({ length: round }, (_, i) => Math.ceil(round - Math.sqrt(round ** 2 - (round - i - 0.5) ** 2)));
  return [
    ...rows.flatMap((off, i) => [y + i, y + height - 1 - i].map((at) => ({ x: x + off, y: at, width: width - 2 * off, height: 1 }))),
    { x, y: y + round, width, height: height - 2 * round },
  ].filter((p) => p.width > 0 && p.height > 0);
}

/**
 * The floating assistant. The window is larger than what is drawn and lets the
 * mouse through everywhere except over visible controls, which avoids resizing
 * a transparent window (it flickers on Windows).
 */
export class PanelWindow {
  readonly win: BrowserWindow;
  private solid: Rect[] = [];
  /** Clicks go to what is behind. */
  private through = true;
  private ticks = 0;
  /** On Wayland: it says where it takes clicks, and what it said last. */
  private readonly byShape: boolean;
  private shape = '';
  private dragging = false;
  private watch: NodeJS.Timeout | null = null;
  private aside = 0;
  private held: Point = { x: 0, y: 0 };
  private leaving: ReturnType<typeof setTimeout> | null = null;
  /** Where it is, on a desktop that does not listen to windows. */
  private at: Point | null = null;
  private readonly home: Point;
  private readonly glass: Glass | null;
  private readonly onLayout: (rects: Rect[], focused: boolean) => void;
  /** It came or went, however that happened. */
  onVisible: () => void = () => {};

  constructor(paths: WindowPaths, roles: Roles, settings: Settings, onLayout: (rects: Rect[], focused: boolean) => void) {
    this.onLayout = onLayout;
    const area = screen.getPrimaryDisplay().workArea;
    this.home = { x: Math.round(area.x + (area.width - PANEL.width) / 2), y: area.y + area.height - PANEL.height - PANEL.margin };
    this.win = create(paths, roles, 'panel', {
      title: APP_NAME,
      width: PANEL.width,
      height: PANEL.height,
      ...this.home,
      frame: false, transparent: true, hasShadow: false, resizable: false, maximizable: false, minimizable: false, fullscreenable: false,
      skipTaskbar: true, alwaysOnTop: true,
      ...kind,
    });
    this.win.setAlwaysOnTop(true, 'screen-saver', 2);
    this.win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
    this.win.setContentProtection(!settings.privacy.visibleInRecordings);
    this.ready = new Promise((r) => { this.win.once('ready-to-show', () => r()); });
    this.byShape = clicksOnly(this.win, []);
    this.win.setIgnoreMouseEvents(!this.byShape && !bare());
    this.glass = createGlass(this.win);
    this.revive();
    this.win.on('focus', () => this.report());
    this.win.on('blur', () => this.report());
    this.win.on('moved', () => this.report());
    // Alt+F4 only puts it away. Once closed for good, it could never be shown again.
    let quitting = false;
    app.once('before-quit', () => { quitting = true; });
    this.win.on('close', (e) => {
      if (quitting) return;
      e.preventDefault();
      this.hide();
    });
  }

  /** It can be shown now. */
  readonly ready: Promise<void>;
  /** The user wants to see it now. */
  onFront: (() => void) | null = null;

  get focused(): boolean {
    return !this.win.isDestroyed() && this.win.isFocused();
  }

  get hasGlass(): boolean {
    return this.glass !== null;
  }

  get visible(): boolean {
    return !this.win.isDestroyed() && this.win.isVisible() && !this.leaving;
  }

  /** Visible control areas in desktop coordinates. */
  get rects(): Rect[] {
    if (!this.visible) return [];
    const b = this.bounds;
    return this.solid.map((r) => ({ x: b.x + r.x, y: b.y + r.y, width: r.width, height: r.height }));
  }

  private get bounds(): Rect {
    return { ...this.win.getBounds(), ...this.at };
  }

  private report(): void {
    if (!this.win.isDestroyed()) this.onLayout(this.rects, this.focused);
  }

  setLayout(solid: Rect[], glass: Rect & { radius: number; opacity: number }): void {
    this.solid = solid;
    this.glass?.shape(glass, glass.radius, glass.opacity);
    // Where nothing can be see-through, the window itself is cut to what is drawn on it.
    if (!seeThrough()) this.win.setShape(solid.flatMap((r) => rounded(r)));
    // It grows upwards. Near the top of the screen it has to come down for that.
    const b = this.bounds;
    if (b.y + Math.min(...solid.map((r) => r.y)) < screen.getDisplayMatching(b).workArea.y) this.move(0, 0);
    this.report();
  }

  /**
   * Takes clicks where something is drawn, and lets them through elsewhere. The
   * mouse is asked for its place again and again. Being told about its movements
   * would be cheaper, but Windows stops telling, for good and without a word,
   * once the app was busy for too long, and then nothing could be clicked anymore.
   */
  private readonly aim = (): void => {
    if (this.win.isDestroyed()) return this.rest();
    if (this.byShape) {
      const { scaleFactor } = screen.getDisplayMatching(this.win.getBounds());
      const boxes = this.aside || !this.visible ? [] : this.solid.map((r) => ({ x: r.x * scaleFactor, y: r.y * scaleFactor, width: r.width * scaleFactor, height: r.height * scaleFactor }));
      const now = JSON.stringify(boxes);
      // Now and then again, because the window may have been given another shape in the meantime.
      if (now === this.shape && ++this.ticks % 12) return;
      this.shape = now;
      clicksOnly(this.win, boxes);
      return;
    }
    if (bare()) return;
    const { x, y } = screen.getCursorScreenPoint();
    // A quick hand gets ahead of the panel while dragging it.
    const over = !this.aside && this.visible && (this.dragging || this.rects.some((r) => x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height));
    if (over !== this.through) {
      if (process.platform === 'linux' && ++this.ticks % AGAIN_TICKS === 0) frameToo(this.win, this.through);
      return;
    }
    this.through = !over;
    letThrough(this.win, this.through);
  };

  private rest(): void {
    if (this.watch) clearInterval(this.watch);
    this.watch = null;
  }

  /** A page that broke down or hangs is loaded anew. It loses nothing: what it shows is kept here. */
  private revive(): void {
    const page = this.win.webContents;
    let last = 0;
    page.on('render-process-gone', (_e, { reason }) => {
      if (reason === 'clean-exit' || this.win.isDestroyed()) return;
      this.dragging = false;
      // One that breaks down right away is not worth hurrying for.
      setTimeout(() => { if (!this.win.isDestroyed()) page.reload(); }, Date.now() - last < 5000 ? 5000 : 0);
      last = Date.now();
    });
    // Electron reports a hanging page only for some windows, and not for this one.
    let misses = 0;
    page.on('did-start-loading', () => { misses = 0; });
    const pulse = setInterval(() => {
      if (this.win.isDestroyed()) return clearInterval(pulse);
      if (page.isCrashed() || page.isLoading()) return;
      if (++misses > MISSES) {
        misses = 0;
        page.forcefullyCrashRenderer();
      } else page.executeJavaScript('0').then(() => { misses = 0; }, () => {});
    }, PULSE_MS);
  }

  /**
   * The agent cannot see this panel, so it may aim at something underneath it.
   * For the length of that one action the panel fades and lets clicks through,
   * which also guarantees that the agent can never press its own buttons.
   */
  async stepAside(points: Point[]): Promise<Undo> {
    if (swallows()) return this.makeWay(points);
    const hit = points.some((p) => this.rects.some((r) => p.x >= r.x - 4 && p.y >= r.y - 4 && p.x <= r.x + r.width + 4 && p.y <= r.y + r.height + 4));
    if (!hit) return () => {};
    this.aside++;
    this.aim();
    this.win.setOpacity(0.25);
    const gnome = /GNOME/i.test(process.env.XDG_CURRENT_DESKTOP ?? '');
    // On Wayland it takes a detour through XWayland, and GNOME only looks again with its next picture.
    await new Promise((r) => setTimeout(r, !isWayland() ? 40 : gnome ? 250 : 90));
    const undo: Undo = () => {
      setTimeout(() => {
        if (--this.aside || this.win.isDestroyed()) return;
        this.win.setOpacity(1);
        this.aim();
      }, 220);
    };
    // While the mouse stays over the same window, GNOME does not look again which one it is over. So it has to leave the panel once.
    if (isWayland() && gnome) undo.past = this.beside(points[0]!);
    return undo;
  }

  /** The nearest place on the same screen that the panel does not cover. */
  private beside(p: Point): Point | undefined {
    const { x, y, width, height } = screen.getDisplayNearestPoint(p).bounds;
    const holds = (r: Rect, q: Point, by = 0): boolean => q.x >= r.x - by && q.y >= r.y - by && q.x <= r.x + r.width + by && q.y <= r.y + r.height + by;
    return this.rects.filter((r) => holds(r, p, 4))
      .flatMap((r) => [{ x: r.x - 16, y: p.y }, { x: r.x + r.width + 16, y: p.y }, { x: p.x, y: r.y - 16 }, { x: p.x, y: r.y + r.height + 16 }])
      .filter((q) => holds({ x: x + 8, y: y + 8, width: width - 16, height: height - 16 }, q) && !this.rects.some((r) => holds(r, q, 8)))
      .sort((a, b) => Math.hypot(a.x - p.x, a.y - p.y) - Math.hypot(b.x - p.x, b.y - p.y))[0];
  }

  /** Where it would take the click even while it lets all through, it goes to the side for a moment. */
  private async makeWay(points: Point[]): Promise<() => void> {
    const b = this.bounds, away = { x: b.x, y: b.y + 20_000 };
    if (!this.visible || !points.some((p) => p.x >= b.x - 4 && p.y >= b.y - 4 && p.x <= b.x + b.width + 4 && p.y <= b.y + b.height + 4)) return () => {};
    const go = (to: Point): void => { if (placeInSway(this.win, to)) this.at = to; else this.win.setBounds({ ...to, width: b.width, height: b.height }); };
    go(away);
    await new Promise((r) => setTimeout(r, 60));
    return () => { if (!this.win.isDestroyed()) go(b); };
  }

  /** Not to be seen for the length of one picture, where a picture cannot be taken without it. Gives back what brings it back. */
  async lift(): Promise<() => void> {
    const page = this.win.webContents, seen = (on: boolean): Promise<unknown> => page.executeJavaScript(`document.documentElement.style.opacity = '${on ? '' : '0'}'; new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(0))))`).catch(() => {});
    await Promise.race([seen(false), new Promise((r) => setTimeout(r, 300))]);
    // The desktop shows it a moment later, and on Wayland it goes through XWayland first.
    await new Promise((r) => setTimeout(r, isWayland() ? 120 : 40));
    return () => { if (!this.win.isDestroyed()) void seen(true); };
  }

  /** While a task runs, clicking a panel button must not take focus from the app being used. */
  setFocusable(on: boolean): void {
    if (this.win.isFocusable() !== on) this.win.setFocusable(on);
  }

  show(focus: boolean): void {
    const arriving = !this.visible;
    if (this.leaving) clearTimeout(this.leaving);
    this.leaving = null;
    if (!focus) {
      this.win.showInactive();
    } else {
      this.setFocusable(true);
      this.win.show();
      this.win.focus();
      this.win.webContents.send('focus', null);
      this.onFront?.();
    }
    this.win.moveTop();
    // It is put into the middle when it appears, a moment after it was asked to.
    if (arriving) for (const ms of [0, 60, 250]) setTimeout(() => {
      if (this.win.isDestroyed() || !this.visible) return;
      const to = this.at ?? this.home;
      if (placeInSway(this.win, to)) { this.at = to; this.report(); }
      plainInHypr();
    }, ms);
    if (arriving) this.win.webContents.send('panel', 'arrive');
    this.watch ??= setInterval(this.aim, WATCH_MS);
    this.aim();
    this.report();
    if (arriving) this.onVisible();
  }

  hide(): void {
    if (!this.visible) return;
    this.win.webContents.send('panel', 'leave');
    this.dragging = false;
    this.leaving = setTimeout(() => {
      this.leaving = null;
      this.rest();
      if (!this.win.isDestroyed()) this.win.hide();
    }, LEAVE_MS);
    this.aim();
    this.report();
    this.onVisible();
  }

  grab(): void {
    this.held = this.bounds;
    this.dragging = true;
  }

  drop(): void {
    this.dragging = false;
  }

  /** Counted from where it was grabbed, so that it stays under the mouse even after bumping into an edge. */
  drag(dx: number, dy: number): void {
    const b = this.bounds;
    this.move(this.held.x + dx - b.x, this.held.y + dy - b.y);
  }

  move(dx: number, dy: number): void {
    const b = this.bounds;
    const visible = this.solid.reduce((u, r) => ({ top: Math.min(u.top, r.y), bottom: Math.max(u.bottom, r.y + r.height) }), { top: Infinity, bottom: 0 });
    if (!visible.bottom) return;
    const area = screen.getDisplayNearestPoint({ x: b.x + b.width / 2 + dx, y: b.y + visible.bottom + dy - 20 }).workArea;
    const clamp = (v: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, v));
    const to = {
      x: Math.round(clamp(b.x + dx, area.x - 20, area.x + area.width - b.width + 20)),
      y: Math.round(clamp(b.y + dy, area.y - visible.top + 8, area.y + area.height - visible.bottom - 4)),
    };
    if (placeInSway(this.win, to)) this.at = to;
    else this.win.setBounds({ ...to, width: b.width, height: b.height });
    this.report();
  }
}

/** What happens somewhere on the desktop, as the display counts it on which it happens. Without a display it is for all of them. */
export function onDisplay(event: OverlayEvent, desktop: Desktop): [OverlayEvent, Electron.Display?] {
  const at = <T extends Point>(p: T, d: Electron.Display): T => ({ ...p, x: p.x - d.bounds.x, y: p.y - d.bounds.y });
  switch (event.t) {
    case 'cursor':
    case 'press': {
      const d = desktop.displayAt(event);
      return [at(event, d), d];
    }
    case 'target': {
      if (!event.rect) return [event];
      const d = desktop.displayAt({ x: event.rect.x + event.rect.width / 2, y: event.rect.y + event.rect.height / 2 });
      return [{ t: 'target', rect: at(event.rect, d) }, d];
    }
    case 'draw': {
      const first = event.shapes[0]!, d = desktop.displayAt('x1' in first ? { x: first.x1, y: first.y1 } : first);
      return [{ ...event, shapes: event.shapes.map((s) => (s.kind === 'arrow'
        ? { ...s, x1: s.x1 - d.bounds.x, y1: s.y1 - d.bounds.y, x2: s.x2 - d.bounds.x, y2: s.y2 - d.bounds.y }
        : at(s, d))) }, d];
    }
    default:
      return [event];
  }
}

/** One click-through window per display for the agent's cursor and drawings. */
export class Overlays implements OverlayPort {
  private readonly windows = new Map<number, BrowserWindow>();
  private ready = new Map<number, Promise<void>>();
  private readonly paths: WindowPaths;
  private readonly roles: Roles;
  private readonly settings: () => Settings;
  private readonly desktop: Desktop;
  private drawings = false;
  private working = false;
  private lastDisplay = 0;
  private closing: NodeJS.Timeout | undefined;

  constructor(paths: WindowPaths, roles: Roles, settings: () => Settings, desktop: Desktop) {
    this.paths = paths;
    this.roles = roles;
    this.settings = settings;
    this.desktop = desktop;
    screen.on('display-removed', (_e, d) => this.drop(d.id));
    screen.on('display-metrics-changed', (_e, d) => this.windows.get(d.id)?.setBounds(d.bounds));
  }

  private drop(id: number): void {
    this.windows.get(id)?.destroy();
    this.windows.delete(id);
    this.ready.delete(id);
  }

  private get(display: Electron.Display): BrowserWindow {
    const existing = this.windows.get(display.id);
    if (existing && !existing.isDestroyed()) return existing;
    const win = create(this.paths, this.roles, 'overlay', {
      ...display.bounds,
      frame: false, transparent: true, hasShadow: false, resizable: false, movable: false, focusable: false, skipTaskbar: true,
      fullscreenable: false, alwaysOnTop: true, enableLargerThanScreen: true,
      ...drawn,
    });
    win.setAlwaysOnTop(true, 'screen-saver', 1);
    win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
    win.setIgnoreMouseEvents(true);
    win.setContentProtection(!this.settings().privacy.visibleInRecordings);
    win.setBounds(display.bounds);
    if (process.platform === 'linux') win.on('show', () => { for (const ms of AGAIN_MS) setTimeout(() => { if (!win.isDestroyed()) { frameToo(win, true); placeInSway(win, display.bounds); plainInHypr(); } }, ms); });
    this.windows.set(display.id, win);
    this.ready.set(display.id, new Promise((r) => win.webContents.once('did-finish-load', () => setTimeout(r, 30))));
    return win;
  }

  protect(on: boolean): void {
    for (const w of this.windows.values()) w.setContentProtection(on);
  }

  /** Whether anything can be drawn on top of the screen here. */
  readonly able = seeThrough() && !swallows();

  /** Every window there is. */
  get all(): BrowserWindow[] {
    return [...this.windows.values()].filter((w) => !w.isDestroyed());
  }

  private post(display: Electron.Display, event: OverlayEvent): void {
    // It would cover the whole screen in black, or keep the user from clicking anything.
    if (!this.able) return;
    const win = this.get(display);
    void this.ready.get(display.id)!.then(() => {
      if (win.isDestroyed()) return;
      if (!win.isVisible()) win.showInactive();
      win.webContents.send('overlay', event);
    });
  }

  send(event: OverlayEvent): void {
    if (event.t === 'draw' && !event.shapes.length) event = { t: 'clear' };
    const [local, d] = onDisplay(event, this.desktop);
    if (event.t === 'cursor' && this.lastDisplay && this.lastDisplay !== d!.id) {
      this.windows.get(this.lastDisplay)?.webContents.send('overlay', { t: 'mode', mode: 'off' } satisfies OverlayEvent);
    }
    if (event.t === 'cursor' || event.t === 'press') this.lastDisplay = d!.id;
    if (event.t === 'draw' || event.t === 'clear') this.drawings = event.t === 'draw';
    if (event.t === 'mode') this.working = event.mode !== 'off';
    if (d) this.post(d, local);
    else this.broadcast(event);
    if (event.t === 'clear' || event.t === 'mode') this.rest();
  }

  private broadcast(event: OverlayEvent): void {
    for (const w of this.windows.values()) if (!w.isDestroyed()) w.webContents.send('overlay', event);
  }

  /** Hide the full-screen windows when there is nothing to show, so they cost nothing. */
  private rest(): void {
    setTimeout(() => {
      if (this.working || this.drawings) return;
      for (const w of this.windows.values()) if (!w.isDestroyed()) w.hide();
    }, 700);
    // A page for the whole screen takes up a good part of the memory. The next task opens it anew while the first step is thought about.
    clearTimeout(this.closing);
    this.closing = setTimeout(() => {
      if (!this.working && !this.drawings) for (const id of [...this.windows.keys()]) this.drop(id);
    }, UNUSED_MS).unref();
  }
}

/** An ordinary window, so the blur is the one Windows gives to ordinary windows. */
export function createSettingsWindow(paths: WindowPaths, roles: Roles, glass: boolean, section = ''): BrowserWindow {
  const dark = nativeTheme.shouldUseDarkColors;
  return create(paths, roles, 'settings', {
    title: `${APP_NAME} settings`,
    ...(section === 'welcome' ? { width: 620, height: 560 } : { width: 640, height: 740 }), minWidth: 480, minHeight: 480,
    ...(glass ? { ...(process.platform === 'darwin' ? { vibrancy: 'under-window' as const, visualEffectState: 'active' as const } : { backgroundMaterial: 'acrylic' as const }), backgroundColor: '#00000000' } : { backgroundColor: dark ? '#151a21' : '#f4f6f9' }),
    titleBarStyle: 'hidden',
    ...(process.platform !== 'darwin' ? { titleBarOverlay: titleBar(dark) } : {}),
    autoHideMenuBar: true,
  }, section);
}

export function titleBar(dark: boolean): { color: string; symbolColor: string; height: number } {
  return { color: '#00000000', symbolColor: dark ? '#cfd7df' : '#36424e', height: 44 };
}
