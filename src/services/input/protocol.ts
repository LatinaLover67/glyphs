import type { MouseButton, Point } from './driver.ts';
import type { KeyCombo, Modifier } from './keys.ts';

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Native operations. Coordinates are native desktop coordinates. */
export type InputOp =
  | { kind: 'click'; at: Point; button: MouseButton; count: number; modifiers: Modifier[] }
  | { kind: 'move'; at: Point }
  | { kind: 'drag'; from: Point; to: Point; durationMs: number }
  | { kind: 'scroll'; at: Point; dx: number; dy: number }
  | { kind: 'type'; text: string; delayMs: number }
  | { kind: 'keys'; combos: KeyCombo[]; delayMs: number };

export type HostRequest =
  | { t: 'op'; id: number; op: InputOp }
  | { t: 'windows'; id: number }
  | { t: 'cursor'; id: number }
  /** Which letters of a text have no key on the user's keyboard. */
  | { t: 'missing'; id: number; text: string }
  | { t: 'focus'; id: number; window: string }
  /** These four only matter where the system decides about it, as Wayland does. */
  | { t: 'access'; id: number }
  | { t: 'connect'; id: number; token: string; ask: boolean; /** The window that the question of the desktop belongs to. */ over: string }
  | { t: 'screen'; id: number }
  | { t: 'blind' }
  /** Start watching for user input and allow operations. */
  | { t: 'arm' }
  /** Refuse operations but keep watching. */
  | { t: 'disarm' }
  /** Refuse operations and stop watching. */
  | { t: 'sleep' }
  /** Where our own interactive windows are; clicks there are not a takeover. */
  | { t: 'zones'; rects: Rect[]; focused: boolean }
  /** The key that is held to talk. Pressing it is not a takeover either. */
  | { t: 'talk-key'; code: number };

export type FailureCode = 'disarmed' | 'user' | 'blocked' | 'failed';

export type HostMessage =
  | { t: 'ready' }
  | { t: 'result'; id: number; ok: true; value?: unknown }
  | { t: 'result'; id: number; ok: false; code: FailureCode; message: string; typed?: number }
  /** The user nudged the mouse or scrolled: give way, then carry on. */
  | { t: 'yield'; scrolled?: boolean }
  /** The user clicked or typed somewhere else: they are in control now. */
  | { t: 'takeover'; by: 'mouse' | 'keyboard' }
  /** Esc pressed twice. */
  | { t: 'panic' }
  | { t: 'fault'; message: string };
