import type { BrowserWindow } from 'electron';
import { swayAsk } from '../../services/input/wayland/shells.ts';
import type { Point } from '../../services/input/driver.ts';
import { xid } from '../linux.ts';

let ask: ReturnType<typeof swayAsk> | null | undefined;
/**
 * Sway puts windows where it wants, also those that say where they belong. It
 * moves them when it is told to in its own words. False on every other desktop.
 */
export function placeInSway(win: BrowserWindow, at: Point): boolean {
  if (ask === undefined) ask = process.platform === 'linux' && process.env.SWAYSOCK ? swayAsk(process.env.SWAYSOCK) : null;
  if (!ask) return false;
  const id = xid(win);
  // Its rules for one window. Nothing in the settings of the user changes.
  if (win.isVisible()) try { for (const what of ['floating enable', 'border none', 'sticky enable', `move absolute position ${Math.round(at.x)} px ${Math.round(at.y)} px`]) ask(0, `[id=${id}] ${what}`); } catch { /* it stays where it is */ }
  return true;
}
