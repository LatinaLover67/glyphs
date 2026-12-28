import koffi from 'koffi';
import { xserver } from './linux.ts';

/** How often the key is looked at. */
const LOOK_MS = 15;
/** Another key pressed this soon makes it a shortcut, such as Ctrl and C. Later on people may type or play while they talk. */
const SHORTCUT_MS = 400;

/** Asks the system about keys, by the system's own numbers. */
export interface Keys {
  isDown(code: number): boolean;
  /** The number of a key, by the name browsers give it. */
  number(name: string): number;
  /** Every key that makes a shortcut together with another. */
  others: number[];
  /** Ctrl, Alt and the like. Together with these a function key means something else. */
  modifiers: number[];
}

export interface TalkKeyDeps {
  keys: Keys;
  /** The name of the key that is held to talk. */
  key: () => string;
  onPress: () => void;
  onRelease: () => void;
  /** It was a shortcut after all. */
  onCancel: () => void;
}

/**
 * Notices that one key is being held, in whatever app. It asks the system about
 * that key instead of listening to the keyboard, so what the user types never
 * passes through here. Other keys are looked at for a moment after it went down,
 * only to tell a shortcut from talking.
 */
export class TalkKey {
  private readonly d: TalkKeyDeps;
  private timer: NodeJS.Timeout | undefined;
  /** `idle` until it goes down; `spent` until it is let go again. */
  private state: 'idle' | 'talking' | 'spent' = 'spent';
  private name = '';
  private since = 0;
  /** What was down already when it began. */
  private before = new Set<number>();

  constructor(deps: TalkKeyDeps) {
    this.d = deps;
  }

  start(): void {
    this.timer ??= setInterval(() => this.look(), LOOK_MS);
  }

  stop(): void {
    clearInterval(this.timer);
    this.timer = undefined;
  }

  look(now = Date.now()): void {
    const { keys } = this.d, name = this.d.key();
    if (name !== this.name) {
      // Just chosen, so it is still being pressed.
      if (this.state === 'talking') this.d.onCancel();
      this.name = name;
      this.state = 'spent';
    }
    const code = keys.number(name);
    if (!keys.isDown(code)) {
      const was = this.state;
      this.state = 'idle';
      if (was === 'talking') this.d.onRelease();
      return;
    }
    if (this.state === 'idle') {
      if (!keys.modifiers.includes(code) && keys.modifiers.some((k) => keys.isDown(k))) {
        this.state = 'spent';
        return;
      }
      this.state = 'talking';
      this.since = now;
      this.before = new Set(keys.others.filter((k) => keys.isDown(k)));
      this.d.onPress();
    } else if (this.state === 'talking' && now - this.since < SHORTCUT_MS && keys.others.some((k) => k !== code && !this.before.has(k) && keys.isDown(k))) {
      this.state = 'spent';
      this.d.onCancel();
    }
  }
}

const range = (from: number, to: number): number[] => Array.from({ length: to - from + 1 }, (_, i) => from + i);

/** The number a key has on this system. */
export function keyNumber(name: string, platform = process.platform): number {
  const f = /^F(\d+)$/.exec(name);
  if (platform === 'darwin') {
    if (f) return [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90][Number(f[1]) - 1] ?? -1;
    return { ControlRight: 62, AltRight: 61, Insert: 114 }[name] ?? -1;
  }
  if (platform === 'linux') {
    const n = Number(f?.[1]);
    if (f) return n <= 10 ? 66 + n : n <= 12 ? 84 + n : 178 + n;
    return { ControlRight: 105, AltRight: 108, Insert: 118, Pause: 127, ScrollLock: 78 }[name] ?? -1;
  }
  if (f) return 0x6f + Number(f[1]);
  return { ControlRight: 0xa3, AltRight: 0xa5, Insert: 0x2d, Pause: 0x13, ScrollLock: 0x91 }[name] ?? -1;
}

export function systemKeys(): Keys {
  if (process.platform === 'darwin') {
    const KeyState = koffi.load('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics').func('bool CGEventSourceKeyState(int32 source, uint16 key)');
    const modifiers = [54, 55, 58, 59, 61, 62];
    return {
      isDown: (k) => k >= 0 && Boolean(KeyState(1 /* the hardware */, k)), number: (n) => keyNumber(n), modifiers,
      others: range(0, 127).filter((k) => k < 54 || k > 63),
    };
  }
  if (process.platform === 'linux') {
    const x = xserver();
    const query = x?.lib.func('int XQueryKeymap(void *d, _Out_ uint8 *keys)');
    const down = Buffer.alloc(32);
    let at = 0;
    return {
      // One answer covers the whole keyboard, so it is asked for once each time all of them are looked at.
      isDown: (k) => {
        if (!x || !query || k < 0) return false;
        if (performance.now() - at > 5) {
          query(x.display, down);
          at = performance.now();
        }
        return (down[k >> 3]! & (1 << (k & 7))) !== 0;
      },
      number: (n) => keyNumber(n), modifiers: [37, 105, 64, 108, 133, 134],
      // Without Shift, Ctrl, Alt, Super and the locks.
      others: range(9, 247).filter((k) => ![37, 50, 62, 64, 66, 77, 105, 108, 133, 134].includes(k)),
    };
  }
  const GetAsyncKeyState = koffi.load('user32.dll').func('int16 __stdcall GetAsyncKeyState(int key)');
  return {
    // The lowest bit only says that it was pressed at some time.
    isDown: (k) => k >= 0 && ((GetAsyncKeyState(k) as number) & 0x8000) !== 0, number: (n) => keyNumber(n),
    modifiers: [0xa2, 0xa3, 0xa4, 0xa5, 0x5b, 0x5c],
    // Without the mouse, Shift, Ctrl and Alt.
    others: range(0x08, 0xfe).filter((k) => (k < 0x10 || k > 0x12) && (k < 0xa0 || k > 0xa5)),
  };
}
