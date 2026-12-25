import { createHash } from 'node:crypto';
import { isHarmless, readAddress } from '../apps/places.ts';
import type { WindowInfo } from '../input/driver.ts';
import type { UiElement } from '../ui-tree/types.ts';
import { core, words } from './lessons.ts';
import { bare, vary } from './pattern.ts';
import type { Observation } from './ports.ts';
import type { ParsedCall } from './tools.ts';

/**
 * What worked once is done again without thinking. A routine holds the steps of
 * a request, each with what it was done to: a control with a name, in a certain
 * app. Before each step the same thing has to be there in the same state. When
 * it is not, Claude goes on from that point, so a routine is never more than a
 * head start.
 */

/** A control as it can be found again. */
interface Spot {
  role: string;
  name: string;
  /** Switched on, chosen, open. The same click on a switch does the opposite when that differs. */
  state: string;
  /** A fingerprint of what stood in it, when several have the same name, such as the name fields of files. */
  holds?: string;
  /** What stood in it, when the request named it: "report", and its ending. */
  about?: string;
  ext?: string;
  /** Another name than last time. */
  says?: string;
}

type Doing =
  | { do: 'open'; name: string }
  | { do: 'click'; app: string; on: Spot; button: 'left' | 'right' | 'middle'; count: number; modifiers: string[] }
  | { do: 'type'; app: string; text: string; submit: boolean; into: string }
  | { do: 'keys'; app: string; keys: string[]; into: string };

/** `along`: came in the same answer as the step before it, without a look in between. */
export type Step = Doing & { why: string; along?: true };

export interface Routine {
  /** The request, without its politeness. */
  ask: string;
  steps: Step[];
  /** Nothing is left to do after these steps. */
  whole: boolean;
  /** How the last thing it touched looked before and after, as fingerprints: what it was is nobody's business. */
  proof?: { before: string; after: string; /** The window alone, when what was typed last stood in the control afterwards. */ shape?: string };
  /** The rules the user had taught for it, as a fingerprint. With others it is a different task. */
  rules: string;
  used: number;
  at: number;
  /** It went wrong with other names, so it is good for its own ones only. */
  stiff?: true;
  /** With other names than it was learnt with. Never kept like this. */
  varied?: true;
}

export interface RoutinesPort {
  /** `text` is the request in the user's own words. */
  find(ask: string, rules: string, text?: string): Routine | null;
  keep(r: Routine): void;
  /** It worked once more. */
  worked(ask: string): void;
  drop(ask: string): void;
  /** Only for its own names from now on. */
  stiffen(ask: string): void;
}

const MOST = 200;
const MOST_STEPS = 40;

/** What these mean changes from one time to the next. */
const VAGUE = new Set(('it this that these those them they there again another other others different same more else back previous next last latest newest new recent recently ' +
  'first second third one ones today tonight tomorrow yesterday current currently unread random undo redo instead also too he she him her').split(' '));
/** A request that is over once it is done. Everything else wants to know something, and that takes a look. */
const DOES = /^(?:open|start|launch|turn|switch|set|change|close|play|pause|mute|unmute|enable|disable|go|put|make|create|add|type|write|click|press|select|maximi[sz]e|minimi[sz]e|save|rename|move|zoom|sort|connect|disconnect|activate|deactivate|stop)\b/;
const ASKS = /\b(?:what|whats|which|who|when|where|why|how|whether|if|tell|say|check|find|read|look|explain|list|count|many|much)\b/;
const FAILED = /\b(?:could ?n[o’']?t|cannot|can[’']?t|unable|did ?n[o’']?t|was ?n[o’']?t|is ?n[o’']?t|no longer|not (?:able|possible|there|found|work)|sorry|failed|unfortunately)\b/i;
/** It went the wrong way and came back. That is not worth repeating. */
const BACK = /^(?:escape|esc|ctrl\+z|alt\+left|meta\+z)$/i;
/** Nothing like this is ever written down. */
const SECRET = /\b(?:pass ?words?|pass ?codes?|pass ?phrases?|pins?|cvv|cvc|ssn|social security|cards?|iban|account number|tokens?|secrets?|api keys?|codes?)\b|\d(?: ?\d){7,}/;
/** Their names are content, such as a mail or a file, so they only count when the request names them. */
const CONTENT = new Set(['link', 'listitem', 'treeitem', 'dataitem', 'document']);

/** Numbers in a name are often a count or a time. */
const plain = (name: string): string => name.toLowerCase().replace(/\d+/g, '#').replace(/\s+/g, ' ').trim();
const appOf = (w: Pick<WindowInfo, 'app'> | null): string => (w?.app ?? '').toLowerCase();
/** What has the keyboard. The name of a text is what it is about, and may be another one next time. */
const field = (e: UiElement | null): string => (e ? `${e.role}|${CONTENT.has(e.role) || e.role === 'textbox' ? '' : plain(e.name)}` : '');
const print = (s: string): string => createHash('sha256').update(s).digest('hex').slice(0, 16);
const looks = (e: UiElement | null): string => (e ? [e.role, plain(e.name), e.state ?? '', e.value ?? ''].join('|') : '');
const named = (text: string, ask: string): boolean => {
  const said = new Set(words(ask)), all = words(text.trim().replace(/\.[a-z]\w{1,3}$/i, ''));
  return all.length > 0 && all.every((w) => said.has(w));
};

/** The name a request is remembered by, or null when it can mean something else tomorrow. */
export function askOf(text: string): string | null {
  const ask = core(text), all = words(ask);
  return all.length >= 2 && all.length <= 30 && !all.some((w) => VAGUE.has(w)) && !SECRET.test(ask) ? ask : null;
}

export const rulesOf = (taught: string[]): string => (taught.length ? print(taught.toSorted().join('\n')) : '');

/** What a click really hits: a word on a button is the button. Null when it has no name to find it by. */
export function hit(e: UiElement | null): UiElement | null {
  const c = e?.role === 'other' ? (e.within ?? null) : e;
  return c?.name ? c : null;
}

/** Whether this is the control of the step, in the same state as then. */
export const fits = (step: Step, e: UiElement | null): boolean =>
  step.do !== 'click' || (e !== null && meant(step.on, e) && (e.state ?? '') === step.on.state);

/** The control by its role and name, and by what stands in it where the request says that. */
function meant(on: Spot, e: UiElement): boolean {
  if (e.role !== on.role || (on.says ? words(e.name).join(' ') !== on.says : plain(e.name) !== on.name)) return false;
  if (!on.about) return true;
  const { said, ext } = bare(e.value ?? '');
  return said === on.about && ext === (on.ext ?? '');
}

/** Looked up with the bar of the browser, or with the address of the results. Websites have a search bar of their own for that. */
const pastTheSite = (r: Routine): boolean => r.steps.some((s, i) => {
  const next = r.steps[i + 1];
  if (s.do !== 'keys' || next?.do !== 'type' || !/^(?:(?:ctrl|meta)\+[lk]|alt\+d|ctrl\+e|f6)$/i.test(s.keys.at(-1) ?? '')) return false;
  const address = readAddress(next.text);
  return !address || !isHarmless(address);
});

/** Whether these words stand in the control or are its name. */
const shows = (e: UiElement | null, text: string): boolean => {
  const { said } = bare(text);
  return Boolean(said && e && [e.value ?? '', e.name].some((v) => bare(v).said === said));
};
export const typedLast = (steps: Step[]): string => steps.findLast((s) => s.do === 'type')?.text ?? '';

/** What a step was done to. */
export interface Touched {
  front: WindowInfo | null;
  control: UiElement | null;
  /** How many of this role and name there are in the window. */
  among?: number;
  /** Fingerprint of the window before it, see `sceneOf`. */
  scene?: string;
}

/** Writes down what is done during a task, as far as it can be done again. */
export class Trace {
  readonly ask: string;
  readonly rules: string;
  readonly steps: Step[] = [];
  private whole = true;
  private spoiled = false;
  private before = '';
  private scene = '';
  private after = '';
  private shape = '';

  constructor(ask: string, taught: string[] = []) {
    this.ask = ask;
    this.rules = rulesOf(taught);
  }

  /** From here on it takes Claude. */
  cut(): void {
    this.whole = false;
  }

  add(call: ParsedCall, t: Touched | null, along: boolean): void {
    if (call.name === 'press_keys' && [call.args.keys].flat().some((k) => BACK.test(k.trim()))) this.spoiled = true;
    if (['wait', 'look', 'set_plan'].includes(call.name) || !this.whole) return;
    // It turned out not to be needed.
    if (!t && ['click', 'type_text', 'press_keys', 'open_app'].includes(call.name)) return;
    const step = t && this.steps.length < MOST_STEPS ? this.read(call, t) : null;
    if (!step) return this.cut();
    this.steps.push({ ...step, why: 'why' in call.args ? call.args.why : '', ...(along && { along }) });
    this.before = looks(t!.control);
    this.scene = t!.scene ?? '';
    this.after = '';
  }

  private read(call: ParsedCall, { front, control, among = 1 }: Touched): Doing | null {
    if ('effect' in call.args && call.args.effect !== 'none') return null;
    const app = appOf(front);
    if (call.name === 'open_app') return { do: 'open', name: call.args.name };
    if (!app) return null;
    const into = field(control);
    switch (call.name) {
      case 'click': {
        if (!control?.name || control.role === 'other' || control.name.length > 60) return null;
        if (CONTENT.has(control.role) && !named(control.name, this.ask)) return null;
        const { button, count, modifiers } = call.args;
        // One of several, with nothing to tell it by: next time it could be another file or row.
        if (among > 1 && !control.value) return null;
        return { do: 'click', app, button, count, modifiers, on: { role: control.role, name: plain(control.name), state: control.state ?? '', ...(among > 1 && { holds: print(control.value!) }), ...(control.value && named(control.value, this.ask) && { about: bare(control.value).said, ext: bare(control.value).ext }) } };
      }
      // Only the user's own words. What Claude made up is made up anew, and is kept nowhere.
      case 'type_text': return named(call.args.text, this.ask) ? { do: 'type', app, text: call.args.text, submit: call.args.submit, into } : null;
      case 'press_keys': return { do: 'keys', app, keys: [call.args.keys].flat(), into };
      default: return null;
    }
  }

  /** How things look once the screen has settled. */
  settled({ scene, shape, control }: Scene): void {
    if (!this.whole) return;
    this.after = scene;
    this.shape = shows(control, typedLast(this.steps)) ? shape : '';
  }

  /** What is worth keeping, once the task has ended with these words. */
  result(said: string, now = Date.now()): Routine | null {
    if (this.spoiled || !this.steps.length || FAILED.test(said)) return null;
    const { ask, rules, steps, whole, before, after, scene, shape } = this;
    return { ask, rules, steps, whole, // Without a difference there is nothing to know it by.
      ...(whole && before && after && scene && scene !== after && { proof: { before: print(before), after, ...(shape && { shape }) } }), used: 1, at: now };
  }
}

/** Which window it is, what can be done in it, and how the control that was touched looks. */
export const sceneOf = (o: Pick<Observation, 'front' | 'elements'>, control: UiElement | null): string =>
  print([appOf(o.front), plain(o.front?.title ?? ''), looks(control), ...[...o.elements.values()].filter((e) => !CONTENT.has(e.role)).slice(0, 60).map((e) => `${e.role} ${plain(e.name)}`)].join('|'));

/** How everything looks, how the window alone looks, and the control it is about. */
export interface Scene { scene: string; shape: string; control: UiElement | null }
export const sceneAt = (o: Observation, control: UiElement | null): Scene =>
  ({ scene: sceneOf(o, control), shape: sceneOf(o, control && { ...control, name: '', value: '', state: '' }), control });

/** How many controls look like this one by role and name. */
export const count = (o: Observation | null, e: UiElement | null): number =>
  (e && o ? [...o.elements.values()].filter((x) => x.role === e.role && plain(x.name) === plain(e.name)).length : 0);

export const lookOf = (e: UiElement | null): string => print(looks(e));

/** Whether it may say "done" without another look, if everything also looks the way it did then. */
export const speaksForItself = (r: Routine): boolean => r.whole && Boolean(r.varied ? r.proof?.shape : r.proof) && DOES.test(r.ask) && !ASKS.test(r.ask);

/** Whether everything looks the way it did when it had worked. With other names, the window has to look the same and the new name has to stand there. */
export const lookedRight = (r: Routine, now: Scene): boolean =>
  (r.varied ? now.shape === r.proof?.shape && shows(now.control, typedLast(r.steps)) : now.scene === r.proof?.after);

/** The same step on the screen as it is now, in the words of the tools. Null as long as something is missing. */
export function match(step: Step, o: Observation, focused: UiElement | null): { name: string; args: Record<string, unknown> } | null {
  const { why } = step;
  if (step.do === 'open') return { name: 'open_app', args: { name: step.name, why } };
  if (!o.front || appOf(o.front) !== step.app) return null;
  if (step.do !== 'click') {
    if (field(focused) !== step.into) return null;
    return step.do === 'type' ? { name: 'type_text', args: { text: step.text, submit: step.submit, why } } : { name: 'press_keys', args: { keys: step.keys, why } };
  }
  const { on, button, count, modifiers } = step;
  const same = [...o.elements].filter(([, e]) => e.enabled && meant(on, e) && (on.about || !on.holds || print(e.value ?? '') === on.holds));
  // Of several, nobody knows which one was meant.
  if (same.length !== 1) return null;
  return { name: 'click', args: { element: same[0]![0], button, count, modifiers, why } };
}

/** All routines, the ones used last at the end. */
export class Routines implements RoutinesPort {
  private all: Routine[];
  private readonly save: (all: Routine[]) => void;

  constructor(all: unknown, save: (all: Routine[]) => void) {
    this.all = Array.isArray(all) ? (all as Routine[]).filter((r) => r && typeof r.ask === 'string' && Array.isArray(r.steps) && !pastTheSite(r)) : [];
    this.save = save;
  }

  get list(): readonly Routine[] {
    return this.all;
  }

  find(ask: string, rules: string, text = ask): Routine | null {
    const mine = this.all.filter((o) => o.rules === rules && o.steps.length);
    const exact = mine.find((o) => o.ask === ask);
    if (exact) return exact;
    const near = mine.toReversed().flatMap((r) => vary(r, text) ?? []).filter((r) => !(r.varied && r.stiff));
    return near.find((r) => !r.varied) ?? near[0] ?? null;
  }

  worked(ask: string): void {
    const r = this.all.find((o) => o.ask === ask);
    if (r) this.set([...this.all.filter((o) => o !== r), { ...r, used: r.used + 1, at: Date.now() }]);
  }

  stiffen(ask: string): void {
    this.set(this.all.map((r) => (r.ask === ask ? { ...r, stiff: true } : r)));
  }

  keep(r: Routine): void {
    const old = this.all.find((o) => o.ask === r.ask);
    this.set([...this.all.filter((o) => o !== old), { ...r, used: (old?.used ?? 0) + 1 }].slice(-MOST));
  }

  drop(ask: string): void {
    if (this.all.some((r) => r.ask === ask)) this.set(this.all.filter((r) => r.ask !== ask));
  }

  clear(): void {
    this.set([]);
  }

  private set(all: Routine[]): void {
    this.all = all;
    this.save(all);
  }
}
