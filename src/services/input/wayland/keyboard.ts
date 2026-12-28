/** The numbers that Linux itself gives to keys (evdev). Wayland and X count from 8 more. */
export const CODES: Record<string, number> = {
  escape: 1, backspace: 14, tab: 15, enter: 28, ctrl: 29, shift: 42, alt: 56, space: 57, capslock: 58, printscreen: 99,
  home: 102, up: 103, pageup: 104, left: 105, right: 106, end: 107, down: 108, pagedown: 109, insert: 110, delete: 111,
  volumedown: 114, volumeup: 115, meta: 125, contextmenu: 127, nexttrack: 163, playpause: 164, previoustrack: 165,
};
[59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88, ...Array.from({ length: 12 }, (_, i) => 183 + i)].forEach((c, i) => { CODES[`f${i + 1}`] = c; });

export const BUTTONS = { left: 0x110, right: 0x111, middle: 0x112 } as const;
/** What a held key means to the letters pressed with it. */
export const MASKS: Record<string, number> = { shift: 1, ctrl: 4, alt: 8, meta: 64 };

const NAMES: Record<string, string> = {
  escape: 'Escape', backspace: 'BackSpace', tab: 'Tab', enter: 'Return', ctrl: 'Control_L', shift: 'Shift_L', alt: 'Alt_L', space: 'space', capslock: 'Caps_Lock', printscreen: 'Print',
  home: 'Home', up: 'Up', pageup: 'Prior', left: 'Left', right: 'Right', end: 'End', down: 'Down', pagedown: 'Next', insert: 'Insert', delete: 'Delete',
  volumedown: 'XF86AudioLowerVolume', volumeup: 'XF86AudioRaiseVolume', meta: 'Super_L', contextmenu: 'Menu', nexttrack: 'XF86AudioNext', playpause: 'XF86AudioPlay', previoustrack: 'XF86AudioPrev',
};
for (let i = 1; i <= 24; i++) NAMES[`f${i}`] = `F${i}`;

const ROWS: [number, string, string][] = [
  [2, '1234567890-=', '!@#$%^&*()_+'], [16, 'qwertyuiop[]', 'QWERTYUIOP{}'], [30, "asdfghjkl;'`", 'ASDFGHJKL:"~'], [43, '\\zxcvbnm,./', '|ZXCVBNM<>?'],
];

/**
 * A keyboard that has every character. Those that no real one has take turns on
 * keys that nothing uses. It says of itself what its keys mean, so the user's
 * own keyboard and its language stay as they are.
 */
export class Keymap {
  private readonly at = new Map<string, { code: number; shifted: boolean }>();
  /** From here on nothing has a meaning that any program would know. */
  private readonly spare = Array.from({ length: 40 }, (_, i) => 200 + i).filter((c) => c < 246);
  private readonly lent = new Map<number, string>();
  private turn = 0;

  constructor() {
    for (const [first, plain, shifted] of ROWS) {
      [...plain].forEach((ch, i) => this.at.set(ch, { code: first + i, shifted: false }));
      [...shifted].forEach((ch, i) => this.at.set(ch, { code: first + i, shifted: true }));
    }
    this.at.set(' ', { code: CODES.space!, shifted: false });
  }

  /** Where a character is. `fresh` when the keyboard has to be handed out anew first. */
  find(ch: string): { code: number; shifted: boolean; fresh: boolean } {
    const known = this.at.get(ch);
    if (known) return { ...known, fresh: false };
    const code = this.spare[this.turn++ % this.spare.length]!, before = this.lent.get(code);
    if (before) this.at.delete(before);
    this.lent.set(code, ch);
    this.at.set(ch, { code, shifted: false });
    return { code, shifted: false, fresh: true };
  }

  /** It in the words of XKB. */
  text(): string {
    const sym = (ch: string): string => `U${ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}`;
    const keys = new Map<number, [string, string?]>();
    for (const [name, code] of Object.entries(CODES)) keys.set(code, [NAMES[name]!]);
    for (const [ch, { code, shifted }] of this.at) {
      if (ch === ' ') continue;
      const pair = keys.get(code) ?? [''];
      if (shifted) pair[1] = sym(ch);
      else pair[0] = sym(ch);
      keys.set(code, pair);
    }
    const all = [...keys].sort((a, b) => a[0] - b[0]);
    return `xkb_keymap {
xkb_keycodes "glyphs" { minimum = 8; maximum = 255;
${all.map(([c]) => `<K${c}> = ${c + 8};`).join('\n')}
};
xkb_types "glyphs" { include "complete" };
xkb_compatibility "glyphs" { include "complete" };
xkb_symbols "glyphs" {
${all.map(([c, s]) => `key <K${c}> { [ ${s.join(', ')} ] };`).join('\n')}
modifier_map Shift { <K${CODES.shift}> };
modifier_map Lock { <K${CODES.capslock}> };
modifier_map Control { <K${CODES.ctrl}> };
modifier_map Mod1 { <K${CODES.alt}> };
modifier_map Mod4 { <K${CODES.meta}> };
};
};
`;
  }
}
