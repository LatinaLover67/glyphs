import { POLITE, words } from './lessons.ts';
import type { Routine, Step } from './routines.ts';

/**
 * "Rename report to summary" also says how to rename notes to ideas. The words
 * of a request that turn up in its steps, as a name that was clicked or a text
 * that was typed, may be others the next time. Every other word has to be the
 * same, because nobody knows what it was good for.
 */

/** A word, and where it stands in what was said. */
interface Word { w: string; from: number; to: number }

const ARTICLE = new Set(['the', 'a', 'an', 'my']);
/** Different words for the same thing. */
const ALIKE: Record<string, string> = { create: 'make', launch: 'open', named: 'called', directory: 'folder', shut: 'close' };
/** They join more to a name than belongs to it, or ask for something to be made up. */
const MORE = new Set(('and or but then also too with without in on at from into onto inside under over after before until except if when while because like about for of by to as called ' +
  'something anything everything nothing whatever whichever whoever someone any all every each both some no not only name better whole entire you your me i we us our mine new').split(' '));
/** What comes behind these is a name, to be written the way it was said. */
const NAMING = new Set(['called', 'to', 'as', 'saying', 'titled']);
const LOOKING = /^(?:search|find|look|google)$/;
const MOST_WORDS = 6;

function read(said: string): Word[] {
  const all = [...said.matchAll(/[\p{L}\p{N}]+(?:[’'][\p{L}\p{N}]+)*/gu)].map((m) => ({ w: words(m[0]).join(''), from: m.index, to: m.index + m[0].length }))
    .filter(({ w }) => w && !POLITE.has(w)).map((x) => ({ ...x, w: Object.hasOwn(ALIKE, x.w) ? ALIKE[x.w]! : x.w }));
  const [first, second] = all;
  if (!first) return all;
  const on = /^(?:enable|activate)$/.test(first.w) ? 'on' : /^(?:disable|deactivate)$/.test(first.w) ? 'off' : '';
  if (on) return [{ ...first, w: 'turn' }, { ...first, w: on }, ...all.slice(1)];
  if (!/^(?:turn|switch)$/.test(first.w) || all.length < 3) return all;
  // "Turn Bluetooth on" is "turn on Bluetooth".
  const way = /^o(?:n|ff)$/.test(second!.w) ? 1 : /^o(?:n|ff)$/.test(all.at(-1)!.w) ? all.length - 1 : 0;
  return way ? [{ ...first, w: 'turn' }, all[way]!, ...all.slice(1).filter((_, i) => i + 1 !== way)] : all;
}

/** "report.txt" is said as "report". */
export const bare = (name: string): { said: string; ext: string } => {
  const ext = /\S(\.[a-z]\w{0,4})$/i.exec(name.trim())?.[1] ?? '';
  return { said: words(name.trim().slice(0, ext ? -ext.length : undefined)).join(' '), ext: ext.toLowerCase() };
};

/** Words `from` up to `to` of the request that may be others. */
interface Slot { from: number; to: number; typed: boolean }

/** The place of these words in the request. -1 when they are not there side by side, or more than once. */
function place(phrase: string, ask: Word[]): number {
  const look = phrase.split(' ').map((w) => (Object.hasOwn(ALIKE, w) ? ALIKE[w]! : w));
  const at = ask.flatMap((_, i) => (look.every((w, n) => ask[i + n]?.w === w) ? [i] : []));
  return at.length === 1 ? at[0]! : -1;
}

/** What a step took from the request. */
const taken = (s: Step): { said: string; typed: boolean } | null =>
  (s.do === 'type' ? { said: bare(s.text).said, typed: true } : s.do === 'click' && s.on.about ? { said: s.on.about, typed: false }
    : s.do === 'click' && s.on.name && !s.on.name.includes('#') ? { said: words(s.on.name).join(' '), typed: false } : null);

/** Null when it is not clear where its words went. */
function slots(r: Routine, ask: Word[]): Slot[] | null {
  const all: Slot[] = [], heard = new Set(ask.map((x) => x.w));
  for (const s of r.steps) {
    const t = taken(s);
    if (!t?.said) continue;
    const at = place(t.said, ask), to = at + t.said.split(' ').length;
    if (at < 0) {
      // Its words are all there, but not as one name. Changing one of them could mean anything.
      if (t.typed || t.said.split(' ').every((w) => heard.has(w))) return null;
      continue;
    }
    // The word that says what to do stays, also when a button has that name.
    if (at === 0) continue;
    const same = all.find((o) => o.from === at && o.to === to);
    if (same) same.typed ||= t.typed;
    else if (all.some((o) => at < o.to && o.from < to)) return null;
    else all.push({ from: at, to, typed: t.typed });
  }
  all.sort((a, b) => a.from - b.from);
  // Two in a row have no border.
  return all.some((s, i) => all[i + 1]?.from === s.to) ? null : all;
}

/** Every way to lay the new words over the old ones. Articles may come and go. */
function lay(ask: Word[], open: Slot[], said: Word[]): [number, number][][] {
  const ways: [number, number][][] = [];
  const next = (i: number, j: number, got: [number, number][]): void => {
    if (ways.length > 1) return;
    const slot = open.find((s) => s.from === i);
    if (slot) {
      for (let to = j + 1; to <= Math.min(said.length, j + MOST_WORDS + 1); to++) next(slot.to, to, [...got, [j, to]]);
      return;
    }
    if (i < ask.length && ARTICLE.has(ask[i]!.w)) return next(i + 1, j, got);
    if (i >= ask.length) {
      if (j >= said.length) ways.push(got);
      return;
    }
    if (said[j]?.w === ask[i]!.w) return next(i + 1, j + 1, got);
    if (j < said.length && ARTICLE.has(said[j]!.w)) next(i, j + 1, got);
  };
  next(0, 0, []);
  return ways;
}

/** The routine for a request that differs from its own only in names. Null when it does not fit. The routine itself when there is no difference that matters. */
export function vary(r: Routine, text: string): Routine | null {
  const ask = read(r.ask), said = read(text), open = slots(r, ask);
  if (!open) return null;
  const ways = lay(ask, open, said);
  if (ways.length !== 1) return null;
  const fresh = new Map<string, { said: string; raw: string }>();
  let same = true;
  for (const [n, slot] of open.entries()) {
    let [from, to] = ways[0]![n]!;
    const old = ask.slice(slot.from, slot.to).map((x) => x.w).join(' ');
    if (!slot.typed) while (to - from > 1 && ARTICLE.has(said[from]!.w)) from++;
    const now = said.slice(from, to), name = now.map((x) => x.w).join(' ');
    if (name === old) continue;
    same = false;
    const raw = text.slice(now[0]!.from, now.at(-1)!.to), before = ask.slice(0, slot.from).findLast((x) => !ARTICLE.has(x.w))!.w;
    // Something in between was left out, such as "please".
    if (words(raw).length !== now.length || now.length > MOST_WORDS) return null;
    if (slot.typed && (ARTICLE.has(now[0]!.w) || now.some((x) => MORE.has(x.w)) || !(NAMING.has(before) || (before === 'for' && LOOKING.test(ask[0]!.w))))) return null;
    fresh.set(old, { said: words(raw).join(' '), raw });
  }
  if (same) return r;
  // All names at once, so that a new one is not taken for the old one of another.
  const olds = [...fresh.keys()].sort((a, b) => b.length - a.length).map((old) => old.replace(/ /g, '\\s+'));
  const old = new RegExp(`(?<![\\p{L}\\p{N}])(?:${olds.join('|')})(?![\\p{L}\\p{N}])`, 'giu');
  const steps: Step[] = [];
  for (const s of r.steps) {
    const t = taken(s), now = t && fresh.get(t.said.split(' ').map((w) => ALIKE[w] ?? w).join(' '));
    const why = s.why.replace(old, (w) => fresh.get(w.toLowerCase().replace(/\s+/g, ' '))?.raw ?? w);
    if (!now) steps.push({ ...s, why });
    else if (s.do === 'type') {
      const { ext } = bare(s.text);
      if (ext && bare(now.raw).ext) return null;
      steps.push({ ...s, why, text: now.raw + (ext && s.text.trim().slice(-ext.length)) });
    } else if (s.do === 'click') steps.push({ ...s, why, on: s.on.about ? { ...s.on, about: now.said } : { ...s.on, says: now.said } });
  }
  return { ...r, steps, varied: true };
}
