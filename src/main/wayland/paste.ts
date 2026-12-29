import { clipboard, ClipboardItem } from 'electron';
import { openGlib, quote } from '../../services/native/gdbus.ts';

const KLIPPER = ['org.kde.klipper', '/klipper', 'org.kde.klipper.klipper'] as const;
/** Without the ones that only mean something to the app they come from. */
const KEPT = /^(text\/(plain|html|rtf)|image\/png)$/;

/** What is on the clipboard now, in full, because it is gone once something else is put there. */
async function saved(): Promise<ClipboardItem[]> {
  const all: ClipboardItem[] = [];
  for (const item of await clipboard.read()) {
    const parts: Record<string, Blob> = {};
    for (const type of item.types.filter((t) => KEPT.test(t))) parts[type] = await item.getType(type) as Blob;
    if (Object.keys(parts).length) all.push(new ClipboardItem(parts));
  }
  return all;
}

/** Lends the clipboard for a moment. What `put` gives back returns what was there. */
export function createPaste(): { put: (text: string) => Promise<() => Promise<void>> } {
  // KDE only listens to X11 apps about it while one of their windows is in front. Its own list of what was copied takes it from everybody.
  const bus = /KDE/i.test(process.env.XDG_CURRENT_DESKTOP ?? '') ? openGlib().session() : null;
  return {
    async put(text) {
      if (bus) {
        const before = (bus.ask(...KLIPPER, 'getClipboardContents', '', 1000) as [string] | null)?.[0];
        const set = (what: string): boolean => bus.ask(...KLIPPER, 'setClipboardContents', `(${quote(what)},)`, 1000) !== null;
        if (before !== undefined && set(text)) return async () => { set(before); };
      }
      const before = await saved();
      await clipboard.writeText(text);
      return async () => {
        // Whatever the user has copied meanwhile stays.
        if (await clipboard.readText() !== text) return;
        if (before.length) await clipboard.write(before);
        else clipboard.clear();
      };
    },
  };
}
