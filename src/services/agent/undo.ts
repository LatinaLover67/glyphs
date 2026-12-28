import type { Category } from '../../shared/settings.ts';
import type { SystemDo } from './ports.ts';
import type { Touched } from './routines.ts';
import type { ParsedCall } from './tools.ts';

/**
 * What was done in a task, in words that Claude can take back later, and with
 * the exact opposite where there is one. Only the last few tasks, only in
 * memory, and gone with the conversation.
 */

/** The opposite of something: keys for that very window, a word to the system, or a reminder that goes away again. */
export type Back = { keys: string[]; window: string } | { system: SystemDo } | { timer: string };

export interface Deed {
  text: string;
  back?: Back;
  /** Sent or paid. Nothing brings that back. */
  gone?: true;
}

export interface Done { ask: string; deeds: Deed[]; at: number }

const THAT_MS = 10 * 60_000;
const BARE_MS = 2 * 60_000;
const MOST = 5;
const MOST_DEEDS = 60;

/** "that" may also mean the last thing the user typed. "task" can only mean Glyphs. */
export function readUndo(text: string): 'bare' | 'that' | 'task' | null {
  const t = text.toLowerCase().replace(/[’']/g, '').replace(/[^a-z\s]+/g, ' ').replace(/\s+/g, ' ').trim()
    .replace(/^(?:(?:hey|hi|ok|okay|no|glyphs|please|pls|just|now|can you|could you|would you)\s)+|(?:\s(?:please|pls|now|again|thanks|thank you))+$/g, '');
  if (t === 'undo') return 'bare';
  if (/^undo (?:it|this|that)$/.test(t)) return 'that';
  if (/^(?:undo|reverse|revert|take back) (?:(?:everything|all|all of it|all of that|the whole thing|the (?:last |whole )?task|the last thing)|(?:what|everything|all|the last thing|whatever|everything that|all that) (?:that )?you (?:just )?(?:did|changed)(?: (?:there|just))?)$/.test(t)) return 'task';
  if (/^(?:take|put|change|turn|set|make) (?:it|that|everything|this|them)(?: all)? back(?: (?:to )?(?:how|the way|like|what) it was(?: before)?| (?:to )?normal)?$/.test(t)) return 'task';
  return null;
}

const GONE: Category[] = ['send', 'purchase'];
const said = (s: string, n = 80): string => { const t = s.replace(/\s+/g, ' ').trim(); return t.length > n ? `${t.slice(0, n)}…` : t; };

/** One step, with what was there before it. Null when it changed nothing. */
export function deedOf(call: ParsedCall, t: Touched | null, category: Category | null): Deed | null {
  if (!['click', 'drag', 'type_text', 'press_keys', 'open_app'].includes(call.name)) return null;
  if (call.name !== 'drag' && !t) return null;
  const c = t?.control, where = t?.front?.name ? ` in ${t.front.name}${t.front.title ? ` (window "${said(t.front.title, 60)}")` : ''}` : '';
  const name = c?.name ? ` "${said(c.name)}"` : '';
  const held = c?.value && !c.secret ? `, which held "${said(c.value)}"` : '';
  const why = 'why' in call.args && call.args.why ? `, to ${said(call.args.why)}` : '';
  const text = call.name === 'click' ? `${call.args.button === 'right' ? 'Right-clicked' : 'Clicked'}${name || ' something without a name'}${c ? ` (${c.role})` : ''}${/^1/.test(c?.state ?? '') ? ', which was on' : /^0/.test(c?.state ?? '') ? ', which was off' : ''}${held}${where}${why}`
    : call.name === 'type_text' ? `Typed "${said(call.args.text, 160)}"${name ? ` into${name}` : ''}${held}${where}`
    : call.name === 'press_keys' ? `Pressed ${[call.args.keys].flat().join(', ')}${held ? ` in a field${held}` : ''}${where}${why}`
    : call.name === 'open_app' ? `Opened ${call.args.name}` : `Dragged something${why}`;
  return { text, ...(category && GONE.includes(category) && { gone: true as const }) };
}

/** The last few tasks that changed something. */
export class Past {
  private readonly all: Done[] = [];

  add(ask: string, deeds: Deed[], at = Date.now()): void {
    if (deeds.length) this.all.push({ ask, deeds: deeds.slice(-MOST_DEEDS), at });
    if (this.all.length > MOST) this.all.shift();
  }

  /** The task that is meant, which then counts as taken back. */
  take(kind: 'bare' | 'that' | 'task', now = Date.now()): Done | null {
    const last = this.all.at(-1);
    return last && (kind === 'task' || now - last.at < (kind === 'that' ? THAT_MS : BARE_MS)) ? this.all.pop()! : null;
  }

  clear(): void {
    this.all.length = 0;
  }
}

/** What Claude is asked to do about it. */
export const askBack = ({ ask, deeds }: Done): string => `Undo what you did in the last task${ask ? ` ("${said(ask, 200)}")` : ''}. These were your steps, the newest last:
${deeds.map((d) => `- ${d.text}${d.gone ? ' [this cannot be taken back, so leave it]' : ''}`).join('\n')}
Take them back, the newest first, until everything is the way it was before: with the undo of the app itself in the same window where that is certain to hit only your own steps, but never in a file manager such as File Explorer or Finder, because its undo also reaches what the user did in other folders. Otherwise by hand, such as switching something back, giving a file its old name, or closing what you opened. Undo nothing that is not in this list, and leave alone what the user has changed since. Say plainly what could not be taken back.`;

/** Added to the answer by Glyphs itself, whatever Claude says. */
export const stays = (deeds: Deed[]): string => {
  const gone = deeds.filter((d) => d.gone).map((d) => d.text.replace(/, to .*$/, ''));
  return gone.length ? ` I cannot take this back: ${gone.join('; ')}.` : '';
};
