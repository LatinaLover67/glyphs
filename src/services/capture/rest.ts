/** Something that has not reacted by now is probably not going to. */
const REACT_MS = 220;
/** So many of the small squares of the screen are a menu, a page or a window. Fewer are a loading circle or a moving picture, which may go on for ever. */
export const BIG = 40;
/** After this long, only something big is still waited for. */
const SMALL_MS = 350;
/** So long after something big, a loading circle still means that more is coming. */
const LOADING_MS = 900;

/** `since` is a time of day. `big`: only a menu, a page or a window counts as a reaction, not a button that lights up. */
export interface Settling { since: number; quietMs: number; maxMs: number; big?: boolean }

/** Whether the wait is over that began at `begun`, and if so, whether the screen has reacted. Null: not yet. */
export function atRest({ since, quietMs, maxMs, big }: Settling, begun: number, now: number, last: { change: number; big: number }): boolean | null {
  const reacted = (big ? last.big : last.change) >= since, waited = now - begun;
  const moved = big ? Math.max(last.big, Math.min(last.change, last.big + LOADING_MS)) : now - since > Math.max(SMALL_MS, 2 * quietMs) ? last.big : last.change;
  return waited >= maxMs || (reacted ? now - moved >= quietMs : waited >= Math.max(REACT_MS, quietMs)) ? reacted : null;
}
