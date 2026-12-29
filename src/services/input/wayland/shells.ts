import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { appNames } from '../../apps/window-names.ts';
import { openGlib, quote, type Bus, type Value } from '../../native/gdbus.ts';
import { Line } from '../../native/socket.ts';
import { around, type Screen, type Wayland } from '../../native/wayland.ts';
import type { Box } from '../../native/x11.ts';
import type { Point, WindowInfo } from '../driver.ts';

/**
 * Which windows there are. Wayland itself does not say, so every desktop is
 * asked in its own way. Places count as windows do there.
 */
export interface Shell {
  /** Front to back. */
  windows(): WindowInfo[];
  focus(id: string): boolean;
  /** Where the pointer is, for those that say so. */
  pointer?(): Point | null;
  /** Hears about changes. */
  pump?(): void;
  /** Whether the pointer matters now. */
  follow?(on: boolean): void;
  close?(): void;
}

type Names = ReturnType<typeof appNames>;
const clean = (s: unknown): string => String(s ?? '').replace(/\s+/g, ' ').trim();

/** What all of them have in common. */
function info(names: Names, w: { id: string; title: unknown; kind: unknown; pid: number; box: Box; focused: boolean; minimized: boolean; loose?: boolean; full?: boolean }): WindowInfo {
  const kind = clean(w.kind), title = clean(w.title);
  return {
    id: w.id, title, app: names.programOf(w.pid, kind || title), name: names.nameOf(kind) || title, pid: w.pid, focused: w.focused, minimized: w.minimized, protected: false,
    bounds: { x: Math.round(w.box.x), y: Math.round(w.box.y), width: Math.round(w.box.width), height: Math.round(w.box.height) }, ...(w.loose && { loose: true }), ...(w.full && { full: true }),
  };
}

/** Sends one question and reads the whole answer. */
function askOnce(line: Line, question: Buffer, complete: (all: Buffer) => boolean, ms = 800): Buffer {
  line.send(question);
  let all = Buffer.alloc(0);
  for (const end = Date.now() + ms; Date.now() < end && !complete(all);) {
    if (!line.wait(end - Date.now())) break;
    const got = line.receive();
    if (!got) continue;
    if (!got.bytes.length) break;
    all = Buffer.concat([all, got.bytes]);
  }
  return all;
}

// ---- Sway ---------------------------------------------------------------------------------

interface SwayNode { id: number; type: string; name: string | null; pid?: number; app_id?: string | null; window_properties?: { class?: string }; rect: Box; window_rect?: Box; focused: boolean; visible?: boolean; fullscreen_mode?: number; nodes?: SwayNode[]; floating_nodes?: SwayNode[]; focus?: number[] }

/** Asks Sway something in the words of i3. Null when it does not answer. */
export function swayAsk(path: string): ((kind: number, text?: string) => unknown) | null {
  let line = Line.to(path);
  if (!line) return null;
  return (kind: number, text = ''): unknown => {
    const head = Buffer.alloc(14), body = Buffer.from(text);
    head.write('i3-ipc', 'latin1');
    head.writeUInt32LE(body.length, 6);
    head.writeUInt32LE(kind, 10);
    line ??= Line.to(path);
    if (!line) return null;
    const all = askOnce(line, Buffer.concat([head, body]), (b) => b.length >= 14 && b.length >= 14 + b.readUInt32LE(6));
    if (all.length < 14) { line.close(); line = null; return null; }
    return JSON.parse(all.toString('utf8', 14));
  };
}

export function swayShell(path: string): Shell | null {
  const names = appNames(), ask = swayAsk(path);
  if (!ask) return null;
  return {
    windows() {
      const out: WindowInfo[] = [];
      // The last one that had the keyboard comes first, inside of every group.
      const walk = (n: SwayNode): void => {
        const kids = [...(n.nodes ?? []), ...(n.floating_nodes ?? [])], order = n.focus ?? [];
        if (!kids.length && n.pid) {
          out.push(info(names, { id: String(n.id), title: n.name, kind: n.app_id ?? n.window_properties?.class, pid: n.pid, box: n.window_rect?.width ? { ...n.window_rect, x: n.rect.x + n.window_rect.x, y: n.rect.y + n.window_rect.y } : n.rect, focused: n.focused, minimized: n.visible === false, full: Boolean(n.fullscreen_mode) }));
        }
        for (const k of kids.sort((a, b) => order.indexOf(a.id) - order.indexOf(b.id))) walk(k);
      };
      const top = ask(4) as SwayNode | null;
      if (top) walk(top);
      return out.sort((a, b) => Number(b.focused) - Number(a.focused) || Number(a.minimized) - Number(b.minimized));
    },
    focus: (id) => Boolean((ask(0, `[con_id=${Number(id)}] focus`) as { success: boolean }[] | null)?.[0]?.success),
  };
}

// ---- Hyprland ---------------------------------------------------------------------------------

interface HyprClient { address: string; mapped: boolean; hidden: boolean; at: [number, number]; size: [number, number]; workspace: { id: number }; class: string; title: string; pid: number; focusHistoryID: number }

/** One question, one answer. Empty when nobody is there. */
export const hyprAsk = (path: string) => (what: string): string => {
  const line = Line.to(path);
  if (!line) return '';
  try { return askOnce(line, Buffer.from(what), () => false, 600).toString('utf8'); } finally { line.close(); }
};

export function hyprShell(path: string): Shell | null {
  const names = appNames(), ask = hyprAsk(path);
  const json = <T>(what: string): T | null => { try { return JSON.parse(ask(`j/${what}`)) as T; } catch { return null; } };
  if (!json('version')) return null;
  return {
    windows() {
      const here = new Set((json<{ activeWorkspace: { id: number }; specialWorkspace?: { id: number } }[]>('monitors') ?? []).flatMap((m) => [m.activeWorkspace.id, m.specialWorkspace?.id ?? 0]));
      const active = json<HyprClient>('activewindow')?.address;
      return (json<HyprClient[]>('clients') ?? []).filter((c) => c.mapped).sort((a, b) => a.focusHistoryID - b.focusHistoryID)
        .map((c) => info(names, { id: c.address, title: c.title, kind: c.class, pid: c.pid, box: { x: c.at[0], y: c.at[1], width: c.size[0], height: c.size[1] }, focused: c.address === active, minimized: c.hidden || !here.has(c.workspace.id) }));
    },
    focus(id) {
      if (!/^0x[0-9a-f]+$/.test(id)) return false;
      // Newer ones speak Lua.
      return [`dispatch focuswindow address:${id}`, `dispatch hl.dsp.focus({ window = "address:${id}" })`].some((what) => /^ok/.test(ask(what)));
    },
    pointer() {
      const p = json<{ x: number; y: number }>('cursorpos');
      return p && { x: p.x, y: p.y };
    },
  };
}

// ---- The others with an open list ------------------------------------------------------------------

/** labwc, river, Wayfire, niri and more tell the titles, but not where the windows are. */
export function listShell(wl: Wayland, own: number): Shell | null {
  const names = appNames();
  interface Top { id: number; title: string; kind: string; states: number[]; outputs: Set<number>; seen: number; thing: Parameters<Wayland['ask']>[0] }
  const all = new Map<number, Top>();
  let turn = 0;
  const manager = wl.bind('zwlr_foreign_toplevel_manager_v1', 3, {
    toplevel: (thing: Top['thing']) => {
      const t: Top = { id: thing.id, title: '', kind: '', states: [], outputs: new Set(), seen: 0, thing };
      all.set(t.id, t);
      Object.assign(thing.on, {
        title: (s: string) => { t.title = s; }, app_id: (s: string) => { t.kind = s; },
        output_enter: (o: number) => t.outputs.add(o), output_leave: (o: number) => t.outputs.delete(o),
        state: (b: Buffer) => {
          t.states = Array.from({ length: b.length / 4 }, (_, i) => b.readUInt32LE(i * 4));
          if (t.states.includes(2)) t.seen = ++turn;
        },
        closed: () => { all.delete(t.id); wl.ask(thing, 'destroy'); },
      });
    },
  });
  if (!manager) return null;
  wl.roundtrip();
  wl.roundtrip();
  return {
    windows() {
      wl.roundtrip(500);
      const screens = wl.screens();
      return [...all.values()].sort((a, b) => b.seen - a.seen).map((t) => {
        const on = screens.filter((s) => t.outputs.has(s.output.id)), full = t.states.includes(0) || t.states.includes(3);
        const mine = /^glyphs$/i.test(t.kind);
        return info(names, { id: String(t.id), title: t.title, kind: t.kind, pid: mine ? own : 0, box: around((on.length ? on : screens).map((s) => s.box)), focused: t.states.includes(2), minimized: t.states.includes(1), loose: !(full && on.length === 1) });
      });
    },
    focus(id) {
      const t = all.get(Number(id));
      if (!t) return false;
      if (t.states.includes(1)) wl.ask(t.thing, 'unset_minimized');
      wl.ask(t.thing, 'activate', wl.seat());
      for (const end = Date.now() + 400; Date.now() < end;) {
        wl.pump(20);
        if (t.states.includes(2)) return true;
      }
      return false;
    },
  };
}

// ---- KDE ---------------------------------------------------------------------------------------------

/** Runs inside of KWin, which offers that to programs, and tells what it sees there. */
const kwinScript = (to: string): string => `
const all = () => (workspace.stackingOrder || workspace.clientList());
const active = () => (workspace.activeWindow !== undefined ? workspace.activeWindow : workspace.activeClient);
function here(w) {
  if (w.onAllDesktops) return true;
  const now = workspace.currentDesktop;
  return w.desktops && w.desktops.length !== undefined ? w.desktops.some((d) => (d.id || d) === (now.id || now)) || !w.desktops.length : w.desktop === now;
}
function tell() {
  const list = [], front = active();
  for (const w of all()) {
    if (w.desktopWindow || w.dock || w.specialWindow && !w.dialog || w.deleted) continue;
    const g = w.frameGeometry;
    list.push({ id: String(w.internalId), title: w.caption, kind: String(w.desktopFileName || w.resourceClass), pid: w.pid, box: { x: g.x, y: g.y, width: g.width, height: g.height }, focused: front === w, minimized: w.minimized || !here(w), full: Boolean(w.fullScreen) });
  }
  callDBus('${to}', '/app/glyphs/Windows', 'app.glyphs.Windows', 'Windows', JSON.stringify(list));
}
// Moving a window changes it many times a second.
let calm = null;
try { calm = new QTimer(); calm.interval = 40; calm.singleShot = true; calm.timeout.connect(tell); } catch (e) { calm = null; }
const soon = () => { if (calm) { if (!calm.active) calm.start(); } else tell(); };
function follow(w) {
  for (const s of ['frameGeometryChanged', 'captionChanged', 'minimizedChanged', 'desktopsChanged', 'fullScreenChanged']) if (w[s] && w[s].connect) w[s].connect(soon);
}
for (const s of ['windowAdded', 'clientAdded']) if (workspace[s]) workspace[s].connect((w) => { follow(w); tell(); });
for (const s of ['windowRemoved', 'clientRemoved', 'windowActivated', 'clientActivated', 'currentDesktopChanged']) if (workspace[s]) workspace[s].connect(tell);
for (const w of all()) follow(w);
tell();
`;
const kwinPointer = (to: string): string => `
const where = () => callDBus('${to}', '/app/glyphs/Windows', 'app.glyphs.Windows', 'Pointer', String(workspace.cursorPos.x), String(workspace.cursorPos.y));
workspace.cursorPosChanged.connect(where);
where();
`;
const HEAR = '<node><interface name="app.glyphs.Windows"><method name="Windows"><arg type="s" direction="in"/></method><method name="Pointer"><arg type="s" direction="in"/><arg type="s" direction="in"/></method></interface></node>';

export function kwinShell(bus: Bus): Shell | null {
  const names = appNames(), folder = mkdtempSync(join(process.env.XDG_RUNTIME_DIR || tmpdir(), 'glyphs-'));
  type Told = Parameters<typeof info>[1];
  let list: Told[] | null = null, at: Point | null = null, n = 0, following = '';
  const KWIN = 'org.kde.KWin', SCRIPTS = 'org.kde.kwin.Scripting';
  let kwin = '';
  bus.offer('/app/glyphs/Windows', HEAR, (sender, method, v) => {
    // Others may call here, too, but only KWin is listened to.
    if (sender !== kwin) return null;
    const [first, second] = v as string[];
    if (method === 'Pointer') at = { x: Number(first), y: Number(second) };
    else list = JSON.parse(first!) as Told[];
    return null;
  });
  kwin = String((bus.ask('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'GetNameOwner', `('${KWIN}',)`, 2000) as [string] | null)?.[0] ?? '');
  const run = (code: string): string => {
    const name = `glyphs-${process.pid}-${++n}`, file = join(folder, `${name}.js`);
    writeFileSync(file, code, { mode: 0o600 });
    const id = (bus.ask(KWIN, '/Scripting', SCRIPTS, 'loadScript', `(${quote(file)}, ${quote(name)})`, 3000) as [number] | null)?.[0] ?? -1;
    if (id < 0) return '';
    // Plasma 6 and Plasma 5.
    if (bus.ask(KWIN, `/Scripting/Script${id}`, 'org.kde.kwin.Script', 'run', '', 2000) === null) bus.ask(KWIN, `/${id}`, 'org.kde.kwin.Script', 'run', '', 2000);
    return name;
  };
  const stop = (name: string): void => bus.call(KWIN, '/Scripting', SCRIPTS, 'unloadScript', `(${quote(name)},)`, () => {});
  const main = kwin ? run(kwinScript(bus.name)) : '';
  if (!main) { rmSync(folder, { recursive: true, force: true }); return null; }
  for (const end = Date.now() + 1500; !list && Date.now() < end;) { bus.finish(Date.now() + 20); bus.poll(); }
  return {
    windows: () => { bus.poll(); return (list ?? []).toReversed().map((w) => info(names, w)); },
    focus(id) {
      if (!/^\{?[0-9a-f-]{8,40}\}?$/i.test(id)) return false;
      const name = run(`for (const w of (workspace.stackingOrder || workspace.clientList())) if (String(w.internalId) === '${id}') { w.minimized = false; if (workspace.activeWindow !== undefined) workspace.activeWindow = w; else workspace.activeClient = w; }`);
      let ok = false;
      for (const end = Date.now() + 600; !ok && Date.now() < end;) { bus.finish(Date.now() + 15); bus.poll(); ok = Boolean(list?.some((w) => w.id === id && w.focused)); }
      if (name) stop(name);
      return ok;
    },
    pointer: () => at,
    follow(on) {
      if (following) stop(following);
      following = on ? run(kwinPointer(bus.name)) : '';
    },
    pump: () => bus.poll(),
    close() {
      if (following) stop(following);
      stop(main);
      bus.finish(Date.now() + 300);
      rmSync(folder, { recursive: true, force: true });
    },
  };
}

// ---- GNOME ----------------------------------------------------------------------------------------------

/** The folder of the small extension that the user can allow. It is the only way in GNOME to know where windows are. */
export const EXTENSION = 'windows@glyphs.app';
export const extensionFolder = (env: NodeJS.ProcessEnv = process.env): string => join(env.XDG_DATA_HOME || join(homedir(), '.local', 'share'), 'gnome-shell', 'extensions', EXTENSION);

export function gnomeShell(bus: Bus): Shell | null {
  const names = appNames();
  let key = '';
  try { key = readFileSync(join(extensionFolder(), 'key'), 'utf8').trim(); } catch { return null; }
  const ask = (method: string, args: string): Value => bus.ask('org.gnome.Shell', '/app/glyphs/Windows', 'app.glyphs.Windows', method, args, 700);
  const list = (): Parameters<typeof info>[1][] | null => {
    const v = ask('Windows', `(${quote(key)},)`) as [string] | null;
    return v?.[0] ? JSON.parse(v[0]) as Parameters<typeof info>[1][] : null;
  };
  // When GNOME is busy for a moment, there are still windows.
  let known = list();
  if (!known) return null;
  let at: Point | null = null, asked = 0, waiting = false;
  return {
    windows: () => (known = list() ?? known!).map((w) => info(names, w)),
    focus(id) {
      if (!/^\d+$/.test(id) || ask('Focus', `(${quote(key)}, ${quote(id)})`) === null) return false;
      for (const end = Date.now() + 600; Date.now() < end;) if (list()?.some((w) => w.id === id && w.focused)) return true;
      return false;
    },
    pointer: () => at,
    pump() {
      if (Date.now() - asked < (waiting ? 800 : 30)) return;
      const t = asked = Date.now();
      waiting = true;
      // An answer that took long tells where it was, perhaps before Glyphs moved it.
      bus.call('org.gnome.Shell', '/app/glyphs/Windows', 'app.glyphs.Windows', 'Pointer', `(${quote(key)},)`, (v) => { waiting = false; if (v && Date.now() - t < 50) at = { x: (v as [number, number])[0], y: (v as [number, number])[1] }; });
    },
  };
}

// ---- What screen readers know ----------------------------------------------------------------------------------

/** Works everywhere, but only tells which windows there are, and not where. */
export function readerShell(screens: () => Screen[], own: number): Shell | null {
  const names = appNames(), glib = openGlib(), session = glib.session();
  const address = (session?.ask('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress', '', 3000) as [string] | null)?.[0], bus = address ? glib.at(address) : null;
  if (!bus) return null;
  const A = 'org.a11y.atspi', DBUS = 'org.freedesktop.DBus', pids = new Map<string, number>();
  const refs = (v: Value): [string, string][] => ((v as [Value[]] | null)?.[0] ?? []).filter((r): r is [string, string] => Array.isArray(r) && typeof r[1] === 'string' && !r[1].endsWith('/null'));
  const has = (s: number[], bit: number): boolean => ((s[bit >> 5] ?? 0) & (1 << (bit & 31))) !== 0;
  return {
    windows() {
      const found: { to: string; path: string; title: string; app: string; states: number[] }[] = [], apps = new Map<string, string>();
      for (const [to, path] of refs(bus.ask(`${A}.Registry`, '/org/a11y/atspi/accessible/root', `${A}.Accessible`, 'GetChildren', '', 500))) {
        if (!pids.has(to)) bus.call(DBUS, '/org/freedesktop/DBus', DBUS, 'GetConnectionUnixProcessID', `('${to}',)`, (v) => { if (v) pids.set(to, (v as [number])[0]); });
        bus.call(to, path, `${DBUS}.Properties`, 'Get', `('${A}.Accessible', 'Name')`, (v) => { apps.set(to, String((v as [string] | null)?.[0] ?? '')); });
        bus.call(to, path, `${A}.Accessible`, 'GetChildren', '', (v) => {
          for (const [cto, cpath] of refs(v).slice(0, 40)) {
            const w = { to: cto, path: cpath, title: '', app: '', states: [] as number[] };
            bus.call(cto, cpath, `${DBUS}.Properties`, 'Get', `('${A}.Accessible', 'Name')`, (a) => { w.title = String((a as [string] | null)?.[0] ?? ''); });
            bus.call(cto, cpath, `${A}.Accessible`, 'GetState', '', (a) => { w.states = (a as [number[]] | null)?.[0] ?? []; if (has(w.states, 25 /* showing */) || has(w.states, 1)) found.push(w); });
          }
        });
      }
      bus.finish(Date.now() + 300);
      const box = around(screens().map((s) => s.box));
      return found.filter((w) => !/^(gnome-shell|mutter-x11-frames|gsd-.*|ibus.*|xdg-desktop-portal.*)$/.test(apps.get(w.to) ?? ''))
        .map((w) => info(names, { id: `${w.to} ${w.path}`, title: w.title, kind: apps.get(w.to), pid: /^glyphs$/i.test(apps.get(w.to) ?? '') ? own : pids.get(w.to) ?? 0, box, focused: has(w.states, 1), minimized: false, loose: true }))
        .sort((a, b) => Number(b.focused) - Number(a.focused));
    },
    // There is nobody who could bring one forward for us.
    focus(id) { return this.windows().some((w) => w.id === id && w.focused); },
  };
}
