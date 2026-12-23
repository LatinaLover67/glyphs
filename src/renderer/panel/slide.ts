import { still } from '../still.ts';

/** The same length and curve as the panel's height in panel.css, so content and edge move as one. */
const LENGTH = 380;

/**
 * The panel stands on its command bar, so whatever appears lower down pushes
 * the rest up. This makes that a slide instead of a jump: each block starts
 * where it was, and new content is uncovered by the block moving off it.
 *
 * Call the result after every change of content, before it is painted.
 */
export function createSlide(body: HTMLElement): () => void {
  const easing = getComputedStyle(document.documentElement).getPropertyValue('--out').trim();
  const blocks = new WeakMap<Element, { below: number; height: number }>();
  const rows = new WeakMap<Element, number>();
  let started = false;

  const slide = (el: HTMLElement, by: number): void => {
    // Added to whatever is still running, so changes in quick succession blend.
    if (by && started && !still()) el.animate([{ transform: `translateY(${by}px)` }, { transform: 'translateY(0)' }], { duration: LENGTH, easing, composite: 'add' });
  };
  const wipe = (el: Element | null, from: number, to: number): void => {
    if (el && from !== to && started && !still()) el.animate([from, to].map((top) => ({ clipPath: `inset(${top}px -40px -40px)` })), { duration: LENGTH, easing });
  };
  const uncover = (el: HTMLElement, by: number): void => {
    if (by > 0) wipe(el, by, 0);
    // The block itself may have no height left, and Chromium does not clip what sticks out of such a box.
    else wipe(el.querySelector(':scope > .out'), 0, -by);
  };

  return () => {
    const bar = body.lastElementChild as HTMLElement;
    for (const el of body.children as HTMLCollectionOf<HTMLElement>) {
      if (el === bar) continue;
      const height = el.offsetHeight;
      const below = bar.offsetTop - el.offsetTop - height;
      const was = blocks.get(el) ?? { below, height: 0 };
      blocks.set(el, { below, height });
      slide(el, below - was.below);
      uncover(el, height - was.height);
    }

    // Inside the conversation the same happens between messages, as long as the newest is in view.
    const list = body.querySelector<HTMLElement>('.swap > :not(.out) > .log > .rows');
    if (list) {
      const log = list.parentElement!;
      const pinned = log.scrollHeight - log.scrollTop - log.clientHeight < 2;
      let edge: number | undefined;
      for (const row of list.children as HTMLCollectionOf<HTMLElement>) {
        const up = list.offsetHeight - row.offsetTop;
        const was = rows.get(row);
        rows.set(row, up);
        if (!pinned) continue;
        if (was !== undefined) {
          slide(row, up - was);
          edge = row.offsetTop + row.offsetHeight + up - was;
        } else if (edge !== undefined) uncover(row, Math.max(0, edge - row.offsetTop));
      }
    }
    started = true;
  };
}
