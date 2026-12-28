/**
 * Platform contract for the input host process.
 *
 * All coordinates here are *native desktop coordinates*: physical pixels on
 * Windows and Linux, points on macOS. Conversion from display-independent coordinates
 * happens in the main process, which is the only side that knows about displays.
 */

export interface Point {
  x: number;
  y: number;
}

export type MouseButton = 'left' | 'right' | 'middle';

export interface WindowInfo {
  id: string;
  title: string;
  /** Executable or bundle name, e.g. "notepad.exe", "TextEdit" or "gedit". */
  app: string;
  /** What people call the app, e.g. "Google Chrome". */
  name: string;
  pid: number;
  bounds: { x: number; y: number; width: number; height: number };
  focused: boolean;
  minimized: boolean;
  /**
   * True when the OS will refuse our input for this window (an elevated window
   * on Windows). We report it and stop; we never try to work around it.
   */
  protected: boolean;
}

/** Input that did NOT come from this application. */
export interface UserEvent {
  kind: 'move' | 'button' | 'wheel' | 'key';
  x: number;
  y: number;
  /** Set for key-down events of the Escape key, used for the Esc Esc stop. */
  escape?: boolean;
  /** The system's own number of the key. */
  code?: number;
}

export interface InputDriver {
  moveTo(p: Point): void;
  button(button: MouseButton, down: boolean, p: Point, clickCount: number): void;
  /** Positive dy scrolls content down, positive dx scrolls content right. Unit: wheel notches. */
  wheel(dx: number, dy: number, p: Point): void;
  key(key: string, down: boolean): void;
  /** Types a single code point, independent of the active keyboard layout. */
  character(ch: string): void;
  cursor(): Point;
  windows(): WindowInfo[];
  focusWindow(id: string): boolean;
  /** Installs a listener that only reports input the agent did not generate. */
  startMonitor(onEvent: (e: UserEvent) => void): void;
  /** Must be called often; waits up to `waitMs` for native messages. */
  pump(waitMs: number): void;
  stopMonitor(): void;
}
