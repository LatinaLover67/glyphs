import { bareName, hasSearch, isSite, plain, type Browser } from './places.ts';

/**
 * Reads "open Google Docs in my browser and write a poem" as something to open
 * at once and something left to do. No model is involved: whoever asks for a
 * place by name should not have to wait for one to look at the screen.
 */

export type Target =
  | { kind: 'open'; what: string; browser: Browser | null; create: boolean }
  | { kind: 'search'; what: string; on: string; browser: Browser | null };

export interface Step<T> {
  thing: T;
  target: Target;
}

export interface Plan<T> {
  steps: Step<T>[];
  /** What the opened things do not settle, in the user's own words. */
  rest: string;
}

const GREETING = /^(?:(?:hey|hi|hello|ok|okay|yo|alright|so)[\s,]+)?(?:glyphs?[\s,!.:]+)?(?:(?:can|could|would|will) (?:you|u) )?(?:(?:please|pls|just|now|quickly|go ahead and|i want (?:you|u) to|i need (?:you|u) to)[\s,]+)*/i;
const OPEN = /^(?:open(?: up)?|launch|start(?: up)?|run|load(?: up)?|visit|go(?: on)? to|go on(?:to)?|head (?:over )?to|navigate to|take me to|bring up|pull up|show me|switch to|get me to|browse to)\s+(?=\S)/i;
const MAKE = /^(?:create|make|start)\s+(?=\S)/i;
/** How a new thing to do begins. "Cats and dogs" stays together, "cats and play the first one" does not. */
const DOING = /^(?:open|launch|start|run|go|visit|click|press|play|pick|choose|select|write|type|enter|send|reply|answer|tell|read|show|find|search|look|google|scroll|download|save|copy|paste|add|put|make|create|close|turn|set|change|buy|order|watch|listen|give|get|check|sign|log|delete|remove|rename|move|drag|fill|use|call|email|message|post|share|upload|print|zoom|switch|navigate|take|summari[sz]e|explain|pause|stop|skip|like|subscribe|help|work|do|let|see|try|join|then|please)\b/i;
const JOINT = /\s*[,;]\s*(?:and\s+)?(?:then\s+)?|\.\s+(?:then\s+)?|\s+and\s+then\s+|\s+then\s+|\s+and\s+/gi;

const NAMED = /(chrome|edge|firefox|brave|opera|vivaldi|safari)$/i;
const IN_BROWSER = /[\s,]+(?:in|on|with|using|through|inside)\s+(?:(?:my|the|a|an)\s+)?(?:(?:default|web|new)\s+)*((?:google |microsoft |mozilla )?(?:chrome|edge|firefox|brave|opera|vivaldi|safari)|browser|internet|web)(?:\s+browser)?$/i;
const NEW_TAB = /[\s,]+in\s+(?:a\s+)?(?:new|another|separate)\s+(?:tab|window)$/i;
const POLITE = /[\s,]+(?:please|for me|now|thanks|thank you)$/i;

/** Which browser goes by this name, if any. */
export const browserNamed = (text: string): Browser | null => (NAMED.exec(plain(text))?.[1]?.toLowerCase() as Browser | undefined) ?? null;

/** "cats on YouTube in Chrome": the browser comes off the end. */
export function takeBrowser(text: string): { text: string; browser: Browser | null } {
  let t = text.trim().replace(/[.,!?]+$/, ''), browser: Browser | null = null;
  for (let before = ''; before !== t;) {
    before = t;
    t = t.replace(POLITE, '').replace(NEW_TAB, '');
    const m = IN_BROWSER.exec(t);
    if (!m) continue;
    browser = browserNamed(m[1]!) ?? 'default';
    t = t.slice(0, m.index);
  }
  return { text: t.trim(), browser };
}

/**
 * `site` is the page that was just opened, where "search for cats" belongs, and
 * `here` the one that was in front already, where only these very words do.
 * Without one, a search has to say that it means the web.
 */
function readSearch(text: string, browser: Browser | null, site: string | null, here: string | null): Target | null {
  const found = (what: string, on: string): Target => ({ kind: 'search', what: what.trim().replace(/\s+online$/i, ''), on, browser });
  let m = /^google\s+(?:for\s+)?(.+)$/i.exec(text);
  // "Google Docs" and "Google Drive" are names of their own.
  if (m) return isSite(text) ? null : found(m[1]!, 'google');
  m = /^(?:search|look)\s+(?:on\s+|in\s+|through\s+)?(.+?)\s+for\s+(.+)$/i.exec(text);
  if (m && hasSearch(m[1]!)) return found(m[2]!, m[1]!);
  m = /^(?:search(?:\s+up)?(?:\s+for)?|look\s+(?:up|for)|find(?:\s+me)?|do\s+a\s+search\s+for)\s+(.+)\s+on\s+(.+)$/i.exec(text);
  if (m && hasSearch(m[2]!)) return found(m[1]!, m[2]!);
  m = /^(?:look\s+up|search\s+up|do\s+a\s+(?:google|web)\s+search\s+for|search\s+(?:the\s+)?(?:web|internet)\s+for)\s+(.+)$/i.exec(text);
  if (m) return found(m[1]!, site ?? 'google');
  m = /^search(?:\s+for)?\s+(.+)$/i.exec(text);
  if (!m) return null;
  if (browser || site || /\s+online$/i.test(text)) return found(m[1]!, site ?? 'google');
  // Words on the page itself are for Claude to find.
  return here && !/^(?:the\s+)?(?:words?|phrase|text|letters?)\b|\b(?:page|document|file|folder|here|this|it|that)$|\b(?:in|on|within)\s+(?:this|that|the|my)\s+\S+(?:\s|$)/i.test(m[1]!) ? found(m[1]!, here) : null;
}

function readTarget(piece: string, first: boolean, site: string | null, here: string | null): Target | null {
  const { text, browser } = takeBrowser(piece.replace(/^(?:please|also|now)\s+/i, ''));
  const search = readSearch(text, browser, site, here);
  if (search) return search;
  const make = MAKE.exec(text);
  if (make && /^(?:(?:a|an|me|new|blank|empty)\s+)*google\b/i.test(text.slice(make[0].length))) return { kind: 'open', what: text.slice(make[0].length).replace(/^me\s+/i, ''), browser, create: true };
  const verb = OPEN.exec(text);
  // After "open Gmail and", a bare name goes on with the list.
  const what = verb ? text.slice(verb[0].length) : first ? '' : text;
  return what ? { kind: 'open', what, browser, create: false } : null;
}

/** Politeness at the end of a request is nothing left to do. */
const isNothing = (rest: string): boolean => /^(?:please|thanks|thank you|thx|for me|now|ok|okay|thats all|nothing else)?$/.test(plain(rest));

/**
 * Finds everything at the start of a request that can be opened at once. `find`
 * says whether a name is a real place, and its answer decides: what it does not
 * know for certain is left to the model. `guess` gets the last word on names
 * that were asked for in a browser. Returns null when nothing can be opened.
 */
export async function readRequest<T>(text: string, find: (t: Target) => Promise<T | null>, guess: (t: Target) => T | null, siteOf: (thing: T) => string | null, here: string | null = null): Promise<Plan<T> | null> {
  const whole = text.trim().replace(GREETING, '');
  if (/\n/.test(whole) || whole.length > 600) return null;
  const joints = [...whole.matchAll(JOINT)];
  const starts = [0, ...joints.map((m) => m.index + m[0].length)];
  const ends = [...joints.map((m) => m.index), whole.length];
  /** Whether a new thing to do begins between these two parts. */
  const turns = (from: number, to: number): boolean => starts.slice(from + 1, to + 1).some((s) => DOING.test(whole.slice(s)));

  const steps: Step<T>[] = [];
  let at = 0;
  while (at < starts.length) {
    const site = steps.length ? siteOf(steps.at(-1)!.thing) : null;
    const read = (to: number): Target | null => readTarget(whole.slice(starts[at], ends[to]), at === 0, site, at === 0 ? here : null);
    let hit: Step<T> | null = null, to = starts.length - 1;
    // The longest name first: "date and time settings" is one thing.
    for (; to >= at && !hit; to--) {
      const target = read(to);
      if (!target || (target.kind === 'search' && turns(at, to))) continue;
      const thing = await find(target);
      if (thing) hit = { thing, target };
    }
    if (!hit) {
      to = starts.length - 1;
      while (to > at && turns(at, to)) to--;
      const target = read(to), thing = target && (at === 0 || OPEN.test(whole.slice(starts[at]))) ? guess(target) : null;
      if (thing) hit = { thing, target: target! };
      to--;
    }
    if (!hit) break;
    // "Open YouTube and search for cats" is one page, not two.
    const last = steps.at(-1);
    if (last && site && hit.target.kind === 'search' && plain(hit.target.on) === plain(site)) {
      hit.target.browser ??= last.target.browser;
      steps.pop();
    }
    steps.push(hit);
    at = to + 2;
  }
  if (!steps.length) return null;
  // "Open Gmail and YouTube in Firefox" means both.
  for (let i = steps.length - 2; i >= 0; i--) steps[i]!.target.browser ??= steps[i + 1]!.target.browser;
  const rest = at < starts.length ? whole.slice(starts[at]).trim() : '';
  return { steps, rest: isNothing(rest) ? '' : rest };
}

/** Leaves out what stands around a name. Shown to the user and to the model. */
export const nameOf = (t: Target): string => (t.kind === 'search' ? t.what : bareName(t.what));
