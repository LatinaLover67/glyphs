import koffi from 'koffi';
import type { InputDriver, MouseButton, Point, UserEvent, WindowInfo } from '../driver.ts';

/**
 * Windows driver: SendInput for output, low-level hooks for telling the user's
 * own input apart from ours.
 *
 * Every event we inject carries MAGIC in dwExtraInfo. The hooks treat anything
 * without it as the user, including input injected by remote-desktop or
 * accessibility software, because a person is behind those too.
 */
const MAGIC = 0x46524546; // "FREF"

const INPUT_SIZE = 40; // sizeof(INPUT) on 64-bit Windows

const MOUSEEVENTF = {
  MOVE: 0x0001, LEFTDOWN: 0x0002, LEFTUP: 0x0004, RIGHTDOWN: 0x0008, RIGHTUP: 0x0010,
  MIDDLEDOWN: 0x0020, MIDDLEUP: 0x0040, WHEEL: 0x0800, HWHEEL: 0x1000,
  VIRTUALDESK: 0x4000, ABSOLUTE: 0x8000,
};
const KEYEVENTF = { EXTENDED: 0x0001, KEYUP: 0x0002, UNICODE: 0x0004 };

const VK: Record<string, number> = {
  ctrl: 0x11, alt: 0x12, shift: 0x10, meta: 0x5b,
  enter: 0x0d, tab: 0x09, space: 0x20, backspace: 0x08, escape: 0x1b, delete: 0x2e, insert: 0x2d,
  home: 0x24, end: 0x23, pageup: 0x21, pagedown: 0x22, up: 0x26, down: 0x28, left: 0x25, right: 0x27,
  capslock: 0x14, printscreen: 0x2c, contextmenu: 0x5d,
  volumedown: 0xae, volumeup: 0xaf, nexttrack: 0xb0, previoustrack: 0xb1, playpause: 0xb3,
  ';': 0xba, '=': 0xbb, ',': 0xbc, '-': 0xbd, '.': 0xbe, '/': 0xbf, '`': 0xc0,
  '[': 0xdb, '\\': 0xdc, ']': 0xdd, "'": 0xde,
};
for (let i = 0; i < 24; i++) VK[`f${i + 1}`] = 0x70 + i;
for (let i = 0; i < 26; i++) VK[String.fromCharCode(97 + i)] = 0x41 + i;
for (let i = 0; i < 10; i++) VK[String(i)] = 0x30 + i;

const EXTENDED = new Set([
  'delete', 'insert', 'home', 'end', 'pageup', 'pagedown', 'up', 'down', 'left', 'right', 'meta', 'printscreen', 'contextmenu',
]);

export function createWin32Driver(): InputDriver {
  const user32 = koffi.load('user32.dll');
  const kernel32 = koffi.load('kernel32.dll');
  const advapi32 = koffi.load('advapi32.dll');
  const dwmapi = koffi.load('dwmapi.dll');
  const version = koffi.load('version.dll');

  const GetFileVersionInfoSizeW = version.func('uint32 __stdcall GetFileVersionInfoSizeW(const char16_t *file, void *unused)');
  const GetFileVersionInfoW = version.func('bool __stdcall GetFileVersionInfoW(const char16_t *file, uint32 unused, uint32 size, uint8 *data)');
  const VerQueryValueW = version.func('bool __stdcall VerQueryValueW(const uint8 *data, const char16_t *block, _Out_ void **at, _Out_ uint32 *len)');

  const SendInput = user32.func('uint32 __stdcall SendInput(uint32 n, const uint8 *inputs, int size)');
  const GetSystemMetrics = user32.func('int __stdcall GetSystemMetrics(int i)');
  const GetCursorPos = user32.func('bool __stdcall GetCursorPos(_Out_ int32 *pt)');
  const MapVirtualKeyW = user32.func('uint32 __stdcall MapVirtualKeyW(uint32 code, uint32 type)');
  const CallNextHookEx = user32.func('int64 __stdcall CallNextHookEx(void *h, int code, uint64 w, void *l)');
  const UnhookWindowsHookEx = user32.func('bool __stdcall UnhookWindowsHookEx(void *h)');
  const HookProc = koffi.proto('int64 __stdcall HookProc(int code, uint64 wParam, void *lParam)');
  const SetWindowsHookExW = user32.func('__stdcall', 'SetWindowsHookExW', 'void *', ['int', koffi.pointer(HookProc), 'void *', 'uint32']);
  const GetModuleHandleW = kernel32.func('void * __stdcall GetModuleHandleW(void *name)');
  const PeekMessageW = user32.func('bool __stdcall PeekMessageW(uint8 *msg, void *hwnd, uint32 min, uint32 max, uint32 remove)');
  const MsgWait = user32.func('uint32 __stdcall MsgWaitForMultipleObjectsEx(uint32 n, void *handles, uint32 ms, uint32 wake, uint32 flags)');

  const EnumProc = koffi.proto('bool __stdcall EnumProc(void *hwnd, int64 lParam)');
  const EnumWindows = user32.func('__stdcall', 'EnumWindows', 'bool', [koffi.pointer(EnumProc), 'int64']);
  const IsWindowVisible = user32.func('bool __stdcall IsWindowVisible(void *h)');
  const IsIconic = user32.func('bool __stdcall IsIconic(void *h)');
  const GetWindowTextW = user32.func('int __stdcall GetWindowTextW(void *h, _Out_ uint16 *buf, int max)');
  const GetForegroundWindow = user32.func('void * __stdcall GetForegroundWindow()');
  const SetForegroundWindow = user32.func('bool __stdcall SetForegroundWindow(void *h)');
  const ShowWindow = user32.func('bool __stdcall ShowWindow(void *h, int cmd)');
  const GetWindowThreadProcessId = user32.func('uint32 __stdcall GetWindowThreadProcessId(void *h, _Out_ uint32 *pid)');
  const GetWindowLongPtrW = user32.func('int64 __stdcall GetWindowLongPtrW(void *h, int i)');
  const GetWindowRect = user32.func('bool __stdcall GetWindowRect(void *h, _Out_ int32 *rect)');
  const DwmGetWindowAttribute = dwmapi.func('int32 __stdcall DwmGetWindowAttribute(void *h, uint32 attr, _Out_ int32 *out, uint32 size)');
  const OpenProcess = kernel32.func('void * __stdcall OpenProcess(uint32 access, bool inherit, uint32 pid)');
  const CloseHandle = kernel32.func('bool __stdcall CloseHandle(void *h)');
  const QueryFullProcessImageNameW = kernel32.func('bool __stdcall QueryFullProcessImageNameW(void *h, uint32 flags, _Out_ uint16 *buf, _Inout_ uint32 *size)');
  const OpenProcessToken = advapi32.func('bool __stdcall OpenProcessToken(void *h, uint32 access, _Out_ void **token)');
  const GetTokenInformation = advapi32.func('bool __stdcall GetTokenInformation(void *t, int cls, _Out_ uint32 *out, uint32 len, _Out_ uint32 *ret)');

  function send(events: Buffer[]): void {
    const buf = Buffer.concat(events);
    const sent = SendInput(events.length, buf, INPUT_SIZE) as number;
    if (sent !== events.length) {
      throw new Error('Windows blocked the input. The target may be running as administrator or be a secure screen.');
    }
  }

  function mouseEvent(flags: number, dx = 0, dy = 0, data = 0): Buffer {
    const b = Buffer.alloc(INPUT_SIZE);
    b.writeUInt32LE(0, 0);
    b.writeInt32LE(dx, 8);
    b.writeInt32LE(dy, 12);
    b.writeInt32LE(data, 16);
    b.writeUInt32LE(flags, 20);
    b.writeBigUInt64LE(BigInt(MAGIC), 32);
    return b;
  }

  function keyEvent(vk: number, scan: number, flags: number): Buffer {
    const b = Buffer.alloc(INPUT_SIZE);
    b.writeUInt32LE(1, 0);
    b.writeUInt16LE(vk, 8);
    b.writeUInt16LE(scan, 10);
    b.writeUInt32LE(flags, 12);
    b.writeBigUInt64LE(BigInt(MAGIC), 24);
    return b;
  }

  function absolute(p: Point): { dx: number; dy: number } {
    const vx = GetSystemMetrics(76), vy = GetSystemMetrics(77);
    const vw = GetSystemMetrics(78), vh = GetSystemMetrics(79);
    // Aim at the middle of the target pixel; plain division lands one pixel short.
    return {
      dx: Math.floor(((Math.round(p.x) - vx) * 65536 + 32768) / vw),
      dy: Math.floor(((Math.round(p.y) - vy) * 65536 + 32768) / vh),
    };
  }

  function moveEvent(p: Point): Buffer {
    const { dx, dy } = absolute(p);
    return mouseEvent(MOUSEEVENTF.MOVE | MOUSEEVENTF.ABSOLUTE | MOUSEEVENTF.VIRTUALDESK, dx, dy);
  }

  const BUTTONS: Record<MouseButton, [number, number]> = {
    left: [MOUSEEVENTF.LEFTDOWN, MOUSEEVENTF.LEFTUP],
    right: [MOUSEEVENTF.RIGHTDOWN, MOUSEEVENTF.RIGHTUP],
    middle: [MOUSEEVENTF.MIDDLEDOWN, MOUSEEVENTF.MIDDLEUP],
  };

  /** The description a program carries in its file, e.g. "Google Chrome" for chrome.exe. */
  function friendlyName(path: string): string {
    const size = GetFileVersionInfoSizeW(path, null) as number;
    if (!size) return '';
    const data = Buffer.alloc(size);
    if (!GetFileVersionInfoW(path, 0, size, data)) return '';
    const at: [bigint | null] = [null];
    const len = new Uint32Array(1);
    if (!VerQueryValueW(data, '\\VarFileInfo\\Translation', at, len) || len[0]! < 4) return '';
    const [lang, codepage] = koffi.decode(at[0], 'uint16', 2) as Uint16Array;
    const hex = (n: number): string => n.toString(16).padStart(4, '0');
    if (!VerQueryValueW(data, `\\StringFileInfo\\${hex(lang!)}${hex(codepage!)}\\FileDescription`, at, len) || len[0]! < 2) return '';
    return Buffer.from(koffi.decode(at[0], 'uint8', (len[0]! - 1) * 2) as Uint8Array).toString('utf16le').replace(/\0.*$/s, '').trim();
  }

  interface ProcessInfo { app: string; name: string; protected: boolean }
  const procCache = new Map<number, ProcessInfo>();

  function processInfo(pid: number): ProcessInfo {
    const hit = procCache.get(pid);
    if (hit) return hit;
    let app = '';
    let name = '';
    let isProtected = false;
    const h = OpenProcess(0x1000 /* QUERY_LIMITED_INFORMATION */, false, pid) as bigint | null;
    if (h) {
      const buf = new Uint16Array(520);
      const size = [520];
      if (QueryFullProcessImageNameW(h, 0, buf, size)) {
        const path = Buffer.from(buf.buffer, 0, size[0]! * 2).toString('utf16le');
        app = path.slice(path.lastIndexOf('\\') + 1);
        name = friendlyName(path);
      }
      const token: [bigint | null] = [null];
      if (OpenProcessToken(h, 0x0008, token)) {
        const out = new Uint32Array(1), ret = new Uint32Array(1);
        if (GetTokenInformation(token[0], 20 /* TokenElevation */, out, 4, ret)) isProtected = out[0] !== 0;
        CloseHandle(token[0]);
      } else {
        // Access denied on the token means the process runs at a higher integrity level than us.
        isProtected = true;
      }
      CloseHandle(h);
    }
    const info = { app, name: name || app.replace(/\.exe$/i, ''), protected: isProtected };
    if (procCache.size > 400) procCache.clear();
    procCache.set(pid, info);
    return info;
  }

  function describe(hwnd: bigint, foreground: bigint | null): WindowInfo | null {
    const text = new Uint16Array(400);
    const len = GetWindowTextW(hwnd, text, 400) as number;
    const title = Buffer.from(text.buffer, 0, len * 2).toString('utf16le');
    const pidOut = new Uint32Array(1);
    GetWindowThreadProcessId(hwnd, pidOut);
    const rect = new Int32Array(4);
    if (DwmGetWindowAttribute(hwnd, 9 /* EXTENDED_FRAME_BOUNDS */, rect, 16) !== 0) GetWindowRect(hwnd, rect);
    const proc = processInfo(pidOut[0]!);
    return {
      id: hwnd.toString(),
      title,
      app: proc.app,
      // Store apps all run inside one host process; only the title tells them apart.
      name: proc.app.toLowerCase() === 'applicationframehost.exe' ? title.split(/ [-–—] /).at(-1)! : proc.name,
      pid: pidOut[0]!,
      bounds: { x: rect[0]!, y: rect[1]!, width: rect[2]! - rect[0]!, height: rect[3]! - rect[1]! },
      focused: hwnd === foreground,
      minimized: Boolean(IsIconic(hwnd)),
      protected: proc.protected,
    };
  }

  let hooks: bigint[] = [];
  let callbacks: bigint[] = [];
  const msg = Buffer.alloc(48);

  const driver: InputDriver = {
    moveTo(p) {
      send([moveEvent(p)]);
    },

    button(button, down, p) {
      send([moveEvent(p), mouseEvent(BUTTONS[button][down ? 0 : 1])]);
    },

    wheel(dx, dy, p) {
      const events = [moveEvent(p)];
      if (dy) events.push(mouseEvent(MOUSEEVENTF.WHEEL, 0, 0, Math.round(-dy * 120)));
      if (dx) events.push(mouseEvent(MOUSEEVENTF.HWHEEL, 0, 0, Math.round(dx * 120)));
      send(events);
    },

    key(key, down) {
      const vk = VK[key];
      if (vk === undefined) throw new Error(`Unsupported key: ${key}`);
      const flags = (down ? 0 : KEYEVENTF.KEYUP) | (EXTENDED.has(key) ? KEYEVENTF.EXTENDED : 0);
      send([keyEvent(vk, MapVirtualKeyW(vk, 0) as number, flags)]);
    },

    character(ch) {
      const events: Buffer[] = [];
      for (let i = 0; i < ch.length; i++) {
        const unit = ch.charCodeAt(i);
        events.push(keyEvent(0, unit, KEYEVENTF.UNICODE), keyEvent(0, unit, KEYEVENTF.UNICODE | KEYEVENTF.KEYUP));
      }
      send(events);
    },

    cursor() {
      const pt = new Int32Array(2);
      GetCursorPos(pt);
      return { x: pt[0]!, y: pt[1]! };
    },

    windows() {
      const foreground = GetForegroundWindow() as bigint | null;
      const handles: bigint[] = [];
      EnumWindows((hwnd: bigint) => {
        handles.push(hwnd);
        return true;
      }, 0);
      const out: WindowInfo[] = [];
      const cloaked = new Int32Array(1);
      for (const hwnd of handles) {
        if (!IsWindowVisible(hwnd)) continue;
        cloaked[0] = 0;
        DwmGetWindowAttribute(hwnd, 14 /* CLOAKED */, cloaked, 4);
        if (cloaked[0] !== 0) continue;
        const ex = BigInt(GetWindowLongPtrW(hwnd, -20) as number | bigint);
        const isTool = (ex & 0x80n) !== 0n && (ex & 0x40000n) === 0n;
        if (isTool && hwnd !== foreground) continue;
        const info = describe(hwnd, foreground);
        if (!info || (!info.title && !info.focused) || info.bounds.width < 2 || info.bounds.height < 2) continue;
        out.push(info);
      }
      return out;
    },

    focusWindow(id) {
      const hwnd = BigInt(id);
      if (IsIconic(hwnd)) ShowWindow(hwnd, 9 /* RESTORE */);
      if (GetForegroundWindow() === hwnd) return true;
      if (SetForegroundWindow(hwnd) && GetForegroundWindow() === hwnd) return true;
      // Windows only lets the process that produced the latest input change the
      // foreground window. A bare Alt tap makes that us; it is a documented rule,
      // not a bypass, and elevated windows still refuse.
      driver.key('alt', true);
      try {
        SetForegroundWindow(hwnd);
      } finally {
        driver.key('alt', false);
      }
      return GetForegroundWindow() === hwnd;
    },

    startMonitor(onEvent) {
      if (hooks.length) return;
      const mod = GetModuleHandleW(null);

      // MSLLHOOKSTRUCT: POINT pt (0), DWORD mouseData (8), flags (12), time (16), ULONG_PTR extra (24)
      const onMouse = (code: number, w: number | bigint, l: bigint): number | bigint => {
        if (code === 0) {
          const d = koffi.decode(l, 'int32', 8) as Int32Array;
          if (d[6] !== MAGIC) {
            const m = Number(w);
            const kind = m === 0x200 ? 'move' : m === 0x20a || m === 0x20e ? 'wheel' : 'button';
            onEvent({ kind, x: d[0]!, y: d[1]! });
          }
        }
        return CallNextHookEx(null, code, w, l) as number;
      };

      // KBDLLHOOKSTRUCT: vkCode (0), scanCode (4), flags (8), time (12), ULONG_PTR extra (16)
      const onKey = (code: number, w: number | bigint, l: bigint): number | bigint => {
        if (code === 0) {
          const d = koffi.decode(l, 'uint32', 6) as Uint32Array;
          const m = Number(w);
          if (d[4] !== MAGIC && (m === 0x100 || m === 0x104)) {
            onEvent({ kind: 'key', x: 0, y: 0, escape: d[0] === 0x1b, code: d[0]! });
          }
        }
        return CallNextHookEx(null, code, w, l) as number;
      };

      const mouseCb = koffi.register(onMouse, koffi.pointer(HookProc)) as unknown as bigint;
      const keyCb = koffi.register(onKey, koffi.pointer(HookProc)) as unknown as bigint;
      callbacks = [mouseCb, keyCb];
      const mh = SetWindowsHookExW(14 /* WH_MOUSE_LL */, mouseCb, mod, 0) as bigint | null;
      const kh = SetWindowsHookExW(13 /* WH_KEYBOARD_LL */, keyCb, mod, 0) as bigint | null;
      hooks = [mh, kh].filter((h): h is bigint => Boolean(h));
      if (hooks.length !== 2) {
        driver.stopMonitor();
        throw new Error('Could not watch for your input, so the agent will not act.');
      }
    },

    pump(waitMs) {
      if (waitMs > 0) MsgWait(0, null, waitMs, 0x04ff /* QS_ALLINPUT */, 0x0004 /* INPUTAVAILABLE */);
      while (PeekMessageW(msg, null, 0, 0, 1)) {
        /* Hook callbacks run inside PeekMessage; there is nothing to dispatch. */
      }
    },

    stopMonitor() {
      for (const h of hooks) UnhookWindowsHookEx(h);
      for (const c of callbacks) koffi.unregister(c as never);
      hooks = [];
      callbacks = [];
    },
  };

  return driver;
}
