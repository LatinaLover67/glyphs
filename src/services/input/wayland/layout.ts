import { closeSync, readSync } from 'node:fs';
import koffi from 'koffi';
import type { Wayland } from '../../native/wayland.ts';
import { CODES } from './keyboard.ts';

/** Where a letter is on the user's own keyboard, and what has to be held for it. */
export interface Place { code: number; shift: boolean; altgr: boolean }

/** The keys with letters and signs on them, and the space bar. */
const TYPED = [...Array.from({ length: 12 }, (_, i) => 2 + i), ...Array.from({ length: 12 }, (_, i) => 16 + i), ...Array.from({ length: 12 }, (_, i) => 30 + i), ...Array.from({ length: 11 }, (_, i) => 43 + i), 57, 86];
export const ALTGR = 100;
/** ISO_Level3_Shift, which is what makes the right Alt key an AltGr. */
const LEVEL3 = 0xfe03;

/** `signs(code, layout, level)` gives the letter there, `layouts` how many languages the user switches between. */
export function placesOf(layouts: number, third: boolean, signs: (code: number, layout: number, level: number) => string): Map<string, Place> {
  const each = Array.from({ length: Math.max(1, layouts) }, (_, layout) => {
    const at = new Map<string, Place>();
    // The easiest way to a letter counts.
    for (let level = 0; level < (third ? 4 : 2); level++) for (const code of TYPED) {
      const ch = signs(code, layout, level);
      if (ch && !at.has(ch)) at.set(ch, { code, shift: level % 2 === 1, altgr: level > 1 });
    }
    return at;
  });
  // Which of them is on right now is told to nobody but the window in front. So only what all agree on is certain.
  return new Map([...each[0]!].filter(([ch, p]) => each.every((m) => { const q = m.get(ch); return q?.code === p.code && q.shift === p.shift && q.altgr === p.altgr; })));
}

/**
 * GNOME and KDE press keys of the user's own keyboard for us, and drop every
 * letter that is not on it without a word. So this looks up what is on it.
 */
export class Layout {
  private places: Map<string, Place> | null = null;

  constructor(wl: Wayland) {
    if (!wl.offers.has('wl_seat')) return;
    let asked = false;
    wl.followKeyboard((there) => {
      if (there && !asked) wl.ask(wl.seat(), 'get_keyboard', wl.make('wl_keyboard', { keymap: (kind: number, fd: number, size: number) => this.take(kind, fd, size) }));
      asked = there;
    });
    wl.roundtrip(500);
  }

  private take(kind: number, fd: number, size: number): void {
    try {
      const text = Buffer.alloc(size);
      readSync(fd, text, 0, size, 0);
      this.places = kind === 1 ? this.read(text.toString('utf8').replace(/\0.*$/s, '')) : null;
    } catch (err) {
      this.places = null;
      if (process.env.GLYPHS_TRACE) console.error('wayland: keyboard', (err as Error).message);
    } finally {
      closeSync(fd);
    }
  }

  private read(text: string): Map<string, Place> {
    const x = koffi.load('libxkbcommon.so.0');
    const context = x.func('void *xkb_context_new(int flags)')(0) as bigint;
    const keymap = x.func('void *xkb_keymap_new_from_string(void *context, const char *text, int format, int flags)')(context, text, 1, 0) as bigint | null;
    if (!keymap) throw new Error('its description cannot be read');
    const get = x.func('int xkb_keymap_key_get_syms_by_level(void *keymap, uint32 key, uint32 layout, uint32 level, _Out_ void **syms)');
    const letter = x.func('uint32 xkb_keysym_to_utf32(uint32 sym)'), count = x.func('uint32 xkb_keymap_num_layouts(void *keymap)');
    const sym = (code: number, layout: number, level: number): number => {
      const out: [bigint | null] = [null];
      return get(keymap, code + 8, layout, level, out) === 1 && out[0] ? (koffi.decode(out[0], 'uint32') as number) : 0;
    };
    const places = placesOf(count(keymap) as number, sym(ALTGR, 0, 0) === LEVEL3, (code, layout, level) => {
      const c = letter(sym(code, layout, level)) as number;
      return c >= 0x20 && c !== 0x7f ? String.fromCodePoint(c) : '';
    });
    x.func('void xkb_keymap_unref(void *keymap)')(keymap);
    x.func('void xkb_context_unref(void *context)')(context);
    if (process.env.GLYPHS_TRACE) console.error('wayland: the keyboard has', [...places.keys()].join(''));
    return places;
  }

  find(ch: string): Place | null {
    return this.places?.get(ch) ?? null;
  }
  /** Nobody said what is on the keyboard. */
  get unknown(): boolean {
    return this.places === null;
  }

  /** The keys to press for it, in this order. They are let go the other way round. */
  static keys({ code, shift, altgr }: Place): number[] {
    return [...(altgr ? [ALTGR] : []), ...(shift ? [CODES.shift!] : []), code];
  }
}
