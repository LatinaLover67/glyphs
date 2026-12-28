import { readdirSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

/** An installed Linux app, from the file that puts it into the menu of the system. */
export interface DesktopFile {
  name: string;
  /** The path of the file. */
  id: string;
  /** What starts it, without the places for files and addresses. */
  command: string[];
  /** What its windows call themselves, when that is written down. */
  windowClass: string;
}

/** Splits what stands behind "Exec=" the way the specification says. Nothing of it ever goes through a shell. */
export function readExec(exec: string): string[] {
  const parts: string[] = [];
  for (const m of exec.matchAll(/"((?:\\.|[^"\\])*)"|(\S+)/g)) {
    const part = m[1] !== undefined ? m[1].replace(/\\(.)/g, '$1') : m[2]!;
    // %u and its like stand for what would be opened with it. "%%" is a percent sign.
    const clean = part.replace(/%(.)/g, (_, c: string) => (c === '%' ? '%' : ''));
    if (clean || !/%/.test(part)) parts.push(clean);
  }
  return parts;
}

/** Null when it does not belong in a list of apps. */
export function readDesktopFile(text: string, id: string, desktops: string[] = []): DesktopFile | null {
  const main = /^\[Desktop Entry\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(text)?.[1] ?? '';
  const get = (key: string): string => new RegExp(`^${key}\\s*=\\s*(.*)$`, 'm').exec(main)?.[1]?.trim() ?? '';
  const list = (key: string): string[] => get(key).split(';').filter(Boolean);
  const command = readExec(get('Exec').replace(/\\\\/g, '\\'));
  if (get('Type') !== 'Application' || !get('Name') || !command.length) return null;
  if (get('NoDisplay') === 'true' || get('Hidden') === 'true' || get('Terminal') === 'true') return null;
  const only = list('OnlyShowIn');
  if ((only.length && !only.some((d) => desktops.includes(d))) || list('NotShowIn').some((d) => desktops.includes(d))) return null;
  return { name: get('Name'), id, command, windowClass: get('StartupWMClass') };
}

const folders = (env: NodeJS.ProcessEnv): string[] => [...new Set([
  env.XDG_DATA_HOME || join(homedir(), '.local', 'share'),
  ...(env.XDG_DATA_DIRS || '/usr/local/share:/usr/share').split(':').filter(Boolean),
  join(homedir(), '.local', 'share', 'flatpak', 'exports', 'share'), '/var/lib/flatpak/exports/share', '/var/lib/snapd/desktop',
])].map((d) => join(d, 'applications'));

/** Every app in the menu. Where two files have the same name, the first one counts, which is how the user can replace one. */
export function installedApps(env: NodeJS.ProcessEnv = process.env): DesktopFile[] {
  const seen = new Set<string>(), found: DesktopFile[] = [];
  const desktops = (env.XDG_CURRENT_DESKTOP ?? '').split(':').filter(Boolean);
  for (const folder of folders(env)) {
    let files: string[] = [];
    try { files = readdirSync(folder, { recursive: true, encoding: 'utf8' }); } catch { continue; }
    for (const f of files) {
      if (!f.endsWith('.desktop') || seen.has(f)) continue;
      seen.add(f);
      try {
        const app = readDesktopFile(readFileSync(join(folder, f), 'utf8'), join(folder, f), desktops);
        if (app) found.push(app);
      } catch { /* a link that leads nowhere */ }
    }
  }
  return found;
}

/** The name of the program itself: a snap is started as "env HINT=... /snap/bin/firefox". */
export const programOf = ({ command }: { command?: string[] }): string => {
  const at = command?.[0]?.split('/').at(-1) === 'env' ? command.findIndex((c, i) => i > 0 && !c.includes('=')) : 0;
  return command?.[at]?.split('/').at(-1) ?? '';
};

/** The app that a window belongs to, by what it calls itself. */
export function appOfClass(windowClass: string, apps: DesktopFile[]): DesktopFile | undefined {
  const c = windowClass.toLowerCase();
  if (!c) return undefined;
  const file = (a: DesktopFile): string => a.id.split('/').at(-1)!.replace(/\.desktop$/, '').toLowerCase();
  return apps.find((a) => a.windowClass.toLowerCase() === c) ?? apps.find((a) => file(a) === c)
    ?? apps.find((a) => file(a).split('.').at(-1) === c) ?? apps.find((a) => programOf(a).toLowerCase() === c);
}
