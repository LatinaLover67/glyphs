import type { Given } from './files.ts';
import type { AppState, OverlayEvent } from './state.ts';
import type { Settings } from './settings.ts';

export type PermissionId = 'screen' | 'microphone' | 'control' | 'keyboard' | 'windows';
export interface PermissionInfo {
  id: PermissionId;
  title: string;
  why: string;
  status: 'granted' | 'denied' | 'unknown' | 'not-needed';
  /** What the button for it says, where it can be asked for right here. */
  ask?: string;
}

export interface DisplayInfo {
  id: string;
  label: string;
  primary: boolean;
}

/** A task Glyphs can do from memory. */
export interface Known {
  ask: string;
  steps: string[];
  used: number;
}

/** A reminder or a task with a time. */
export interface Planned {
  id: string;
  when: string;
  what: string;
  task: boolean;
}

/** Request/response calls available to the panel and settings windows. */
interface Area { x: number; y: number; width: number; height: number }

export interface Api {
  'app:state': () => AppState;
  'app:quit': () => void;
  /** On Windows this opens the uninstaller, which asks once more. Elsewhere Settings has asked, and `all` says whether the settings go, too. */
  'app:uninstall': (all?: boolean) => void;
  /** The first steps are done, or were skipped. */
  'app:welcomed': () => void;
  'agent:send': (text: string) => void;
  'agent:stop': () => void;
  'agent:pause': () => void;
  'agent:resume': () => void;
  'agent:approve': (id: string, yes: boolean) => void;
  'agent:answer': (id: string, text: string) => void;
  'agent:new': () => void;
  'voice:toggle': () => void;
  'voice:hush': () => void;
  /** Where the visible panel is right now, and the glass behind it. Sent on every frame that changes either. */
  'panel:layout': (solid: Area[], glass: Area & { radius: number; opacity: number }) => void;
  'panel:typing': (focused: boolean) => void;
  /** A request is being written. */
  'panel:writing': () => void;
  /** The user takes hold of the panel. */
  'panel:grab': () => void;
  /** How far the mouse is from where it took hold. */
  'panel:drag': (dx: number, dy: number) => void;
  'panel:drop': () => void;
  'panel:hide': () => void;
  /** What the user gave, already read, and what went wrong with the rest. */
  'files:add': (files: Given[], problems: string[]) => void;
  'files:remove': (id: string) => void;
  'settings:open': (section?: string) => void;
  'settings:get': () => Settings;
  'settings:set': (patch: unknown) => Settings;
  /** Starts or continues the download. How it goes is part of the state. */
  'local:install': () => void;
  'local:pause': () => void;
  'local:remove': () => void;
  /** Lets the chosen voice say a few words. */
  'voice:sample': () => void;
  /** The microphones, or null when the page finds them itself. */
  'voice:inputs': () => { id: string; name: string }[] | null;
  /** Fetches Claude Code if needed, then opens Anthropic's page to sign in. How it goes is part of the state. */
  'claude:connect': () => void;
  'claude:cancel': () => void;
  /** Changes to the model and effort that make their first move soonest. */
  'claude:quicker': () => void;
  'claude:disconnect': () => void;
  /** Looks for a new version, or installs the one that was found. */
  'update:check': () => void;
  'update:install': () => void;
  /** What it can do from memory, the one used last first. */
  'memory:list': () => Known[];
  /** Forgets one request, or all of them. */
  'memory:forget': (ask?: string) => Known[];
  /** Reminders and timed tasks, the next one first. */
  'timers:list': () => Planned[];
  'timers:remove': (id: string) => Planned[];
  'permissions:list': () => PermissionInfo[];
  'permissions:request': (id: PermissionId) => PermissionInfo[];
  'displays:list': () => DisplayInfo[];
  'history:clear': () => void;
  'history:open': () => void;
}

/** One-way pushes from the main process. */
export interface Pushes {
  state: AppState;
  settings: Settings;
  overlay: OverlayEvent;
  level: number;
  section: string;
  focus: null;
  /** The panel is about to be seen, or about to be hidden. */
  panel: 'arrive' | 'leave';
}

export type Bridge = {
  call<K extends keyof Api>(channel: K, ...args: Parameters<Api[K]>): Promise<ReturnType<Api[K]>>;
  on<K extends keyof Pushes>(channel: K, listener: (value: Pushes[K]) => void): () => void;
  platform: string;
  /** A Linux desktop that tells nobody which key was pressed. */
  wayland: boolean;
};
