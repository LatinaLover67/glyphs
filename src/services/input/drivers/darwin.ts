import koffi from 'koffi';
import type { InputDriver, MouseButton, Point, WindowInfo } from '../driver.ts';
import { loadCoreFoundation, type Ref } from '../../native/core-foundation.ts';

/**
 * macOS driver: Quartz events for output, a listen-only event tap for telling
 * the user's own input apart from ours (via kCGEventSourceUserData).
 *
 * Needs the Accessibility permission to post events and Input Monitoring to
 * watch the keyboard. Both are requested through the normal system prompts.
 */
const MAGIC = 0x46524546;

const EV = {
  leftDown: 1, leftUp: 2, rightDown: 3, rightUp: 4, moved: 5, leftDrag: 6, rightDrag: 7,
  keyDown: 10, scroll: 22, otherDown: 25, otherUp: 26, otherDrag: 27,
};
const FIELD = { clickState: 1, keycode: 9, userData: 42 };
const FLAG: Record<string, bigint> = { shift: 0x20000n, ctrl: 0x40000n, alt: 0x80000n, meta: 0x100000n };

const KEYCODE: Record<string, number> = {
  a: 0, s: 1, d: 2, f: 3, h: 4, g: 5, z: 6, x: 7, c: 8, v: 9, b: 11, q: 12, w: 13, e: 14, r: 15, y: 16, t: 17,
  1: 18, 2: 19, 3: 20, 4: 21, 6: 22, 5: 23, '=': 24, 9: 25, 7: 26, '-': 27, 8: 28, 0: 29, ']': 30, o: 31, u: 32,
  '[': 33, i: 34, p: 35, enter: 36, l: 37, j: 38, "'": 39, k: 40, ';': 41, '\\': 42, ',': 43, '/': 44, n: 45, m: 46,
  '.': 47, tab: 48, space: 49, '`': 50, backspace: 51, escape: 53, meta: 55, shift: 56, capslock: 57, alt: 58, ctrl: 59,
  f17: 64, f18: 79, f19: 80, f20: 90, f5: 96, f6: 97, f7: 98, f3: 99, f8: 100, f9: 101, f11: 103, f13: 105, f16: 106,
  f14: 107, f10: 109, contextmenu: 110, f12: 111, f15: 113, insert: 114, home: 115, pageup: 116, delete: 117, f4: 118,
  end: 119, f2: 120, pagedown: 121, f1: 122, left: 123, right: 124, down: 125, up: 126,
};

export function createDarwinDriver(): InputDriver {
  const cf = loadCoreFoundation();
  const cg = koffi.load('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics');
  const ax = koffi.load('/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices');

  const CGPoint = koffi.struct('CGPoint', { x: 'double', y: 'double' });
  const CGRect = koffi.struct('CGRect', { x: 'double', y: 'double', width: 'double', height: 'double' });

  const CGEventSourceCreate = cg.func('void *CGEventSourceCreate(int32 state)');
  const CGEventCreate = cg.func('void *CGEventCreate(void *src)');
  const CGEventGetLocation = cg.func('CGEventGetLocation', CGPoint, ['void *']);
  const CGEventCreateMouseEvent = cg.func('CGEventCreateMouseEvent', 'void *', ['void *', 'uint32', CGPoint, 'uint32']);
  const CGEventCreateScrollWheelEvent2 = cg.func('void *CGEventCreateScrollWheelEvent2(void *src, uint32 units, uint32 count, int32 w1, int32 w2, int32 w3)');
  const CGEventCreateKeyboardEvent = cg.func('void *CGEventCreateKeyboardEvent(void *src, uint16 code, bool down)');
  const CGEventKeyboardSetUnicodeString = cg.func('void CGEventKeyboardSetUnicodeString(void *e, uint64 len, const uint16 *chars)');
  const CGEventSetFlags = cg.func('void CGEventSetFlags(void *e, uint64 flags)');
  const CGEventSetIntegerValueField = cg.func('void CGEventSetIntegerValueField(void *e, uint32 field, int64 v)');
  const CGEventGetIntegerValueField = cg.func('int64 CGEventGetIntegerValueField(void *e, uint32 field)');
  const CGEventPost = cg.func('void CGEventPost(uint32 tap, void *e)');
  const CGEventTapEnable = cg.func('void CGEventTapEnable(void *port, bool on)');
  const CGWindowListCopyWindowInfo = cg.func('void *CGWindowListCopyWindowInfo(uint32 opts, uint32 rel)');
  const CGRectMakeWithDictionaryRepresentation = cg.func('CGRectMakeWithDictionaryRepresentation', 'bool', ['void *', koffi.out(koffi.pointer(CGRect))]);
  const TapProc = koffi.proto('void *TapProc(void *proxy, uint32 type, void *event, void *info)');
  const CGEventTapCreate = cg.func('CGEventTapCreate', 'void *', ['uint32', 'uint32', 'uint32', 'uint64', koffi.pointer(TapProc), 'void *']);
  const CFMachPortCreateRunLoopSource = cf.lib.func('void *CFMachPortCreateRunLoopSource(void *a, void *port, int64 order)');
  const CFMachPortInvalidate = cf.lib.func('void CFMachPortInvalidate(void *port)');
  const CFRunLoopGetCurrent = cf.lib.func('void *CFRunLoopGetCurrent()');
  const CFRunLoopAddSource = cf.lib.func('void CFRunLoopAddSource(void *rl, void *src, void *mode)');
  const CFRunLoopRunInMode = cf.lib.func('int32 CFRunLoopRunInMode(void *mode, double seconds, bool returnAfter)');

  const AXUIElementCreateApplication = ax.func('void *AXUIElementCreateApplication(int32 pid)');
  const AXUIElementSetAttributeValue = ax.func('int32 AXUIElementSetAttributeValue(void *el, void *attr, void *v)');
  const AXUIElementCopyAttributeValue = ax.func('int32 AXUIElementCopyAttributeValue(void *el, void *attr, _Out_ void **v)');
  const AXUIElementPerformAction = ax.func('int32 AXUIElementPerformAction(void *el, void *action)');

  const source = CGEventSourceCreate(1 /* kCGEventSourceStateHIDSystemState */) as Ref;
  // Run-loop modes are compared by value, so an equal string is enough.
  const mode = cf.str('kCFRunLoopDefaultMode');

  const held = { button: null as MouseButton | null, flags: 0n };
  const lastWindows = new Map<string, WindowInfo>();

  function post(event: Ref): void {
    CGEventSetIntegerValueField(event, FIELD.userData, MAGIC);
    CGEventSetFlags(event, held.flags);
    CGEventPost(0 /* kCGHIDEventTap */, event);
    cf.release(event);
  }

  const buttonNumber: Record<MouseButton, number> = { left: 0, right: 1, middle: 2 };

  let port: Ref | null = null;
  let callback: Ref | null = null;

  const driver: InputDriver = {
    moveTo(p) {
      const b = held.button;
      const type = b === 'left' ? EV.leftDrag : b === 'right' ? EV.rightDrag : b === 'middle' ? EV.otherDrag : EV.moved;
      post(CGEventCreateMouseEvent(source, type, p, b ? buttonNumber[b] : 0) as Ref);
    },

    button(button, down, p, clickCount) {
      const type = {
        left: down ? EV.leftDown : EV.leftUp,
        right: down ? EV.rightDown : EV.rightUp,
        middle: down ? EV.otherDown : EV.otherUp,
      }[button];
      const e = CGEventCreateMouseEvent(source, type, p, buttonNumber[button]) as Ref;
      CGEventSetIntegerValueField(e, FIELD.clickState, clickCount);
      held.button = down ? button : null;
      post(e);
    },

    wheel(dx, dy, p) {
      driver.moveTo(p);
      post(CGEventCreateScrollWheelEvent2(source, 1 /* line */, 2, Math.round(-dy * 3), Math.round(-dx * 3), 0) as Ref);
    },

    key(key, down) {
      const code = KEYCODE[key];
      if (code === undefined) throw new Error(`Unsupported key: ${key}`);
      const flag = FLAG[key];
      if (flag) held.flags = down ? held.flags | flag : held.flags & ~flag;
      post(CGEventCreateKeyboardEvent(source, code, down) as Ref);
    },

    character(ch) {
      const units = Uint16Array.from({ length: ch.length }, (_, i) => ch.charCodeAt(i));
      for (const down of [true, false]) {
        const e = CGEventCreateKeyboardEvent(source, 0, down) as Ref;
        CGEventKeyboardSetUnicodeString(e, units.length, units);
        post(e);
      }
    },

    cursor(): Point {
      const e = CGEventCreate(null) as Ref;
      const p = CGEventGetLocation(e) as Point;
      cf.release(e);
      return { x: p.x, y: p.y };
    },

    windows() {
      // 1 = on-screen only, 16 = exclude desktop elements. Order is front to back.
      const list = CGWindowListCopyWindowInfo(1 | 16, 0) as Ref | null;
      const out: WindowInfo[] = [];
      for (const w of cf.array(list)) {
        if (cf.number(cf.get(w, cf.str('kCGWindowLayer'))) !== 0) continue;
        const rect = {} as WindowInfo['bounds'];
        const dict = cf.get(w, cf.str('kCGWindowBounds'));
        if (!dict || !CGRectMakeWithDictionaryRepresentation(dict, rect) || rect.width < 2) continue;
        const app = cf.text(cf.get(w, cf.str('kCGWindowOwnerName')));
        out.push({
          id: String(cf.number(cf.get(w, cf.str('kCGWindowNumber')))),
          title: cf.text(cf.get(w, cf.str('kCGWindowName'))),
          app,
          name: app,
          pid: cf.number(cf.get(w, cf.str('kCGWindowOwnerPID'))),
          bounds: { ...rect },
          focused: out.length === 0,
          minimized: false,
          protected: false,
        });
      }
      cf.release(list);
      lastWindows.clear();
      for (const w of out) lastWindows.set(w.id, w);
      return out;
    },

    focusWindow(id) {
      const target = lastWindows.get(id) ?? driver.windows().find((w) => w.id === id);
      if (!target) return false;
      const app = AXUIElementCreateApplication(target.pid) as Ref;
      const out: [Ref | null] = [null];
      if (AXUIElementCopyAttributeValue(app, cf.str('AXWindows'), out) === 0) {
        for (const w of cf.array(out[0])) {
          const title: [Ref | null] = [null];
          AXUIElementCopyAttributeValue(w, cf.str('AXTitle'), title);
          const match = cf.text(title[0]) === target.title;
          cf.release(title[0]);
          if (match) {
            AXUIElementPerformAction(w, cf.str('AXRaise'));
            break;
          }
        }
        cf.release(out[0]);
      }
      const ok = AXUIElementSetAttributeValue(app, cf.str('AXFrontmost'), cf.true) === 0;
      cf.release(app);
      return ok;
    },

    startMonitor(onEvent) {
      if (port) return;
      const onTap = (_proxy: Ref, type: number, event: Ref): Ref => {
        if (type >= 0xfffffffe) {
          if (port) CGEventTapEnable(port, true); // the system disabled a slow tap; turn it back on
          return event;
        }
        if (Number(CGEventGetIntegerValueField(event, FIELD.userData)) !== MAGIC) {
          const p = CGEventGetLocation(event) as Point;
          if (type === EV.keyDown) {
            const code = Number(CGEventGetIntegerValueField(event, FIELD.keycode));
            onEvent({ kind: 'key', x: p.x, y: p.y, escape: code === KEYCODE.escape, code });
          } else if (type === EV.scroll) onEvent({ kind: 'wheel', x: p.x, y: p.y });
          else if (type === EV.moved || type === EV.leftDrag || type === EV.rightDrag || type === EV.otherDrag) {
            onEvent({ kind: 'move', x: p.x, y: p.y });
          } else onEvent({ kind: 'button', x: p.x, y: p.y });
        }
        return event;
      };
      callback = koffi.register(onTap, koffi.pointer(TapProc)) as unknown as Ref;
      const types = [1, 2, 3, 4, 5, 6, 7, 10, 22, 25, 26, 27];
      const mask = types.reduce((m, t) => m | (1n << BigInt(t)), 0n);
      port = CGEventTapCreate(1 /* session */, 0 /* head */, 1 /* listen only */, mask, callback, null) as Ref | null;
      if (!port) {
        driver.stopMonitor();
        throw new Error('Allow Input Monitoring in System Settings so your own input can always interrupt the agent.');
      }
      const src = CFMachPortCreateRunLoopSource(null, port, 0) as Ref;
      CFRunLoopAddSource(CFRunLoopGetCurrent(), src, mode);
      CGEventTapEnable(port, true);
      cf.release(src);
    },

    pump(waitMs) {
      CFRunLoopRunInMode(mode, waitMs / 1000, true);
    },

    stopMonitor() {
      if (port) {
        CFMachPortInvalidate(port);
        cf.release(port);
      }
      if (callback) koffi.unregister(callback as never);
      port = null;
      callback = null;
    },
  };

  return driver;
}
