/** What has to happen to a recording (16 kHz, mono, 16 bit, WAV) before the speech model may hear it. */
const RATE = 16_000;
const HEADER = 44;
/** 20 ms, long enough to tell speech from a click. */
const PIECE = 320;
/** The model refuses more than 35 s at once. */
const MOST_SECONDS = 28;
/** How far back from there it looks for a pause. */
const SEARCH_SECONDS = 10;
const PAUSE = RATE / 5;

/** The samples, in a copy: the bytes may start at an odd place in memory. */
const samples = (wav: Uint8Array): Int16Array => new Int16Array(wav.slice(HEADER, wav.length - ((wav.length - HEADER) % 2)).buffer);

function volume(s: Int16Array): number {
  let sum = 0;
  for (const v of s) sum += v * v;
  return Math.sqrt(sum / s.length) / 32768;
}

/**
 * Whether there is no speech in it at all. From silence the model makes up whole
 * sentences, and Glyphs would act on them. Speech is some twenty times louder than this.
 */
export function isQuiet(wav: Uint8Array): boolean {
  if (wav.length <= HEADER) return true;
  const s = samples(wav);
  let loud = 0;
  for (let i = 0; i + PIECE <= s.length; i += PIECE) if (volume(s.subarray(i, i + PIECE)) > 0.004 && ++loud >= 5) return false;
  return true;
}

/** Cuts a long recording into parts the model accepts, where the speaker pauses. */
export function split(wav: Uint8Array): Uint8Array[] {
  const s = samples(wav);
  const cuts = [0];
  for (let from = 0; s.length - from > MOST_SECONDS * RATE;) {
    const end = from + MOST_SECONDS * RATE;
    let quietest = Infinity;
    for (let i = end - SEARCH_SECONDS * RATE; i + PAUSE <= end; i += PIECE) {
      const v = volume(s.subarray(i, i + PAUSE));
      if (v >= quietest) continue;
      quietest = v;
      from = i + PAUSE / 2;
    }
    cuts.push(from);
  }
  if (cuts.length === 1) return [wav];
  return cuts.map((from, n) => {
    const from8 = HEADER + from * 2, to8 = n + 1 < cuts.length ? HEADER + cuts[n + 1]! * 2 : wav.length;
    const part = new Uint8Array(HEADER + to8 - from8);
    part.set(wav.subarray(0, HEADER));
    part.set(wav.subarray(from8, to8), HEADER);
    const head = new DataView(part.buffer);
    head.setUint32(4, part.length - 8, true);
    head.setUint32(40, part.length - HEADER, true);
    return part;
  });
}
