import type { OverlayEvent } from '../../shared/state.ts';
import type { MouseButton, Point, WindowInfo } from '../input/driver.ts';
import type { KeyCombo, Modifier } from '../input/keys.ts';
import type { Rect } from '../input/protocol.ts';
import type { UiElement } from '../ui-tree/types.ts';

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
  observe(o: { frame: { width: number; height: number }; screen?: number }, signal: AbortSignal): Promise<Observation>;
  /** The same without a picture: which window is in front, and all its controls. Takes a fraction of the time. */
  controls(signal: AbortSignal): Promise<Observation>;
  /** Resolves once the screen has reacted to what was done at `since` and is at rest again. False when nothing changed at all. */
  settle(o: { since: number; quietMs: number; maxMs: number }, signal: AbortSignal): Promise<boolean>;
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
}

export interface AppsPort {
  /** What the user's words ask to open, as far as there is no doubt about it, and what is left to do then. */
  plan(request: string): Promise<{ things: Opening[]; rest: string } | null>;
  /** An app, website or settings page by the name the model gives it. */
  open(name: string): Promise<Opened>;
}

export interface OverlayPort {
  /** Positions inside overlay events are desktop coordinates; the port localises them. */
  send(event: OverlayEvent): void;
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
