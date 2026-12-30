import { atRest, BIG, type Settling } from './rest.ts';

/** Tells whether something has changed on the screen, from a few small squares of it. The same rules as in the hidden window that other systems use. */
export const COLS = 96, ROWS = 54;
const DOTS = 4;
const LOOK_MS = 40;

export const grey = (d: Buffer, i: number): number => (d[i]! * 29 + d[i + 1]! * 150 + d[i + 2]! * 77) >> 8;

/** A picture as a few squares, enough to tell whether anything has changed. */
export function squaresOf(data: Buffer, stride: number, width: number, height: number): Float32Array {
  const out = new Float32Array(COLS * ROWS), w = width / COLS, h = height / ROWS;
  for (let r = 0; r < ROWS; r++) for (let c = 0; c < COLS; c++) {
    let sum = 0;
    for (let i = 0; i < DOTS; i++) for (let k = 0; k < DOTS; k++) sum += grey(data, Math.floor((r + (i + 0.5) / DOTS) * h) * stride + Math.floor((c + (k + 0.5) / DOTS) * w) * 4);
    out[r * COLS + c] = sum / (DOTS * DOTS);
  }
  return out;
}

const changed = (a: Float32Array, b: Float32Array): number => {
  let n = 0;
  for (let i = 0; i < a.length; i++) if (Math.abs(a[i]! - b[i]!) > 6) n++;
  return n;
};

/** Waits until the screen has reacted and come to rest. `look` gives the squares as they are now. */
export async function settle(look: () => Float32Array, last: { squares: Float32Array | null }, o: Settling): Promise<boolean> {
  const t0 = Date.now();
  let lastChange = 0, lastBig = 0;
  for (;;) {
    const next = look(), n = last.squares ? changed(last.squares, next) : 0, now = Date.now();
    last.squares = next;
    if (n > 3) lastChange = now;
    if (n > BIG) lastBig = now;
    const over = atRest(o, t0, now, { change: lastChange, big: lastBig });
    if (over !== null) return over;
    await new Promise((r) => setTimeout(r, LOOK_MS));
  }
}
