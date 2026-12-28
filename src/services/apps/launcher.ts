import { execFile, spawn } from 'node:child_process';
import { join } from 'node:path';
import { installedApps, programOf } from './desktop-files.ts';
import type { AppsPort, Opened, Opening } from '../agent/ports.ts';
import type { WindowInfo } from '../input/driver.ts';
import { bareName, findPlace, isBrowser, isHarmless, plain, readAddress, searchFor, type Browser, type Place } from './places.ts';
import { browserNamed, nameOf, readRequest, type Target } from './request.ts';

interface InstalledApp {
  name: string;
  id: string;
  /** What starts it. Only Linux tells. */
  command?: string[];
}

type Thing = Place | ({ kind: 'app' } & InstalledApp);

const simplify = (s: string): string => s.toLowerCase().replace(/\.(exe|app|lnk)$/, '').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
/** From this score on, there is no doubt that the app is meant: it has this very name, or this is its last word. */
const CERTAIN = 80.5;

/** Best match for a spoken or typed app name, or null when nothing is close. */
export function matchApp<T extends { name: string }>(query: string, apps: T[], atLeast = 0): T | null {
  const q = simplify(query);
  if (!q) return null;
  let best: T | null = null;
  let bestScore = atLeast;
  for (const app of apps) {
    const n = simplify(app.name);
    if (!n) continue;
    const words = n.split(' ');
    const score =
      n === q ? 100
      : words.at(-1) === q ? 85 // "Chrome" for "Google Chrome"
      : n.startsWith(`${q} `) ? 80
      : words.includes(q) ? 70
      : q.split(' ').every((w) => words.includes(w)) ? 65
      : n.startsWith(q) ? 55
      : 0;
    // Prefer the shorter name on a tie, and never an uninstaller or help file.
    const adjusted = score && !/\b(uninstall|help|readme|website)\b/.test(n) ? score - n.length / 100 : 0;
    if (adjusted > bestScore) {
      best = app;
      bestScore = adjusted;
    }
  }
  return best;
}

export interface LauncherDeps {
  /** Open windows, front to back, without our own. */
  windows: () => Promise<WindowInfo[]>;
  focus: (id: string) => Promise<boolean>;
  /** Hands an address to whatever the system uses for it. */
  openUrl: (url: string) => Promise<unknown>;
  openFolder: (which: Extract<Place, { kind: 'folder' }>['folder']) => Promise<unknown>;
  platform?: NodeJS.Platform;
  sleep?: (ms: number) => Promise<void>;
  /** Only tests bring their own list and their own way to start something. */
  installed?: () => Promise<InstalledApp[]>;
  start?: (exe: string, args: string[]) => void;
}

const system32 = (...p: string[]): string => join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', ...p);
const output = (exe: string, args: string[]): Promise<string> =>
  new Promise((resolve) => execFile(exe, args, { windowsHide: true, timeout: 15_000, maxBuffer: 8 << 20 }, (err, out) => resolve(err ? '' : out)));

const BROWSER_APPS: Record<Exclude<Browser, 'default'>, { exe: string; mac: string; linux: string[] }> = {
  chrome: { exe: 'chrome.exe', mac: 'Google Chrome', linux: ['google-chrome-stable', 'google-chrome', 'chromium', 'chromium-browser'] }, edge: { exe: 'msedge.exe', mac: 'Microsoft Edge', linux: ['microsoft-edge-stable', 'microsoft-edge'] }, firefox: { exe: 'firefox.exe', mac: 'Firefox', linux: ['firefox', 'firefox-esr'] },
  brave: { exe: 'brave.exe', mac: 'Brave Browser', linux: ['brave-browser-stable', 'brave-browser', 'brave'] }, opera: { exe: 'opera.exe', mac: 'Opera', linux: ['opera'] }, vivaldi: { exe: 'vivaldi.exe', mac: 'Vivaldi', linux: ['vivaldi-stable', 'vivaldi'] }, safari: { exe: '', mac: 'Safari', linux: [] },
};

const STEP_MS = 100;
const PATIENCE_MS = 5000;

/**
 * Opens what has a name: installed apps, websites, searches, settings pages and
 * the user's own folders. Never a file or a command.
 */
export class AppLauncher implements AppsPort {
  private readonly d: Required<LauncherDeps>;
  private list: Promise<InstalledApp[]> | null = null;

  constructor(deps: LauncherDeps) {
    this.d = {
      platform: process.platform,
      sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
      installed: () => this.startMenu(),
      start: (exe, args) => {
        const child = spawn(exe, args, { detached: true, stdio: 'ignore' });
        child.on('error', () => { /* its window does not come, and that is noticed */ });
        child.unref();
      },
      ...deps,
    };
  }

  // ---- What there is ----------------------------------------------------------------

  /** Looks up what is installed. Asked early, because Windows takes a second or two to answer. */
  apps(): Promise<InstalledApp[]> {
    const list = (this.list ??= this.d.installed());
    // An empty answer means it did not work, so the next question asks again.
    void list.then((l) => { if (!l.length && this.list === list) this.list = null; });
    return list;
  }

  private async startMenu(): Promise<InstalledApp[]> {
    if (this.d.platform === 'darwin') {
      const out = await output('/usr/bin/mdfind', ["kMDItemContentType == 'com.apple.application-bundle'"]);
      return out.split('\n').filter((p) => /^(\/System)?\/Applications\/.*\.app$/.test(p)).map((p) => ({ name: p.split('/').at(-1)!.replace(/\.app$/, ''), id: p }));
    }
    if (this.d.platform === 'linux') return installedApps();
    const script = '[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | Select-Object Name,AppID | ConvertTo-Json -Compress';
    const out = await output(system32('WindowsPowerShell', 'v1.0', 'powershell.exe'), ['-NoProfile', '-NonInteractive', '-Command', script]);
    try {
      return ([JSON.parse(out)].flat() as { Name: string; AppID: string }[]).map((r) => ({ name: r.Name, id: r.AppID }));
    } catch {
      return [];
    }
  }

  private async app(name: string, atLeast: number): Promise<Thing | null> {
    const found = matchApp(name, await this.apps(), atLeast);
    return found && { kind: 'app', ...found };
  }

  /** What is certainly meant by the user's own words. Everything less than certain is for the model to find out. */
  private async certain(t: Target): Promise<Thing | null> {
    if (t.kind === 'search') return searchFor(t.what, t.on);
    const address = readAddress(bareName(t.what));
    if (address) return { kind: 'web', name: address.hostname.replace(/^www\./, ''), url: address.href };
    const place = findPlace(t.what, { platform: this.d.platform, create: t.create });
    if (t.browser || t.create) return place?.kind === 'web' ? place : null;
    const name = bareName(t.what);
    // An app of exactly this name comes before a website, and a website before an app that is only called something like it.
    const exact = (await this.apps()).find((a) => simplify(a.name) === simplify(name));
    return exact ? { kind: 'app', ...exact } : place ?? this.app(name, CERTAIN);
  }

  /** The name of a site that is in no list. A search finds it. */
  private guess(t: Target): Thing | null {
    if (t.kind !== 'open' || t.create || (!t.browser && !/\b(?:web\s?site|site|web\s?page|homepage)[\s.!?]*$/i.test(t.what))) return null;
    const name = nameOf(t);
    return name && plain(name).split(' ').length <= 6 && !/^(?:new|another|next|previous|last|this|that|it)\b/i.test(name) ? searchFor(name) : null;
  }

  // ---- Opening it ---------------------------------------------------------------------

  async plan(request: string, here: string | null = null): Promise<{ things: Opening[]; rest: string } | null> {
    const site = (t: Thing): string | null => (t.kind === 'web' ? t.name === 'your browser' ? 'google' : t.name : t.kind === 'app' && browserNamed(t.name) ? 'google' : null);
    const plan = await readRequest<Thing>(request, (t) => this.certain(t), (t) => this.guess(t), site, here);
    return plan && {
      rest: plan.rest,
      things: plan.steps.map(({ thing, target }) => ({
        name: thing.name, open: () => this.start(thing, target.browser),
        ...(thing.kind === 'web' && thing.seek && { seek: { what: thing.seek, site: thing.name, anew: target.browser !== null && target.browser !== 'default' } }),
      })),
    };
  }

  async open(name: string): Promise<Opened> {
    if (this.d.platform === 'win32' && /^ms-settings:[a-z-]{1,60}$/i.test(name.trim())) return this.start({ kind: 'settings', name: 'Settings', url: name.trim().toLowerCase() }, null);
    const address = readAddress(name);
    if (address) {
      if (!isHarmless(address)) return { ok: false, name, message: 'Only plain addresses are opened this way, without "?" or "#". Open the website first, then go on from there.' };
      return this.start({ kind: 'web', name: address.hostname.replace(/^www\./, ''), url: address.href }, null);
    }
    const thing = (await this.certain({ kind: 'open', what: name, browser: null, create: false }))
      ?? findPlace(name, { platform: this.d.platform, loose: true })
      ?? (await this.app(name, 0));
    if (thing) return this.start(thing, null);
    // It may be running without being installed.
    return (await this.bringForward(name)) ?? { ok: false, name, message: `No app or website called "${name}" was found.` };
  }

  private async bringForward(name: string): Promise<Opened | null> {
    const windows = await this.d.windows();
    const open = matchApp(name, windows) ?? matchApp(name, windows.map((w) => ({ ...w, name: w.title.split(/ [-–—] /).at(-1)! })));
    return open && (await this.d.focus(open.id)) ? { ok: true, name: open.name, message: `${open.name} was already open and is now in front.` } : null;
  }

  private async start(thing: Thing, browser: Browser | null): Promise<Opened> {
    try {
      const before = await this.d.windows();
      let fits: (w: WindowInfo) => boolean;
      if (thing.kind === 'app') {
        const there = await this.bringForward(thing.name);
        if (there) return there;
        if (this.d.platform === 'darwin') this.d.start('/usr/bin/open', [thing.id]);
        // This comes from the file of the app itself, never from the model, and does not go through a shell.
        else if (this.d.platform === 'linux') {
          if (!thing.command?.length) throw new Error('It does not say how it is started.');
          this.d.start(thing.command[0]!, thing.command.slice(1));
        }
        // The id comes from Windows' own list, never from the model.
        else this.d.start(join(process.env.SystemRoot ?? 'C:\\Windows', 'explorer.exe'), [`shell:AppsFolder\\${thing.id}`]);
        fits = (w) => matchApp(thing.name, [w]) !== null;
      } else if (thing.kind === 'web') {
        if (!browser || browser === 'default' || !(await this.startBrowser(browser, thing.url))) await this.d.openUrl(thing.url);
        fits = (w) => isBrowser(w.app);
      } else if (thing.kind === 'settings') {
        await this.d.openUrl(thing.url);
        fits = (w) => /^(ApplicationFrameHost|SystemSettings)/i.test(w.app);
      } else {
        await this.d.openFolder(thing.folder);
        fits = (w) => /^(explorer|finder|nautilus|org\.gnome\.nautilus|nemo|caja|thunar|dolphin|pcmanfm)/i.test(w.app);
      }
      await this.toFront(before, fits);
      return { ok: true, name: thing.name, message: `Opening ${thing.name}. It may take a moment to appear.` };
    } catch (err) {
      return { ok: false, name: thing.name, message: `Could not open ${thing.name}. ${(err as Error).message}` };
    }
  }

  /**
   * Waits until what was opened is in front. When the request was spoken, the
   * keyboard belongs to some other app, and Windows then leaves the new window
   * behind it.
   */
  private async toFront(before: WindowInfo[], fits: (w: WindowInfo) => boolean): Promise<void> {
    const changed = (w: WindowInfo): boolean => !before.some((b) => b.id === w.id && b.title === w.title);
    for (let waited = STEP_MS; waited <= PATIENCE_MS; waited += STEP_MS) {
      await this.d.sleep(STEP_MS);
      const now = (await this.d.windows()).filter((w) => !w.minimized);
      if (now[0] && fits(now[0]) && (changed(now[0]) || waited >= 1000)) return;
      if (waited < 1400) continue;
      const behind = now.find((w) => fits(w) && (changed(w) || waited >= 2600));
      if (behind) return void (await this.d.focus(behind.id));
    }
  }

  /** Windows notes where each browser is. Returns false when it is not installed: then the usual one opens the page. */
  private async startBrowser(browser: Exclude<Browser, 'default'>, url: string): Promise<boolean> {
    const { exe, mac, linux } = BROWSER_APPS[browser];
    if (this.d.platform === 'linux') {
      const all = await this.apps();
      // As it is started from the menu, so that one from a box of its own works, too.
      const found = linux.map((n) => all.find((a) => programOf(a) === n)).find(Boolean) ?? matchApp(mac, all, CERTAIN);
      if (!found?.command) return false;
      this.d.start(found.command[0]!, [...found.command.slice(1), url]);
      return true;
    }
    if (this.d.platform === 'darwin') {
      if (!matchApp(mac, await this.apps(), CERTAIN)) return false;
      this.d.start('/usr/bin/open', ['-a', mac, url]);
      return true;
    }
    if (!exe) return false;
    for (const hive of ['HKCU', 'HKLM']) {
      const out = await output(system32('reg.exe'), ['query', `${hive}\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\${exe}`, '/ve']);
      const path = /REG_(?:EXPAND_)?SZ\s+"?([A-Z]:\\[^"\r\n]+\.exe)"?/i.exec(out)?.[1];
      if (path?.toLowerCase().endsWith(`\\${exe}`)) {
        this.d.start(path, [url]);
        return true;
      }
    }
    return false;
  }
}
