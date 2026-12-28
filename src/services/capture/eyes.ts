import type { X11, Box } from '../native/x11.ts';
import { VIEWABLE } from '../native/x11.ts';

/** Something that was drawn over the picture: how see-through each spot is stands in the fourth byte. */
export interface Layer { box: Box; data: Buffer; stride: number }

export const overlap = (a: Box, b: Box): Box | null => {
  const x = Math.max(a.x, b.x), y = Math.max(a.y, b.y);
  const width = Math.min(a.x + a.width, b.x + b.width) - x, height = Math.min(a.y + a.height, b.y + b.height) - y;
  return width > 0 && height > 0 ? { x, y, width, height } : null;
};

/** The part of a layer where something is drawn. Null when there is nothing. */
export function inked({ box, data, stride }: Layer): Box | null {
  let left = box.width, right = -1, top = -1, bottom = -1;
  for (let y = 0; y < box.height; y++) {
    const row = y * stride;
    let first = 0, last = box.width - 1;
    while (first <= last && data[row + first * 4 + 3] === 0) first++;
    if (first > last) continue;
    while (data[row + last * 4 + 3] === 0) last--;
    if (top < 0) top = y;
    bottom = y;
    if (first < left) left = first;
    if (last > right) right = last;
  }
  return top < 0 ? null : { x: box.x + left, y: box.y + top, width: right - left + 1, height: bottom - top + 1 };
}

/** Lays `over` on top. Its colours have been multiplied by how see-through they are already, as X has it. */
export function blend(into: Layer, over: Layer, solid: boolean): void {
  const at = overlap(into.box, over.box);
  if (!at) return;
  for (let y = at.y; y < at.y + at.height; y++) {
    let to = (y - into.box.y) * into.stride + (at.x - into.box.x) * 4, from = (y - over.box.y) * over.stride + (at.x - over.box.x) * 4;
    if (solid) {
      over.data.copy(into.data, to, from, from + at.width * 4);
      continue;
    }
    for (let i = 0; i < at.width; i++, to += 4, from += 4) {
      const a = over.data[from + 3]!;
      if (a === 255) into.data.writeInt32LE(over.data.readInt32LE(from), to);
      else if (a) for (let c = 0; c < 3; c++) into.data[to + c] = Math.min(255, over.data[from + c]! + ((into.data[to + c]! * (255 - a) + 127) / 255 | 0));
    }
  }
}

/** Puts back what was there before `over` was drawn on it. */
export function uncover(picture: Layer, over: Layer, under: Layer): void {
  const a = overlap(picture.box, under.box), at = a && overlap(a, over.box);
  if (!at) return;
  for (let y = at.y; y < at.y + at.height; y++) {
    let to = (y - picture.box.y) * picture.stride + (at.x - picture.box.x) * 4;
    let o = (y - over.box.y) * over.stride + (at.x - over.box.x) * 4 + 3, u = (y - under.box.y) * under.stride + (at.x - under.box.x) * 4;
    for (let i = 0; i < at.width; i++, to += 4, o += 4, u += 4) if (over.data[o]) picture.data.writeInt32LE(under.data.readInt32LE(u), to);
  }
}

/**
 * The screen of an X11 session, without the windows of Glyphs.
 *
 * Linux has no way to keep a window out of a picture of the screen, so what lies
 * behind ours is looked up and put in their place. A window manager with effects
 * keeps the whole contents of every window, also of covered parts.
 */
export function createEyes(x: X11) {
  const screen = (): Box => { const { width, height } = x.look(x.root)!; return { x: 0, y: 0, width, height }; };
  const empty = (box: Box): Layer => ({ box, stride: box.width * 4, data: Buffer.alloc(box.width * box.height * 4) });

  /** The outermost window around one of ours, which is the one that the stacking order knows. */
  function outermost(w: number): number {
    for (let i = 0; i < 8; i++) {
      const { parent } = x.tree(w);
      if (!parent || parent === x.root) return w;
      w = parent;
    }
    return w;
  }

  function part(w: number, box: Box): { layer: Layer; solid: boolean } | null {
    const at = x.look(w);
    if (!at || at.input || at.state !== VIEWABLE) return null;
    const want = overlap(at, box), all = want && overlap(want, screen());
    if (!all) return null;
    const got = x.pixels(w, { ...all, x: all.x - at.x, y: all.y - at.y });
    return got && { layer: { box: all, data: got.data, stride: got.stride }, solid: got.depth !== 32 };
  }

  /** Everything in the box, from the wallpaper up, except our own windows. */
  function behind(box: Box, ours: Set<number>): Layer {
    const out = empty(box);
    const wallpaper = x.property(x.root, '_XROOTPMAP_ID')?.numbers[0];
    if (wallpaper) {
      const got = x.pixels(wallpaper, box);
      if (got) blend(out, { box, data: got.data, stride: got.stride }, true);
    }
    const parts: NonNullable<ReturnType<typeof part>>[] = [];
    for (const w of x.tree(x.root).children.toReversed()) {
      if (ours.has(w)) continue;
      const p = part(w, box);
      if (!p) continue;
      parts.push(p);
      // Nothing below this one can be seen.
      if (p.solid && p.layer.box.width === box.width && p.layer.box.height === box.height) break;
    }
    for (const p of parts.toReversed()) blend(out, p.layer, p.solid);
    return out;
  }

  /** `box` may reach beyond the screen, which stays black there. */
  function picture(box: Box, own: number[]): Layer {
    const out = empty(box), seen = overlap(box, screen());
    if (!seen) return out;
    const got = x.pixels(x.root, seen);
    if (!got) throw new Error('The X server did not hand out a picture of the screen.');
    blend(out, { box: seen, data: got.data, stride: got.stride }, true);
    const ours = own.map((w) => [w, outermost(w)] as const), hidden = new Set(ours.map(([, top]) => top));
    for (const [w] of ours) {
      const p = part(w, seen);
      if (!p) continue;
      const box = p.solid ? p.layer.box : inked(p.layer);
      if (!box) continue;
      // Without see-through windows, all of it is ours.
      if (p.solid) for (let i = 3; i < p.layer.data.length; i += 4) p.layer.data[i] = 255;
      uncover(out, p.layer, behind(box, hidden));
    }
    return out;
  }

  return { picture, screen };
}
export type Eyes = ReturnType<typeof createEyes>;
