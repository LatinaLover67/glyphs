import type { Granted, MouseButton, Point, ScreenSource } from '../driver.ts';

/** What moves the pointer and presses keys in a Wayland session. Places count as windows do there. */
export interface Hands {
  connect(token: string, ask: boolean, over: string): Promise<Granted>;
  readonly ready: boolean;
  screen(): ScreenSource;
  moveTo(p: Point): void;
  button(button: MouseButton, down: boolean): void;
  /** Whole notches, down and to the right. */
  wheel(dx: number, dy: number): void;
  key(code: number, down: boolean): void;
  /** The key with this letter on it, for the shortcuts of apps. */
  sign(ch: string, down: boolean): void;
  character(ch: string): void;
  /** Whether it has a key for that. */
  can(ch: string): boolean;
  /** Handles what has come in, after waiting for it at most that long. */
  pump(ms: number): void;
  /** Starts and stops telling what the user does. */
  listen(on: boolean): void;
  /** Since when it would have heard the user. */
  readonly heard: number;
  /** The desktop is that late with everything at the moment. */
  readonly behind?: number;
  /** It is about to turn out whether the user is there. */
  readonly unsure: boolean;
  /** Knows exactly which news come from itself. */
  readonly sure: boolean;
  /** Gives everything back that the system lent. */
  rest(): void;
}
