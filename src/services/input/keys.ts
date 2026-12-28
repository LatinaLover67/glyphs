/**
 * Canonical key names shared by the agent tools, the risk policy and both
 * native drivers. Models write key combos in many dialects ("cmd+S",
 * "Control-Shift-T", "Return"), so parsing is deliberately forgiving.
 */

export const MODIFIERS = ['ctrl', 'alt', 'shift', 'meta'] as const;
export type Modifier = (typeof MODIFIERS)[number];

const ALIASES: Record<string, string> = {
  control: 'ctrl', ctl: 'ctrl',
  option: 'alt', opt: 'alt',
  cmd: 'meta', command: 'meta', win: 'meta', windows: 'meta', super: 'meta',
  return: 'enter', esc: 'escape', del: 'delete', ins: 'insert', bksp: 'backspace', back: 'backspace',
  spacebar: 'space', ' ': 'space',
  pgup: 'pageup', page_up: 'pageup', prior: 'pageup',
  pgdn: 'pagedown', pgdown: 'pagedown', page_down: 'pagedown', next: 'pagedown',
  arrowup: 'up', arrowdown: 'down', arrowleft: 'left', arrowright: 'right',
  plus: '=', minus: '-', comma: ',', period: '.', dot: '.', slash: '/', backslash: '\\',
  semicolon: ';', quote: "'", apostrophe: "'", backtick: '`', grave: '`',
  bracketleft: '[', bracketright: ']', equal: '=', equals: '=',
  prtsc: 'printscreen', print: 'printscreen', apps: 'contextmenu', menu: 'contextmenu',
};

const NAMED = new Set<string>([
  ...MODIFIERS,
  'enter', 'tab', 'space', 'backspace', 'escape', 'delete', 'insert',
  'home', 'end', 'pageup', 'pagedown', 'up', 'down', 'left', 'right',
  'capslock', 'printscreen', 'contextmenu',
  // On Windows and Linux only
  'volumeup', 'volumedown', 'nexttrack', 'previoustrack', 'playpause',
  ...Array.from({ length: 24 }, (_, i) => `f${i + 1}`),
]);

const PRINTABLE = /^[a-z0-9`\-=[\]\\;',./]$/;

export interface KeyCombo {
  modifiers: Modifier[];
  key: string;
}

function normaliseKey(raw: string): string | null {
  const lower = raw.length === 1 ? raw.toLowerCase() : raw.trim().toLowerCase();
  const key = ALIASES[lower] ?? lower;
  return NAMED.has(key) || PRINTABLE.test(key) ? key : null;
}

/** Parses "ctrl+shift+t". Throws a message the model can act on. */
export function parseCombo(input: string): KeyCombo {
  const text = input.trim();
  if (!text) throw new Error('No key given.');

  let parts: string[];
  if (text.length === 1) parts = [text];
  else if (text.endsWith('++')) parts = [...text.slice(0, -2).split('+'), 'plus'];
  else if (text.includes('+')) parts = text.split('+');
  else if (/^[a-z]+(-[a-z0-9]+)+$/i.test(text)) parts = text.split('-');
  else parts = [text];

  const keys = parts.map((p) => {
    const key = normaliseKey(p);
    if (!key) throw new Error(`Unknown key "${p.trim()}" in "${input}".`);
    return key;
  });

  const modifiers = keys.slice(0, -1);
  for (const m of modifiers) {
    if (!(MODIFIERS as readonly string[]).includes(m)) {
      throw new Error(`"${m}" is not a modifier in "${input}". Press separate keys one at a time.`);
    }
  }
  return { modifiers: [...new Set(modifiers)] as Modifier[], key: keys[keys.length - 1]! };
}

/** Accepts "ctrl+a, delete" or an array; returns combos to press in order. */
export function parseSequence(input: string | string[]): KeyCombo[] {
  const list = Array.isArray(input) ? input : input.length > 1 ? input.split(/\s*,\s+|\s+(?=\S)/) : [input];
  return list.filter((s) => s.length > 0).map(parseCombo);
}

export function formatCombo(c: KeyCombo, platform: NodeJS.Platform = 'win32'): string {
  const mac = platform === 'darwin';
  const names: Record<string, string> = mac
    ? { ctrl: '⌃', alt: '⌥', shift: '⇧', meta: '⌘' }
    : { ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift', meta: platform === 'linux' ? 'Super' : 'Win' };
  const key = c.key.length === 1 ? c.key.toUpperCase() : c.key[0]!.toUpperCase() + c.key.slice(1);
  return [...c.modifiers.map((m) => names[m]!), names[c.key] ?? key].join(mac ? '' : '+');
}
