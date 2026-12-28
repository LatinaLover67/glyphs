import { readlinkSync } from 'node:fs';
import koffi from 'koffi';
import { appOfClass, installedApps, type DesktopFile } from '../../apps/desktop-files.ts';
import { openX11, type Ptr, type X11 } from '../../native/x11.ts';
import type { InputDriver, MouseButton, WindowInfo } from '../driver.ts';

/**
 * Linux driver for X11: the XTEST extension for output, raw XInput 2 events for
 * telling the user's own input apart from ours.
 *
 * XTEST has devices of its own. What they do is ours when it is something that
 * was just sent from here. Everything else is the user, including input that
 * remote-desktop software sends through XTEST, because a person is behind that.
 */

const KEYSYM: Record<string, number> = {
  ctrl: 0xffe3, alt: 0xffe9, shift: 0xffe1, meta: 0xffeb,
  enter: 0xff0d, tab: 0xff09, space: 0x20, backspace: 0xff08, escape: 0xff1b, delete: 0xffff, insert: 0xff63,
  home: 0xff50, end: 0xff57, pageup: 0xff55, pagedown: 0xff56, up: 0xff52, down: 0xff54, left: 0xff51, right: 0xff53,
  capslock: 0xffe5, printscreen: 0xff61, contextmenu: 0xff67,
  volumedown: 0x1008ff11, volumeup: 0x1008ff13, playpause: 0x1008ff14, previoustrack: 0x1008ff16, nexttrack: 0x1008ff17,
};
for (let i = 0; i < 24; i++) KEYSYM[`f${i + 1}`] = 0xffbe + i;

const BUTTON: Record<MouseButton, number> = { left: 1, middle: 2, right: 3 };
const WHEEL = { up: 4, down: 5, left: 6, right: 7 };

const RAW = { keyPress: 13, buttonPress: 15, motion: 17 };
const GENERIC = 35, MAPPING = 34, CLIENT_MESSAGE = 33;
/** What was sent and has not come back after this long never will. */
const ECHO_MS = 500;
/** Characters the keyboard does not have borrow one of this many unused keys, in turn. */
const SPARE = 12;

/** The number X has for a character. */
export const keysymOf = (ch: string): number => {
  const c = ch.codePointAt(0)!;
  return (c >= 0x20 && c <= 0x7e) || (c >= 0xa0 && c <= 0xff) ? c : 0x01000000 + c;
};

/** What was sent from here and has to come back as an event. */
export class Echoes {
  private list: { what: string; at: number }[] = [];

  sent(what: string, now = Date.now()): void {
    this.list = this.list.filter((e) => now - e.at < ECHO_MS);
    this.list.push({ what, at: now });
  }

  /** True when this one is ours. */
  back(what: string, now = Date.now()): boolean {
    const i = this.list.findIndex((e) => e.what === what && now - e.at < ECHO_MS);
    if (i < 0) return false;
    // Moving to where the pointer is already causes no event, so earlier moves are done with as well.
    if (what === 'move') this.list = this.list.filter((e, n) => e.what !== what || n > i);
    else this.list.splice(i, 1);
    return true;
  }
}

const NOWHERE = 'Glyphs cannot reach the screen. It needs a desktop session with X11 (Xorg).';

export function createLinuxDriver(): InputDriver {
  const x = openX11();
  if (x) return x11Driver(x);
  const no = (): never => { throw new Error(NOWHERE); };
  return { moveTo: no, button: no, wheel: no, key: no, character: no, cursor: () => ({ x: 0, y: 0 }), windows: () => [], focusWindow: () => false, startMonitor: no, pump: () => {}, stopMonitor: () => {} };
}

function x11Driver(x: X11): InputDriver {
  const { lib, display, root } = x;
  const xtst = koffi.load('libXtst.so.6'), xi = koffi.load('libXi.so.6'), libc = koffi.load('libc.so.6');

  const XTestFakeMotionEvent = xtst.func('int XTestFakeMotionEvent(void *d, int screen, int x, int y, ulong delay)');
  const XTestFakeButtonEvent = xtst.func('int XTestFakeButtonEvent(void *d, uint button, int down, ulong delay)');
  const XTestFakeKeyEvent = xtst.func('int XTestFakeKeyEvent(void *d, uint code, int down, ulong delay)');
  const XTestGrabControl = xtst.func('int XTestGrabControl(void *d, int impervious)');
  const XDisplayKeycodes = lib.func('int XDisplayKeycodes(void *d, _Out_ int *min, _Out_ int *max)');
  const XGetKeyboardMapping = lib.func('void *XGetKeyboardMapping(void *d, uint8 first, int count, _Out_ int *per)');
  const XChangeKeyboardMapping = lib.func('int XChangeKeyboardMapping(void *d, int first, int per, const ulong *syms, int count)');
  const XSendEvent = lib.func('int XSendEvent(void *d, ulong w, int propagate, long mask, uint8 *event)');
  const XQueryExtension = lib.func('int XQueryExtension(void *d, const char *name, _Out_ int *op, _Out_ int *event, _Out_ int *error)');
  const XPending = lib.func('int XPending(void *d)');
  const XNextEvent = lib.func('int XNextEvent(void *d, _Out_ uint8 *event)');
  const XGetEventData = lib.func('int XGetEventData(void *d, _Inout_ uint8 *cookie)');
  const XFreeEventData = lib.func('void XFreeEventData(void *d, _Inout_ uint8 *cookie)');
  const XConnectionNumber = lib.func('int XConnectionNumber(void *d)');
  const XIQueryVersion = xi.func('int XIQueryVersion(void *d, _Inout_ int *major, _Inout_ int *minor)');
  const XIEventMask = koffi.struct('XIEventMask', { device: 'int', length: 'int', mask: 'uint8 *' });
  const XISelectEvents = xi.func('XISelectEvents', 'int', ['void *', 'ulong', koffi.pointer(XIEventMask), 'int']);
  const XIQueryDevice = xi.func('void *XIQueryDevice(void *d, int device, _Out_ int *count)');
  const XIFreeDeviceInfo = xi.func('void XIFreeDeviceInfo(void *info)');
  const poll = libc.func('int poll(_Inout_ uint8 *fds, ulong n, int ms)');

  // A menu that holds the pointer and the keyboard for itself would otherwise keep our clicks out.
  XTestGrabControl(display, 1);

  const echoes = new Echoes();
  const event = Buffer.alloc(192), fds = Buffer.alloc(8);
  fds.writeInt32LE(XConnectionNumber(display) as number, 0);
  fds.writeInt16LE(1 /* POLLIN */, 4);

  // ---- The keyboard ----------------------------------------------------------------

  let keys: { code: number; shifted: boolean }[] = [], bySym = new Map<number, { code: number; shifted: boolean }>();
  let spare: number[] = [], turn = 0, group = -1, per = 0;
  const borrowed = new Map<number, number>();

  /** Which layout is in use, as X packs it into the state of the pointer. */
  const layoutNow = (mask: number): number => (mask >> 13) & 3;

  function readKeyboard(which: number): void {
    const min = [0], max = [0], n = [0];
    XDisplayKeycodes(display, min, max);
    const count = max[0]! - min[0]! + 1, list = XGetKeyboardMapping(display, min[0]!, count, n) as Ptr | null;
    group = which;
    keys = [];
    bySym = new Map();
    const free: number[] = [];
    if (!list) return;
    per = n[0]!;
    const syms = x.copy(list, count * per * 8);
    x.free(list);
    for (let i = 0; i < count; i++) {
      const all = Array.from({ length: per }, (_, k) => syms.readUInt32LE((i * per + k) * 8)), code = min[0]! + i;
      if (all.every((s) => s === 0)) free.push(code);
      // The first two belong to the first layout, the next two to the second one.
      const at = which === 1 && per >= 4 && (all[2] || all[3]) ? 2 : 0;
      for (const level of [0, 1]) {
        let s = all[at + level] ?? 0;
        if (!s && level && all[at]! >= 0x61 && all[at]! <= 0x7a) s = all[at]! - 32;
        if (s && !bySym.has(s)) bySym.set(s, { code, shifted: level === 1 });
      }
    }
    if (!spare.length) spare = free.reverse().slice(0, SPARE);
  }

  function find(sym: number): { code: number; shifted: boolean } {
    const now = layoutNow(x.pointer().mask);
    if (now !== group) readKeyboard(now);
    const known = bySym.get(sym);
    if (known) return known;
    if (!spare.length) throw new Error('This keyboard has no free key for that character.');
    const code = spare[turn++ % spare.length]!;
    XChangeKeyboardMapping(display, code, 2, BigUint64Array.of(BigInt(sym), BigInt(sym)), 1);
    x.sync();
    for (const [s, c] of borrowed) if (c === code) { borrowed.delete(s); bySym.delete(s); }
    borrowed.set(sym, code);
    const at = { code, shifted: false };
    bySym.set(sym, at);
    return at;
  }

  function press(code: number, down: boolean): void {
    if (down) echoes.sent(`key ${code}`);
    XTestFakeKeyEvent(display, code, down ? 1 : 0, 0);
  }

  const held = new Set<string>();
  /** Keys that needed Shift, which was not being held. */
  const helped = new Set<string>();
  const shiftCode = (): number => find(KEYSYM.shift!).code;

  // ---- Windows -----------------------------------------------------------------------

  let apps: { at: number; list: DesktopFile[] } = { at: 0, list: [] };
  const names = new Map<string, string>();
  function nameOf(windowClass: string): string {
    let name = names.get(windowClass);
    if (name === undefined) {
      if (Date.now() - apps.at > 60_000) apps = { at: Date.now(), list: installedApps() };
      name = appOfClass(windowClass, apps.list)?.name ?? windowClass.split('.').at(-1)!.replace(/[-_]+/g, ' ').replace(/^./, (c) => c.toUpperCase());
      names.set(windowClass, name);
    }
    return name;
  }
  const programs = new Map<number, string>();
  function programOf(pid: number, otherwise: string): string {
    if (!pid) return otherwise;
    let exe = programs.get(pid);
    if (exe === undefined) {
      try { exe = readlinkSync(`/proc/${pid}/exe`).split('/').at(-1)!.replace(/ \(deleted\)$/, ''); } catch { exe = ''; }
      if (programs.size > 200) programs.clear();
      // Many programs are run by one of these, which says nothing about them.
      if (/^(?:python|perl|ruby|node|java|gjs|bash|sh|bwrap|electron)[\d.]*$/.test(exe)) exe = '';
      programs.set(pid, exe);
    }
    return exe || otherwise;
  }

  const isDesktopPart = (w: number): boolean => {
    const type = x.property(w, '_NET_WM_WINDOW_TYPE')?.numbers[0];
    return type !== undefined && [x.atom('_NET_WM_WINDOW_TYPE_DESKTOP'), x.atom('_NET_WM_WINDOW_TYPE_DOCK')].includes(type);
  };

  /** What the user sees of a window: with its frame, and without the shadow that some apps draw themselves. */
  function boundsOf(w: number, at: { x: number; y: number; width: number; height: number }): WindowInfo['bounds'] {
    const [l = 0, r = 0, t = 0, b = 0] = x.property(w, '_NET_FRAME_EXTENTS')?.numbers ?? [];
    const [sl = 0, sr = 0, st = 0, sb = 0] = x.property(w, '_GTK_FRAME_EXTENTS')?.numbers ?? [];
    return { x: at.x - l + sl, y: at.y - t + st, width: at.width + l + r - sl - sr, height: at.height + t + b - st - sb };
  }

  // ---- The user's own input ------------------------------------------------------------

  let monitor: Parameters<InputDriver['startMonitor']>[0] | null = null;
  let opcode = -1, escapeCode = 9;
  /** The devices of XTEST, which anybody may use. */
  let tests = new Set<number>();

  function readDevices(): void {
    const n = [0], list = XIQueryDevice(display, 0 /* all */, n) as Ptr | null;
    tests = new Set();
    if (!list) return;
    // XIDeviceInfo: id at 0, name at 8, and 40 bytes long.
    const info = x.copy(list, n[0]! * 40);
    for (let i = 0; i < n[0]!; i++) {
      const name = info.readBigUInt64LE(i * 40 + 8);
      if (name && /XTEST/.test(koffi.decode(name, 'char', -1) as string)) tests.add(info.readInt32LE(i * 40));
    }
    XIFreeDeviceInfo(list);
  }

  function onRaw(type: number, data: Ptr): void {
    const raw = x.copy(data, 64), source = raw.readInt32LE(52), detail = raw.readInt32LE(56);
    const kind = type === RAW.keyPress ? 'key' : type === RAW.motion ? 'move' : detail >= 4 && detail <= 7 ? 'wheel' : 'button';
    const what = kind === 'move' ? 'move' : kind === 'key' ? `key ${detail}` : `down ${detail}`;
    if (tests.has(source) && echoes.back(what)) return;
    const p = x.pointer();
    monitor?.({ kind, x: p.x, y: p.y, ...(kind === 'key' && { escape: detail === escapeCode, code: detail }) });
  }

  const driver: InputDriver = {
    moveTo(p) {
      echoes.sent('move');
      XTestFakeMotionEvent(display, -1, Math.round(p.x), Math.round(p.y), 0);
      x.flush();
    },

    button(button, down) {
      if (down) echoes.sent(`down ${BUTTON[button]}`);
      XTestFakeButtonEvent(display, BUTTON[button], down ? 1 : 0, 0);
      x.flush();
    },

    wheel(dx, dy, p) {
      driver.moveTo(p);
      for (const [d, back, on] of [[dy, WHEEL.up, WHEEL.down], [dx, WHEEL.left, WHEEL.right]] as const) {
        // There are only whole notches here.
        for (let i = Math.round(Math.abs(d)) || (Math.abs(d) >= 0.3 ? 1 : 0); i > 0; i--) {
          echoes.sent(`down ${d < 0 ? back : on}`);
          XTestFakeButtonEvent(display, d < 0 ? back : on, 1, 0);
          XTestFakeButtonEvent(display, d < 0 ? back : on, 0, 0);
        }
      }
      x.flush();
    },

    key(key, down) {
      const sym = KEYSYM[key] ?? (key.length === 1 ? keysymOf(key) : 0);
      if (!sym) throw new Error(`Unsupported key: ${key}`);
      const at = find(sym);
      if (down && at.shifted && !held.has('shift')) {
        helped.add(key);
        press(shiftCode(), true);
      }
      press(at.code, down);
      if (!down && helped.delete(key)) press(shiftCode(), false);
      if (down) held.add(key);
      else held.delete(key);
      x.flush();
    },

    character(ch) {
      const at = find(keysymOf(ch));
      // With Caps Lock on, letters come out the other way round.
      const flip = (x.pointer().mask & 2) !== 0 && ch.toLowerCase() !== ch.toUpperCase() && ![...borrowed.values()].includes(at.code);
      const shift = at.shifted !== flip ? shiftCode() : 0;
      if (shift) press(shift, true);
      press(at.code, true);
      press(at.code, false);
      if (shift) press(shift, false);
      x.flush();
    },

    cursor() {
      const p = x.pointer();
      return { x: p.x, y: p.y };
    },

    windows() {
      const list = x.property(root, '_NET_CLIENT_LIST_STACKING')?.numbers ?? x.property(root, '_NET_CLIENT_LIST')?.numbers ?? x.tree(root).children;
      const active = x.property(root, '_NET_ACTIVE_WINDOW')?.numbers[0] ?? 0;
      const here = x.property(root, '_NET_CURRENT_DESKTOP')?.numbers[0];
      const out: WindowInfo[] = [];
      for (const w of list.toReversed()) {
        const at = x.look(w);
        if (!at || !at.width || at.input || isDesktopPart(w)) continue;
        const windowClass = x.text(w, 'WM_CLASS').split('\0').at(-1) ?? '';
        const title = (x.text(w, '_NET_WM_NAME') || x.text(w, 'WM_NAME')).replace(/\s+/g, ' ').trim();
        if (!windowClass && !title) continue;
        const states = x.property(w, '_NET_WM_STATE')?.numbers ?? [];
        // 0xffffffff is on every desktop.
        const desktop = x.property(w, '_NET_WM_DESKTOP')?.numbers[0];
        const pid = x.property(w, '_NET_WM_PID')?.numbers[0] ?? 0;
        out.push({
          id: String(w), title, app: programOf(pid, windowClass || title), name: nameOf(windowClass) || title, pid,
          bounds: boundsOf(w, at), focused: w === active,
          minimized: states.includes(x.atom('_NET_WM_STATE_HIDDEN')) || at.state !== 2 || (desktop !== undefined && here !== undefined && desktop !== 0xffffffff && desktop !== here),
          protected: false,
        });
      }
      return out;
    },

    focusWindow(id) {
      const w = Number(id);
      if (!x.look(w)) return false;
      // As a taskbar asks for it (2), so that the window manager does not take it for a window that wants attention.
      const e = Buffer.alloc(192);
      e.writeInt32LE(CLIENT_MESSAGE, 0);
      e.writeInt32LE(1, 16);
      e.writeBigUInt64LE(BigInt(w), 32);
      e.writeBigUInt64LE(BigInt(x.atom('_NET_ACTIVE_WINDOW')), 40);
      e.writeInt32LE(32, 48);
      e.writeBigInt64LE(2n, 56);
      XSendEvent(display, root, 0, 0x180000 /* to the window manager */, e);
      x.sync();
      for (let i = 0; i < 40; i++) {
        if (x.property(root, '_NET_ACTIVE_WINDOW')?.numbers[0] === w) return true;
        poll(Buffer.alloc(8), 0, 10);
      }
      return false;
    },

    startMonitor(onEvent) {
      if (monitor) return;
      const op = [0], first = [0], error = [0], major = [2], minor = [2];
      if (!XQueryExtension(display, 'XInputExtension', op, first, error) || XIQueryVersion(display, major, minor) !== 0) {
        throw new Error('This X server does not tell your own input apart, so you could not interrupt the agent.');
      }
      opcode = op[0]!;
      readDevices();
      escapeCode = find(KEYSYM.escape!).code;
      const mask = Buffer.alloc(4);
      for (const t of Object.values(RAW)) mask[t >> 3]! |= 1 << (t & 7);
      XISelectEvents(display, root, [{ device: 1 /* every pointer and keyboard as the user has them */, length: mask.length, mask }], 1);
      x.sync();
      monitor = onEvent;
    },

    pump(waitMs) {
      if (!XPending(display) && waitMs > 0) {
        fds.writeInt16LE(0, 6);
        poll(fds, 1, Math.max(1, Math.round(waitMs)));
      }
      while ((XPending(display) as number) > 0) {
        XNextEvent(display, event);
        const type = event.readInt32LE(0);
        // The keyboard was changed, by the user or by ourselves.
        if (type === MAPPING && !borrowed.size) group = -1;
        if (type !== GENERIC || event.readInt32LE(32) !== opcode) continue;
        if (!XGetEventData(display, event)) continue;
        const data = event.readBigUInt64LE(48), kind = event.readInt32LE(36);
        if (data) onRaw(kind, data);
        XFreeEventData(display, event);
      }
    },

    stopMonitor() {
      if (!monitor) return;
      XISelectEvents(display, root, [{ device: 1, length: 4, mask: Buffer.alloc(4) }], 1);
      // The borrowed keys go back to meaning nothing.
      for (const code of borrowed.values()) XChangeKeyboardMapping(display, code, 2, BigUint64Array.of(0n, 0n), 1);
      borrowed.clear();
      group = -1;
      x.sync();
      monitor = null;
    },
  };
  return driver;
}
