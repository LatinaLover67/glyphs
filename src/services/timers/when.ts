/** Reads times the way people say them: "tomorrow at half past 4", "in an hour and a half", "every weekday at 9 am". */

type Part = 'morning' | 'afternoon' | 'evening' | 'night';
interface Clock { h: number; m: number; /** Said with "pm", a colon or the like, so there is only one way to read it. */ sure: boolean; half?: 'am' | 'pm' }
export interface When {
  /** Milliseconds from now. */
  in?: number;
  clock?: Clock;
  part?: Part;
  day?: { ahead: number } | { weekday: number } | { month?: number; date: number };
  /** Days of the week, Sunday is 0. */
  every?: number[];
}

/** On these days at this time. */
export interface Every { days: number[]; h: number; m: number }

const NUMBERS: Record<string, number> = { a: 1, an: 1, one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7, eight: 8, nine: 9, ten: 10, eleven: 11, twelve: 12, fifteen: 15, twenty: 20, thirty: 30, forty: 40, 'forty five': 45, 'forty-five': 45, fifty: 50, sixty: 60, ninety: 90 };
const NUM = `(\\d{1,4}|${Object.keys(NUMBERS).sort((a, b) => b.length - a.length).join('|')})`;
const num = (s: string): number => NUMBERS[s.toLowerCase()] ?? Number(s);
const UNIT: Record<string, number> = { second: 1000, sec: 1000, minute: 60_000, min: 60_000, hour: 3_600_000, hr: 3_600_000, day: 86_400_000, week: 604_800_000 };
const UNITS = `(${Object.keys(UNIT).join('|')})s?`;
const DAYS = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
const DAY = `(${DAYS.join('|')})s?`;
const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
const MONTH = `(${MONTHS.map((m) => `${m}|${m.slice(0, 3)}`).join('|')})`;
const PART = '(morning|afternoon|evening|night)';
const HALF = '(a\\.?m\\.?|p\\.?m\\.?)(?![a-z])';
const END = '(?![\\p{L}\\p{N}:%]|[.,]\\d)';

const re = (s: string): RegExp => new RegExp(s + END, 'iuy');
const half = (s: string | undefined): { half?: 'am' | 'pm' } => (s ? { half: /^a/i.test(s) ? 'am' : 'pm' } : {});
const ALL = [0, 1, 2, 3, 4, 5, 6];
const PIECES: [RegExp, (m: RegExpExecArray) => When | null][] = [
  [re('in (?:about )?half an hour'), () => ({ in: 1_800_000 })],
  [re('in (?:about )?(?:a )?quarter of an hour'), () => ({ in: 900_000 })],
  [re(`in (?:about )?${NUM} ${UNITS}( and a half)?(?:,? (?:and )?${NUM} ${UNITS})?`), (m) => {
    const unit = UNIT[m[2]!.toLowerCase()]!;
    return { in: num(m[1]!) * unit + (m[3] ? unit / 2 : 0) + (m[4] ? num(m[4]) * UNIT[m[5]!.toLowerCase()]! : 0) };
  }],
  [re('(?:every|each) (?:single )?day|daily'), () => ({ every: ALL })],
  [re(`(?:every|each) (?:single )?${PART}`), (m) => ({ every: ALL, part: m[1]!.toLowerCase() as Part })],
  [re('(?:every|each) (?:weekday|school day|work ?day)|on (?:weekdays|school days|work ?days)'), () => ({ every: [1, 2, 3, 4, 5] })],
  [re('(?:every|each) weekend|on (?:the )?weekends'), () => ({ every: [0, 6] })],
  [re(`(?:every|each) ${DAY}(?:(?:,? and |, ?| )${DAY})*(?: ${PART})?|on ${DAYS.map((d) => `${d}s`).join('|on ')}`), (m) => {
    const text = m[0].toLowerCase(), part = new RegExp(PART).exec(text)?.[1] as Part | undefined;
    return { every: DAYS.flatMap((d, i) => (text.includes(d) ? [i] : [])), ...(part && { part }) };
  }],
  [re(`(?:at |by |around )?(noon|midday|midnight)`), (m) => ({ clock: { h: m[1]!.toLowerCase() === 'midnight' ? 0 : 12, m: 0, sure: true } })],
  [re(`(?:at |by |around )?(half|(?:a )?quarter|${NUM}(?: minutes?)?) (past|after|to|before|til) ${NUM}(?: o.?clock)?(?: ?${HALF})?`), (m) => {
    const by = /half/i.test(m[1]!) ? 30 : /quarter/i.test(m[1]!) ? 15 : num(m[2]!), h = num(m[4]!), late = /past|after/i.test(m[3]!);
    if (!(h >= 1 && h <= 12 && by < 60)) return null;
    return { clock: { h: late ? h : h === 1 ? 12 : h - 1, m: late ? by : 60 - by, sure: Boolean(m[5]), ...half(m[5]) } };
  }],
  [re(`(?:at |by |around )?(\\d{1,2})[:.h](\\d{2})(?: ?${HALF})?`), (m) => clock(num(m[1]!), num(m[2]!), m[3], true)],
  [re(`(?:at |by |around )?${NUM} ?${HALF}`), (m) => clock(num(m[1]!), 0, m[2], true)],
  [re(`(?:at |by |around )${NUM}(?: o.?clock)?`), (m) => (num(m[1]!) <= 12 ? clock(num(m[1]!), 0, undefined, false) : null)],
  [re(`${NUM} o.?clock`), (m) => clock(num(m[1]!), 0, undefined, true)],
  [re('tonight'), () => ({ day: { ahead: 0 }, part: 'night' })],
  [re(`(?:the )?day after tomorrow(?: ${PART})?`), (m) => ({ day: { ahead: 2 }, ...(m[1] && { part: m[1].toLowerCase() as Part }) })],
  [re(`(today|tomorrow)(?: ${PART})?`), (m) => ({ day: { ahead: m[1]!.toLowerCase() === 'today' ? 0 : 1 }, ...(m[2] && { part: m[2].toLowerCase() as Part }) })],
  [re(`this ${PART}`), (m) => ({ day: { ahead: 0 }, part: m[1]!.toLowerCase() as Part })],
  [re(`(?:in the|at) ${PART}`), (m) => ({ part: m[1]!.toLowerCase() as Part })],
  [re(`(?:on |next |this |on the next )?${DAY}(?: ${PART})?`), (m) => ({ day: { weekday: DAYS.indexOf(m[1]!.toLowerCase()) }, ...(m[2] && { part: m[2].toLowerCase() as Part }) })],
  [re(`(?:on )?${MONTH} (?:the )?(\\d{1,2})(?:st|nd|rd|th)?`), (m) => date(m[2]!, m[1])],
  [re(`(?:on )?(?:the )?(\\d{1,2})(?:st|nd|rd|th)? (?:of )?${MONTH}`), (m) => date(m[1]!, m[2])],
  [re('on the (\\d{1,2})(?:st|nd|rd|th)'), (m) => date(m[1]!)],
];

function clock(h: number, m: number, mer: string | undefined, sure: boolean): When | null {
  return m < 60 && (mer ? h >= 1 && h <= 12 : h <= 23) ? { clock: { h, m, sure: sure || h > 12 || h === 0, ...half(mer) } } : null;
}
const date = (d: string, month?: string): When | null =>
  (Number(d) >= 1 && Number(d) <= 31 ? { day: { date: Number(d), ...(month && { month: MONTHS.findIndex((x) => x.startsWith(month.toLowerCase().slice(0, 3))) }) } } : null);

/** Puts two halves of a time together. Null when they say the same thing twice. */
export function join(a: When, b: When): When | null {
  for (const k of ['in', 'clock', 'part', 'day', 'every'] as const) if (a[k] !== undefined && b[k] !== undefined) return null;
  const w = { ...a, ...b };
  return (w.in !== undefined && Object.keys(w).length > 1) || (w.every && w.day) ? null : w;
}

/** The time that begins right here, as long as it goes on. */
export function readWhen(text: string, from: number): { when: When; end: number } | null {
  let when: When = {}, end = -1, at = from;
  for (;;) {
    let next: { when: When; end: number } | null = null;
    for (const [piece, make] of PIECES) {
      piece.lastIndex = at;
      const m = piece.exec(text), more = m && make(m), both = more && join(when, more);
      if (both) {
        next = { when: both, end: piece.lastIndex || at + m[0].length };
        break;
      }
    }
    if (!next) break;
    when = next.when;
    end = next.end;
    at = end + (/^[,\s]*/.exec(text.slice(end))?.[0].length ?? 0);
  }
  return end < 0 ? null : { when, end };
}

const USUAL: Record<Part, number> = { morning: 9, afternoon: 15, evening: 18, night: 20 };

/** `morning`: for getting up, "7" is seven in the morning. */
function hour(c: Clock, part: Part | undefined, morning: boolean): number[] {
  if (c.half) return [(c.h % 12) + (c.half === 'pm' ? 12 : 0)];
  if (c.h > 12 || c.h === 0) return [c.h];
  const am = c.h % 12, pm = am + 12;
  if (part) return [part === 'morning' ? am : part === 'night' && am < 5 ? am : pm];
  // First the more likely one: between seven in the morning and seven in the evening.
  if (morning) return am >= 5 ? [am] : [pm, am];
  return am >= 7 ? [am, pm] : [pm, am];
}

export function nextOf(e: Every, after: number): number {
  for (let i = 0; i <= 8; i++) {
    const d = new Date(after);
    d.setHours(e.h, e.m, 0, 0);
    d.setDate(d.getDate() + i);
    if (e.days.includes(d.getDay()) && d.getTime() > after) return d.getTime();
  }
  return NaN;
}

/** The moment that is meant, or why there is none. */
export function settle(w: When, now: number, morning = false): { at: number; every?: Every } | 'over' {
  if (w.in !== undefined) return { at: now + w.in };
  const c = w.clock ?? { h: w.part ? USUAL[w.part] : 9, m: 0, sure: true }, usual = !w.clock, hours = usual ? [c.h] : hour(c, w.part, morning);
  if (w.every) {
    const every = { days: w.every, h: hours[0]!, m: c.m };
    return { at: nextOf(every, now), every };
  }
  const on = (ahead: number, h: number): number => {
    const d = new Date(now);
    d.setDate(d.getDate() + ahead);
    d.setHours(h, c.m, 0, 0);
    return d.getTime();
  };
  const today = (sameDay: boolean): number | null => {
    const left = hours.map((h) => on(0, h)).filter((t) => t > now).sort((a, b) => a - b);
    // Soon is always meant. Otherwise not in the middle of the night, unless the day is certain.
    return left.find((t) => t - now < 3 * 3_600_000 || sameDay || hours.length === 1 || (new Date(t).getHours() >= 7 && new Date(t).getHours() < 22)) ?? null;
  };
  if (!w.day) return { at: today(false) ?? on(1, hours[0]!) };
  if ('ahead' in w.day) {
    if (w.day.ahead) return { at: on(w.day.ahead, hours[0]!) };
    // "Tonight at 1" is after midnight.
    if (w.part === 'night' && hours[0]! < 5) return { at: on(1, hours[0]!) };
    const t = today(true);
    return t === null ? 'over' : { at: t };
  }
  if ('weekday' in w.day) {
    const ahead = (w.day.weekday - new Date(now).getDay() + 7) % 7, t = ahead ? on(ahead, hours[0]!) : today(true);
    return { at: t ?? on(7, hours[0]!) };
  }
  const { month, date: day } = w.day, d = new Date(now);
  for (let i = 0; i < 24; i++) {
    const t = month === undefined ? new Date(d.getFullYear(), d.getMonth() + i, day, hours[0]!, c.m) : new Date(d.getFullYear() + i, month, day, hours[0]!, c.m);
    // The 31st is not in every month.
    if (t.getDate() === day && t.getTime() > now) return { at: t.getTime() };
  }
  return 'over';
}

const time = (at: number): string => new Date(at).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

/** "today at 5:00 PM", "every weekday at 4:00 PM". */
export function sayWhen(at: number, every: Every | undefined, now: number): string {
  if (every) {
    const { days } = every, all = days.toSorted((a, b) => a - b).join('');
    const names = days.toSorted((a, b) => ((a + 6) % 7) - ((b + 6) % 7)).map((d) => DAYS[d]![0]!.toUpperCase() + DAYS[d]!.slice(1));
    const which = all === '0123456' ? 'day' : all === '12345' ? 'weekday' : all === '06' ? 'weekend day' : names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names[0];
    return `every ${which} at ${time(at)}`;
  }
  const midnight = (t: number): number => new Date(t).setHours(0, 0, 0, 0);
  const ahead = Math.round((midnight(at) - midnight(now)) / 86_400_000), d = new Date(at);
  const day = ahead === 0 ? 'today' : ahead === 1 ? 'tomorrow' : ahead > 1 && ahead < 7 ? `on ${DAYS[d.getDay()]![0]!.toUpperCase()}${DAYS[d.getDay()]!.slice(1)}` : `on ${d.toLocaleDateString('en', { month: 'long', day: 'numeric', ...(d.getFullYear() !== new Date(now).getFullYear() && { year: 'numeric' }) })}`;
  return `${day} at ${time(at)}`;
}
