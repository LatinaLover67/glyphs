import { useEffect, useLayoutEffect, useState, type RefObject } from 'react';
import { bridge, send } from '../shared.tsx';
import { createSlide } from './slide.ts';

interface Look { x: number; y: number; right: number; bottom: number; radius: number; opacity: number; at: number }

/** Milliseconds by which our page can reach the screen later than the system's glass does. */
const PAGE_LAG = 32;
/** A list that hangs over the edge of the panel. */
const OPEN = '.menu:popover-open';

/**
 * The panel's body in the world: it grows and shrinks with its content, tells
 * the main process where the glass and the clickable area are, and comes and
 * goes when the window is shown or hidden.
 */
export function useSurface(surface: RefObject<HTMLElement | null>, content: RefObject<HTMLElement | null>): 'arrive' | 'leave' {
  const [presence, setPresence] = useState<'arrive' | 'leave'>('arrive');
  useEffect(() => bridge.on('panel', setPresence), []);

  useLayoutEffect(() => {
    const el = surface.current!, inner = content.current!;
    // An explicit height is what lets CSS animate it.
    const slide = createSlide(inner);
    const fit = (): void => {
      el.style.height = `${inner.offsetHeight}px`;
      slide();
    };
    let raf = 0;
    let last = '';
    const recent: Look[] = [];

    const measure = (): void => {
      const r = el.getBoundingClientRect();
      const style = getComputedStyle(el);
      const at = performance.now();
      recent.push({ x: r.left, y: r.top, right: r.right, bottom: r.bottom, radius: parseFloat(style.borderTopLeftRadius), opacity: Number(style.opacity), at });
      while (recent.length > 1 && recent[1]!.at < at - PAGE_LAG) recent.shift();

      // Glass that runs ahead of the page shows as a bare edge, so it only covers what the last few frames share.
      const all = (key: keyof Omit<Look, 'at'>, pick: (...v: number[]) => number): number => pick(...recent.map((l) => l[key]));
      const x = all('x', Math.max), y = all('y', Math.max);
      const glass = { x, y, width: Math.max(0, all('right', Math.min) - x), height: Math.max(0, all('bottom', Math.min) - y), radius: recent.at(-1)!.radius, opacity: all('opacity', Math.min) };
      const solid = [r, ...[...el.querySelectorAll(OPEN)].map((m) => m.getBoundingClientRect())].map((b) => ({ x: b.x, y: b.y, width: b.width, height: b.height }));
      const key = [...solid, glass].flatMap((b) => Object.values(b)).join();
      if (key === last) return;
      last = key;
      send('panel:layout', solid, glass);
    };
    const settled = (): boolean => {
      const a = recent[0]!, b = recent.at(-1)!;
      return b.at - a.at >= PAGE_LAG && recent.every((l) => l.x === b.x && l.y === b.y && l.right === b.right && l.bottom === b.bottom && l.opacity === b.opacity);
    };
    const follow = (): void => {
      raf = 0;
      measure();
      if (!settled() || el.querySelector(OPEN) || el.getAnimations().some((a) => a.playState === 'running')) kick();
    };
    const kick = (): void => { raf ||= requestAnimationFrame(follow); };
    const moved = (e: Event): void => { if (e.target === el) kick(); };

    const contentSize = new ResizeObserver(fit);
    const surfaceSize = new ResizeObserver(() => { measure(); kick(); });
    contentSize.observe(inner);
    surfaceSize.observe(el);
    // A full conversation scrolls instead of growing, which is not a resize.
    const changes = new MutationObserver(fit);
    changes.observe(inner, { childList: true, characterData: true, subtree: true });
    // Fades and transforms do not count as resizes.
    el.addEventListener('toggle', kick, true);
    const events = ['animationstart', 'animationend', 'transitionrun'] as const;
    for (const e of events) el.addEventListener(e, moved);
    fit();
    kick();
    return () => {
      contentSize.disconnect();
      surfaceSize.disconnect();
      changes.disconnect();
      cancelAnimationFrame(raf);
      el.removeEventListener('toggle', kick, true);
      for (const e of events) el.removeEventListener(e, moved);
    };
  }, [surface, content]);

  return presence;
}
