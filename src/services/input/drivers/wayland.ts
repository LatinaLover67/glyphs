import { openX11 } from '../../native/x11.ts';
import { Portal } from '../../native/portal.ts';
import { around, Wayland } from '../../native/wayland.ts';
import type { InputDriver, Point, UserEvent, WindowInfo } from '../driver.ts';
import { Ears } from '../wayland/ears.ts';
import type { Hands } from '../wayland/hands.ts';
import { IdleNotice, IdleTime } from '../wayland/idle.ts';
import { Layout } from '../wayland/layout.ts';
import { CODES } from '../wayland/keyboard.ts';
import { PortalHands } from '../wayland/portal-hands.ts';
import { gnomeShell, hyprShell, kwinShell, listShell, readerShell, swayShell, type Shell } from '../wayland/shells.ts';
import { WlrHands } from '../wayland/wlr.ts';

/** After working for this long, it stops for a moment to hear whether the user wants something. Typing goes in short bursts, with more time to listen than to type. */
const BREATH_MS = 500, BURST_MS = 40;
/** So long it listens then: to become quiet takes a part of that. */
const LISTEN_MS = 130, LISTEN_SURE_MS = 80;
/** Between typing it is a different time each time. Somebody who presses a key again and again could be in step with a steady one, and never be heard. */
const typingPause = (sure: boolean): number => Math.round(sure ? 60 + Math.random() * 80 : 100 + Math.random() * 200);
/** So long the consent of the system is kept when nobody uses it. A task that follows then begins at once. */
const KEEP_MS = 8000;
/** The desktop talks to us even when nobody listens, and hangs up when too much of it has piled up. */
const DRAIN_MS = 1000, LOOK_MS = 12;
const NOTHING = 'This desktop does not let any app see the screen or use the mouse and the keyboard, so Glyphs can only open things here. It works on GNOME, KDE Plasma, Sway, Hyprland and most others.';
const DEAF = 'This desktop does not tell when you use the mouse or the keyboard, so you could not interrupt Glyphs. That is why it only opens things here.';

const trace = (...what: unknown[]): void => { if (process.env.GLYPHS_TRACE) console.error('wayland:', ...what); };

/**
 * Linux driver for Wayland. Glyphs' own windows are X11 windows there, too, which
 * every desktop shows, so the numbers of places it hands out are those of X11.
 * On a sharp screen they are larger than those that Wayland counts in.
 */
export function createWaylandDriver(own: number, env: NodeJS.ProcessEnv = process.env): InputDriver {
  const wl = Wayland.open(env), x = openX11(), ears = new Ears();
  if (!wl) throw new Error('The desktop does not answer.');
  const portal = WlrHands.able(wl) ? null : Portal.open();
  const idle = IdleNotice.able(wl) ? new IdleNotice(wl, ears) : portal && IdleTime.able(portal.bus) ? new IdleTime(portal.bus, ears) : null;
  const hands: Hands | null = WlrHands.able(wl) ? new WlrHands(wl, ears) : portal && PortalHands.able(portal) ? new PortalHands(portal, ears, idle, new Layout(wl)) : null;
  trace('hands', hands?.constructor.name, 'ears', idle?.constructor.name, 'screens', JSON.stringify(wl.screens().map((s) => [s.name, s.box, s.pixels])));

  let shell_: Shell | null | undefined, kind = '';
  /** Looked up when it is first needed, because some take a moment. */
  function shell(): Shell | null {
    if (shell_ !== undefined) return shell_;
    const open: [string, () => Shell | null][] = [
      ['sway', () => (env.SWAYSOCK ? swayShell(env.SWAYSOCK) : null)],
      ['hyprland', () => (env.HYPRLAND_INSTANCE_SIGNATURE ? hyprShell(`${env.XDG_RUNTIME_DIR}/hypr/${env.HYPRLAND_INSTANCE_SIGNATURE}/.socket.sock`) : null)],
      ['kwin', () => (portal && /KDE/i.test(env.XDG_CURRENT_DESKTOP ?? '') ? kwinShell(portal.bus) : null)],
      ['gnome', () => (portal && /GNOME/i.test(env.XDG_CURRENT_DESKTOP ?? '') ? gnomeShell(portal.bus) : null)],
      ['list', () => listShell(wl!, own)],
      ['reader', () => readerShell(() => wl!.screens(), own)],
    ];
    for (const [name, make] of open) {
      try { shell_ = make(); } catch (err) { trace(name, (err as Error).message); shell_ = null; }
      if (shell_) { kind = name; trace('windows from', name); break; }
    }
    return shell_ ?? null;
  }

  // ---- Between the numbers of X11 and those of Wayland -----------------------------------------
  function sizes(): { left: number; top: number; k: number } {
    const all = around(wl!.screens().map((s) => s.box)), wide = x?.look(x.root)?.width ?? all.width;
    const k = all.width ? wide / all.width : 1;
    // Differences of a pixel come from rounding.
    return { left: all.x, top: all.y, k: Math.abs(k - 1) < 0.01 ? 1 : k };
  }
  const inside = (p: Point): Point => { const s = sizes(); return { x: p.x / s.k + s.left, y: p.y / s.k + s.top }; };
  const outside = (p: Point): Point => { const s = sizes(); return { x: (p.x - s.left) * s.k, y: (p.y - s.top) * s.k }; };

  const need = (): Hands => {
    if (!hands) throw new Error('This desktop does not let any app use the mouse and the keyboard. Glyphs can only open things here.');
    if (!hands.ready) throw new Error('The system has not allowed Glyphs to use the mouse and the keyboard yet.');
    return hands;
  };

  let pointer: Point | null = null, looked = 0, began = 0;
  /** Where the pointer is, from whoever knows. */
  function watchPointer(): void {
    const s = shell();
    s?.pump?.();
    if (Date.now() - looked >= 30) {
      looked = Date.now();
      // Over a window of X11, such as our own panel, X11 knows it as well.
      const p = s?.pointer?.() ?? null, q = p ? null : x?.pointer();
      const now = p ?? (q ? inside(q) : null);
      if (now && (!pointer || now.x !== pointer.x || now.y !== pointer.y)) {
        // The first answer is only where it was all the time.
        if (pointer) ears.at(now);
        pointer = now;
      }
    }
    ears.tick();
  }

  let looking = false, tell: ((e: UserEvent) => void) | null = null, resting: NodeJS.Timeout | undefined, drain: NodeJS.Timeout | undefined;
  /** Works off what came in while nobody drives it. */
  function pace(): void {
    clearInterval(drain);
    drain = setInterval(() => {
      if (wl!.gone) { trace('the desktop hung up:', wl!.gone); process.exit(1); } // The desktop has ended or hung up. The next question starts a new process.
      if (tell) return; // Then it is pumped all the time.
      if (hands) hands.pump(0);
      wl!.pump(0);
    }, looking ? LOOK_MS : DRAIN_MS);
    drain.unref();
  }
  pace();
  /** Gives back what the system lent, unless somebody needs it soon. */
  function rest(): void {
    clearTimeout(resting);
    if (!looking && !tell) resting = setTimeout(() => { if (!looking && !tell) hands?.rest(); }, KEEP_MS);
  }

  const act = (): Hands => {
    const h = need();
    if (Date.now() - ears.lastActed > 200) began = Date.now();
    return h;
  };

  const loose = (): boolean => { shell(); return /^(?:list|reader|)$/.test(kind); };

  const driver: InputDriver = {
    async connect(token, ask, over) {
      const { way, why } = driver.access!();
      return way === 'none' ? { ok: false, why } : hands!.connect(token, ask, over);
    },
    access() {
      const why = !hands ? NOTHING : !idle ? DEAF : undefined;
      return { way: why ? 'none' : hands instanceof WlrHands ? 'open' : 'asks', ready: !why && hands!.ready, places: !why && !loose(), why };
    },
    screen() {
      const source = need().screen();
      looking = true;
      clearTimeout(resting);
      pace();
      return source;
    },
    blind() {
      looking = false;
      pace();
      rest();
    },

    moveTo: (p) => act().moveTo(inside(p)),
    button: (button, down) => act().button(button, down),
    wheel(dx, dy, p) {
      driver.moveTo(p);
      const whole = (d: number): number => Math.round(d) || (Math.abs(d) >= 0.3 ? Math.sign(d) : 0);
      act().wheel(whole(dx), whole(dy));
    },
    key(key, down) {
      const h = act(), code = CODES[key];
      if (code !== undefined) return h.key(code, down);
      if (key.length !== 1) throw new Error(`Unsupported key: ${key}`);
      h.sign(key, down);
    },
    character: (ch) => act().character(ch),
    can: (ch) => hands?.can(ch) ?? true,

    cursor() {
      const p = ears.where ?? pointer ?? shell()?.pointer?.() ?? null;
      if (p) return outside(p);
      const q = x?.pointer();
      return { x: q?.x ?? 0, y: q?.y ?? 0 };
    },
    windows(): WindowInfo[] {
      const s = sizes();
      return (shell()?.windows() ?? []).map((w) => {
        const { x: left, y: top } = outside(w.bounds);
        return { ...w, bounds: { x: Math.round(left), y: Math.round(top), width: Math.round(w.bounds.width * s.k), height: Math.round(w.bounds.height * s.k) } };
      });
    },
    focusWindow: (id) => shell()?.focus(id) ?? false,

    startMonitor(onEvent) {
      const h = need();
      pointer = null;
      tell = (e) => { trace('the user', e.kind); onEvent({ ...e, ...outside(e), ...(e.from && { from: outside(e.from) }) }); };
      trace('listening');
      ears.start(tell);
      h.listen(true);
      shell()?.follow?.(true);
    },
    pump(waitMs) {
      if (!hands) return;
      // Whoever takes the consent back wants it to stop.
      if (tell && !hands.ready) tell({ kind: 'some', x: NaN, y: NaN });
      wl.pump(0);
      hands.pump(waitMs);
      watchPointer();
    },
    stopMonitor() {
      ears.stop();
      hands?.listen(false);
      shell_?.follow?.(false);
      tell = null;
      rest();
    },
    /** While Glyphs types or moves without a break, the user could not be told from it. */
    rest(typing) {
      if (!hands || Math.max(began, hands.heard) > Date.now() - (typing ? BURST_MS : BREATH_MS)) return 0;
      // A desktop that lags needs longer until the user can be told from Glyphs.
      const ms = (typing ? typingPause(hands.sure) : hands.sure ? LISTEN_SURE_MS : LISTEN_MS) + (hands.behind ?? 0);
      began = Date.now() + ms;
      return ms;
    },
    get unsure() { return Boolean(hands?.unsure); },
    bursts: true,
  };
  return driver;
}
