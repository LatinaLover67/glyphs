import { words } from '../agent/lessons.ts';
import { join, nextOf, readWhen, sayWhen, settle, type Every, type When } from './when.ts';

/**
 * "Remind me at 5 to call Mom", "open my homework every weekday at 4". Read and
 * kept on this computer, without a model. Something to be done later is a plain
 * request that is made again when its time comes, with every check it always has.
 */

export interface Timer {
  id: string;
  kind: 'reminder' | 'timer' | 'alarm' | 'task';
  /** What to say, or for a task what to do, in the user's own words. For a timer how long it is, for an alarm nothing. */
  what: string;
  at: number;
  every?: Every;
}

export type Heard =
  | { t: 'set'; kind: Timer['kind']; what: string; at: number; every?: Every }
  | { t: 'list' }
  | { t: 'drop'; kind: Timer['kind'] | null; all: boolean; about: string }
  /** It is about time, but something is missing. */
  | { t: 'say'; text: string };

const GREETING = /^(?:(?:hey|hi|ok|okay|glyphs|please|pls|so|and|just|from now on|can you|could you|would you|will you|i want you to|i need you to)[\s,!.:]+)+/i;
const THANKS = /[\s,]*(?:please|thanks|thank you|for me)?[\s.!?]*$/i;
/** These can only be meant as something to do at that time. "Write to Sam that we meet at 5" is not one of them. */
const LATER = /^(?:open|launch|start|play|pause|stop|close|turn|switch|mute|unmute|lock|run|set)\b/i;
/** For these a bare "at 5" may belong to something else, such as the volume. */
const LEVEL = /^(?:set|turn|switch)\b/i;
const OFTEN = /^(?:open|launch|start|play|pause|stop|close|turn|switch|mute|unmute|lock|run|set|check|read|show|tell|give|send|write|search|look|summari[sz]e|go|take|make|empty|clean|copy|download)\b/i;
const ORDER = /^(?:open|launch|start|play|pause|stop|close|turn|switch|mute|unmute|lock|run|set|check|read|show|tell|give|send|write|type|search|look|find|summari[sz]e|go|take|make|create|put|add|copy|paste|move|rename|download|upload|post|reply|answer|message|email|call|click|press|save|print|scroll|zoom|log|sign|join|buy|order|delete|remove|empty|clean)\b/i;
/** "Snooze", "remind me again in 5 minutes". */
const AGAIN = /^(?:snooze(?: (?:it|this|that))?|remind me again)(?: (?:for|in) (.{1,40}))?$/i;
const MOST_AHEAD = 5 * 365 * 86_400_000;

const cut = (s: string): string => s.replace(/^[\s,.:;–-]+|[\s,;–-]+$/g, '');

/** Takes the time off the beginning and the end. Null when it is told twice. */
function takeWhen(text: string): { when: When | null; rest: string; lead: boolean } | null {
  let rest = cut(text), when: When | null = null;
  const lead = readWhen(rest, 0);
  if (lead) {
    when = lead.when;
    rest = cut(rest.slice(lead.end));
  }
  for (const m of rest.matchAll(/(?<![\p{L}\p{N}:.])[\p{L}\p{N}]/gu)) {
    if (!m.index && !lead) continue;
    const trail = readWhen(rest, m.index);
    if (trail?.end !== rest.length) continue;
    const both = when ? join(when, trail.when) : trail.when;
    if (!both) return null;
    return { when: both, rest: cut(rest.slice(0, m.index)), lead: Boolean(lead) };
  }
  return { when, rest, lead: Boolean(lead) };
}

const KIND: Record<string, Timer['kind'] | null> = { reminder: 'reminder', timer: 'timer', alarm: 'alarm', task: 'task', 'timed task': 'task', 'scheduled task': 'task' };
const THINGS = '((?:(?:timed|scheduled) )?tasks?|reminders?|timers?|alarms?)';

/** Null when it is about something else. */
export function readTimer(said: string, now = Date.now()): Heard | null {
  const text = said.trim().replace(GREETING, '').replace(THANKS, '').replace(/[’]/g, "'");
  if (!text || text.length > 400 || /\n/.test(text)) return null;
  const kindOf = (s: string): Timer['kind'] | null => KIND[s.toLowerCase().replace(/s$/, '')] ?? null;

  if (new RegExp(`^(?:(?:what|which|show|list|see|do i have|are there|tell me)\\b.{0,20})?\\b(?:my |any |the |all )*(?:open |active |running )?${THINGS}(?: (?:do i have|are there|are (?:on|set|running)|have i set|did i set|i have))?(?: (?:left|right now|now|today))?$`, 'i').test(text) && !/^(?:reminder|timer|alarm|task)$/i.test(text)) {
    return /^(?:.*\b)?tasks?\b/i.test(text) && !/(?:timed|scheduled) tasks?/i.test(text) ? null : { t: 'list' };
  }
  const drop = new RegExp(`^(?:cancel|delete|remove|clear|stop|end|turn off|forget)(?: (all))?(?: of)?(?: (?:my|the|that|this))*(?: (.{1,40}?))? ${THINGS}(?: (?:to|about|for|at|on|called|that says) (.+)| ((?:every|each|tomorrow|today|tonight)\\b.*))?$`, 'i').exec(text);
  if (drop && !/(?<!timed |scheduled )tasks?$/i.test(drop[3]!)) return { t: 'drop', kind: kindOf(drop[3]!), all: Boolean(drop[1]) || (/s$/i.test(drop[3]!) && !drop[2] && !drop[4] && !drop[5]), about: [drop[2], drop[4], drop[5]].filter(Boolean).join(' ') };

  const set = (kind: Timer['kind'], what: string, when: When | null): Heard => {
    if (!when) return { t: 'say', text: kind === 'timer' ? 'For how long? Say it again with a time, such as “set a timer for 10 minutes”.' : `When? Say it again with a time, such as “${kind === 'alarm' ? 'set an alarm for 7 am' : 'remind me at 5 pm to call Mom'}”.` };
    const moment = settle(when, now, kind === 'alarm');
    if (moment === 'over') return { t: 'say', text: 'That time is over for today. Say it again with another one.' };
    if (!Number.isFinite(moment.at) || moment.at - now > MOST_AHEAD) return { t: 'say', text: 'That is too far ahead for me.' };
    return { t: 'set', kind, what, ...moment };
  };

  const remind = /^(?:(?:set|make|create|add) (?:me )?(?:a |an )?(?:new )?reminder|(?:remember to )?remind me|give me a reminder|reminder)\b(?! (?:what|how|who|where|why|when|which|whether|if|of (?:the|what|how))\b)\s*/i.exec(text);
  if (remind) {
    if (/\bevery (?:\d+|few|other|couple|half|hour|minute|second|two|three|five|ten)\b/i.test(text)) return { t: 'say', text: 'I can remind you once, or at a set time on certain days, but not in steps like that.' };
    const t = takeWhen(text.slice(remind[0].length).replace(/^for (?=\S)/i, ''));
    if (!t) return { t: 'say', text: 'I heard two times. Say it again with one.' };
    const what = cut(t.rest.replace(/^(?:to|that|about|for)\s+/i, ''));
    // "Remind me to be there at 5" without anything else has at least told what.
    return what ? set('reminder', what, t.when) : t.when ? { t: 'say', text: 'What should I remind you of?' } : set('reminder', '', null);
  }

  const wake = /^(?:(?:set|make|create|start|add) (?:me )?(?:a |an |the |my )?(?:new )?alarm(?: clock)?|alarm|wake me(?: up)?)\b\s*/i.exec(text);
  if (wake) {
    const t = takeWhen(text.slice(wake[0].length).replace(/^for\s+(?!\d+ (?:min|hour|sec))/i, 'at ').replace(/^at (?=today|tomorrow|tonight|every|each|on |next |this |in |the )/i, '').replace(/^(tomorrow|today) for /i, '$1 at '));
    return !t || t.rest ? (t?.when ? null : set('alarm', '', null)) : set('alarm', '', t.when);
  }

  const timer = /^(?:(?:set|make|create|start|add|put on) (?:me )?)?(?:a |an |the )?(?:(.+?)[\s-]+)?timer\b(?: (?:for|of) (.+?))?(?: (?:called|named|for) (.+))?$/i.exec(text);
  if (timer && (timer[1] || timer[2] || /^(?:set|start|make|create)\b/i.test(text))) {
    const long = (timer[1] ?? timer[2] ?? '').replace(/-/g, ' ').replace(/^(?:for|of) /i, ''), t = long ? takeWhen(`in ${long}`) : null;
    if (long && (!t?.when?.in || t.rest)) return null;
    return set('timer', timer[3] ? cut(timer[3]) : long.replace(/^(?!an? |one |1 )(.*(?:second|sec|minute|min|hour|hr|day))$/i, '$1s').replace(/^an? /i, ''), t?.when ?? null);
  }

  // Something to do later.
  if (/\?\s*$/.test(said) || /\bevery (?:\d+|few|other|couple|half)\b/i.test(text)) return null;
  const t = takeWhen(text);
  if (!t?.when || !t.rest) return null;
  const { when, rest, lead } = t, bare = Boolean(when.clock && !when.clock.sure && !when.day && !when.part && !when.every);
  const meant = lead ? ORDER.test(rest) && !(when.day && 'ahead' in when.day && !when.day.ahead && !when.clock && !when.part)
    : when.every ? OFTEN.test(rest) : LATER.test(rest) && Boolean(when.clock || when.in) && !(bare && LEVEL.test(rest));
  return meant ? set('task', rest, when) : null;
}

export const sayWhat = ({ kind, what }: Pick<Timer, 'kind' | 'what'>): string => (kind === 'alarm' ? 'alarm' : kind === 'timer' ? `timer, ${what}` : what);
export const sayTimer = (t: Omit<Timer, 'id'>, now = Date.now()): string => `${sayWhen(t.at, t.every, now)}: ${sayWhat(t)}`;

export interface TimersDeps {
  save: (all: Timer[]) => void;
  /** Its time has come, or came while the computer was off. */
  due: (t: Timer) => void;
  changed?: () => void;
  now?: () => number;
}

const MOST = 100;
/** It looks at the clock this often. A computer that slept does not keep count. */
const LOOK_MS = 30_000;

export class Timers {
  private all: Timer[];
  private readonly d: TimersDeps;
  private clock: NodeJS.Timeout | null = null;
  private count = 0;
  /** The one that came last, for "snooze". */
  private last: Timer | null = null;

  constructor(all: unknown, deps: TimersDeps) {
    this.d = deps;
    this.all = Array.isArray(all) ? (all as Timer[]).filter((t) => t && typeof t.id === 'string' && typeof t.what === 'string' && Number.isFinite(t.at)) : [];
  }

  private get now(): number {
    return this.d.now?.() ?? Date.now();
  }

  /** The next one first. */
  get list(): Timer[] {
    return this.all.toSorted((a, b) => a.at - b.at);
  }

  /** Answers what is about reminders and the like. `id` is the one that was just set. Null for everything else. */
  hear(text: string): { said: string; id?: string } | null {
    const again = AGAIN.exec(text.trim().replace(GREETING, '').replace(THANKS, '')), when = again && (again[1] ? readWhen(`in ${again[1]}`, 0)?.when : { in: 10 * 60_000 });
    if (again && (!this.last || !when?.in)) return this.last ? null : { said: 'There is nothing to remind you of again.' };
    const h: Heard | null = again ? { t: 'set', kind: this.last!.kind === 'task' ? 'task' : 'reminder', what: sayWhat(this.last!), at: this.now + when!.in! } : readTimer(text, this.now);
    if (!h) return null;
    if (h.t === 'say') return { said: h.text };
    if (h.t === 'list') return { said: this.sayAll(this.list, 'You have no reminders or timed tasks.') };
    if (h.t === 'drop') return { said: this.cancel(h) };
    if (this.all.length >= MOST) return { said: `There are ${MOST} already. Take some away in Settings first.` };
    const { t: _, ...rest } = h, timer: Timer = { id: `t${this.now.toString(36)}${this.count++}`, ...rest };
    this.set([...this.all, timer]);
    const at = sayWhen(timer.at, timer.every, this.now);
    return { id: timer.id, said: timer.kind === 'task' ? `Okay, ${at} I will do this: ${timer.what}. The computer has to be on, and Glyphs in the tray is enough.`
      : timer.kind === 'reminder' ? `Okay, I will remind you ${at}: ${timer.what}.` : `Okay, the ${timer.kind} is set for ${at.replace(/^today at /, '')}.` };
  }

  private sayAll(some: Timer[], none: string): string {
    return some.length ? some.map((t) => { const s = sayTimer(t, this.now); return s[0]!.toUpperCase() + s.slice(1); }).join('\n') : none;
  }

  private cancel({ kind, all, about }: Extract<Heard, { t: 'drop' }>): string {
    const mine = this.list.filter((t) => !kind || t.kind === kind), name = kind === 'task' ? 'timed task' : kind ?? 'reminder';
    const heard = words(about).filter((w) => !['to', 'at', 'the', 'my', 'about', 'for', 'me', 'on'].includes(w));
    const fits = all && !about ? mine : mine.filter((t) => { const has = words(sayTimer(t, this.now)); return heard.every((w) => has.includes(w)); });
    if (!fits.length) return mine.length ? `I found no ${name} like that. There ${mine.length > 1 ? 'are' : 'is'}:\n${this.sayAll(mine, '')}` : `You have no ${name}s.`;
    if (fits.length > 1 && !all) return `Which one?\n${this.sayAll(fits, '')}`;
    this.set(this.all.filter((t) => !fits.includes(t)));
    return fits.length > 1 ? `All ${fits.length} are cancelled.` : `Cancelled: ${sayWhat(fits[0]!)}.`;
  }

  drop(id: string): void {
    if (this.all.some((t) => t.id === id)) this.set(this.all.filter((t) => t.id !== id));
  }

  start(): void {
    this.check();
  }

  stop(): void {
    if (this.clock) clearTimeout(this.clock);
    this.clock = null;
  }

  /** Hands over what is due. It is written down first, so that nothing comes twice. */
  check(): void {
    this.stop();
    const { now } = this, due = this.list.filter((t) => t.at <= now);
    if (due.length) {
      this.set(this.all.flatMap((t) => (!due.includes(t) ? [t] : t.every ? [{ ...t, at: nextOf(t.every, now) }] : [])));
      for (const t of due) this.d.due(this.last = t);
    }
    this.plan();
  }

  private plan(): void {
    this.stop();
    const next = this.list[0];
    if (next) this.clock = setTimeout(() => this.check(), Math.max(20, Math.min(LOOK_MS, next.at - this.now))).unref();
  }

  private set(all: Timer[]): void {
    this.all = all;
    this.d.save(all);
    this.d.changed?.();
    this.plan();
  }
}
