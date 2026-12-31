import type { Chip } from './files.ts';
import type { Category, Settings } from './settings.ts';

/**
 * Everything the interface needs to draw itself. The main process owns it and
 * pushes whole snapshots, so a window can open or reload at any moment and be right.
 */
export type Phase =
  | 'idle'
  | 'thinking'
  | 'acting'
  /** Giving way because the user moved the mouse; resumes by itself. */
  | 'yielding'
  /** The user took over; waits to be handed back. */
  | 'user'
  | 'paused'
  | 'approval'
  | 'question';

export interface ChatMessage {
  id: string;
  role: 'user' | 'agent' | 'notice' | 'error';
  text: string;
  files?: Chip[];
  /** The part of Settings this is about. */
  fix?: 'model' | 'permissions' | 'voice' | 'memory' | 'quicker' | 'undo' | 'timers' | 'hush';
}

export interface PlanStep {
  title: string;
  status: 'todo' | 'doing' | 'done';
}

export interface ApprovalRequest {
  id: string;
  category: Category;
  /** "Click “Send” in Outlook" */
  action: string;
  /** Exact content that would be typed or sent, if any. */
  detail?: string;
  reason: string;
}

export interface QuestionRequest {
  id: string;
  text: string;
  options: string[];
}

export interface VoiceState {
  status: 'off' | 'starting' | 'listening' | 'transcribing';
  /** Listens for "Hey Glyphs" and for nothing else. Only while Glyphs is out of sight. */
  waiting: boolean;
  speaking: boolean;
  caption: string;
}

/** What writes down speech, on this computer. `done` and `total` are bytes. */
export interface LocalState {
  status: 'unsupported' | 'absent' | 'downloading' | 'ready';
  hears: boolean;
  done: number;
  total: number;
  error: string;
}

/** The natural voice that reads the answers. */
export interface SpeakerState {
  status: 'absent' | 'downloading' | 'ready';
  done: number;
  total: number;
  error: string;
}

/** One the plan includes. */
export interface ModelInfo {
  id: string;
  /** "Opus 5.6" */
  name: string;
  older: boolean;
  /** How long it can be told to think, from short to long. Empty when it cannot be told. */
  efforts: Settings['claude']['effort'][];
}

/** Claude as the brain, through the user's own Claude plan. */
export interface ClaudeState {
  status: 'unsupported' | 'absent' | 'installing' | 'checking' | 'signed-out' | 'signing-in' | 'ready';
  /** The plan it is signed in with, such as "pro". */
  plan: string;
  done: number;
  total: number;
  error: string;
  /** The limit of the plan is used up until then. 0 when it is not. */
  until: number;
  models: ModelInfo[];
  /** The one in use. Differs from the setting when the plan does not include that one. */
  model: string;
}

/** New versions of Glyphs itself. `done` and `total` are bytes. */
export interface UpdateState {
  /** "off" for a copy that was not installed. "found" waits for the user, "ready" for a good moment. */
  status: 'off' | 'idle' | 'checking' | 'found' | 'loading' | 'ready' | 'installing';
  version: string;
  next: string;
  done: number;
  total: number;
  error: string;
  /** When it last looked. */
  checked: number;
  /** The system asks for a password for it, so it never happens by itself. */
  byHand: boolean;
}

export interface AppState {
  phase: Phase;
  /** One short live line: what is happening right now. */
  status: string;
  messages: ChatMessage[];
  /** Given, but not sent yet. */
  files: Chip[];
  plan: PlanStep[];
  approval: ApprovalRequest | null;
  question: QuestionRequest | null;
  voice: VoiceState;
  local: LocalState;
  speaker: SpeakerState;
  claude: ClaudeState;
  update: UpdateState;
  /** Put here by the installer, so there is an uninstaller as well. */
  installed: boolean;
  /** The system blurs what is behind the panel. Without it the panel is drawn solid. */
  glass: boolean;
  /** True only while frames are actually being captured. */
  watching: { active: boolean; screen: string };
  task: { steps: number; startedAt: number } | null;
}

export function initialState(): AppState {
  return {
    phase: 'idle',
    status: '',
    messages: [],
    files: [],
    plan: [],
    approval: null,
    question: null,
    voice: { status: 'off', waiting: false, speaking: false, caption: '' },
    local: { status: 'absent', hears: false, done: 0, total: 0, error: '' },
    speaker: { status: 'absent', done: 0, total: 0, error: '' },
    claude: { status: 'absent', plan: '', done: 0, total: 0, error: '', until: 0, models: [], model: 'sonnet' },
    update: { status: 'off', version: '', next: '', done: 0, total: 0, error: '', checked: 0, byHand: false },
    installed: false,
    glass: false,
    watching: { active: false, screen: '' },
    task: null,
  };
}

export const isRunning = (p: Phase): boolean => p !== 'idle';

/** There is a new version, and it will not install itself. */
export const updateWaits = (u: UpdateState, auto: boolean): boolean => u.status === 'found' || (u.status === 'ready' && (!auto || Boolean(u.error)));

/** Claude is connected and not at its limit. */
export const canThink = (s: Pick<AppState, 'claude'>): boolean => s.claude.status === 'ready' && s.claude.until < Date.now();

/** When the limit is over, the way one would say it: "3:40 PM", or "Friday 3:40 PM" when that is not today. */
export function clock(until: number, now = Date.now()): string {
  const at = new Date(until), sameDay = at.toDateString() === new Date(now).toDateString();
  return at.toLocaleString([], { ...(!sameDay && { weekday: 'long' }), hour: 'numeric', minute: '2-digit' });
}

/** Overlay drawing commands, in coordinates local to one display (CSS pixels). */
export type Shape =
  | { kind: 'circle'; x: number; y: number; rx: number; ry: number; label?: string }
  | { kind: 'box'; x: number; y: number; width: number; height: number; label?: string }
  | { kind: 'arrow'; x1: number; y1: number; x2: number; y2: number; label?: string }
  | { kind: 'text'; x: number; y: number; text: string };

export type OverlayEvent =
  | { t: 'cursor'; x: number; y: number; ms: number; label: string }
  | { t: 'press'; x: number; y: number; count: number; button: 'left' | 'right' | 'middle' }
  | { t: 'typing'; text: string }
  | { t: 'mode'; mode: 'working' | 'yielding' | 'asking' | 'off' }
  | { t: 'target'; rect: { x: number; y: number; width: number; height: number } | null }
  | { t: 'draw'; shapes: Shape[]; replace: boolean }
  | { t: 'clear' }
  | { t: 'style'; ink: string; cursorInk: string; motion: Settings['motion'] };
