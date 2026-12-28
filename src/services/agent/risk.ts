import { CATEGORIES, type Category } from '../../shared/settings.ts';
import { isSearchBar } from '../apps/searchbar.ts';
import type { KeyCombo } from '../input/keys.ts';

/**
 * Decides which actions need the user's approval.
 *
 * The model is asked to declare consequences, but its word can only make the
 * policy stricter. The checks below run on what is actually about to happen:
 * which control is under the pointer, which app is in front, what is typed.
 */

export interface Target {
  role: string;
  name: string;
  secret?: boolean;
  bounds?: { height: number };
}

export type RiskInput = {
  /** App and title of the window that will receive the action. */
  app: string;
  title: string;
  /** Effect the model declared, if any. */
  declared?: string;
  /** The agent has just selected everything there is. */
  selected?: boolean;
} & (
  | { kind: 'click'; target: Target | null }
  | { kind: 'drag'; target: Target | null }
  | { kind: 'type'; text: string; focused: Target | null }
  | { kind: 'keys'; combos: KeyCombo[]; focused: Target | null }
  | { kind: 'open'; name: string }
);

export type Verdict =
  | { action: 'allow' }
  | { action: 'ask'; category: Category; reason: string }
  | { action: 'refuse'; reason: string };

/** Ordered: the first match wins, most serious first. */
const LABELS: [Category, RegExp][] = [
  ['purchase', /\b(buy|purchase|pay|checkout|check out|order now|place (your |the )?order|(confirm|complete|submit) (the |your )?(order|payment|purchase)|subscribe|donate|place (a )?bid|send money|transfer (money|funds)|upgrade( now| plan)?)\b/i],
  ['delete', /\b(delete|erase|empty (the )?(recycle bin|trash|bin)|discard|uninstall|format|wipe|factory reset|permanently|move to (trash|bin|recycle bin)|don.?t save|close account|deactivate)\b/i],
  ['send', /\b(send|reply all|post|publish|tweet|submit|comment|place call|start call|call now)\b/i],
  ['share', /\b(share|invite|grant access|make public|anyone with the link|give access|upload)\b/i],
  ['system', /\b(install|run anyway|run as administrator|allow|authori[sz]e|grant|turn off|disable|sign out|log ?out|shut ?down|restart|reboot|i agree|accept (all|terms)|agree and)\b/i],
];

/** Text fields and list rows carry content, not commands: a mail titled "Pay rent" is not a Pay button. */
const COMMAND_ROLES = new Set(['button', 'link', 'menuitem', 'splitbutton', 'checkbox', 'radio', 'tab', 'other', 'combobox']);

const MESSAGING_APP = /^(slack|discord|teams|ms-teams|whatsapp|telegram(?:-desktop)?|signal(?:-desktop)?|evolution|geary|messages|messenger|outlook|olk|mail|thunderbird(?:-bin)?|spark|zoom|skype|wechat|line)(\.exe|\.root\.exe)?$/i;
const MESSAGING_SITE = /\b(gmail|inbox|outlook|whatsapp|messenger|slack|discord|telegram|microsoft teams|linkedin|instagram|facebook|reddit|bluesky|direct messages|compose|chatgpt|claude|gemini)\b|\/ X$/i;
const TERMINAL = /^(cmd|powershell|pwsh|windowsterminal|wt|conhost|bash|wsl|mintty|alacritty|terminal|iterm2?|warp|kitty|hyper|ghostty|konsole|tilix|guake|yakuake|x?term|urxvt|foot|kgx|ptyxis|terminator|(?:gnome|mate|xfce4|deepin|cosmic)-terminal(?:-server)?|regedit)(\.exe)?$/i;
/** File managers of all three systems. */
export const FILES = /^(explorer(\.exe)?|finder|nautilus|nemo|caja|thunar|dolphin|pcmanfm(-qt)?|io\.elementary\.files)$/i;
/** The desktop itself, which belongs to the file manager. */
const DESKTOP = /^(program manager)?$/i;
const SHUTDOWN = /^shut down windows$/i;

export function isMessaging(app: string, title: string): boolean {
  return MESSAGING_APP.test(app) || MESSAGING_SITE.test(title);
}

function luhn(digits: string): boolean {
  let sum = 0;
  for (let i = 0; i < digits.length; i++) {
    let d = Number(digits[digits.length - 1 - i]);
    if (i % 2) d = d * 2 > 9 ? d * 2 - 9 : d * 2;
    sum += d;
  }
  return sum % 10 === 0;
}

function hasCardNumber(text: string): boolean {
  return (text.match(/\d(?:[ -]?\d){12,18}/g) ?? []).some((m) => luhn(m.replace(/\D/g, '')));
}

/** Follows "select all" through a row of keys: is everything still selected at the end, and did a key replace it on the way? */
export function followSelection(combos: KeyCombo[], selected = false): { selected: boolean; replaced: boolean } {
  let replaced = false;
  for (const { key, modifiers } of combos) {
    const command = modifiers.includes('ctrl') || modifiers.includes('meta');
    if (command && key === 'a') selected = true;
    // Copying, saving or making it bold leaves the selection as it is.
    else if (command && /^[^xv]$/.test(key)) continue;
    else {
      replaced ||= selected && (command || key.length === 1 || /^(delete|backspace|enter|space|tab)$/.test(key)) && !/^(home|end|left|right|up|down|pageup|pagedown)$/.test(key);
      selected = false;
    }
  }
  return { selected, replaced };
}

/** Would this wipe a whole text? Replacing what stands in a one-line field, such as a file name, is ordinary. */
export function wipes(input: RiskInput): boolean {
  if (input.kind !== 'type' && input.kind !== 'keys') return false;
  const f = input.focused;
  if (f && /^(textbox|combobox)$/.test(f.role) && (f.bounds?.height ?? 0) <= 60) return false;
  return input.kind === 'type' ? input.selected === true : followSelection(input.combos, input.selected).replaced;
}

const REASON: Record<Category, string> = {
  send: 'This will send or post something as you.',
  purchase: 'This looks like it spends money.',
  share: 'This may give someone else access.',
  delete: 'This may remove something for good.',
  system: 'This changes your system or an app’s permissions.',
  credentials: 'This involves card or sign-in details.',
};

const WIPED = 'Everything here is selected, so this replaces all of it.';

const ask = (category: Category, reason = REASON[category]): Verdict => ({ action: 'ask', category, reason });

function labelRisk(target: Target | null): Category | null {
  if (!target || !COMMAND_ROLES.has(target.role)) return null;
  // Long names are usually content (a whole card made clickable), not a command.
  if (target.name.length > 60) return null;
  return LABELS.find(([, re]) => re.test(target.name))?.[0] ?? null;
}

function observed(input: RiskInput): Verdict {
  switch (input.kind) {
    case 'click': {
      if (SHUTDOWN.test(input.title) && /^ok$/i.test(input.target?.name ?? '')) return ask('system', 'This can shut down your computer.');
      const c = labelRisk(input.target);
      return c ? ask(c) : { action: 'allow' };
    }

    case 'drag':
      return input.target && /recycle bin|trash|^bin$/i.test(input.target.name) ? ask('delete') : { action: 'allow' };

    case 'type':
      if (input.focused?.secret) return { action: 'refuse', reason: 'This is a password field. Ask the user to type it themselves, then continue.' };
      if (hasCardNumber(input.text)) return ask('credentials');
      if (wipes(input)) return ask('delete', WIPED);
      if (/[\r\n]/.test(input.text)) {
        if (TERMINAL.test(input.app)) return ask('system', 'This runs a command on your computer.');
        if (/^run$/i.test(input.title)) return ask('system', 'This runs a program from the Run box.');
        if (isMessaging(input.app, input.title)) return ask('send', 'A new line here can send the message.');
      }
      return { action: 'allow' };

    case 'keys': {
      if (wipes(input)) return ask('delete', WIPED);
      for (const { key, modifiers } of input.combos) {
        const mods = new Set(modifiers);
        if (key === 'f4' && mods.has('alt') && (!input.app || (FILES.test(input.app) && DESKTOP.test(input.title)))) {
          return { action: 'refuse', reason: 'No window is in front, so there is nothing to close. This would bring up the menu to shut down the computer.' };
        }
        if (key === 'enter') {
          if (SHUTDOWN.test(input.title)) return ask('system', 'This can shut down your computer.');
          if (TERMINAL.test(input.app)) return ask('system', 'This runs a command on your computer.');
          if (/^run$/i.test(input.title)) return ask('system', 'This runs a program from the Run box.');
          const c = labelRisk(input.focused);
          if (c) return ask(c);
          // Looking something up on Reddit or in Gmail sends nothing.
          if (isMessaging(input.app, input.title) && !mods.has('shift') && !isSearchBar(input.focused)) return ask('send', 'Enter here can send the message.');
        }
        if (key === 'space') {
          const c = input.focused?.role === 'textbox' ? null : labelRisk(input.focused);
          if (c) return ask(c);
        }
        const inText = input.focused?.role === 'textbox' || input.focused?.role === 'document';
        if ((key === 'delete' || (key === 'backspace' && mods.has('meta'))) && (FILES.test(input.app) || mods.has('shift')) && !inText) return ask('delete');
      }
      return { action: 'allow' };
    }

    case 'open':
      return TERMINAL.test(input.name) || /\b(registry editor|command prompt|powershell|terminal)\b/i.test(input.name)
        ? ask('system', 'This opens a tool that can run commands.')
        : { action: 'allow' };
  }
}

const SEVERITY: Category[] = ['credentials', 'purchase', 'delete', 'send', 'share', 'system'];

export function assess(input: RiskInput): Verdict {
  const seen = observed(input);
  if (seen.action === 'refuse') return seen;
  const declared = CATEGORIES.find((c) => c === input.declared);
  if (!declared) return seen;
  if (seen.action === 'allow') return ask(declared);
  // Both apply: keep the more serious one, so a "send" that is really a payment asks as a payment.
  return SEVERITY.indexOf(declared) < SEVERITY.indexOf(seen.category) ? ask(declared) : seen;
}
