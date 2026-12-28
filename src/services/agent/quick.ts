import { isBrowser } from '../apps/places.ts';
import type { Folder, SystemDo } from './ports.ts';
import { sum } from './sums.ts';

/**
 * Small things everybody says the same way. They need no look at the screen and
 * no model, so they happen at once. Only when they are the whole request, and
 * only where they mean the same everywhere: "go back" is a key in a browser, and
 * a question for Claude in any other app.
 */
export interface Quick {
  keys?: string[];
  /** Typed into the field those keys bring up, and followed by Enter. */
  fill?: string;
  /** The keys that take it back. Without them, and unless it changes nothing, taking it back needs a look. */
  back?: string[];
  /** Leaves everything as it was, so there is nothing to undo. */
  idle?: true;
  system?: SystemDo;
  /** Notches of the mouse wheel, down when positive. */
  scroll?: number;
  type?: string;
  /** All there is to it, when nothing else is given. */
  said: string;
}

const AROUND = /^(?:(?:hey|hi|ok|okay|glyphs|please|pls|just|now|can you|could you|would you|will you)[\s,!.:]+)+|(?:[\s,]+(?:please|pls|for me|now|thanks|thank you))+$/gi;
const KEY = /^(?:(?:ctrl|control|alt|shift|win|windows|cmd|command)\s*\+\s*)*(?:[a-z0-9]|enter|return|esc|escape|tab|space|spacebar|backspace|delete|home|end|page ?up|page ?down|up|down|left|right|f\d{1,2})$/i;

interface Row { is: RegExp; does: Omit<Quick, 'said'>; mac?: string[]; said: string; browser?: boolean; windows?: true }
/** A Linux desktop has these keys as well. The others with `windows` belong to Windows itself. */
const MEDIA = new Set(['volumeup', 'volumedown', 'playpause', 'nexttrack', 'previoustrack']);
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
  { is: /^(?:go )?back(?: a page| one page)?$/, does: { keys: ['alt+left'], back: ['alt+right'] }, mac: ['cmd+['], said: 'Went back.', browser: true },
  { is: /^go forward(?: a page| one page)?$/, does: { keys: ['alt+right'], back: ['alt+left'] }, mac: ['cmd+]'], said: 'Went forward.', browser: true },
  { is: /^(?:refresh|reload)(?: (?:the|this) (?:page|site|tab)| it)?$/, does: { keys: ['ctrl+r'], idle: true }, mac: ['cmd+r'], said: 'Reloaded.', browser: true },
  { is: /^(?:open )?(?:a )?new tab$/, does: { keys: ['ctrl+t'], back: ['ctrl+w'] }, mac: ['cmd+t'], said: 'Opened a new tab.', browser: true },
  { is: /^close (?:the|this|current|the current) tab$/, does: { keys: ['ctrl+w'], back: ['ctrl+shift+t'] }, mac: ['cmd+w'], said: 'Closed the tab.', browser: true },
  { is: /^(?:reopen|bring back|restore) (?:the |my )?(?:last |closed |last closed )?tab$/, does: { keys: ['ctrl+shift+t'], back: ['ctrl+w'] }, mac: ['cmd+shift+t'], said: 'The tab is back.', browser: true },
  { is: /^(?:go to (?:the )?|switch to (?:the )?)?next tab$/, does: { keys: ['ctrl+tab'], back: ['ctrl+shift+tab'] }, said: 'Next tab.', browser: true },
  { is: /^(?:go to (?:the )?|switch to (?:the )?)?(?:previous|last) tab$/, does: { keys: ['ctrl+shift+tab'], back: ['ctrl+tab'] }, said: 'Previous tab.', browser: true },
  { is: /^zoom in$/, does: { keys: times('ctrl+=', 2), back: times('ctrl+-', 2) }, mac: times('cmd+=', 2), said: 'Zoomed in.', browser: true },
  { is: /^zoom out$/, does: { keys: times('ctrl+-', 2), back: times('ctrl+=', 2) }, mac: times('cmd+-', 2), said: 'Zoomed out.', browser: true },
  { is: /^show (?:me )?(?:the |my )?desktop$|^minimi[sz]e (?:everything|all(?: windows)?)$/, does: { keys: ['win+d'], back: ['win+d'] }, said: 'Here is your desktop.', windows: true },
  { is: /^maximi[sz]e(?: (?:it|this|the|this window|the window))?$/, does: { keys: ['win+up'], back: ['win+down'] }, said: 'Maximized.', windows: true },
  { is: /^copy(?: (?:it|this|that))?$/, does: { keys: ['ctrl+c'], idle: true }, mac: ['cmd+c'], said: 'Copied.' },
  { is: /^paste(?: (?:it|this|that)(?: here)?| here)?$/, does: { keys: ['ctrl+v'], back: ['ctrl+z'] }, mac: ['cmd+v'], said: 'Pasted.' },
  { is: /^undo(?: (?:it|this|that))?$/, does: { keys: ['ctrl+z'], idle: true }, mac: ['cmd+z'], said: 'Undone.' },
  { is: /^redo(?: (?:it|this|that))?$/, does: { keys: ['ctrl+y'], idle: true }, mac: ['cmd+shift+z'], said: 'Done again.' },
  { is: /^select (?:all|everything)(?: of it)?$/, does: { keys: ['ctrl+a'], idle: true }, mac: ['cmd+a'], said: 'Everything is selected.' },
  { is: /^(?:turn )?(?:the |my )?(?:volume|sound) up$|^turn (?:up (?:the |my )?(?:volume|sound)|it up)$|^louder$/, does: { keys: times('volumeup', 5), back: times('volumedown', 5) }, said: 'Louder.', windows: true },
  { is: /^(?:turn )?(?:the |my )?(?:volume|sound) down$|^turn (?:down (?:the |my )?(?:volume|sound)|it down)$|^quieter$/, does: { keys: times('volumedown', 5), back: times('volumeup', 5) }, said: 'Quieter.', windows: true },
  { is: /^(?:play|pause|resume|unpause|stop) (?:the |my |this )?(?:music|song|video|track)$/, does: { keys: ['playpause'], back: ['playpause'] }, said: 'Done.', windows: true },
  { is: /^(?:next|skip)(?: (?:the|this|to the next))? (?:song|track)$|^play the next (?:song|track)$/, does: { keys: ['nexttrack'], back: ['previoustrack'] }, said: 'Next one.', windows: true },
  { is: /^(?:(?:play |go to )?(?:the )?)previous (?:song|track)$/, does: { keys: ['previoustrack'], back: ['nexttrack'] }, said: 'Previous one.', windows: true },
  { is: /^(?:take|make|grab) (?:a |an? new )?(?:screenshot|screen ?shot|picture of (?:my|the) screen)$|^screenshot$/, does: { keys: ['win+printscreen'], idle: true }, said: 'Saved with your other screenshots, in Pictures.', windows: true },
  { is: /^save(?: (?:it|this|that|(?:the|this|my) (?:file|document|doc)))?$/, does: { keys: ['ctrl+s'], idle: true }, mac: ['cmd+s'], said: 'Saved, unless it asks you for a name.', browser: false },
  { is: /^(?:put|snap|move) (?:it|this|that|(?:the|this) window) (?:to|on) the left(?: side| half)?$/, does: { keys: ['win+left'], back: ['win+right'] }, said: 'It is on the left.', windows: true },
  { is: /^(?:put|snap|move) (?:it|this|that|(?:the|this) window) (?:to|on) the right(?: side| half)?$/, does: { keys: ['win+right'], back: ['win+left'] }, said: 'It is on the right.', windows: true },
  { is: /^(?:(?:go |turn on |enter |exit |leave )?full ?screen(?: mode)?)$/, does: { keys: ['f11'], back: ['f11'] }, said: 'Done.', browser: true, windows: true },
];

const CALLS = /^(slack|discord|teams|ms-teams|zoom|skype|whatsapp|webex)/i;
const LEVEL = /^(?:(?:set|turn|put|change|make) )?(?:the |my )?(?:volume|sound)(?:(?: up| down)? to| at)? (\d{1,3})(?: ?%| ?percent)?$|^(?:set|turn|put|change) (?:the |my )?(?:volume|sound) (?:up |down )?(?:to|at) (?:the )?(max|maximum|full|half)$|^(max|maximum|full|half) volume$/;
const DARK = /^(?:turn |switch |put )?(on|off) (?:the )?(dark|light) mode$|^(?:turn |switch |put )?(?:the )?(dark|light) mode (on|off)$|^(enable|disable|activate|deactivate) (?:the )?(dark|light) mode$|^(?:(?:switch|change|go|set (?:it|windows)|turn) (?:it |windows )?(?:to|into) )?(?:the )?(dark|light) mode$/;
const FOLDERS: Record<string, Folder> = { desktop: 'desktop', documents: 'documents', document: 'documents', downloads: 'downloads', download: 'downloads', pictures: 'pictures', music: 'music', videos: 'videos' };
const NEW_FOLDER = /^(?:make|create|add)(?: me)? (?:a |an )?(?:new |empty )?folder(?: (here|(?:on|in) (?:my |the )?(desktop|documents?|downloads?|pictures|music|videos)(?: folder)?))? (?:called|named|with the name) (.+?)(?: (here|(?:on|in) (?:my |the )?(desktop|documents?|downloads?|pictures|music|videos)(?: folder)?))?$/i;
/** Windows keeps these to itself. */
const BAD_NAME = /[\\/:*?"<>|]|[. ]$|^\.|^(?:con|prn|aux|nul|com\d|lpt\d)$/i;

/** What Windows can be told without a mouse, and what needs no computer at all. */
function told(asked: string, plain: string, app: string, title: string, now: Date): Quick | null {
  const level = LEVEL.exec(plain);
  if (level) {
    const word = level[2] ?? level[3], to = word ? (word === 'half' ? 50 : 100) : Number(level[1]);
    return to <= 100 ? { system: { do: 'volume', to }, said: '' } : null;
  }
  // In a call it may well be the microphone.
  const quiet = /^(un)?mute(?: (?:it|(?:the |my )?(?:sound|volume|audio|computer|pc|speakers?)))?$|^turn (on|off) (?:the |my )?sound$/.exec(plain);
  if (quiet && !(CALLS.test(app) && /mute$/.test(plain))) return { system: { do: 'mute', on: quiet[2] ? quiet[2] === 'off' : !quiet[1] }, said: '' };
  const m = DARK.exec(plain);
  if (m) {
    const on = !/^(?:off|disable|deactivate)$/.test(m[1] ?? m[4] ?? m[5] ?? 'on'), dark = (m[2] ?? m[3] ?? m[6] ?? m[7]) === 'dark';
    return { system: { do: 'dark', on: on === dark }, said: '' };
  }
  if (/^lock (?:my |the |this )?(?:computer|pc|screen|laptop)$/.test(plain)) return { system: { do: 'lock' }, said: '', idle: true };
  const folder = NEW_FOLDER.exec(asked.replace(/[.!?]+$/, ''));
  if (folder) {
    const name = folder[3]!.trim().replace(/^["“'‘]|["”'’]$/g, ''), where = folder[2] ?? folder[5];
    if (!name || name.length > 80 || BAD_NAME.test(name) || /\b(?:and|then|in|on|inside|with|something|whatever)\b/i.test(name)) return null;
    if (where) return { system: { do: 'folder', name, in: FOLDERS[where.toLowerCase()]! }, said: '' };
    if (!/^explorer/i.test(app)) return null;
    if (/^program manager$/i.test(title)) return { system: { do: 'folder', name, in: 'desktop' }, said: '' };
    return { keys: ['ctrl+shift+n'], fill: name, said: `The folder “${name}” is there.` };
  }
  return known(plain, now);
}

function known(plain: string, now: Date): Quick | null {
  if (/^(?:what(?:s| is) the (?:current )?time|what time is it|tell me the time)(?: now| right now)?$/.test(plain)) return { said: `It is ${now.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}.`, idle: true };
  if (/^(?:what(?:s| is) (?:the |todays )(?:current )?date(?: today)?|what day is (?:it|today)(?: today)?|what(?:s| is) today)$/.test(plain)) return { said: `It is ${now.toLocaleDateString('en', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })}.`, idle: true };
  const v = sum(plain.replace(/^(?:what(?:s| is)|how much is|calculate|work out|compute)\s+/, '').replace(/\s*=$/, ''));
  return v === null ? null : { said: `${v.toLocaleString('en', { maximumFractionDigits: 8 })}.`, idle: true };
}

const bare = (s: string): string => s.toLowerCase().replace(/\.(exe|app)$/, '').replace(/^(?:google|microsoft|windows) /, '');

/** `front` is the window in front. Null when it takes more than a key. */
export function readQuick(text: string, front: { app: string; name: string; title?: string } | null, platform: NodeJS.Platform = 'win32', now = new Date()): Quick | null {
  const app = front?.app ?? '';
  const asked = text.trim().replace(AROUND, '').trim();
  const typed = /^(?:type|write) (?:"([^"]{1,400})"|“([^”]{1,400})”)$/i.exec(asked);
  if (typed) return { type: typed[1] ?? typed[2]!, back: ['ctrl+z'], said: 'Typed it.' };
  const plain = asked.replace(/[.!?]+$/, '').toLowerCase().replace(/[’']/g, '');
  const pressed = /^(?:press|hit) (?:the )?(.{1,40}?)(?: key| button)?$/.exec(plain)?.[1];
  if (pressed && KEY.test(pressed)) return { keys: [pressed.replace(/\s*\+\s*/g, '+').replace(/^page /, 'page')], said: 'Pressed.' };
  const closed = /^(?:close|quit|exit) (?:the )?(?:(this|current|window)(?: (?:window|app|program))?|(.{2,40}?)(?: (?:window|app|program))?)$/.exec(plain);
  if (front && closed && (closed[1] || [bare(front.name), bare(front.app)].includes(bare(closed[2]!)))) {
    // It asks by itself when something is not saved yet.
    return { keys: [platform === 'darwin' ? 'cmd+q' : 'alt+f4'], said: `Closed ${front.name}, unless it asks you something first.` };
  }
  const row = ROWS.find((r) => r.is.test(plain));
  if (row && (row.browser === undefined || row.browser === isBrowser(app)) && (!row.windows || platform === 'win32' || (platform === 'linux' && row.does.keys!.every((k) => MEDIA.has(k))))) return { ...row.does, ...(platform === 'darwin' && row.mac && { keys: row.mac, back: undefined }), said: row.said };
  if (isBrowser(app)) {
    // The page may hold it more than once. The first one is shown, and Enter goes on to the next.
    const find = /^(?:find|search for|look for) ["“']?(.{1,80}?)["”']? (?:on|in) (?:this|the) (?:page|site|website|article)$/i.exec(asked.replace(/[.!?]+$/, ''));
    if (find) return { keys: [platform === 'darwin' ? 'cmd+f' : 'ctrl+f'], fill: find[1]!, idle: true, said: `Looking for “${find[1]}” on this page.` };
  }
  const it = told(asked, plain, app, front?.title ?? '', now);
  // Every Linux desktop keeps its colours somewhere else, so that one takes a look.
  return platform === 'linux' && it?.system?.do === 'dark' ? null : it;
}
