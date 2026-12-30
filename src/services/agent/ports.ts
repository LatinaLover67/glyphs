import type { OverlayEvent } from '../../shared/state.ts';
import type { MouseButton, Point, WindowInfo } from '../input/driver.ts';
import type { KeyCombo, Modifier } from '../input/keys.ts';
import type { Rect } from '../input/protocol.ts';
import type { UiElement } from '../ui-tree/types.ts';
import type { Settling } from '../capture/rest.ts';

/**
 * What the agent engine needs from the rest of the app. The engine knows
 * nothing about Electron or native APIs, so it can be tested with fakes.
 *
 * All positions here are display-independent desktop coordinates.
 */

export interface ScreenInfo {
  id: string;
  /** 1-based position in the list the model is told about. */
  index: number;
  count: number;
  label: string;
  bounds: Rect;
}

export interface Observation {
  screen: ScreenInfo;
  /** What the full image shows, in desktop coordinates. Usually the whole screen; it may reach past its edge. */
  view: Rect;
  /** Image size as sent to the model; coordinates refer to this. */
  image: { width: number; height: number };
  /** The picture, as a data URL. */
  images: string[];
  elements: Map<string, UiElement>;
  /** The controls are read while Claude already looks at the picture. Until this is over, `elements` may be empty. */
  ready?: Promise<void>;
  truncated: boolean;
  windows: Map<string, WindowInfo>;
  front: WindowInfo | null;
  /** Names of private apps that were blacked out. */
  hidden: string[];
}

export interface Perception {
  start(): Promise<void>;
  stop(): void;
  /** The image has exactly the size of `frame` and shows the part of the screen around the front window. */
  /** `behind`: also what our own panel covers. `passing`: only a picture on the way, without the controls; `drift` still compares with the one before. */
  observe(o: { frame: { width: number; height: number }; screen?: number; behind?: boolean; passing?: boolean }, signal: AbortSignal): Promise<Observation>;
  /** The same without a picture: which window is in front, and all its controls. Takes a fraction of the time. */
  controls(signal: AbortSignal): Promise<Observation>;
  /** Resolves once the screen has reacted to what was done at `since` and is at rest again. False when nothing changed at all. */
  settle(o: Settling, signal: AbortSignal): Promise<boolean>;
  /** How much the area around a point changed since the last observation, 0 to 1. */
  drift(at: Point): Promise<number>;
  controlAt(at: Point): Promise<UiElement | null>;
  focusedControl(): Promise<UiElement | null>;
  frontWindow(): Promise<WindowInfo | null>;
}

export type DesktopOp =
  | { kind: 'click'; at: Point; button: MouseButton; count: number; modifiers: Modifier[] }
  | { kind: 'move'; at: Point }
  | { kind: 'drag'; from: Point; to: Point }
  | { kind: 'scroll'; at: Point; dx: number; dy: number }
  | { kind: 'type'; text: string }
  | { kind: 'keys'; combos: KeyCombo[] };

export type OpResult =
  | { ok: true }
  | { ok: false; code: 'user' | 'disarmed' | 'blocked' | 'failed'; message: string; typed?: number };

export interface InputPort {
  arm(): Promise<void>;
  disarm(): void;
  sleep(): void;
  perform(op: DesktopOp, label: string, signal: AbortSignal): Promise<OpResult>;
  focusWindow(id: string): Promise<boolean>;
}

export interface Opened {
  ok: boolean;
  name: string;
  message: string;
}

export interface Opening {
  name: string;
  open(): Promise<Opened>;
  /** What is to be looked up there, with the search bar of the site. `anew`: in a certain browser, so not in the page that is there. */
  seek?: { what: string; site: string; anew: boolean };
}

export interface AppsPort {
  /** What the user's words ask to open, as far as there is no doubt about it, and what is left to do then. `here` is the website in front. */
  plan(request: string, here?: string | null): Promise<{ things: Opening[]; rest: string } | null>;
  /** An app, website or settings page by the name the model gives it. */
  open(name: string): Promise<Opened>;
}

export type Folder = 'desktop' | 'documents' | 'downloads' | 'pictures' | 'music' | 'videos';

/** What the system itself can be told, without a mouse. */
export type SystemDo =
  | { do: 'volume'; to: number }
  | { do: 'mute'; on: boolean }
  | { do: 'dark'; on: boolean }
  | { do: 'folder'; name: string; in: Folder }
  /** Takes away a folder it made itself, as long as nothing is in it. */
  | { do: 'unfolder'; path: string }
  /** The same for one that was made by hand in this window of File Explorer. */
  | { do: 'unfolder-here'; window: string; name: string; since: number }
  | { do: 'lock' };

export interface SystemPort {
  /** `back` undoes it. Rejects with words for the user when it did not work. */
  do(what: SystemDo): Promise<{ said: string; back?: SystemDo }>;
}

/** Reminders and tasks with a time. */
export interface TimersPort {
  /** Null when it is about something else. `id` when one was set. */
  hear(text: string): { said: string; id?: string } | null;
  drop(id: string): void;
}

export interface OverlayPort {
  /** Positions inside overlay events are desktop coordinates; the port localises them. */
  send(event: OverlayEvent): void;
  /** False where nothing can be drawn on top of the screen. */
  readonly able?: boolean;
}

export interface SpeechPort {
  say(text: string, kind: 'answer' | 'narration' | 'prompt'): void;
  hush(): void;
}

export interface JournalEntry {
  kind: 'task' | 'action' | 'approval' | 'answer' | 'error' | 'stop';
  text: string;
  app?: string;
  outcome?: string;
  screenshot?: string;
}

export interface JournalPort {
  write(entry: JournalEntry): void;
}
