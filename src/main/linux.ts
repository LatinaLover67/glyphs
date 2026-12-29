import type { BrowserWindow } from 'electron';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { APP_NAME } from '../shared/brand.ts';
import { isWayland, openX11, type X11 } from '../services/native/x11.ts';
import { homeOf } from '../services/update/unix.ts';
import type { LoginItems } from './startup.ts';

let opened: X11 | null | undefined;
/** The main process' own line to the X server, which Wayland sessions mostly have as well. Null on other systems. */
export const xserver = (): X11 | null => (opened === undefined ? (opened = process.platform === 'linux' && process.env.DISPLAY ? openX11(false) : null) : opened);

/** Whether windows can be see-through. Some small window managers draw them black. */
export const seeThrough = (): boolean => process.platform !== 'linux' || isWayland() || (xserver()?.composited() ?? true);

/** The number the X server knows a window by. */
export const xid = (win: BrowserWindow): number => win.getNativeWindowHandle().readUInt32LE(0);

/** Whether clicks go through a window to what is behind it. */
export function letThrough(win: BrowserWindow, through: boolean): void {
  win.setIgnoreMouseEvents(through);
  frameToo(win, through);
}
/** The same for its frame alone, which on Linux belongs to the window manager. */
export const frameToo = (win: BrowserWindow, through: boolean): void => xserver()?.frameThrough(xid(win), through);

/**
 * GNOME and KDE look themselves where a window lets clicks through. The others
 * rely on Xwayland for it, which says so since version 24.1. Before that, a window
 * there takes every click, however empty it is.
 */
export const swallows = (): boolean => process.platform === 'linux' && isWayland() && !/GNOME|KDE/i.test(process.env.XDG_CURRENT_DESKTOP ?? '') && (xserver()?.version ?? 99999999) < 12401000;

/** Shown by Wayland itself, for want of an X server. Then a window can neither be placed nor cut to its shape. */
export const bare = (): boolean => process.platform === 'linux' && isWayland() && !xserver();

/**
 * A Wayland desktop tells nobody where the mouse is, so a window there says beforehand where it takes clicks.
 * False where this is not needed.
 */
export function clicksOnly(win: BrowserWindow, boxes: { x: number; y: number; width: number; height: number }[]): boolean {
  const x = isWayland() ? xserver() : null;
  x?.clickable(xid(win), boxes);
  return x !== null;
}

/** What the system starts this app with: the command that came with it, or an AppImage, which unpacks itself somewhere else each time. */
export const ownProgram = (env: NodeJS.ProcessEnv = process.env): string => homeOf('linux', process.execPath, env)?.path ?? process.execPath;
/** The line that starts this app, for the settings of a desktop. */
export function ownCommand(arg: string, env: NodeJS.ProcessEnv = process.env): string {
  const program = ownProgram(env);
  if (program === '/usr/bin/glyphs') return `glyphs ${arg}`;
  // Started by itself, it would open as a Wayland app where it may not even choose where its panel is.
  return `${/^[\w./+-]+$/.test(program) ? program : `"${program}"`} ${program === process.execPath ? '--ozone-platform=x11 ' : ''}${arg}`;
}

const config = (): string => process.env.XDG_CONFIG_HOME || join(homedir(), '.config');
const data = (): string => process.env.XDG_DATA_HOME || join(homedir(), '.local', 'share');
/** The way the specification wants it: in quotes, with these four characters marked, and a percent sign twice. */
const exec = (path: string, args: string[]): string => [`"${path.replace(/(["`$\\])/g, '\\$1').replace(/%/g, '%%')}"`, ...args].join(' ');

/** Electron does not do this on Linux: a file in a folder that every desktop looks through at the start. */
export function linuxLogin(folder = join(config(), 'autostart')): LoginItems {
  const file = join(folder, 'glyphs.desktop');
  return {
    getLoginItemSettings({ path = '' }) {
      let text = '';
      try { text = readFileSync(file, 'utf8'); } catch { /* not there */ }
      return { openAtLogin: text.includes(exec(path, [])) && !/^(?:Hidden=true|X-GNOME-Autostart-enabled=false)$/m.test(text) };
    },
    setLoginItemSettings({ openAtLogin, path = '', args = [] }) {
      if (!openAtLogin) return rmSync(file, { force: true });
      mkdirSync(folder, { recursive: true });
      writeFileSync(file, `[Desktop Entry]\nType=Application\nName=${APP_NAME}\nExec=${exec(path, args)}\nIcon=glyphs\nX-GNOME-Autostart-enabled=true\n`);
    },
  };
}

const menuFile = (): string => join(data(), 'applications', 'glyphs.desktop');
const iconFile = (): string => join(data(), 'icons', 'hicolor', '512x512', 'apps', 'glyphs.png');

/** Puts an AppImage into the menu of apps. A package does that by itself. */
export function addToMenu(path: string, icon: Buffer): void {
  const text = `[Desktop Entry]\nType=Application\nName=${APP_NAME}\nComment=An assistant that sees your screen and works alongside you\nExec=${exec(path, [])}\nIcon=glyphs\nStartupWMClass=${APP_NAME}\nCategories=Utility;\n`;
  let before = '';
  try { before = readFileSync(menuFile(), 'utf8'); } catch { /* the first time */ }
  if (before === text) return;
  for (const [file, content] of [[iconFile(), icon], [menuFile(), text]] as const) {
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, content);
  }
}

export function removeFromMenu(): void {
  for (const file of [menuFile(), iconFile()]) rmSync(file, { force: true });
}
