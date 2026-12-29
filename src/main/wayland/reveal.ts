import type { BrowserWindow } from 'electron';
import type { WindowInfo } from '../../services/input/driver.ts';
import { swayAsk } from '../../services/input/wayland/shells.ts';
import { xid } from '../linux.ts';

interface Node { id: number; fullscreen_mode?: number; visible?: boolean; pid?: number; nodes?: Node[]; floating_nodes?: Node[] }
const every = (n: Node): Node[] => [n, ...[...(n.nodes ?? []), ...(n.floating_nodes ?? [])].flatMap(every)];
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/**
 * In Sway and KDE an app that fills the screen covers everything, also the panel.
 * When the user has to decide something, they have to see it. This puts the panel
 * in front, and gives back what makes the screen as it was, because the next
 * click counts on that.
 */
export function createReveal(d: { win: BrowserWindow; ownPid: number; title: string; windows: () => Promise<WindowInfo[]>; focus: (id: string) => Promise<boolean> }): () => Promise<() => Promise<void>> {
  const nothing = async (): Promise<void> => {};
  const path = process.env.SWAYSOCK, kde = /KDE/i.test(process.env.XDG_CURRENT_DESKTOP ?? '');
  if (process.platform !== 'linux' || (!path && !kde)) return async () => nothing;
  return async () => {
    try {
      if (path) {
        const ask = swayAsk(path), top = ask?.(4) as Node | null;
        const full = top && every(top).find((n) => n.fullscreen_mode && n.pid && n.visible !== false);
        if (!ask || !full) return nothing;
        // Whatever gets the keyboard there comes out from under it.
        ask(0, `[id=${xid(d.win)}] focus`);
        return async () => {
          ask(0, `[con_id=${full.id}] focus`);
          ask(0, `[con_id=${full.id}] fullscreen enable`);
          await sleep(150);
        };
      }
      const all = await d.windows(), front = all.find((w) => w.focused), own = all.find((w) => w.pid === d.ownPid && w.title === d.title);
      if (!front?.full || !own || !await d.focus(own.id)) return nothing;
      return async () => { await d.focus(front.id); await sleep(100); };
    } catch {
      return nothing;
    }
  };
}
