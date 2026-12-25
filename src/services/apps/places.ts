/**
 * Places that open by address: websites, searches, settings pages and folders.
 * "Open Google Docs in my browser" needs no screenshot and no thinking, only
 * someone who knows where Google Docs is.
 */

export type Browser = 'default' | 'chrome' | 'edge' | 'firefox' | 'brave' | 'opera' | 'vivaldi' | 'safari';

export type Place =
  /** `seek`: to be looked up there, with the search bar of the site itself. */
  | { kind: 'web'; name: string; url: string; seek?: string }
  | { kind: 'settings'; name: string; url: string }
  | { kind: 'folder'; name: string; folder: 'home' | 'downloads' | 'documents' | 'pictures' | 'videos' | 'music' | 'desktop' };

/** Lower case, no punctuation, single spaces. */
export const plain = (s: string): string => s.toLowerCase().normalize('NFKC').replace(/[’']/g, '').replace(/[^\p{L}\p{N}+]+/gu, ' ').trim();

// ---- Websites ------------------------------------------------------------------------------

/** What people call it, first the proper name. Where the address of a search is known, it follows. */
const SITES: [names: string, url: string, search?: string][] = [
  ['Google Docs|docs|google doc|google documents', 'https://docs.google.com/document/', 'https://docs.google.com/document/?q='],
  ['Google Sheets|sheets|google sheet|google spreadsheets', 'https://docs.google.com/spreadsheets/'],
  ['Google Slides|slides|google slide|google presentations', 'https://docs.google.com/presentation/'],
  ['Google Forms|google form', 'https://docs.google.com/forms/'],
  ['Google Drive|drive|gdrive', 'https://drive.google.com/', 'https://drive.google.com/drive/search?q='],
  ['Gmail|google mail|g mail', 'https://mail.google.com/', 'https://mail.google.com/mail/#search/'],
  ['Google Calendar|gcal', 'https://calendar.google.com/'],
  ['Google Classroom|classroom', 'https://classroom.google.com/'],
  ['Google Meet', 'https://meet.google.com/'],
  ['Google Photos', 'https://photos.google.com/'],
  ['Google Keep', 'https://keep.google.com/'],
  ['Google Translate', 'https://translate.google.com/'],
  ['Google News', 'https://news.google.com/'],
  ['Google Maps|gmaps', 'https://www.google.com/maps', 'https://www.google.com/maps/search/'],
  ['Google Images', 'https://images.google.com/', 'https://www.google.com/search?udm=2&q='],
  ['Google|google search', 'https://www.google.com/', 'https://www.google.com/search?q='],
  ['Bing', 'https://www.bing.com/', 'https://www.bing.com/search?q='],
  ['DuckDuckGo|duck duck go', 'https://duckduckgo.com/', 'https://duckduckgo.com/?q='],
  ['YouTube|you tube|yt', 'https://www.youtube.com/', 'https://www.youtube.com/results?search_query='],
  ['YouTube Music|yt music', 'https://music.youtube.com/', 'https://music.youtube.com/search?q='],
  ['YouTube Studio', 'https://studio.youtube.com/'],
  ['Wikipedia', 'https://www.wikipedia.org/', 'https://en.wikipedia.org/w/index.php?search='],
  ['Amazon', 'https://www.amazon.com/', 'https://www.amazon.com/s?k='],
  ['eBay', 'https://www.ebay.com/', 'https://www.ebay.com/sch/i.html?_nkw='],
  ['Walmart', 'https://www.walmart.com/', 'https://www.walmart.com/search?q='],
  ['Etsy', 'https://www.etsy.com/', 'https://www.etsy.com/search?q='],
  ['Reddit', 'https://www.reddit.com/', 'https://www.reddit.com/search/?q='],
  ['X|twitter', 'https://x.com/', 'https://x.com/search?q='],
  ['Instagram|insta', 'https://www.instagram.com/'],
  ['Facebook', 'https://www.facebook.com/'],
  ['TikTok|tik tok', 'https://www.tiktok.com/', 'https://www.tiktok.com/search?q='],
  ['Snapchat', 'https://web.snapchat.com/'],
  ['Pinterest', 'https://www.pinterest.com/', 'https://www.pinterest.com/search/pins/?q='],
  ['LinkedIn|linked in', 'https://www.linkedin.com/'],
  ['Twitch', 'https://www.twitch.tv/', 'https://www.twitch.tv/search?term='],
  ['Discord', 'https://discord.com/app'],
  ['WhatsApp|whatsapp web', 'https://web.whatsapp.com/'],
  ['Spotify', 'https://open.spotify.com/', 'https://open.spotify.com/search/'],
  ['SoundCloud|sound cloud', 'https://soundcloud.com/', 'https://soundcloud.com/search?q='],
  ['Netflix', 'https://www.netflix.com/', 'https://www.netflix.com/search?q='],
  ['Hulu', 'https://www.hulu.com/'],
  ['Disney Plus|disney+', 'https://www.disneyplus.com/'],
  ['Prime Video|amazon prime video', 'https://www.primevideo.com/'],
  ['Crunchyroll', 'https://www.crunchyroll.com/', 'https://www.crunchyroll.com/search?q='],
  ['Roblox', 'https://www.roblox.com/home'],
  ['Steam Store', 'https://store.steampowered.com/', 'https://store.steampowered.com/search/?term='],
  ['ChatGPT|chat gpt', 'https://chatgpt.com/'],
  ['Claude', 'https://claude.ai/'],
  ['Gemini|google gemini', 'https://gemini.google.com/'],
  ['GitHub|git hub', 'https://github.com/', 'https://github.com/search?q='],
  ['Stack Overflow', 'https://stackoverflow.com/', 'https://stackoverflow.com/search?q='],
  ['Hugging Face', 'https://huggingface.co/', 'https://huggingface.co/models?search='],
  ['Figma', 'https://www.figma.com/files'],
  ['Canva', 'https://www.canva.com/', 'https://www.canva.com/search?q='],
  ['Notion', 'https://www.notion.so/'],
  ['Trello', 'https://trello.com/'],
  ['Dropbox', 'https://www.dropbox.com/home'],
  ['OneDrive|one drive', 'https://onedrive.live.com/'],
  ['iCloud', 'https://www.icloud.com/'],
  ['Outlook|outlook web', 'https://outlook.live.com/mail/'],
  ['Khan Academy', 'https://www.khanacademy.org/', 'https://www.khanacademy.org/search?page_search_query='],
  ['Quizlet', 'https://quizlet.com/', 'https://quizlet.com/search?query='],
  ['Duolingo', 'https://www.duolingo.com/learn'],
  ['Kahoot', 'https://kahoot.com/'],
  ['IMDb', 'https://www.imdb.com/', 'https://www.imdb.com/find/?q='],
];

/** Things a site makes when its address is opened. */
const NEW: [names: RegExp, name: string, url: string][] = [
  [/^google (doc|document)s?$/, 'a new Google Doc', 'https://docs.google.com/document/create'],
  [/^google (sheet|spreadsheet)s?$/, 'a new Google Sheet', 'https://docs.google.com/spreadsheets/create'],
  [/^google (slides?|slideshow|presentation)$/, 'a new Google Slides presentation', 'https://docs.google.com/presentation/create'],
  [/^google forms?$/, 'a new Google Form', 'https://docs.google.com/forms/create'],
];

const known = new Map(SITES.flatMap(([names, url, search]) => {
  const [name, ...others] = names.split('|') as [string, ...string[]];
  return [name, ...others].map((n) => [plain(n), { name, url, search }] as const);
}));

/** Endings that are an address when written without "https://". "notes.md" and "setup.sh" are files. */
const ENDINGS = 'com|org|net|edu|gov|io|ai|app|dev|co|me|tv|gg|info|online|store|shop|site|xyz|us|uk|ca|au|nz|ie|de|at|ch|fr|es|it|pt|nl|be|dk|se|no|fi|pl|cz|eu|br|mx|ar|cl|jp|kr|in|za|so|to|ly|fm|page|blog|news|wiki|live|cloud|tech|games?';
const BARE = new RegExp(`^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\\.)+(?:${ENDINGS})(?::\\d{1,5})?(?:[/?#]\\S*)?$`, 'i');

/** An address that was typed or spoken, or null when it is none. Web pages only, and never with a password in it. */
export function readAddress(text: string): URL | null {
  const t = text.trim().replace(/\s+dot\s+/gi, '.').replace(/\s+slash\s+/gi, '/').replace(/[.,!?]+$/, '');
  const full = /^https?:\/\//i.test(t) ? t : BARE.test(t) ? `https://${t}` : '';
  if (!full || /\s/.test(full) || full.length > 2000) return null;
  try {
    const url = new URL(full);
    return /^https?:$/.test(url.protocol) && url.hostname && !url.username && !url.password ? url : null;
  } catch {
    return null;
  }
}

/** An address that can carry nothing away with it. The model may only open those: it could have read the address on a page that wants something. */
export const isHarmless = (url: URL): boolean => !url.search && !url.hash && url.href.length <= 100;

const web = (name: string, url: string): Extract<Place, { kind: 'web' }> => ({ kind: 'web', name, url });

export const isSite = (name: string): boolean => known.has(plain(name));
export const hasSearch = (name: string): boolean => Boolean(known.get(plain(name))?.search) || readAddress(name) !== null;

/** For these, the address of the results is what everybody means by looking something up on the web. */
const WEB = new Set(['google', 'google images', 'bing', 'duckduckgo']);

/** Looks something up. On a website that is done with its own search bar, the way a person would. */
export function searchFor(what: string, where = 'google'): Place | null {
  const site = known.get(plain(where)), words = what.trim();
  if (!words) return null;
  if (site?.search) return WEB.has(plain(site.name)) ? web(`${site.name}, looking for “${words}”`, site.search + encodeURIComponent(words)) : { ...web(site.name, site.url), seek: words };
  const address = readAddress(where);
  return address ? { ...web(address.hostname.replace(/^www\./, ''), address.origin), seek: words } : null;
}

const BROWSER = /^(chrome|google chrome|chromium|msedge|microsoft edge|firefox|brave|opera|vivaldi|arc|safari|zen|librewolf|waterfox)/i;
export const isBrowser = (app: string): boolean => BROWSER.test(app);

/** The parts of a window's title that come from the page: "Cats - YouTube and 3 more pages - Personal - Microsoft Edge" has two. */
function partsOf(title: string): string[] {
  const all = title.replace(/[\u200b\u200e\u200f\ufeff]/g, '').split(/\s+[-–—]\s+/);
  const end = all.findLastIndex((p) => /^(?:google chrome|chromium|microsoft ?edge|(?:mozilla )?firefox|brave|opera|vivaldi|safari)\b/i.test(p));
  return (end > 0 ? all.slice(0, end) : all).flatMap((p) => p.replace(/ and \d+ more pages?$/i, '').replace(/^\(\d+\+?\)\s*/, '').split(/\s+[|·•/:]\s+|:\s+/)).map(plain).filter(Boolean);
}

/** The website a window shows, when its title says so. What comes last counts: "YouTube - Google Docs" is a document. */
export function siteIn(title: string): string | null {
  for (const part of partsOf(title).toReversed()) {
    const site = known.get(part) ?? known.get(part.replace(/ com\b.*$/, '')) ?? known.get(part.replace(/ search$/, ''));
    if (site) return site.name;
  }
  return null;
}

/** Whether a page that was just opened has arrived. */
export const shows = (title: string, site: string): boolean => {
  const close = (s: string): string => plain(s.replace(/^www\.|\.[a-z.]+$/gi, '').replace(/ (?:store|web)$/i, '')).replace(/ /g, '');
  return partsOf(title).some((p) => p === plain(site) || (close(site).length > 1 && p.replace(/ /g, '').includes(close(site))));
};

// ---- Settings pages and folders -----------------------------------------------------------------

/** Pages of Windows' Settings. A name with "!" means nothing else, so it needs no "settings" after it. */
const PAGES: [names: string, page: string][] = [
  ['display|screen|brightness|resolution', 'display'], ['sound|volume|audio', 'sound'], ['notifications|notification', 'notifications'],
  ['night light!', 'nightlight'], ['focus|do not disturb', 'quiethours'], ['power|battery|sleep|power and battery', 'powersleep'], ['storage', 'storagesense'],
  ['about|about this pc|about my pc', 'about'], ['bluetooth!|devices|bluetooth and devices!', 'bluetooth'], ['printers|printer|printers and scanners', 'printers'],
  ['mouse|cursor|pointer', 'mousetouchpad'], ['touchpad', 'devices-touchpad'], ['wifi!|wi fi!|wireless', 'network-wifi'], ['network|internet|network and internet!', 'network-status'],
  ['vpn', 'network-vpn'], ['hotspot|mobile hotspot', 'network-mobilehotspot'], ['personalization!|personalisation!', 'personalization'],
  ['background|wallpaper|desktop background', 'personalization-background'], ['color|colors|colour|colours|dark mode|light mode|theme color', 'colors'],
  ['themes|theme', 'themes'], ['lock screen', 'lockscreen'], ['taskbar', 'taskbar'], ['start menu', 'personalization-start'], ['fonts|font', 'fonts'],
  ['apps|installed apps!|app|apps and features!', 'appsfeatures'], ['default apps!', 'defaultapps'], ['startup apps!|startup', 'startupapps'],
  ['account|accounts|your info', 'yourinfo'], ['sign in options|sign in', 'signinoptions'], ['date and time|time|clock|date|time zone', 'dateandtime'],
  ['language|region|language and region', 'regionlanguage'], ['typing|keyboard', 'typing'], ['game mode|gaming', 'gaming-gamemode'],
  ['accessibility!|ease of access!', 'easeofaccess'], ['privacy|privacy and security|security', 'privacy'], ['microphone', 'privacy-microphone'], ['camera|webcam', 'privacy-webcam'],
  ['location', 'privacy-location'], ['windows update!|update|updates', 'windowsupdate'],
];
const pages = new Map(PAGES.flatMap(([names, page]) => names.split('|').map((n) => [n.replace('!', ''), { page, alone: n.endsWith('!') }] as const)));

/** `loose`: the name of the page alone will do, as in the Start menu. */
function settingsPage(name: string, loose: boolean): Place | null {
  const m = /^(?:windows )?(.+) settings?(?: page)?$|^settings? (?:for|of) (?:the |my )?(.+)$/.exec(name);
  const topic = m?.[1] ?? m?.[2];
  const page = pages.get(topic ?? name);
  return page && (topic || loose || page.alone) ? { kind: 'settings', name: `the ${topic ?? name} settings`, url: `ms-settings:${page.page}` } : null;
}
const FOLDERS: Record<string, Extract<Place, { kind: 'folder' }>['folder']> = {
  downloads: 'downloads', download: 'downloads', documents: 'documents', pictures: 'pictures', videos: 'videos', music: 'music', desktop: 'desktop',
};
function folder(name: string, said: string): Place | null {
  const m = /^(.+?) folder$/.exec(name);
  const f = FOLDERS[m?.[1] ?? name];
  // "Open videos" could mean anything, "open my videos" and "open the videos folder" do not.
  return f && (m || name === 'downloads' || /^my /.test(plain(said))) ? { kind: 'folder', name: `your ${f === 'desktop' ? 'desktop folder' : `${f} folder`}`, folder: f } : null;
}

// ---- Finding a place by name ------------------------------------------------------------------------

/** Words around a name that say nothing: "the Google Docs website, please". */
export const bareName = (text: string): string => {
  let t = text.trim().replace(/^["“'‘]+|["”'’.,!?]+$/g, '');
  for (let before = ''; before !== t;) {
    before = t;
    t = t.replace(/^(?:up|the|my|a|an|to|this)\s+/i, '').replace(/[\s,]+(?:app|application|program|website|web\s?site|site|web\s?page|homepage|home page|for me|please|now|real quick|quickly|again|thanks|thank you)[.!?]*$/i, '').trim();
  }
  return t;
};

/** A place that goes by exactly this name. With `loose`, a settings page needs no more than its topic. */
export function findPlace(said: string, o: { platform: NodeJS.Platform; loose?: boolean; create?: boolean }): Place | null {
  const name = plain(bareName(said));
  const fresh = /^(?:(?:new|blank|empty|fresh) )+/.exec(name);
  if (fresh || o.create) {
    const made = NEW.find(([re]) => re.test(name.slice(fresh?.[0].length ?? 0)));
    return made ? web(made[1], made[2]) : null;
  }
  if (/^(?:web ?browser|browser|internet|the internet|web)$/.test(name)) return web('your browser', 'https://www.google.com/');
  const site = known.get(name);
  if (site) return web(site.name, site.url);
  return (o.platform === 'win32' ? settingsPage(name, o.loose ?? false) : null) ?? folder(name, said);
}
