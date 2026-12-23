import type { Rect } from '../input/protocol.ts';

/**
 * The part of a screen that goes into a picture of fixed size, which is the size
 * of the positions Claude answers with.
 *
 * It lies around `focus`, usually the window in use, and is never enlarged: a
 * small screen leaves a black edge at the right and the bottom. A window larger
 * than the picture is shrunk to fit, and then the picture is coarse. With no
 * focus it shows the whole screen.
 */
export function viewOf(screen: Rect, focus: Rect | null, frame: { width: number; height: number }): Rect {
  const f = focus ?? screen;
  const left = Math.max(f.x, screen.x), top = Math.max(f.y, screen.y);
  const right = Math.min(f.x + f.width, screen.x + screen.width), bottom = Math.min(f.y + f.height, screen.y + screen.height);
  // A window that is not on this screen at all says nothing about where to look.
  if (right <= left || bottom <= top) return focus ? viewOf(screen, null, frame) : { ...screen };
  const scale = Math.max(1, (right - left) / frame.width, (bottom - top) / frame.height);
  const width = Math.round(frame.width * scale), height = Math.round(frame.height * scale);
  const place = (middle: number, size: number, from: number, room: number): number =>
    (size >= room ? from : Math.round(Math.max(from, Math.min(from + room - size, middle - size / 2))));
  return {
    x: place((left + right) / 2, width, screen.x, screen.width),
    y: place((top + bottom) / 2, height, screen.y, screen.height),
    width, height,
  };
}

/**
 * What to paint black in a picture to hide a private window lying at `r`.
 *
 * In a shrunk picture the window's edge falls between pixels and is blended
 * into those beside it, so this takes whole pixels, and two more on every side.
 */
export function cover(r: Rect): Rect {
  const x = Math.floor(r.x) - 2, y = Math.floor(r.y) - 2;
  return { x, y, width: Math.ceil(r.x + r.width) + 2 - x, height: Math.ceil(r.y + r.height) + 2 - y };
}

/** True when the picture shows things noticeably smaller than they are. */
export const isCoarse = (view: Rect, frame: { width: number }): boolean => view.width > frame.width * 1.05;
