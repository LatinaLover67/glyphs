import { execFile, spawn } from 'node:child_process';
import { accessSync, chmodSync, constants, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join } from 'node:path';
import type { UpdaterOptions } from './updater.ts';

/**
 * Installing, updating and removing on macOS and Linux, where Glyphs has no
 * installer of its own: it is dragged to Applications, is one file (AppImage) or
 * one folder, or belongs to the system's own list of programs (deb, rpm, pacman).
 */
export type Kind = 'mac' | 'appimage' | 'folder' | Listed;
/** Those that the system installs and removes itself, and how. */
type Listed = 'deb' | 'rpm' | 'pacman';
const SYSTEM: Record<Listed, { add: string[]; drop: string[] }> = {
  deb: { add: ['dpkg', '-i'], drop: ['dpkg', '-r', 'glyphs'] },
  // Its fingerprint has been checked already, and there is no signature that rpm would know.
  rpm: { add: ['rpm', '-U', '--nosignature'], drop: ['rpm', '-e', 'glyphs'] },
  pacman: { add: ['pacman', '-U', '--noconfirm'], drop: ['pacman', '-R', '--noconfirm', 'glyphs'] },
};
const listed = (kind: Kind): kind is Listed => Object.hasOwn(SYSTEM, kind);
export interface Home { kind: Kind; /** The app, the file, or the program that the package put there. */ path: string }

/** What this copy is. Null for one that is only being tried out. */
export function homeOf(platform: NodeJS.Platform, exe: string, env: NodeJS.ProcessEnv = {}, read: (file: string) => string = (file) => readFileSync(file, 'utf8')): Home | null {
  if (platform === 'darwin') {
    const path = /^(.*\.app)\/Contents\/MacOS\/[^/]+$/.exec(exe)?.[1];
    // Opened from the disk image, or put aside by macOS because it was never moved out of the downloads.
    return path && !/^\/Volumes\/|\/AppTranslocation\//.test(path) ? { kind: 'mac', path } : null;
  }
  if (platform !== 'linux') return null;
  if (env.APPIMAGE && isAbsolute(env.APPIMAGE)) return { kind: 'appimage', path: env.APPIMAGE };
  let kind = '';
  // scripts/pack.mjs puts it there. Up to 0.19.0 there was only the package for Debian.
  try { kind = read(join(dirname(exe), 'package.txt')).trim(); } catch { if (exe === '/opt/Glyphs/Glyphs') kind = 'deb'; }
  if (kind === 'folder') return { kind, path: join(dirname(exe), 'glyphs') };
  return exe === '/opt/Glyphs/Glyphs' && listed(kind as Kind) ? { kind: kind as Listed, path: '/usr/bin/glyphs' } : null;
}

/** These replace themselves, without a password. */
export const byItself = ({ kind }: Home): boolean => kind === 'appimage' || kind === 'folder';

/** The names under which scripts/pack.mjs publishes them. */
export const fileKey = ({ kind }: Home, arch: string): string => (kind === 'mac' ? `mac-${arch}` : `linux-${arch}-${kind}`);

/** Waits until this app is gone, then does the rest. Everything it needs comes as an argument, so nothing has to be quoted. */
function after(script: string, args: string[]): void {
  const wait = 'pid=$1; shift; i=0; while kill -0 "$pid" 2>/dev/null; do i=$((i+1)); [ $i -gt 300 ] && exit 1; sleep 0.1; done\n';
  spawn('/bin/sh', ['-c', wait + script, 'glyphs', String(process.pid), ...args], { cwd: tmpdir(), detached: true, stdio: 'ignore' }).unref();
}
const run = (program: string, args: string[]): Promise<string> => new Promise((ok, no) => execFile(program, args, { timeout: 180_000 }, (err, out) => (err ? no(err) : ok(out))));

/** Puts the new one in the place of the old one, or the old one back when that fails. */
export const SWAP = `
new=$1; old=$2; log=$3; shift 3
rm -rf "$old.before"
if mv "$old" "$old.before" && mv "$new" "$old"; then rm -rf "$old.before"
else [ -e "$old" ] || mv "$old.before" "$old"; echo "The new version could not be put in its place." > "$log"; fi
exec "$@"
`;

/**
 * What macOS allowed was allowed to the old version. Without a certificate the new one is a stranger to it, and the
 * switches would stay on in System Settings without doing anything. So Glyphs gives its own back, and macOS asks anew.
 */
const ASK_ANEW = `[ -e "$log" ] || for what in Accessibility ListenEvent PostEvent ScreenCapture Microphone; do /usr/bin/tccutil reset $what app.glyphs.desktop > /dev/null 2>&1; done`;

class NoWindow extends Error {}
/** The system asks for the password itself. Glyphs never sees it. */
async function asRoot(command: string[]): Promise<void> {
  try {
    await run('pkexec', command);
  } catch (err) {
    // 127: nobody is there who could ask for it, as in some small desktops.
    const { code } = err as { code?: number | string };
    if (code === 127 || code === 'ENOENT') throw new NoWindow(`This desktop has no window that asks for the password. Run this in a terminal instead: sudo ${command.join(' ')}`);
    throw err;
  }
}

export interface Quitter { quit(): void }
const never = (): Promise<never> => new Promise((_, no) => setTimeout(() => no(new Error('Glyphs did not close.')), 40_000));

/** Replaces this app with the file that was downloaded. Its fingerprint has been checked by then. */
export function replacer(home: Home, app: Quitter, hidden: string, more: string[] = []): UpdaterOptions['run'] {
  return async (file, { shown, log }) => {
    const how = [...more, ...(shown ? [] : [hidden])];
    if (listed(home.kind)) {
      try { await asRoot([...SYSTEM[home.kind].add, file]); } catch (err) {
        if (err instanceof NoWindow) writeFileSync(log, err.message);
        throw err;
      }
      after('exec "$@"', [home.path, ...how]);
      app.quit();
      return never();
    }
    if (home.kind === 'folder') {
      const folder = dirname(home.path), above = dirname(folder), unpacked = join(above, `.${basename(folder)}.new`);
      accessSync(above, constants.W_OK);
      rmSync(unpacked, { recursive: true, force: true });
      mkdirSync(unpacked);
      await run('tar', ['-xzf', file, '-C', unpacked, '--strip-components=1']);
      if (!existsSync(join(unpacked, 'glyphs'))) throw new Error('That is not Glyphs.');
      after(SWAP, [unpacked, folder, log, home.path, ...how]);
      app.quit();
      return never();
    }
    const place = dirname(home.path);
    accessSync(place, constants.W_OK);
    if (home.kind === 'appimage') {
      chmodSync(file, 0o755);
      // Moving a file to another disk is copying it, so that happens first, and the swap itself is one step.
      const fresh = join(place, `.${basename(home.path)}.new`);
      await run('cp', ['-f', file, fresh]);
      after(SWAP, [fresh, home.path, log, home.path, ...how]);
      app.quit();
      return never();
    }
    const fresh = join(place, '.Glyphs.new');
    rmSync(fresh, { recursive: true, force: true });
    mkdirSync(fresh);
    try {
      await run('/usr/bin/ditto', ['-x', '-k', file, fresh]);
      const name = readdirSync(fresh).find((f) => f.endsWith('.app'));
      if (!name) throw new Error('There is no app in it.');
      await run('/usr/bin/codesign', ['--verify', '--deep', '--strict', join(fresh, name)]);
      const id = await run('/usr/bin/plutil', ['-extract', 'CFBundleIdentifier', 'raw', '-o', '-', join(fresh, name, 'Contents', 'Info.plist')]);
      if (id.trim() !== 'app.glyphs.desktop') throw new Error('That is not Glyphs.');
      after(SWAP.replace('exec "$@"', `rm -rf "$(dirname "$new")"\n${ASK_ANEW}\nexec "$@"`), [join(fresh, name), home.path, log, '/usr/bin/open', home.path, ...(how.length ? ['--args', ...how] : [])]);
    } catch (err) {
      rmSync(fresh, { recursive: true, force: true });
      throw err;
    }
    app.quit();
    return never();
  };
}

/** Folders that only Glyphs uses, and nothing that a mistake could turn into the user's own. */
export const own = (dir: string): boolean => /^(\/[^/]+){2,}\/Glyphs(\/(models|claude|updates))?$/.test(dir) && !/\/\.\.?(\/|$)/.test(dir);

/** Takes Glyphs off this computer. `data` are the folders to go with it. */
export async function remove(home: Home, app: Quitter & { trash(path: string): Promise<void> }, data: string[]): Promise<void> {
  if (listed(home.kind)) await asRoot(SYSTEM[home.kind].drop);
  else if (existsSync(home.path)) await app.trash(home.kind === 'folder' ? dirname(home.path) : home.path);
  const dirs = data.filter(own);
  if (dirs.length) after('rm -rf "$@"', dirs);
  app.quit();
}
