/**
 * Words that must work instantly, without waiting for a model. Matched only
 * when they are the whole utterance: "stop" stops, "stop at the next page" is
 * an instruction for the agent.
 */
export type Intent = 'stop' | 'pause' | 'resume' | 'yes' | 'no' | null;

const PATTERNS: [Exclude<Intent, null>, RegExp][] = [
  ['stop', /^(stop|cancel|abort|halt|quit)( (it|that|this|now|everything|please|the task))*$/],
  ['pause', /^((wait|pause|freeze)( (a (second|moment|minute|sec)|please|there|up|now|it))*|(hold|hang) on( a (second|moment|minute|sec))?|one (second|moment|sec))$/],
  ['resume', /^(continue|resume|carry on|go on|keep going|you can continue|your turn|back to you)( please| now)?$/],
  ['yes', /^(yes|yeah|yep|yup|sure|ok|okay|go ahead|do it|approve|allow( it)?|confirm|send it|please do)( please)?$/],
  ['no', /^((no|nope|nah)( no)*|decline|deny|not now|no thanks|no thank you|never ?mind)?( ?(don t|do not)( (do|send|buy|delete|share|allow)( (it|that|this))?)?)?( please)?$/],
];

export function readIntent(text: string): Intent {
  const t = text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  return t ? (PATTERNS.find(([, re]) => re.test(t))?.[0] ?? null) : null;
}

/** Our name, in the spellings the speech model gave it. */
const NAME = String.raw`gl[iy](?:ph|pp?|ff?)s?(?![\p{L}'])`;
const BEFORE = new RegExp(String.raw`^[^\p{L}\p{N}]*(?:(?:hey|hi|hello|ok|okay)[^\p{L}\p{N}]+)?${NAME}[^\p{L}\p{N}]*`, 'iu');
const AFTER = new RegExp(String.raw`[,.!?]\s*(?:hey\s+)?${NAME}[^\p{L}\p{N}]*$`, 'iu');

/** "Glyphs, open Paint" and "Open Paint, Glyphs" both ask to open Paint. Everything else stays as it was said. */
export function dropName(text: string): string {
  return text.replace(BEFORE, '').replace(AFTER, '').trim();
}

/** Behind a "hey" these can only be meant for us, however it was written down. */
const CALLED = String.raw`(?:gl[iye](?:ph|pp?|ff?|mps?e?|s)s?|b?lips|clips|cliffs?)(?![\p{L}'])`;
const WAKE = new RegExp(String.raw`^[^\p{L}\p{N}]*(?:(?:um+|uh+|oh|so|well|and)[^\p{L}\p{N}]+)*(?:hey|hay|hi|hello|ok|okay|he|pi)[^\p{L}\p{N}]*${CALLED}`, 'iu');
/** "Wake up" belongs to the call. "Wake up my laptop at seven" does not. */
const UP = /^[^\p{L}\p{N}]*(?:please\s+)?wake[\s-]*up(?!\s+(?:my|the|me|him|her|us|in|at|on|every\w*)\b)(?!\p{L})/iu;

/** What was said after "Hey Glyphs" or "Hey Glyphs, wake up". Null when it does not begin with that. */
export function wakes(text: string): string | null {
  if (!WAKE.test(text)) return null;
  return text.replace(WAKE, '').replace(UP, '').replace(/^[^\p{L}\p{N}]+/u, '').replace(/^(?:and|then)\s+/i, '');
}

/** Speech models invent these from near-silence. */
const PHANTOM = /^(thank you( for watching)?|thanks for watching|bye|cool|you|subtitles by.*|\[.*\]|\(.*\)|♪+)$/i;

export function isPhantom(text: string): boolean {
  const t = text.trim().replace(/[.!?…]+$/, '');
  return t.length < 2 || PHANTOM.test(t);
}
