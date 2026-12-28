import { screen, type Display } from 'electron';
import type { Point } from '../services/input/driver.ts';
import type { Rect } from '../services/input/protocol.ts';

/**
 * The one place that converts between display-independent coordinates (used by
 * Electron, the overlay and the agent) and native ones (used by the OS input
 * and accessibility APIs). They differ on Windows and Linux whenever scaling is not 100%.
 */
export class Desktop {
  private readonly win = process.platform === 'win32';
  private readonly same = process.platform === 'darwin';

  toNative(p: Point): Point {
    if (this.same) return p;
    return screen.dipToScreenPoint({ x: Math.round(p.x), y: Math.round(p.y) });
  }

  rectToNative(r: Rect): Rect {
    if (this.same) return r;
    if (!this.win) return this.corners(r, (p) => screen.dipToScreenPoint(p));
    return screen.dipToScreenRect(null, { x: Math.round(r.x), y: Math.round(r.y), width: Math.round(r.width), height: Math.round(r.height) });
  }

  /** Only Windows converts a whole rectangle. */
  private corners(r: Rect, convert: (p: Point) => Point): Rect {
    const a = convert({ x: Math.round(r.x), y: Math.round(r.y) }), b = convert({ x: Math.round(r.x + r.width), y: Math.round(r.y + r.height) });
    return { x: a.x, y: a.y, width: b.x - a.x, height: b.y - a.y };
  }

  rectFromNative(r: Rect): Rect {
    if (this.same) return r;
    if (!this.win) return this.corners(r, (p) => screen.screenToDipPoint(p));
    return screen.screenToDipRect(null, { x: Math.round(r.x), y: Math.round(r.y), width: Math.round(r.width), height: Math.round(r.height) });
  }

  cursor(): Point {
    return screen.getCursorScreenPoint();
  }

  displays(): Display[] {
    const primary = screen.getPrimaryDisplay().id;
    return screen.getAllDisplays().sort((a, b) => Number(b.id === primary) - Number(a.id === primary) || a.bounds.x - b.bounds.x);
  }

  label(d: Display): string {
    const size = `${Math.round(d.size.width * d.scaleFactor)} × ${Math.round(d.size.height * d.scaleFactor)}`;
    return d.label ? `${d.label}, ${size}` : size;
  }

  displayAt(p: Point): Display {
    return screen.getDisplayNearestPoint({ x: Math.round(p.x), y: Math.round(p.y) });
  }
}
