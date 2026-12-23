/**
 * Small things everybody says the same way. They need no look at the screen and
 * no model, so they happen at once. Only when they are the whole request, and
 * only where they mean the same everywhere: "go back" is a key in a browser, and
 * a question for Claude in any other app.
 */
export interface Quick {
  keys?: string[];
  /** Notches of the mouse wheel, down when positive. */
  scroll?: number;
  type?: string;
  said: string;
}

const BROWSER = /^(chrome|google chrome|msedge|microsoft edge|firefox|brave|opera|vivaldi|arc|safari|zen|librewolf|chromium)/i;
const AROUND = /^(?:(?:hey|hi|ok|okay|glyphs|please|pls|just|now|can you|could you|would you|will you)[\s,!.:]+)+|(?:[\s,]+(?:please|pls|for me|now|thanks|thank you))+$/gi;
const KEY = /^(?:(?:ctrl|control|alt|shift|win|windows|cmd|command)\s*\+\s*)*(?:[a-z0-9]|enter|return|esc|escape|tab|space|spacebar|backspace|delete|home|end|page ?up|page ?down|up|down|left|right|f\d{1,2})$/i;

interface Row { is: RegExp; does: Omit<Quick, 'said'>; mac?: string[]; said: string; browser?: true; windows?: true }
const times = (key: string, n: number): string[] => Array<string>(n).fill(key);
const ROWS: Row[] = [
  { is: /^(?:scroll|go) down$|^scroll$/, does: { scroll: 6 }, said: 'Scrolled down.' },
  { is: /^(?:scroll|go) up$/, does: { scroll: -6 }, said: 'Scrolled up.' },
  { is: /^scroll down (?:a (?:bit|little)(?: bit)?|slightly)$/, does: { scroll: 2 }, said: 'Scrolled down a little.' },
  { is: /^scroll up (?:a (?:bit|little)(?: bit)?|slightly)$/, does: { scroll: -2 }, said: 'Scrolled up a little.' },
  { is: /^scroll down (?:a lot|more|further)$/, does: { scroll: 15 }, said: 'Scrolled down.' },
  { is: /^scroll up (?:a lot|more|further)$/, does: { scroll: -15 }, said: 'Scrolled up.' },
  { is: /^(?:scroll|go|jump)(?: all the way| back)?(?: up)? to the (?:very )?top(?: of the page)?$/, does: { keys: ['ctrl+home'] }, mac: ['cmd+up'], said: 'At the top.' },
  { is: /^(?:scroll|go|jump)(?: all the way)?(?: down)? to the (?:very )?(?:bottom|end)(?: of the page)?$/, does: { keys: ['ctrl+end'] }, mac: ['cmd+down'], said: 'At the bottom.' },
  { is: /^(?:go )?back(?: a page| one page)?$/, does: { keys: ['alt+left'] }, mac: ['cmd+['], said: 'Went back.', browser: true },
  { is: /^go forward(?: a page| one page)?$/, does: { keys: ['alt+right'] }, mac: ['cmd+]'], said: 'Went forward.', browser: true },
  { is: /^(?:refresh|reload)(?: (?:the|this) (?:page|site|tab)| it)?$/, does: { keys: ['ctrl+r'] }, mac: ['cmd+r'], said: 'Reloaded.', browser: true },
  { is: /^(?:open )?(?:a )?new tab$/, does: { keys: ['ctrl+t'] }, mac: ['cmd+t'], said: 'Opened a new tab.', browser: true },
  { is: /^close (?:the|this|current|the current) tab$/, does: { keys: ['ctrl+w'] }, mac: ['cmd+w'], said: 'Closed the tab.', browser: true },
  { is: /^(?:reopen|bring back|restore) (?:the |my )?(?:last |closed |last closed )?tab$/, does: { keys: ['ctrl+shift+t'] }, mac: ['cmd+shift+t'], said: 'The tab is back.', browser: true },
  { is: /^(?:go to (?:the )?|switch to (?:the )?)?next tab$/, does: { keys: ['ctrl+tab'] }, said: 'Next tab.', browser: true },
  { is: /^(?:go to (?:the )?|switch to (?:the )?)?(?:previous|last) tab$/, does: { keys: ['ctrl+shift+tab'] }, said: 'Previous tab.', browser: true },
  { is: /^zoom in$/, does: { keys: times('ctrl+=', 2) }, mac: times('cmd+=', 2), said: 'Zoomed in.', browser: true },
  { is: /^zoom out$/, does: { keys: times('ctrl+-', 2) }, mac: times('cmd+-', 2), said: 'Zoomed out.', browser: true },
  { is: /^show (?:me )?(?:the |my )?desktop$|^minimi[sz]e (?:everything|all(?: windows)?)$/, does: { keys: ['win+d'] }, said: 'Here is your desktop.', windows: true },
  { is: /^maximi[sz]e(?: (?:it|this|the|this window|the window))?$/, does: { keys: ['win+up'] }, said: 'Maximized.', windows: true },
  { is: /^copy(?: (?:it|this|that))?$/, does: { keys: ['ctrl+c'] }, mac: ['cmd+c'], said: 'Copied.' },
  { is: /^paste(?: (?:it|this|that)(?: here)?| here)?$/, does: { keys: ['ctrl+v'] }, mac: ['cmd+v'], said: 'Pasted.' },
  { is: /^undo(?: (?:it|this|that))?$/, does: { keys: ['ctrl+z'] }, mac: ['cmd+z'], said: 'Undone.' },
  { is: /^redo(?: (?:it|this|that))?$/, does: { keys: ['ctrl+y'] }, mac: ['cmd+shift+z'], said: 'Done again.' },
  { is: /^select (?:all|everything)(?: of it)?$/, does: { keys: ['ctrl+a'] }, mac: ['cmd+a'], said: 'Everything is selected.' },
  { is: /^(?:turn )?(?:the |my )?(?:volume|sound) up$|^turn (?:up (?:the |my )?(?:volume|sound)|it up)$|^louder$/, does: { keys: times('volumeup', 5) }, said: 'Louder.', windows: true },
  { is: /^(?:turn )?(?:the |my )?(?:volume|sound) down$|^turn (?:down (?:the |my )?(?:volume|sound)|it down)$|^quieter$/, does: { keys: times('volumedown', 5) }, said: 'Quieter.', windows: true },
  { is: /^(?:play|pause|resume|unpause|stop) (?:the |my |this )?(?:music|song|video|track)$/, does: { keys: ['playpause'] }, said: 'Done.', windows: true },
  { is: /^(?:next|skip)(?: (?:the|this|to the next))? (?:song|track)$|^play the next (?:song|track)$/, does: { keys: ['nexttrack'] }, said: 'Next one.', windows: true },
  { is: /^(?:(?:play |go to )?(?:the )?)previous (?:song|track)$/, does: { keys: ['previoustrack'] }, said: 'Previous one.', windows: true },
];

const bare = (s: string): string => s.toLowerCase().replace(/\.(exe|app)$/, '').replace(/^(?:google|microsoft|windows) /, '');

/** `front` is the window in front. Null when it takes more than a key. */
export function readQuick(text: string, front: { app: string; name: string } | null, platform: NodeJS.Platform = 'win32'): Quick | null {
  const app = front?.app ?? '';
  const asked = text.trim().replace(AROUND, '').trim();
  const typed = /^(?:type|write) (?:"([^"]{1,400})"|“([^”]{1,400})”)$/i.exec(asked);
  if (typed) return { type: typed[1] ?? typed[2]!, said: 'Typed it.' };
  const plain = asked.replace(/[.!?]+$/, '').toLowerCase();
  const pressed = /^(?:press|hit) (?:the )?(.{1,40}?)(?: key| button)?$/.exec(plain)?.[1];
  if (pressed && KEY.test(pressed)) return { keys: [pressed.replace(/\s*\+\s*/g, '+').replace(/^page /, 'page')], said: 'Pressed.' };
  const closed = /^(?:close|quit|exit) (?:the )?(?:(this|current|window)(?: (?:window|app|program))?|(.{2,40}?)(?: (?:window|app|program))?)$/.exec(plain);
  if (front && closed && (closed[1] || [bare(front.name), bare(front.app)].includes(bare(closed[2]!)))) {
    // It asks by itself when something is not saved yet.
    return { keys: [platform === 'darwin' ? 'cmd+q' : 'alt+f4'], said: `Closed ${front.name}, unless it asks you something first.` };
  }
  const row = ROWS.find((r) => r.is.test(plain));
  if (!row || (row.browser && !BROWSER.test(app)) || (row.windows && platform !== 'win32')) return null;
  return { ...row.does, ...(platform === 'darwin' && row.mac && { keys: row.mac }), said: row.said };
}
