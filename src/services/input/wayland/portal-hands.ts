import { randomBytes } from 'node:crypto';
import { chmodSync, mkdtempSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import type { Granted, MouseButton, Point, ScreenSource } from '../driver.ts';
import { quote, type Value } from '../../native/gdbus.ts';
import { entries, path, Portal } from '../../native/portal.ts';
import { libc, listenAt, type Line } from '../../native/socket.ts';
import type { Ears } from './ears.ts';
import type { Hands } from './hands.ts';
import type { Watch } from './idle.ts';
import { BUTTONS, CODES, Keymap } from './keyboard.ts';
import { Layout } from './layout.ts';

const KDE = /KDE/i.test(process.env.XDG_CURRENT_DESKTOP ?? '');
/** KDE up to 6.8 takes a notch of the wheel for one pixel. This many are one. Its smooth way is no help, there up is down. */
export const notchInKde = (about: string): number => {
  const [, major, minor, patch] = /KWin version: (\d+)\.(\d+)\.(\d+)/.exec(about)?.map(Number) ?? [];
  return major! > 6 || (major === 6 && (minor! > 8 || (minor === 8 && patch! >= 80))) ? 1 : 15;
};
const KEYBOARD = 1, POINTER = 2, MONITOR = 1;
/** So long the user may think about the question of the system. */
const THINKING_MS = 120_000;

const keysym = (ch: string): number => {
  const c = ch.codePointAt(0)!;
  return (c >= 0x20 && c <= 0x7e) || (c >= 0xa0 && c <= 0xff) ? c : 0x01000000 + c;
};

/** GNOME, KDE and others give the mouse, the keyboard and the picture through one question to the user. */
export class PortalHands implements Hands {
  private readonly portal: Portal;
  private readonly ears: Ears;
  private readonly watch: Watch | null;
  private readonly layout: Layout;
  private readonly usual = new Keymap();
  private session = '';
  private notch: number | null = null;
  private streams: ScreenSource['streams'] = [];
  private door: { path: string; folder: string; accept(): Line | null; close(): void } | null = null;
  private eyes: Line | null = null;
  private news = '';
  private opening: Promise<Granted> | null = null;

  static able = (portal: Portal): boolean => portal.get('RemoteDesktop') > 0 && (portal.get('RemoteDesktop', 'AvailableDeviceTypes') & 3) === 3 && portal.get('ScreenCast') > 0;

  constructor(portal: Portal, ears: Ears, watch: Watch | null, layout: Layout) {
    this.layout = layout;
    this.portal = portal;
    this.ears = ears;
    this.watch = watch;
  }

  get ready(): boolean {
    if (this.session && this.portal.hasClosed(this.session)) this.forget();
    return this.session !== '';
  }
  get heard(): number {
    return this.watch?.heard ?? 0;
  }
  get unsure(): boolean {
    return Boolean(this.watch?.unsure) || this.ears.wondering;
  }
  get behind(): number {
    return this.watch?.behind ?? 0;
  }
  readonly sure = false;

  // ---- Asking ------------------------------------------------------------------------

  connect(token: string, ask: boolean, over: string): Promise<Granted> {
    this.portal.bus.poll();
    if (this.ready) return Promise.resolve({ ok: true });
    // Without a token there would be a question, and nobody has done anything to expect one.
    if (!token && !ask) return Promise.resolve({ ok: false });
    return (this.opening ??= this.open(token, over).finally(() => { this.opening = null; }));
  }

  private async open(token: string, over: string): Promise<Granted> {
    const refused = { ok: false, why: 'You did not allow Glyphs to use the screen, the mouse and the keyboard, so it cannot do this.' };
    const made = await this.portal.request('RemoteDesktop', 'CreateSession', '', { session_handle_token: quote(this.portal.token()) });
    const session = String(made?.session_handle ?? '');
    if (!session) return { ok: false, why: 'The system did not answer when Glyphs asked for the screen. Log out and in again, and try once more.' };
    const give = async (portal: string, method: string, o: Record<string, string>): Promise<boolean> => (await this.portal.request(portal, method, path(session), o)) !== null;

    const lasting: Record<string, string> = this.portal.get('RemoteDesktop') >= 2 ? { persist_mode: 'uint32 2', ...(token && { restore_token: quote(token) }) } : {};
    const cursors = this.portal.get('ScreenCast', 'AvailableCursorModes');
    const chosen = await give('RemoteDesktop', 'SelectDevices', { types: `uint32 ${KEYBOARD | POINTER}`, ...lasting })
      && await give('ScreenCast', 'SelectSources', { types: `uint32 ${MONITOR}`, multiple: 'true', ...(cursors & 4 ? { cursor_mode: 'uint32 4' } : {}) });
    const started = chosen ? await this.portal.request('RemoteDesktop', 'Start', `${path(session)}, ${quote(over)}`, {}, THINKING_MS) : null;
    if (!started) {
      this.portal.close(session);
      return refused;
    }
    if ((Number(started.devices ?? 0) & 3) !== 3) {
      this.portal.close(session);
      return { ok: false, why: 'The system only shared the screen. Try again, and also switch on “Allow Remote Interaction” in the question of the system.' };
    }
    this.streams = ((started.streams ?? []) as [number, Value][]).map(([node, more]) => {
      const { position, size } = entries(more) as { position?: number[]; size?: number[] };
      return { node, box: { x: position?.[0] ?? 0, y: position?.[1] ?? 0, width: size?.[0] ?? 0, height: size?.[1] ?? 0 } };
    });
    this.session = session;
    // GNOME plugs in a mouse and a keyboard for us with the first use of each. Apps that knew none before miss that one, so it is spent on nothing.
    this.portal.tell('RemoteDesktop', 'NotifyPointerMotion', `(${path(session)}, @a{sv} {}, 0.0, 0.0)`);
    if (this.layout.unknown) this.portal.tell('RemoteDesktop', 'NotifyKeyboardKeycode', `(${path(session)}, @a{sv} {}, ${CODES.shift}, uint32 0)`);
    return { ok: true, token: typeof started.restore_token === 'string' ? started.restore_token : undefined };
  }

  private forget(): void {
    this.session = '';
    this.streams = [];
    this.eyes?.close();
    this.eyes = null;
  }

  rest(): void {
    if (this.session) this.portal.close(this.session);
    this.forget();
    this.door?.close();
    if (this.door) rmSync(this.door.folder, { recursive: true, force: true });
    this.door = null;
  }

  // ---- The picture goes to another process ------------------------------------------------

  screen(): ScreenSource {
    if (!this.ready) throw new Error('Glyphs may not look at the screen yet.');
    if (!this.door) {
      const folder = mkdtempSync(join(process.env.XDG_RUNTIME_DIR || '/tmp', 'glyphs-'));
      chmodSync(folder, 0o700);
      const at = join(folder, randomBytes(6).toString('hex'));
      this.door = { path: at, folder, ...listenAt(at) };
    }
    return { pipe: this.door.path, streams: this.streams };
  }

  /** Whoever comes gets a line to the picture, if it is a part of Glyphs. */
  private greet(): void {
    const line = this.door?.accept();
    if (line) {
      const fd = line.peer().uid === process.getuid?.() && this.session ? this.portal.file('ScreenCast', 'OpenPipeWireRemote', `(${path(this.session)}, @a{sv} {})`) : null;
      if (fd === null) line.close();
      else {
        line.send(Buffer.from('picture\n'), [fd]);
        libc().close(fd);
        this.eyes?.close();
        this.eyes = line;
      }
    }
    // It tells where the pointer is, one line each time.
    for (let got = this.eyes?.receive(); got; got = this.eyes?.receive()) {
      if (!got.bytes.length) { this.eyes!.close(); this.eyes = null; break; }
      const lines = (this.news + got.bytes.toString('latin1')).split('\n');
      this.news = lines.pop()!;
      for (const l of lines) {
        const [node, x, y] = l.split(' ').map(Number), s = this.streams.find((t) => t.node === node);
        if (s) this.ears.at({ x: s.box.x + x! * s.box.width, y: s.box.y + y! * s.box.height });
      }
    }
  }

  // ---- Acting ---------------------------------------------------------------------------------

  private act(method: string, args: string, to?: Point): void {
    if (!this.ready) throw new Error('The system has taken the mouse and the keyboard back.');
    this.ears.acting(to);
    const arrived = this.portal.tell('RemoteDesktop', method, `(${path(this.session)}, @a{sv} {}, ${args})`);
    this.ears.done();
    if (!arrived) throw new Error('The desktop did not take that.');
  }

  moveTo(p: Point): void {
    const inside = (s: ScreenSource['streams'][number]): boolean => p.x >= s.box.x && p.y >= s.box.y && p.x < s.box.x + s.box.width && p.y < s.box.y + s.box.height;
    const s = this.streams.find(inside);
    if (!s) throw new Error('That place is on a screen that was not shared with Glyphs.');
    this.act('NotifyPointerMotionAbsolute', `uint32 ${s.node}, ${(p.x - s.box.x).toFixed(3)}, ${(p.y - s.box.y).toFixed(3)}`, p);
  }
  button(button: MouseButton, down: boolean): void {
    this.act('NotifyPointerButton', `${BUTTONS[button]}, uint32 ${down ? 1 : 0}`);
  }
  wheel(dx: number, dy: number): void {
    this.notch ??= KDE ? notchInKde(String((this.portal.bus.ask('org.kde.KWin', '/KWin', 'org.kde.KWin', 'supportInformation', '', 1500) as [string] | null)?.[0])) : 1;
    if (dy) this.act('NotifyPointerAxisDiscrete', `uint32 0, ${dy * this.notch}`);
    if (dx) this.act('NotifyPointerAxisDiscrete', `uint32 1, ${dx * this.notch}`);
  }
  key(code: number, down: boolean): void {
    this.act('NotifyKeyboardKeycode', `${code}, uint32 ${down ? 1 : 0}`);
  }
  /** By its letter and not by its place, which is another one on many keyboards. */
  sign(ch: string, down: boolean): void {
    // On a keyboard with other letters, shortcuts belong to the places of these.
    if (!this.layout.unknown && /^[a-z0-9]$/.test(ch)) return this.key(this.layout.find(ch)?.code ?? this.usual.find(ch).code, down);
    this.act('NotifyKeyboardKeysym', `${keysym(ch)}, uint32 ${down ? 1 : 0}`);
  }
  character(ch: string): void {
    const place = this.layout.find(ch);
    if (!place) {
      // Without knowing the keyboard, the desktop has to find it.
      this.sign(ch, true);
      return this.sign(ch, false);
    }
    // By its keys. Told only the letter, GNOME sometimes leaves Shift down.
    const keys = Layout.keys(place);
    for (const k of keys) this.key(k, true);
    for (const k of keys.reverse()) this.key(k, false);
  }
  can(ch: string): boolean {
    return this.layout.unknown ? /[\x20-\x7e]/.test(ch) : this.layout.find(ch) !== null;
  }

  pump(ms: number): void {
    this.portal.bus.poll();
    this.greet();
    this.watch?.pump();
    if (ms > 0) {
      if (this.eyes) this.eyes.wait(ms);
      else libc().poll(Buffer.alloc(8), 0, Math.max(1, Math.round(ms)));
      this.portal.bus.poll();
    }
  }

  listen(on: boolean): void {
    if (on && !this.watch) throw new Error('This desktop does not tell when you use the mouse or the keyboard, so you could not interrupt the agent.');
    if (on) this.watch!.start();
    else this.watch?.stop();
  }
}
