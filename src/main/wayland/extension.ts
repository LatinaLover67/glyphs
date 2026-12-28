import { execFile } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { EXTENSION, extensionFolder } from '../../services/input/wayland/shells.ts';

/**
 * GNOME tells no app where windows are. This small extension does, and only to
 * whoever knows the key that lies beside it, which only the user's own programs
 * can read. It is put there when the user presses the button for it.
 */
const IFACE = `<node><interface name="app.glyphs.Windows">
<method name="Windows"><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
<method name="Focus"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
<method name="Pointer"><arg type="s" direction="in"/><arg type="i" direction="out"/><arg type="i" direction="out"/></method>
</interface></node>`;

const BODY = `
const NORMAL = [Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG, Meta.WindowType.UTILITY];

class Windows {
  constructor(folder) {
    const [, bytes] = GLib.file_get_contents(folder + '/key');
    this._key = new TextDecoder().decode(bytes).trim();
    this._object = Gio.DBusExportedObject.wrapJSObject(\`${IFACE}\`, this);
    this._object.export(Gio.DBus.session, '/app/glyphs/Windows');
  }
  _check(key) {
    if (!this._key || key !== this._key) throw new Error('This is only for Glyphs.');
  }
  _all() {
    return global.get_window_actors().map((a) => a.meta_window).filter((w) => w && NORMAL.includes(w.get_window_type())).reverse();
  }
  Windows(key) {
    this._check(key);
    const front = global.display.focus_window;
    return JSON.stringify(this._all().map((w) => {
      const r = w.get_frame_rect();
      return {
        id: String(w.get_id()), title: w.get_title() || '', kind: w.get_gtk_application_id() || w.get_wm_class() || '', pid: w.get_pid(),
        box: { x: r.x, y: r.y, width: r.width, height: r.height }, focused: w === front, minimized: w.minimized || !w.showing_on_its_workspace(),
      };
    }));
  }
  Focus(key, id) {
    this._check(key);
    const w = this._all().find((v) => String(v.get_id()) === id);
    if (w) Main.activateWindow(w);
  }
  Pointer(key) {
    this._check(key);
    const [x, y] = global.get_pointer();
    return [Math.round(x), Math.round(y)];
  }
  end() {
    this._object.unexport();
  }
}
`;

/** GNOME 45 changed how extensions are written. */
export function extensionFiles(major: number): Record<string, string> {
  const modern = major >= 45;
  return {
    'metadata.json': `${JSON.stringify({ uuid: EXTENSION, name: 'Glyphs', description: 'Tells Glyphs where windows are, so that it can read their buttons.', url: 'https://getglyphs.vercel.app', version: 1, 'shell-version': modern ? Array.from({ length: Math.max(6, major - 44 + 3) }, (_, i) => String(45 + i)) : ['42', '43', '44'] }, null, 2)}\n`,
    'extension.js': modern
      ? `import Gio from 'gi://Gio';\nimport GLib from 'gi://GLib';\nimport Meta from 'gi://Meta';\nimport { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';\nimport * as Main from 'resource:///org/gnome/shell/ui/main.js';\n${BODY}
export default class extends Extension {
  enable() { this._windows = new Windows(this.path); }
  disable() { this._windows?.end(); this._windows = null; }
}\n`
      : `const { Gio, GLib, Meta } = imports.gi;\nconst Main = imports.ui.main;\nconst Me = imports.misc.extensionUtils.getCurrentExtension();\n${BODY}
let windows = null;
function init() {}
function enable() { windows = new Windows(Me.path); }
function disable() { if (windows) windows.end(); windows = null; }\n`,
  };
}

const run = (program: string, args: string[]): Promise<string> =>
  new Promise((done, failed) => execFile(program, args, { timeout: 8000 }, (err, out) => (err ? failed(err) : done(out.trim()))));

/** Puts another one into a list of GNOME's settings. */
export async function addTo(schema: string, key: string, value: string): Promise<void> {
  const list = [...(await run('gsettings', ['get', schema, key])).matchAll(/'((?:[^'\\]|\\.)*)'/g)].map((m) => m[1]!);
  if (!list.includes(value)) await run('gsettings', ['set', schema, key, `[${[...list, value].map((v) => `'${v}'`).join(', ')}]`]);
}
export const setGnome = (schema: string, key: string, value: string): Promise<string> => run('gsettings', ['set', schema, key, value]);

export const hasExtension = (folder = extensionFolder()): boolean => existsSync(join(folder, 'extension.js'));

/** GNOME finds it at the next login. */
export async function addExtension(folder = extensionFolder()): Promise<void> {
  const major = Number(/(\d+)/.exec(await run('gnome-shell', ['--version']))?.[1] ?? 0);
  if (major < 42) throw new Error('This GNOME is too old for it.');
  mkdirSync(folder, { recursive: true });
  for (const [name, text] of Object.entries(extensionFiles(major))) writeFileSync(join(folder, name), text);
  const key = join(folder, 'key');
  if (!existsSync(key) || !readFileSync(key, 'utf8').trim()) writeFileSync(key, randomBytes(24).toString('hex'), { mode: 0o600 });
  await addTo('org.gnome.shell', 'enabled-extensions', EXTENSION);
}
