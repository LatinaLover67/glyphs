import type { WindowInfo } from '../input/driver.ts';

/** Wayland cannot leave it out of a picture, so there it is painted over. */
export const OWN = 'your own panel';

export function isHiddenApp(w: Pick<WindowInfo, 'app' | 'name' | 'title'>, hidden: string[]): string | null {
  const clean = (s: string): string => s.trim().toLowerCase().replace(/\.(exe|app)$/, '');
  const known = [clean(w.app), clean(w.name)];
  return hidden.find((h) => {
    const name = clean(h);
    return name.length > 1 && (known.some((k) => k === name || k.startsWith(`${name} `)) || w.title.toLowerCase().includes(name));
  }) ?? null;
}
