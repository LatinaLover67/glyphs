import { z } from 'zod';

/**
 * Everything the agent can do. `talk.ts` puts what Claude says into these words,
 * and nothing that is not in this list ever happens.
 */

const EFFECTS = ['none', 'send', 'purchase', 'share', 'delete', 'system', 'credentials'] as const;

const why = z.string().max(80).default('').describe('What this does, in 2 to 6 words, shown to the user next to the cursor. Example: "Open the File menu".');
const effect = z
  .enum(EFFECTS)
  .catch('none')
  .default('none')
  .describe('The real-world consequence, if any: send (message, post, form), purchase, share (files or access), delete, system (install, settings, commands, consent), credentials. Use "none" for navigation and reversible edits.');
const x = z.number().optional();
const y = z.number().optional();
const element = z.string().optional().describe('Id of a listed control, such as "e12". Prefer this over coordinates when the control is listed.');

const point = z.object({ x: z.number(), y: z.number() });

export const toolSchemas = {
  click: {
    description: 'Click a control or a point on the screen.',
    schema: z.object({
      element, x, y,
      called: z.string().max(200).optional().describe('The name of a control that may only come up now. It is waited for.'),
      button: z.enum(['left', 'right', 'middle']).default('left'),
      count: z.number().int().min(1).max(3).default(1).describe('2 for a double click, 3 to select a line.'),
      modifiers: z.array(z.string()).default([]).describe('Keys to hold, such as ["ctrl"].'),
      why, effect,
    }),
  },
  move: {
    description: 'Move the pointer without clicking, to reveal a hover menu or tooltip.',
    schema: z.object({ element, x, y, why }),
  },
  drag: {
    description: 'Press at one point, drag to another and release. For selecting, moving or resizing.',
    schema: z.object({ from: point, to: point, why, effect }),
  },
  scroll: {
    description: 'Scroll at a point.',
    schema: z.object({
      element, x, y,
      direction: z.enum(['up', 'down', 'left', 'right']),
      amount: z.number().min(1).max(30).default(5).describe('Wheel notches. 5 is roughly half a page.'),
      why,
    }),
  },
  type_text: {
    description: 'Type text into whatever has keyboard focus. Click the field first. Never use this for passwords.',
    schema: z.object({
      text: z.string().max(8000),
      submit: z.boolean().default(false).describe('Press Enter afterwards.'),
      why, effect,
    }),
  },
  press_keys: {
    description: 'Press keys or shortcuts, in order. Examples: ["ctrl+s"], ["tab","tab","enter"].',
    schema: z.object({ keys: z.union([z.array(z.string()).min(1).max(40), z.string()]), why, effect }),
  },
  open_app: {
    description: 'Open an app, website or settings page by name, or bring an app forward that is already running.',
    schema: z.object({ name: z.string().min(1).max(100), why }),
  },
  focus_window: {
    description: 'Bring an open window to the front by its id, such as "w2".',
    schema: z.object({ window: z.string(), why }),
  },
  look: {
    description: 'Get a fresh image. Give a screen number to look at another screen.',
    schema: z.object({ screen: z.number().int().optional() }),
  },
  wait: {
    description: 'Wait for something to load or finish.',
    schema: z.object({ seconds: z.number().min(0.2).max(30).default(1), why }),
  },
  draw: {
    description: 'Draw on top of the screen to point things out or teach. The user sees this; apps do not. Drawings stay until cleared or replaced.',
    schema: z.object({
      shapes: z.array(z.object({
        kind: z.enum(['circle', 'box', 'arrow', 'text']),
        element: z.string().optional().describe('Draw around this listed control instead of giving coordinates.'),
        x: z.number().optional(), y: z.number().optional(),
        x2: z.number().optional().describe('Opposite corner of a box, tip of an arrow, or a point on a circle’s edge.'),
        y2: z.number().optional(),
        label: z.string().max(140).optional(),
      })).max(12),
      keep: z.boolean().default(false).describe('Keep earlier drawings as well.'),
    }),
  },
  set_plan: {
    description: 'Show or update a short checklist for tasks with three or more steps. Send the whole list each time.',
    schema: z.object({
      steps: z.array(z.object({ title: z.string().max(80), status: z.enum(['todo', 'doing', 'done']) })).max(10),
    }),
  },
  ask_user: {
    description: 'Ask a question and wait for the answer. Only when you cannot reasonably decide yourself.',
    schema: z.object({ question: z.string().max(300), options: z.array(z.string().max(60)).max(4).default([]) }),
  },
} as const;

export type ToolName = keyof typeof toolSchemas;
export type ToolArgs<K extends ToolName> = z.infer<(typeof toolSchemas)[K]['schema']>;
export type ParsedCall = { [K in ToolName]: { name: K; args: ToolArgs<K> } }[ToolName];

/** Repairs the argument shapes models commonly get wrong before validating. */
function repair(name: string, raw: Record<string, unknown>): Record<string, unknown> {
  const a = { ...raw };
  const pair = (v: unknown): [number, number] | null =>
    Array.isArray(v) && v.length === 2 && v.every((n) => Number.isFinite(Number(n))) ? [Number(v[0]), Number(v[1])] : null;
  const coordinate = pair(a.coordinate) ?? pair(a.coordinates) ?? pair(a.point) ?? pair(a.x);
  if (coordinate) [a.x, a.y] = coordinate;
  for (const k of ['x', 'y', 'x2', 'y2', 'amount', 'seconds', 'count', 'screen']) {
    if (typeof a[k] === 'string' && a[k] !== '' && Number.isFinite(Number(a[k]))) a[k] = Number(a[k]);
  }
  for (const k of ['from', 'to']) {
    const p = pair(a[k]);
    if (p) a[k] = { x: p[0], y: p[1] };
  }
  if (typeof a.modifiers === 'string') a.modifiers = a.modifiers ? a.modifiers.split('+') : [];
  if (name === 'press_keys' && a.keys === undefined && a.key !== undefined) a.keys = a.key;
  for (const k of Object.keys(a)) if (a[k] === null) delete a[k];
  if (typeof a.why === 'string') a.why = a.why.slice(0, 80);
  return a;
}

export function parseCall(name: string, json: string): ParsedCall {
  if (!Object.hasOwn(toolSchemas, name)) throw new Error(`There is no tool called "${name}".`);
  let raw: unknown;
  try {
    raw = json.trim() ? JSON.parse(json) : {};
  } catch {
    throw new Error('The arguments were not valid JSON.');
  }
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) throw new Error('The arguments must be an object.');
  const result = toolSchemas[name as ToolName].schema.safeParse(repair(name, raw as Record<string, unknown>));
  if (!result.success) {
    throw new Error(result.error.issues.map((i) => `${i.path.join('.') || 'arguments'}: ${i.message}`).join('; '));
  }
  return { name, args: result.data } as ParsedCall;
}
