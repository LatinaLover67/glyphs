import { openGlib, type Bus, type Value } from '../native/gdbus.ts';
import { isWayland, openX11, type Box, type X11 } from '../native/x11.ts';
import type { UiElement, UiSnapshot, UiTreeReader, WindowRef } from './types.ts';

/**
 * Controls on Linux, through AT-SPI, which every toolkit speaks for the sake of
 * screen readers. Each question is a message to the app, so they are sent many at
 * a time, level by level, instead of one after the other.
 */

/** Says where it ends when a desktop answers differently: `GLYPHS_TRACE=1`. Numbers and addresses only, nothing that is on the screen. */
const trace = (...what: unknown[]): void => { if (process.env.GLYPHS_TRACE) console.error('controls:', ...what); };

/** Numbers from atspi-constants.h. */
const ROLES: Record<number, string> = {
  7: 'checkbox', 8: 'menuitem', 11: 'combobox', 32: 'listitem', 33: 'menuitem', 35: 'menuitem', 37: 'tab', 40: 'textbox', 43: 'button',
  44: 'radio', 45: 'menuitem', 51: 'slider', 52: 'spinner', 56: 'dataitem', 57: 'headeritem', 61: 'textbox', 62: 'button', 76: 'combobox',
  77: 'textbox', 79: 'textbox', 82: 'document', 88: 'link', 91: 'treeitem', 95: 'document', 129: 'button',
};
const SECRET = 40, TEXT = 61, TERMINAL = 60, FRAME = 23;
const STATE = { active: 1, checked: 4, editable: 7, enabled: 8, expanded: 10, focused: 12, pressed: 20, selected: 23, sensitive: 24, showing: 25 };

const A11Y = 'org.a11y.atspi', DBUS = 'org.freedesktop.DBus';
const ROOT = '/org/a11y/atspi/accessible/root';
const MAX_CHILDREN = 250;

interface Node {
  to: string;
  path: string;
  role: number;
  states: number[];
  name: string;
  about: string;
  value?: string;
  box: Box;
  children: Node[];
}
interface Shift { dx: number; dy: number; scale: number }

export const has = (states: number[], bit: number): boolean => ((states[bit >> 5] ?? 0) & (1 << (bit & 31))) !== 0;
const clean = (s: string): string => s.replace(/\ufffc/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 120);
const refs = (v: Value): [string, string][] => ((v as [Value[]] | null)?.[0] ?? []).filter((r): r is [string, string] => Array.isArray(r) && typeof r[0] === 'string' && typeof r[1] === 'string' && !r[1].endsWith('/null'));

/**
 * How the places an app tells relate to the screen. Most toolkits count from the
 * corner of the screen, some from the corner of their window, some include the
 * shadow, and some count in larger units on a sharp screen.
 */
export function shiftOf(told: Box, window: { whole: Box; seen: Box }): Shift {
  const fits = [window.seen, window.whole].map((w) => ({ w, off: Math.abs(told.width - w.width) + Math.abs(told.height - w.height) })).sort((a, b) => a.off - b.off)[0]!;
  if (!told.width || !told.height) return { dx: 0, dy: 0, scale: 1 };
  const ratio = fits.w.width / told.width, scale = Math.abs(ratio - 1) > 0.15 && Math.abs(ratio - fits.w.height / told.height) < 0.1 ? Math.round(ratio * 4) / 4 : 1;
  return { scale, dx: fits.w.x - told.x * scale, dy: fits.w.y - told.y * scale };
}

/**
 * The same where only the window without its frame is known, or only the one with it.
 * What an app tells is larger by its shadow, or smaller by the bar with its title.
 */
export function looseShiftOf(told: Box, seen: Box): Shift {
  const exact = shiftOf(told, { whole: seen, seen });
  if (exact.scale !== 1 || !told.width || !told.height) return exact;
  const wide = told.width - seen.width, high = told.height - seen.height;
  if (wide > 0 && wide <= 160 && high > 0 && high <= 160) return { scale: 1, dx: exact.dx - Math.round(wide / 2), dy: exact.dy - Math.round(high / 2) };
  if (wide <= 0 && wide > -20 && high < 0 && high >= -80) return { scale: 1, dx: exact.dx - Math.round(wide / 2), dy: exact.dy - high + Math.round(wide / 2) };
  return exact;
}

/** `own` is the process of Glyphs itself. */
export function createAtspiReader(own: number): UiTreeReader {
  const x = openX11(), wayland = isWayland();
  let bus: Bus | null = null, tried = 0;
  /** What got the keyboard last, as far as an app told. */
  let last: [string, string] | null = null;

  function open(): Bus | null {
    if (bus || Date.now() - tried < 5000) return bus;
    tried = Date.now();
    const glib = openGlib(), session = glib.session();
    const address = (session?.ask('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress', '', 3000) as [string] | null)?.[0];
    trace('session', Boolean(session), 'address', address);
    if (!session || !address) return null;
    bus = glib.at(address);
    trace('connected', Boolean(bus));
    if (!bus) return null;
    bus.hear(`${A11Y}.Event.Object`, 'StateChanged', (sender, path, v) => {
      const [what, on] = v as [string, number];
      if (what === 'focused' && on === 1) last = [sender, path];
    });
    bus.call(`${A11Y}.Registry`, '/org/a11y/atspi/registry', `${A11Y}.Registry`, 'RegisterEvent', "('object:state-changed:focused',)", () => {});
    // Browsers and many other apps only answer once somebody has said that they need it.
    session.call('org.a11y.Bus', '/org/a11y/bus', `${DBUS}.Properties`, 'Set', "('org.a11y.Status', 'IsEnabled', <true>)", () => {});
    session.finish(Date.now() + 300);
    return bus;
  }

  const node = (to: string, path: string): Node => ({ to, path, role: 0, states: [], name: '', about: '', box: { x: 0, y: 0, width: 0, height: 0 }, children: [] });

  /** Asks for everything about a control. The answers are there after `finish`. */
  function ask(b: Bus, n: Node, then?: () => void): void {
    let open = 4;
    const one = (use: (v: Value) => void) => (v: Value): void => {
      if (v) use(v);
      if (!--open) then?.();
    };
    b.call(n.to, n.path, `${A11Y}.Accessible`, 'GetRole', '', one((v) => { n.role = (v as [number])[0]; }));
    b.call(n.to, n.path, `${A11Y}.Accessible`, 'GetState', '', one((v) => { n.states = (v as [number[]])[0]; }));
    b.call(n.to, n.path, `${DBUS}.Properties`, 'Get', `('${A11Y}.Accessible', 'Name')`, one((v) => { n.name = String((v as [string])[0] ?? ''); }));
    b.call(n.to, n.path, `${A11Y}.Component`, 'GetExtents', '(uint32 0,)', one((v) => {
      const [bx, by, width, height] = (v as [number[]])[0] as [number, number, number, number];
      n.box = { x: bx, y: by, width, height };
    }));
  }

  /** What a control holds, for those where it matters. */
  function askMore(b: Bus, n: Node): void {
    if (ROLES[n.role] && !n.name) b.call(n.to, n.path, `${DBUS}.Properties`, 'Get', `('${A11Y}.Accessible', 'Description')`, (v) => { n.about = String((v as [string] | null)?.[0] ?? ''); });
    if (n.role === SECRET) return; // Never read out, not even masked.
    if (ROLES[n.role] === 'textbox' || n.role === 11) b.call(n.to, n.path, `${A11Y}.Text`, 'GetText', '(0, 120)', (v) => { n.value = clean(String((v as [string] | null)?.[0] ?? '')) || undefined; });
    else if (n.role === 51 || n.role === 52) b.call(n.to, n.path, `${DBUS}.Properties`, 'Get', `('${A11Y}.Value', 'CurrentValue')`, (v) => { n.value = v ? String((v as [number])[0]) : undefined; });
  }

  const roleOf = (n: Node): string => (n.role === TEXT || n.role === TERMINAL) && !has(n.states, STATE.editable) ? 'other' : n.role === TERMINAL ? 'textbox' : ROLES[n.role] ?? 'other';

  function toElement(n: Node, s: Shift): UiElement {
    return {
      role: roleOf(n), name: clean(n.name || n.about), value: n.role === SECRET ? undefined : n.value,
      bounds: { x: Math.round(n.box.x * s.scale + s.dx), y: Math.round(n.box.y * s.scale + s.dy), width: Math.round(n.box.width * s.scale), height: Math.round(n.box.height * s.scale) },
      enabled: has(n.states, STATE.enabled) || has(n.states, STATE.sensitive), focused: has(n.states, STATE.focused), secret: n.role === SECRET,
    };
  }
  /** On, chosen and open, the way the reader for Windows tells it. */
  const stateOf = (n: Node): string => [
    /checkbox|radio|button|menuitem/.test(ROLES[n.role] ?? '') ? Number(has(n.states, STATE.checked) || has(n.states, STATE.pressed)) : '',
    has(n.states, STATE.selected) ? 1 : 0, has(n.states, STATE.expanded) ? 1 : 0,
  ].join();

  // ---- Which app, and which of its windows ---------------------------------------------

  const pids = new Map<string, number>();
  function frameIn(b: Bus, w: X11, id: number): { frame: Node; shift: Shift } | null {
    const at = w.look(id);
    if (!at) return null;
    const [l = 0, r = 0, t = 0, bottom = 0] = w.property(id, '_GTK_FRAME_EXTENTS')?.numbers ?? [];
    const window = { whole: at, seen: { x: at.x + l, y: at.y + t, width: at.width - l - r, height: at.height - t - bottom } };
    return frameOf(b, w.property(id, '_NET_WM_PID')?.numbers[0] ?? 0, clean(w.text(id, '_NET_WM_NAME') || w.text(id, 'WM_NAME')), window);
  }
  /** On Wayland. The numbers of X11 are not known there, and neither is where the frame ends. */
  function frameFor(b: Bus, r: WindowRef | undefined): { frame: Node; shift: Shift } | null {
    if (!r?.bounds) return null;
    const found = frameOf(b, r.pid, clean(r.title ?? ''), { whole: r.bounds, seen: r.bounds });
    return found && { frame: found.frame, shift: looseShiftOf(found.frame.box, r.bounds) };
  }
  const topOf = (b: Bus | null, r: WindowRef | undefined, id: number): { frame: Node; shift: Shift } | null =>
    (!b ? null : wayland ? frameFor(b, r) : x && id ? frameIn(b, x, id) : null);

  function frameOf(b: Bus, pid: number, title: string, window: { whole: Box; seen: Box }): { frame: Node; shift: Shift } | null {
    const apps = refs(b.ask(`${A11Y}.Registry`, ROOT, `${A11Y}.Accessible`, 'GetChildren', ''));
    for (const [to] of apps) if (!pids.has(to)) b.call(DBUS, '/org/freedesktop/DBus', DBUS, 'GetConnectionUnixProcessID', `('${to}',)`, (v) => { if (v) pids.set(to, (v as [number])[0]); });
    b.finish(Date.now() + 250);
    // Apps in a box of their own have other process numbers inside of it. Those are found by the title.
    const same = apps.filter(([to]) => pid && pids.get(to) === pid), tops: Node[] = [];
    for (const [to, path] of same.length ? same : apps) {
      b.call(to, path, `${A11Y}.Accessible`, 'GetChildren', '', (v) => {
        for (const [cto, cpath] of refs(v).slice(0, 40)) { const n = node(cto, cpath); tops.push(n); ask(b, n); }
      });
    }
    b.finish(Date.now() + 350);
    const score = (n: Node): number => (clean(n.name) === title && title ? 4 : 0) + (has(n.states, STATE.active) ? 2 : 0) + (n.role === FRAME ? 0.5 : 0)
      + (Math.min(Math.abs(n.box.width - window.seen.width), Math.abs(n.box.width - window.whole.width)) < 4 ? 1 : 0);
    const frame = tops.filter((n) => same.length || (title && clean(n.name) === title)).sort((p, q) => score(q) - score(p))[0];
    trace('process', pid, 'apps', apps.length, [...pids], 'same', same.length, 'tops', tops.length, 'found', Boolean(frame));
    return frame ? { frame, shift: shiftOf(frame.box, window) } : null;
  }

  // ---- Reading a window ------------------------------------------------------------------

  function walk(b: Bus, top: Node, limit: number, until: number): boolean {
    let found = 0, cut = false;
    const open = (n: Node, depth: number): void => {
      if (found >= limit || depth > 45 || Date.now() > until) { cut = true; return; }
      b.call(n.to, n.path, `${A11Y}.Accessible`, 'GetChildren', '', (v) => {
        const list = refs(v);
        if (list.length > MAX_CHILDREN) cut = true;
        n.children = list.slice(0, MAX_CHILDREN).map(([to, path]) => node(to, path));
        for (const c of n.children) ask(b, c, () => {
          if (!has(c.states, STATE.showing)) return;
          if (ROLES[c.role]) found++;
          askMore(b, c);
          open(c, depth + 1);
        });
      });
    };
    open(top, 0);
    b.finish(until);
    return cut || Date.now() >= until;
  }

  function* all(n: Node): Generator<Node> {
    for (const c of n.children) {
      if (!has(c.states, STATE.showing)) continue;
      yield c;
      yield* all(c);
    }
  }

  const front = (): number => x?.property(x.root, '_NET_ACTIVE_WINDOW')?.numbers[0] ?? 0;

  /** The window at a point that takes the click, as the window manager knows it. */
  function windowAt(w: X11, px: number, py: number): number {
    for (const id of w.clients().toReversed()) {
      const at = w.look(id);
      if (!at || at.state !== 2 || px < at.x || py < at.y || px >= at.x + at.width || py >= at.y + at.height) continue;
      // Those of Glyphs let clicks through where they matter.
      if (w.property(id, '_NET_WM_PID')?.numbers[0] === own) continue;
      return id;
    }
    return 0;
  }

  // Early, because many apps only look whether somebody needs it when they start.
  open();

  return {
    read(window, limit): UiSnapshot {
      const b = open(), top = window.loose ? null : topOf(b, window, Number(window.id));
      if (!b || !top) return { elements: [], truncated: false };
      const truncated = walk(b, top.frame, limit, Date.now() + 700), elements: UiElement[] = [];
      for (const n of all(top.frame)) {
        const e = toElement(n, top.shift);
        if (e.role !== 'other' && (e.name || e.value || e.role === 'textbox' || e.role === 'document') && e.bounds.width > 2 && e.bounds.height > 2 && elements.length < limit) elements.push(e);
      }
      return { elements, truncated };
    },

    focused(window): UiElement | null {
      const b = open(), top = topOf(b, window, wayland ? 0 : front());
      if (!b || !top) return null;
      b.poll();
      if (last && last[0] === top.frame.to) {
        const n = node(...last);
        ask(b, n, () => askMore(b, n));
        b.finish(Date.now() + 200);
        if (has(n.states, STATE.focused) && has(n.states, STATE.showing)) return { ...toElement(n, top.shift), state: stateOf(n) };
      }
      walk(b, top.frame, 2000, Date.now() + 450);
      const n = [...all(top.frame)].findLast((c) => has(c.states, STATE.focused));
      return n ? { ...toElement(n, top.shift), state: stateOf(n) } : null;
    },

    at(px, py, window): UiElement | null {
      const b = open(), top = topOf(b, window, x && !wayland ? windowAt(x, px, py) : 0);
      if (!b || !top) return null;
      const s = top.shift, tx = Math.round((px - s.dx) / s.scale), ty = Math.round((py - s.dy) / s.scale), until = Date.now() + 450;
      let n = top.frame, within: Node | null = null;
      for (let depth = 0; depth < 45 && Date.now() < until; depth++) {
        const r = b.ask(n.to, n.path, `${A11Y}.Component`, 'GetAccessibleAtPoint', `(${tx}, ${ty}, uint32 0)`, 200) as [[string, string]] | null;
        const [to, path] = r?.[0] ?? ['', ''];
        if (!to || path.endsWith('/null') || (to === n.to && path === n.path)) break;
        const next = node(to, path);
        ask(b, next, () => askMore(b, next));
        b.finish(Math.min(until, Date.now() + 200));
        n = next;
        if (roleOf(n) !== 'other') within = n;
      }
      const e: UiElement = { ...toElement(n, s), state: stateOf(n) };
      return e.role === 'other' && within ? { ...e, within: { ...toElement(within, s), state: stateOf(within) } } : e;
    },
  };
}
