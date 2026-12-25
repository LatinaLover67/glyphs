import type { Lesson } from '../../shared/settings.ts';

/**
 * What the user teaches Glyphs. The model itself cannot learn on this computer,
 * but it reads what it is told: a lesson either replaces what was said ("homework"
 * means "open Google Classroom") or goes along with the task as a rule.
 */

/** The model has little room, and forgets what stands in a long list. */
const MOST_RULES = 8;
const MOST_CHARS = 900;
const MOST_LESSONS = 60;

export const words = (s: string): string[] => s.toLowerCase().normalize('NFKC').replace(/[’']/g, '').match(/[\p{L}\p{N}]+/gu) ?? [];
export const POLITE = new Set('please pls hey hi ok okay glyphs can could would will you just now thanks'.split(' '));
/** What is left of a request without its politeness. */
export const core = (s: string): string => words(s).filter((w) => !POLITE.has(w)).join(' ');

const PREFIX = /^(?:(?:ok|okay|hey|hi|please|glyphs|so|and)[\s,]+)*(?:(?:from now on|in (?:the )?future|next time|remember(?: that| this)?|learn(?: that| this)?|keep in mind(?: that)?)[\s,:]+)/i;
const WHEN = /^(?:(?:every ?time|when(?:ever)?|if|next time)\s+i\s+(?:say|ask(?:\s+(?:you\s+)?(?:for|to))?|tell\s+you(?:\s+to)?|type|write|want(?:\s+to)?)\s+)/i;
const MEANS = /^["“]?(.{1,80}?)["”]?\s+means\s+(.+)$/i;
/** What stands between the two halves when neither quotes nor a comma do. */
const SPLIT = /\s*(?:,\s*(?:then\s+)?(?:you\s+(?:should|must|have\s+to|need\s+to)\s+|i\s+(?:mean|want\s+you\s+to)\s+|it\s+means\s+|that\s+means\s+)?|\s+(?:then|you\s+(?:should|must|have\s+to|need\s+to)|i\s+(?:mean|want\s+you\s+to)|it\s+means|that\s+means)\s+)/i;
const VERB = /\s+(?=(?:open|go\s+to|launch|start|click|press|type|search|play|close|show|use|do|run|write|turn)\s)/i;
const RULE = /^(?:always|never(?!\s*mind))\s+\S+\s+\S/i;

const tidy = (s: string): string => s.trim().replace(/^["“]+|["”]+$/g, '').replace(/^(?:then|please)\s+/i, '').replace(/[\s.]+$/, '').trim();
const lesson = (when: string, then: string): Lesson | null => {
  const w = tidy(when).replace(/[,!?]+$/, '').slice(0, 120), t = tidy(then).slice(0, 500);
  return t && core(t) !== core(w) ? { when: w, then: t } : null;
};

/** "When I say homework, open Google Classroom" and the like, or null for an ordinary request. */
export function readLesson(text: string): Lesson | null {
  const said = text.trim();
  if (!said || said.length > 700 || /\?\s*$/.test(said)) return null;
  const rest = said.replace(PREFIX, ''), told = rest !== said;
  const when = WHEN.exec(rest);
  if (when) {
    const body = rest.slice(when[0].length);
    const quoted = /^["“](.+?)["”][\s,]*(.+)$/s.exec(body);
    if (quoted) return lesson(quoted[1]!, quoted[2]!.replace(/^(?:then|you\s+should|i\s+(?:mean|want\s+you\s+to)|it\s+means)\s+/i, ''));
    const at = SPLIT.exec(body) ?? VERB.exec(body);
    return at && at.index > 0 ? lesson(body.slice(0, at.index), body.slice(at.index + at[0].length)) : null;
  }
  if (told) {
    // "Next time" and "from now on" come before a rule, and so may "remember to".
    const means = MEANS.exec(rest);
    return means ? lesson(means[1]!, means[2]!) : lesson('', rest.replace(/^to\s+/i, ''));
  }
  return RULE.test(said) ? lesson('', said) : null;
}

/** The newest word counts: a lesson for the same words takes the place of the old one. */
export function learn(all: Lesson[], said: Lesson): Lesson[] {
  const l = lesson(said.when, said.then);
  if (!l) return all;
  return [...all.filter((o) => (l.when ? core(o.when) !== core(l.when) : core(o.then) !== core(l.then))), l].slice(-MOST_LESSONS);
}

/** How a lesson is repeated back. */
export const sayLesson = ({ when, then }: Lesson): string => (when ? `Got it. When you say “${when}”, I will do this: ${then}.` : `Got it. I will remember this: ${then}.`);

/** What the user means, and the rules that go with it. */
export function apply(text: string, all: Lesson[]): { text: string; taught: string[] } {
  const asked = core(text);
  const same = all.findLast((l) => l.when && core(l.when) === asked);
  const meant = same?.then ?? text;
  const heard = new Set(words(`${text} ${meant}`));
  const fits = all.filter((l) => l !== same && l.then && (!l.when || words(l.when).filter((w) => !POLITE.has(w)).every((w) => heard.has(w))));
  const taught: string[] = [];
  // Those that name something in this request matter more than general ones, and newer ones more than older ones.
  for (const l of [...fits.filter((f) => f.when).toReversed(), ...fits.filter((f) => !f.when).toReversed()]) {
    const line = l.when ? `When the user says "${l.when}", do this: ${l.then}` : l.then;
    if (taught.length < MOST_RULES && taught.join('').length + line.length <= MOST_CHARS) taught.push(line);
  }
  return { text: meant, taught };
}
