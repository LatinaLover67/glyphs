/** The part of Electron's `app` that knows what starts with the computer. */
export interface LoginItems {
  getLoginItemSettings(o: { path?: string; args?: string[] }): { openAtLogin: boolean };
  setLoginItemSettings(o: { openAtLogin: boolean; path?: string; args?: string[] }): void;
}

/** Started by the system and not by the user: it waits in the tray. */
export const HIDDEN = '--hidden';
/** The installer asks the Glyphs that is running to close, before it puts a new one in its place. */
export const QUIT = '--quit';

/**
 * Adds Glyphs to what starts with the computer, or takes it off again. An entry
 * that is there stays as it is, unless the user has just used the switch:
 * they may have turned it off in the Task Manager, and that counts too.
 */
export function startWithSystem(items: LoginItems, path: string, on: boolean, asked: boolean): void {
  const entry = { path, args: [HIDDEN] };
  const { openAtLogin } = items.getLoginItemSettings(entry);
  if (openAtLogin !== on || (asked && on)) items.setLoginItemSettings({ ...entry, openAtLogin: on });
}
