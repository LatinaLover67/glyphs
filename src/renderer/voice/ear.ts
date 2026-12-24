/**
 * Cuts what the waiting microphone hears into pieces: from where somebody
 * begins to speak to where they pause. Only these are looked at, everything else is
 * forgotten at once. A sound is what stands out from the usual noise of the room.
 */

/** 32 ms each. */
const PER_SECOND = 16_000 / 512;
/** Kept from before the first loud sound, so that the "h" of "hey" is not cut off. */
export const BEFORE = 10;
/** This much silence ends it. */
const QUIET = 19;
/** Less than this is a click or a cough. */
const SHORTEST = 8;
/** Nobody asks for anything in one breath for longer. It is music or the television. */
const LONGEST = Math.round(20 * PER_SECOND);
/** Whoever speaks gets quieter for a moment more often than this. A fan, rain or a game does not. */
const STEADY = Math.round(1.6 * PER_SECOND);
/** A room is never quieter than this for long. From nothing at all it would take minutes to get used to a new noise. */
const HUSH = 0.002;

export const volume = (f: Float32Array): number => Math.sqrt(f.reduce((s, v) => s + v * v, 0) / f.length);

/** `onStir` says that somebody begins, and with false that it came to nothing after all. */
export function createEar(onPiece: (frames: Float32Array[]) => void, onStir: (on: boolean) => void = () => {}): (frame: Float32Array) => void {
  /** How loud the room is. It sinks quickly and climbs slowly, so speech does not count towards it. */
  let floor = 0.01;
  let before: Float32Array[] = [], piece: Float32Array[] | null = null;
  let strikes = 0, loud = 0, quiet = 0;
  /** How quiet it got lately while somebody seemed to speak, and since when that is counted. */
  let dip = Infinity, since = 0;

  return (frame) => {
    const v = volume(frame);
    floor = Math.max(HUSH, v < floor ? floor * 0.8 + v * 0.2 : floor * 1.003);
    if (!piece) {
      before.push(frame);
      if (before.length > BEFORE) before.shift();
      strikes = v > Math.max(0.006, floor * 2.5) ? strikes + 1 : Math.max(0, strikes - 1);
      if (strikes < 3) return;
      piece = before;
      before = [];
      loud = strikes;
      strikes = quiet = since = 0;
      dip = Infinity;
      onStir(true);
      return;
    }
    // One frame more than allowed says that it was too long. The rest does not have to be kept.
    if (piece.length <= LONGEST) piece.push(frame);
    dip = Math.min(dip, v);
    if (++since >= STEADY) {
      // It never let up, so this is what the room sounds like now.
      if (dip > floor * 1.8) floor = dip;
      dip = Infinity;
      since = 0;
    }
    if (v > Math.max(0.005, floor * 1.8)) {
      loud++;
      quiet = 0;
    } else quiet++;
    if (quiet < QUIET) return;
    if (loud >= SHORTEST && piece.length <= LONGEST) onPiece(piece.slice(0, 6 - QUIET));
    else onStir(false);
    piece = null;
  };
}

/** A pause this long may be the end of what somebody says. */
const PAUSE = 8;

/**
 * Tells when whoever holds the key has paused, so that what was said until then can be
 * written down before the key is even let go. `over` says whether anything was heard since.
 * It decides nothing about what counts: if anything at all stirred, everything is written down anew.
 */
export function createPause(onPause: () => void): { hear: (frame: Float32Array) => void; readonly over: boolean } {
  let top = 0, last = Infinity, quiet = 0, hush = 0, paused = false;
  return {
    hear(frame) {
      const v = volume(frame);
      top = Math.max(top * 0.999, v);
      if (paused) {
        // A word said very softly is still louder than the silence before it.
        if (v > Math.max(0.0012, hush * 1.6)) {
          paused = false;
          quiet = 0;
        }
        return;
      }
      const silent = v < Math.max(0.0015, top * 0.08);
      last = silent ? Math.max(quiet ? last : 0, v) : Infinity;
      quiet = silent ? quiet + 1 : 0;
      // Nobody has said anything yet: there is nothing to write down.
      if (quiet < PAUSE || top < 0.008) return;
      paused = true;
      hush = last;
      onPause();
    },
    get over() { return paused; },
  };
}
