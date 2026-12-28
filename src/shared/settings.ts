import { z } from 'zod';
import { TALK_KEY } from './talk.ts';

/** The name of a model, as Claude Code knows it: "opus" is always the newest one, "claude-opus-5-5" that very one. */
export const MODEL = /^(?!default$)[a-z][a-z0-9.-]{1,60}$/;

/** Kinds of consequence that can require the user's approval. */
export const CATEGORIES = ['send', 'purchase', 'share', 'delete', 'system', 'credentials'] as const;
export type Category = (typeof CATEGORIES)[number];

/** Money and secrets always ask. There is no setting to turn that off. */
export const ALWAYS_ASK: readonly Category[] = ['purchase', 'credentials'];

export const CATEGORY_LABEL: Record<Category, string> = {
  send: 'Sending messages or posts',
  purchase: 'Purchases and payments',
  share: 'Sharing files or access',
  delete: 'Deleting things',
  system: 'Installs, commands and system settings',
  credentials: 'Passwords and card details',
};

/** Who can speak: the voices of Kokoro that sound best in English, and the one that comes with the computer. */
export const VOICES: [id: string, name: string][] = [
  ['af_heart', 'Heart'], ['af_bella', 'Bella'], ['af_nicole', 'Nicole'], ['af_sarah', 'Sarah'], ['am_michael', 'Michael'], ['am_fenrir', 'Fenrir'], ['am_puck', 'Puck'],
  ['bf_emma', 'Emma, British'], ['bm_george', 'George, British'],
];

const lessonSchema = z.object({ when: z.string().max(120), then: z.string().min(1).max(600) });
export type Lesson = z.infer<typeof lessonSchema>;

export const settingsSchema = z.object({
  /** Which Claude, and how long it may think. What the plan does not include is not used, whatever is written here. */
  claude: z.object({
    model: z.string().regex(MODEL).default('opus'),
    effort: z.enum(['low', 'medium', 'high', 'xhigh', 'max']).default('low'),
    /** The choice the user was told is slow. Once is enough. */
    slow: z.string().max(80).default(''),
  }).prefault({}),
  maxSteps: z.number().int().min(5).max(500).default(80),
  /** The first steps are done. Only asked where no installer goes through them. */
  welcomed: z.boolean().default(false),

  capture: z.object({
    /** "auto" follows the active window. Otherwise an Electron display id. */
    display: z.string().default('auto'),
    /** Pictures per second that it checks for changes, and keeps to itself. */
    rate: z.number().int().min(1).max(30).default(30),
    readControls: z.boolean().default(true),
  }).prefault({}),

  privacy: z.object({
    /** Windows of these apps are blacked out before an image leaves the capture process. */
    hiddenApps: z.array(z.string()).default([
      '1Password', 'Bitwarden', 'KeePass', 'KeePassXC', 'LastPass', 'Dashlane', 'Keychain Access', 'Passwords',
    ]),
    history: z.enum(['off', '1d', '7d', '30d']).default('off'),
    keepScreenshots: z.boolean().default(false),
    visibleInRecordings: z.boolean().default(false),
  }).prefault({}),

  control: z.object({
    cursorSpeed: z.enum(['slow', 'natural', 'fast', 'instant']).default('natural'),
    typingDelayMs: z.number().int().min(0).max(80).default(6),
    /** What to do after the user clicks or types somewhere else mid-task. */
    afterTakeover: z.enum(['wait', 'resume']).default('wait'),
  }).prefault({}),

  approvals: z.object({
    send: z.enum(['ask', 'allow']).default('ask'),
    share: z.enum(['ask', 'allow']).default('ask'),
    delete: z.enum(['ask', 'allow']).default('ask'),
    system: z.enum(['ask', 'allow']).default('ask'),
  }).prefault({}),

  voice: z.object({
    /** Empty: found out from what is said. */
    language: z.string().max(5).default(''),
    liveCaptions: z.boolean().default(true),
    microphone: z.string().default(''),
    /** Held down to talk, in any app. Empty: the usual one of this system. */
    key: z.union([z.literal(''), z.string().regex(TALK_KEY)]).default(''),
    /** While Glyphs waits in the tray it listens for "Hey Glyphs", and for nothing else. */
    wake: z.boolean().default(true),
    /** Takes fans, keyboards and the like out of the recording. */
    noise: z.boolean().default(true),
    speak: z.enum(['off', 'answers', 'everything']).default('answers'),
    rate: z.number().min(0.6).max(2).default(1.05),
    /** Who speaks, see VOICES. */
    who: z.string().regex(/^(?:system|[a-z]{2}_[a-z]{2,12})$/).default('af_heart'),
  }).prefault({}),

  /** What the user taught Glyphs. Without `when` it is a rule for every task. */
  lessons: z.array(lessonSchema).max(60).default([]),

  /** Does again what worked before, without asking Claude for every step. */
  remember: z.boolean().default(true),

  /** Start with the computer, waiting in the tray. */
  startup: z.boolean().default(true),
  /** Fetches and installs new versions by itself, while it is not in use. */
  autoUpdate: z.boolean().default(true),
  shortcut: z.string().default('CommandOrControl+Shift+Space'),
  theme: z.enum(['system', 'light', 'dark']).default('system'),
  /** Not "system" by default: many people turn off Windows' own window effects for speed, not to have stillness everywhere. */
  motion: z.enum(['on', 'system', 'off']).default('on'),
  ink: z.string().regex(/^#[0-9a-f]{6}$/i).default('#8b3dff'),
  /** For the agent's cursor and drawings. Empty: the same as `ink`. */
  cursorInk: z.string().regex(/^(#[0-9a-f]{6})?$/i).default(''),
});

export type Settings = z.infer<typeof settingsSchema>;

export const settingsPatchSchema = z.looseObject({});

export function defaultSettings(): Settings {
  return settingsSchema.parse({});
}

/** Deep-merges a partial update and validates the result. */
export function mergeSettings(current: Settings, patch: unknown): Settings {
  const isObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
  const merge = (a: Record<string, unknown>, b: Record<string, unknown>): Record<string, unknown> => {
    const out = { ...a };
    for (const [k, v] of Object.entries(b)) {
      if (k === '__proto__' || k === 'constructor') continue;
      out[k] = isObject(v) && isObject(a[k]) ? merge(a[k], v) : v;
    }
    return out;
  };
  return settingsSchema.parse(isObject(patch) ? merge(current, patch) : current);
}
