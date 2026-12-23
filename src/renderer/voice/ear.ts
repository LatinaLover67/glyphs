/**
 * Cuts what the waiting microphone hears into pieces: from where somebody
 * begins to speak to where they pause. Only these are looked at, everything else is
 * forgotten at once. A sound is what stands out from the usual noise of the room.
 */

/** 32 ms each. */
const PER_SECOND = 16_000 / 512;
/** Kept from before the first loud sound, so that the "h" of "hey" is not cut off. */
const BEFORE = 10;
/** This much silence ends it. */
const QUIET = 19;
/** Less than this is a click or a cough. */
const SHORTEST = 8;
/** Nobody asks for anything in one breath for longer. It is music or the television. */
const LONGEST = Math.round(20 * PER_SECOND);

export const volume = (f: Float32Array): number => Math.sqrt(f.reduce((s, v) => s + v * v, 0) / f.length);

/** `onStir` says that somebody begins, and with false that it came to nothing after all. */
export function createEar(onPiece: (frames: Float32Array[]) => void, onStir: (on: boolean) => void = () => {}): (frame: Float32Array) => void {
  /** How loud the room is. It sinks quickly and climbs slowly, so speech does not count towards it. */
  let floor = 0.01;
  let before: Float32Array[] = [], piece: Float32Array[] | null = null;
  let strikes = 0, loud = 0, quiet = 0;

  return (frame) => {
    const v = volume(frame);
    floor = v < floor ? floor * 0.8 + v * 0.2 : floor * 1.003;
    if (!piece) {
      before.push(frame);
      if (before.length > BEFORE) before.shift();
      strikes = v > Math.max(0.006, floor * 2.5) ? strikes + 1 : Math.max(0, strikes - 1);
      if (strikes < 3) return;
      piece = before;
      before = [];
      loud = strikes;
      strikes = quiet = 0;
      onStir(true);
      return;
    }
    // One frame more than allowed says that it was too long. The rest does not have to be kept.
    if (piece.length <= LONGEST) piece.push(frame);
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
