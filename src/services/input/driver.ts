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
  /** It fills the screen, and covers what else is on top there. Only said where that matters. */
  full?: boolean;
  /** The system does not tell where this window is, so its bounds are those of all screens. */
  loose?: boolean;
}

/** Input that did NOT come from this application. */
export interface UserEvent {
  /** `some` is a key or a button, where the system does not say which. */
  kind: 'move' | 'button' | 'wheel' | 'key' | 'some';
  x: number;
  y: number;
  /** Set for key-down events of the Escape key, used for the Esc Esc stop. */
  escape?: boolean;
  /** Where the pointer was before it moved, if that is known. */
  from?: Point;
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
  /** Where the system presses the keys of the user's keyboard for us: whether this one is on it. */
  can?(ch: string): boolean;
  cursor(): Point;
  windows(): WindowInfo[];
  focusWindow(id: string): boolean;
  /** Installs a listener that only reports input the agent did not generate. */
  startMonitor(onEvent: (e: UserEvent) => void): void;
  /** Must be called often; waits up to `waitMs` for native messages. */
  pump(waitMs: number): void;
  stopMonitor(): void;
  /** How long to do nothing now, so that the user can be heard. Only where our own actions drown them out. */
  rest?(typing?: boolean): number;
  /** During such a pause: whether the user is there turns out any moment, so it is worth waiting for. */
  readonly unsure?: boolean;
  /** Types in bursts with pauses, so the letters of one do not need any between them. */
  readonly bursts?: boolean;
  /** Asks the system for what it needs, which may bring up the system's own question. `ask` is false when nobody is there to answer. */
  connect?(token: string, ask: boolean, over: string): Promise<Granted>;
  /** Where the part that looks at the screen finds it. From then on somebody is looking. */
  screen?(): ScreenSource;
  /** Nobody is looking anymore. */
  blind?(): void;
  /** What this desktop lets an app do. */
  access?(): Access;
}

export interface Access {
  /** `open`: the desktop offers it to every app. `asks`: it asks the user first. `none`: not at all, and `why` says it. */
  way: 'open' | 'asks' | 'none';
  /** Allowed right now. */
  ready: boolean;
  /** The desktop tells where windows are. */
  places: boolean;
  why?: string;
}

/** What the system allowed. `token` spares the user the question the next time. */
export interface Granted { ok: boolean; token?: string; why?: string }
/** `pipe` is a line that hands over the picture. Without one, the desktop gives it to whoever asks. */
export interface ScreenSource { pipe?: string; streams: { node: number; box: { x: number; y: number; width: number; height: number } }[] }
