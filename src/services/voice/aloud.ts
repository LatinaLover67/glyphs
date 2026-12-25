/** Gets a text ready to be spoken by the natural voice, and its sound ready to be played. */

export const VOICE_RATE = 24_000;

const COMMON = /\b(?:the|a|an|is|are|was|to|of|in|on|and|or|for|you|your|it|its|i|i'm|this|that|there|here|not|no|yes|done|with|what|which|now|at|be|have|has|did|do|can|will|opened|undone|by|from)\b/i;

/** The natural voice only knows English. Everything else is read by the voice of the system. */
export function isEnglish(text: string): boolean {
  const letters = text.match(/\p{L}/gu) ?? [], foreign = letters.filter((c) => c > 'z');
  if (!letters.length || foreign.length > Math.max(2, letters.length * 0.04)) return false;
  // A few words may well be the name of something.
  return text.trim().split(/\s+/).length < 6 || COMMON.test(text);
}

/** What is written differently than it is said. */
export function spoken(text: string): string {
  return text
    .replace(/[*_`#>]+/g, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/https?:\/\/(?:www\.)?([^\s/]+)\S*/gi, '$1')
    .replace(/[“”„]/g, '"').replace(/[‘’]/g, "'").replace(/…/g, '...')
    .replace(/(\d)\s*[×x]\s*(?=\d)/g, '$1 times ').replace(/(\d)\s*÷\s*(?=\d)/g, '$1 divided by ').replace(/\s=\s/g, ' is ')
    .replace(/(\d)\s*°\s*([CF])\b/g, (_, n: string, u: string) => `${n} degrees ${u === 'C' ? 'Celsius' : 'Fahrenheit'}`)
    .replace(/(\d)\s?km\/h\b/g, '$1 kilometers per hour').replace(/(\d)\s?(km|cm|mm|kg|GB|MB|ft|m)\b/g, (_, n: string, u: string) => `${n} ${UNITS[u]}`)
    .replace(/\bCtrl\b/gi, 'Control').replace(/\b(Control|Alt|Shift|Win|Windows|Cmd)\s?\+\s?(?=\w)/gi, '$1 ')
    // A file is said "summary dot text", not "summary." and then something else.
    .replace(/([\p{L}\p{N}_-])\.(?=[a-z][a-z0-9]{1,4}\b)/giu, '$1 dot ')
    .replace(/\s*\n+\s*/g, '. ').replace(/([.!?:,;])\s*\.(?=\s|$)/g, '$1').replace(/[\p{Extended_Pictographic}\u{fe0f}]/gu, '').replace(/\s+/g, ' ').trim();
}
const UNITS: Record<string, string> = { km: 'kilometers', cm: 'centimeters', mm: 'millimeters', kg: 'kilograms', GB: 'gigabytes', MB: 'megabytes', ft: 'feet', m: 'meters' };

/** Letters in the first part, the second and so on. A part takes about half as long to make as to say, so each one buys the time for a longer one. */
const MOST = [45, 60, 80, 110, 160];
/** A dot after these ends no sentence. */
const SHORTENED = /(?:^|[\s("'])(?:Dr|Mr|Mrs|Ms|Prof|St|Jr|Sr|vs|etc|approx|No|Nr|Fig|e\.g|i\.e|[A-Z])\.$/;

/** Cuts a text where a speaker breathes, so that the first part can be heard while the others are being made. */
export function parts(text: string): string[] {
  const sentences: string[] = [];
  for (const m of text.match(/.+?(?:[.!?]+["')]*(?=\s|$)|$)/gs) ?? []) {
    const s = m.trim(), before = sentences.at(-1);
    if (!s) continue;
    // Neither does one in front of a small letter, as in "9 a.m. on Friday".
    if (before && (SHORTENED.test(before) || (/\.$/.test(before) && /^\p{Ll}/u.test(s)))) sentences[sentences.length - 1] = `${before} ${s}`;
    else sentences.push(s);
  }
  const out: string[] = [];
  for (const s of sentences) {
    let rest = s;
    for (;;) {
      const most = MOST[Math.min(out.length, MOST.length - 1)]!;
      if (rest.length <= most) break;
      const at = cut(rest, most);
      if (!at) break;
      out.push(rest.slice(0, at).trim());
      rest = rest.slice(at).trim();
    }
    const last = out.at(-1);
    // Very short sentences sound better together, but not at the cost of the first one.
    if (last && out.length > 1 && last.length + rest.length < 70 && /[.!?]["')]*$/.test(last)) out[out.length - 1] = `${last} ${rest}`;
    else out.push(rest);
  }
  return out;
}

/** The place of the last breath before `most`, or the first one after it. 0 when there is none. */
function cut(text: string, most: number): number {
  const all = [...text.matchAll(/[,;:]["')]*\s|\s[-–—]\s|\s(?=(?:and|but|because|so|which|while|then)\s)/g)].map((m) => m.index + m[0].length).filter((i) => i >= 12 && text.length - i >= 12);
  return all.findLast((i) => i <= most) ?? all.find((i) => i <= most * 2) ?? 0;
}

const LOUD = 0.72, MOST_GAIN = 3;

/** Takes the silence off both ends, leaves a breath at the end of a sentence, and makes it as loud as other voices. */
export function trim(pcm: Uint8Array, ends: boolean): Uint8Array {
  const all = new Int16Array(pcm.buffer.slice(pcm.byteOffset, pcm.byteOffset + (pcm.byteLength & ~1)));
  let peak = 0;
  for (const v of all) peak = Math.max(peak, Math.abs(v));
  if (peak < 200) return new Uint8Array(0);
  const edge = peak * 0.02, ms = VOICE_RATE / 1000;
  const first = all.findIndex((v) => Math.abs(v) > edge), last = all.findLastIndex((v) => Math.abs(v) > edge);
  const from = Math.max(0, first - 25 * ms), to = Math.min(all.length, last + (ends ? 260 : 90) * ms);
  const gain = Math.min(MOST_GAIN, (LOUD * 32_767) / peak);
  return new Uint8Array(all.slice(from, to).map((v) => Math.round(v * gain)).buffer);
}
