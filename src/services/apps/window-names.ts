import { readlinkSync } from 'node:fs';
import { appOfClass, installedApps, type DesktopFile } from './desktop-files.ts';

/** What people call the app behind a window on Linux, and which program it is. */
export function appNames() {
  let apps: { at: number; list: DesktopFile[] } = { at: 0, list: [] };
  const names = new Map<string, string>(), programs = new Map<number, string>();
  return {
    nameOf(windowClass: string): string {
      let name = names.get(windowClass);
      if (name === undefined) {
        if (Date.now() - apps.at > 60_000) apps = { at: Date.now(), list: installedApps() };
        name = appOfClass(windowClass, apps.list)?.name ?? windowClass.split('.').at(-1)!.replace(/[-_]+/g, ' ').replace(/^./, (c) => c.toUpperCase());
        names.set(windowClass, name);
      }
      return name;
    },
    programOf(pid: number, otherwise: string): string {
      if (!pid) return otherwise;
      let exe = programs.get(pid);
      if (exe === undefined) {
        try { exe = readlinkSync(`/proc/${pid}/exe`).split('/').at(-1)!.replace(/ \(deleted\)$/, ''); } catch { exe = ''; }
        if (programs.size > 200) programs.clear();
        // Many programs are run by one of these, which says nothing about them.
        if (/^(?:python|perl|ruby|node|java|gjs|bash|sh|bwrap|electron)[\d.]*$/.test(exe)) exe = '';
        programs.set(pid, exe);
      }
      return exe || otherwise;
    },
  };
}
