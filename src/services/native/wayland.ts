import { join } from 'node:path';
import { Line } from './socket.ts';
import type { Box } from './x11.ts';

/**
 * A small Wayland client. It speaks the protocol itself, so that nothing has to
 * be installed for it, and it only uses what the desktop offers to everybody.
 *
 * What is sent and heard is described by one letter each, as in libwayland:
 * u and i are numbers, f a number with a fraction, s text, o something known
 * already, n something new, a a list of bytes, h an open file.
 */
export type Arg = number | string | null | Buffer;

/** The messages of each interface, in the order that gives them their numbers. */
export const SPEECH: Record<string, { asks: [string, string][]; tells: [string, string][] }> = {
  wl_display: { asks: [['sync', 'n'], ['get_registry', 'n']], tells: [['error', 'ous'], ['delete_id', 'u']] },
  wl_registry: { asks: [['bind', 'usun']], tells: [['global', 'usu'], ['global_remove', 'u']] },
  wl_callback: { asks: [], tells: [['done', 'u']] },
  wl_shm: { asks: [['create_pool', 'nhi']], tells: [['format', 'u']] },
  wl_shm_pool: { asks: [['create_buffer', 'niiiiu'], ['destroy', ''], ['resize', 'i']], tells: [] },
  wl_buffer: { asks: [['destroy', '']], tells: [['release', '']] },
  wl_seat: { asks: [['get_pointer', 'n'], ['get_keyboard', 'n'], ['get_touch', 'n'], ['release', '']], tells: [['capabilities', 'u'], ['name', 's']] },
  wl_keyboard: { asks: [['release', '']], tells: [['keymap', 'uhu'], ['enter', 'uoa'], ['leave', 'uo'], ['key', 'uuuu'], ['modifiers', 'uuuuu'], ['repeat_info', 'ii']] },
  // Never asked for its events. It only stands for the mouse of the user.
  wl_pointer: { asks: [['set_cursor', 'uoii'], ['release', '']], tells: [['enter', 'uoff'], ['leave', 'uo'], ['motion', 'uff'], ['button', 'uuuu'], ['axis', 'uuf'], ['frame', ''], ['axis_source', 'u'], ['axis_stop', 'uu'], ['axis_discrete', 'ui'], ['axis_value120', 'ui'], ['axis_relative_direction', 'uu']] },
  wl_output: { asks: [['release', '']], tells: [['geometry', 'iiiiissi'], ['mode', 'uiii'], ['done', ''], ['scale', 'i'], ['name', 's'], ['description', 's']] },
  zxdg_output_manager_v1: { asks: [['destroy', ''], ['get_xdg_output', 'no']], tells: [] },
  zxdg_output_v1: { asks: [['destroy', '']], tells: [['logical_position', 'ii'], ['logical_size', 'ii'], ['done', ''], ['name', 's'], ['description', 's']] },
  zwlr_virtual_pointer_manager_v1: { asks: [['create_virtual_pointer', 'on'], ['destroy', ''], ['create_virtual_pointer_with_output', 'oon']], tells: [] },
  zwlr_virtual_pointer_v1: { asks: [['motion', 'uff'], ['motion_absolute', 'uuuuu'], ['button', 'uuu'], ['axis', 'uuf'], ['frame', ''], ['axis_source', 'u'], ['axis_stop', 'uu'], ['axis_discrete', 'uufi'], ['destroy', '']], tells: [] },
  zwp_virtual_keyboard_manager_v1: { asks: [['create_virtual_keyboard', 'on']], tells: [] },
  zwp_virtual_keyboard_v1: { asks: [['keymap', 'uhu'], ['key', 'uuu'], ['modifiers', 'uuuu'], ['destroy', '']], tells: [] },
  zwlr_screencopy_manager_v1: { asks: [['capture_output', 'nio'], ['capture_output_region', 'nioiiii'], ['destroy', '']], tells: [] },
  zwlr_screencopy_frame_v1: { asks: [['copy', 'o'], ['destroy', ''], ['copy_with_damage', 'o']], tells: [['buffer', 'uuuu'], ['flags', 'u'], ['ready', 'uuu'], ['failed', ''], ['damage', 'uuuu'], ['linux_dmabuf', 'uuu'], ['buffer_done', '']] },
  ext_output_image_capture_source_manager_v1: { asks: [['create_source', 'no'], ['destroy', '']], tells: [] },
  ext_image_capture_source_v1: { asks: [['destroy', '']], tells: [] },
  ext_image_copy_capture_manager_v1: { asks: [['create_session', 'nou'], ['create_pointer_cursor_session', 'noo'], ['destroy', '']], tells: [] },
  ext_image_copy_capture_session_v1: { asks: [['create_frame', 'n'], ['destroy', '']], tells: [['buffer_size', 'uu'], ['shm_format', 'u'], ['dmabuf_device', 'a'], ['dmabuf_format', 'ua'], ['done', ''], ['stopped', '']] },
  ext_image_copy_capture_frame_v1: { asks: [['destroy', ''], ['attach_buffer', 'o'], ['damage_buffer', 'iiii'], ['capture', '']], tells: [['transform', 'u'], ['damage', 'iiii'], ['presentation_time', 'uuu'], ['ready', ''], ['failed', 'u']] },
  ext_image_copy_capture_cursor_session_v1: { asks: [['destroy', ''], ['get_capture_session', 'n']], tells: [['enter', ''], ['leave', ''], ['position', 'ii'], ['hotspot', 'ii']] },
  zwlr_foreign_toplevel_manager_v1: { asks: [['stop', '']], tells: [['toplevel', 'n'], ['finished', '']] },
  zwlr_foreign_toplevel_handle_v1: {
    asks: [['set_maximized', ''], ['unset_maximized', ''], ['set_minimized', ''], ['unset_minimized', ''], ['activate', 'o'], ['close', ''], ['set_rectangle', 'oiiii'], ['destroy', '']],
    tells: [['title', 's'], ['app_id', 's'], ['output_enter', 'o'], ['output_leave', 'o'], ['state', 'a'], ['done', ''], ['closed', ''], ['parent', 'o']],
  },
  ext_idle_notifier_v1: { asks: [['destroy', ''], ['get_idle_notification', 'nuo'], ['get_input_idle_notification', 'nuo']], tells: [] },
  ext_idle_notification_v1: { asks: [['destroy', '']], tells: [['idled', ''], ['resumed', '']] },
};
/** What a "toplevel" event brings. The others are always asked for by name. */
const BRINGS: Record<string, string> = { zwlr_foreign_toplevel_manager_v1: 'zwlr_foreign_toplevel_handle_v1' };

/** Puts a message together. Open files travel beside it. */
export function pack(object: number, opcode: number, letters: string, args: Arg[]): { bytes: Buffer; files: number[] } {
  const parts: Buffer[] = [], files: number[] = [];
  const number = (write: (b: Buffer) => void): void => { const b = Buffer.alloc(4); write(b); parts.push(b); };
  const blob = (bytes: Buffer): void => {
    number((b) => b.writeUInt32LE(bytes.length));
    parts.push(bytes, Buffer.alloc((4 - (bytes.length % 4)) % 4));
  };
  [...letters].forEach((l, i) => {
    const a = args[i] ?? null;
    if (l === 'h') files.push(Number(a));
    else if (l === 's') blob(Buffer.from(`${String(a)}\0`));
    else if (l === 'a') blob(a as Buffer);
    else if (l === 'f') number((b) => b.writeInt32LE(Math.round(Number(a) * 256)));
    else if (l === 'i') number((b) => b.writeInt32LE(Number(a)));
    else number((b) => b.writeUInt32LE(Number(a ?? 0) >>> 0));
  });
  const body = Buffer.concat(parts), head = Buffer.alloc(8);
  head.writeUInt32LE(object, 0);
  head.writeUInt32LE((((body.length + 8) << 16) | opcode) >>> 0, 4);
  return { bytes: Buffer.concat([head, body]), files };
}

/** Takes the parts of a message apart again. */
export function unpack(letters: string, body: Buffer, files: number[]): Arg[] {
  let at = 0;
  const blob = (): Buffer => {
    const n = body.readUInt32LE(at), b = body.subarray(at + 4, at + 4 + n);
    at += 4 + ((n + 3) & ~3);
    return b;
  };
  return [...letters].map((l): Arg => {
    if (l === 'h') return files.shift() ?? -1;
    if (l === 's') return blob().toString('utf8').replace(/\0$/, '');
    if (l === 'a') return Buffer.from(blob());
    at += 4;
    return l === 'i' ? body.readInt32LE(at - 4) : l === 'f' ? body.readInt32LE(at - 4) / 256 : body.readUInt32LE(at - 4);
  });
}

type Hears = Record<string, (...args: any[]) => void>;

/** Something that the desktop knows as well, by its number. */
export interface Thing { id: number; kind: string; on: Hears }

export interface Screen { output: Thing; name: string; box: Box; pixels: { width: number; height: number }; scale: number; turned: number }

export class Wayland {
  private readonly line: Line;
  private readonly things = new Map<number, Thing>();
  private readonly free: number[] = [];
  private next = 1;
  private rest: Buffer = Buffer.alloc(0);
  private files: number[] = [];
  private readonly display: Thing;
  private readonly registry: Thing;
  /** What the desktop offers. */
  readonly offers = new Map<string, { name: number; version: number }>();
  private readonly bound = new Map<string, Thing>();
  private readonly outputs = new Map<number, Screen>();
  private seat_: Thing | null = null;
  private onSeat: ((has: number) => void) | null = null;
  private has = 0;
  /** Why it hung up. */
  gone = '';

  static open(env: NodeJS.ProcessEnv = process.env): Wayland | null {
    const name = env.WAYLAND_DISPLAY || 'wayland-0';
    if (process.platform !== 'linux' || (!name.startsWith('/') && !env.XDG_RUNTIME_DIR)) return null;
    try {
      const line = Line.to(name.startsWith('/') ? name : join(env.XDG_RUNTIME_DIR!, name));
      return line && new Wayland(line);
    } catch (err) {
      if (env.GLYPHS_TRACE) console.log('wayland', (err as Error).message);
      return null;
    }
  }

  private constructor(line: Line) {
    this.line = line;
    this.display = this.add('wl_display', {
      error: (_o: number, code: number, text: string) => { this.gone = `${text} (${code})`; },
      delete_id: (id: number) => { this.things.delete(id); this.free.push(id); },
    }, this.next++);
    this.registry = this.make('wl_registry', {
      global: (name: number, kind: string, version: number) => {
        if (kind === 'wl_output') this.addOutput(name, version);
        else if (!this.offers.has(kind)) this.offers.set(kind, { name, version });
      },
      global_remove: (name: number) => {
        this.outputs.delete(name);
        for (const [kind, o] of this.offers) if (o.name === name) this.offers.delete(kind);
      },
    });
    this.ask(this.display, 'get_registry', this.registry);
    this.roundtrip();
    this.placeOutputs();
    this.roundtrip();
  }

  // ---- Talking ----------------------------------------------------------------------

  private add(kind: string, on: Hears, id: number): Thing {
    const thing = { id, kind, on };
    this.things.set(id, thing);
    return thing;
  }

  /**
   * A new thing. It gets its number with the message that tells the desktop about it, because the
   * desktop hangs up when it hears of a number before it has heard of the one below.
   */
  make(kind: string, on: Hears = {}): Thing {
    return { id: 0, kind, on };
  }

  ask(thing: Thing, what: string, ...args: (Arg | Thing)[]): void {
    if (this.gone) throw new Error(`The desktop has hung up: ${this.gone}`);
    const { asks } = SPEECH[thing.kind]!, code = asks.findIndex(([name]) => name === what);
    args.forEach((a, i) => {
      if (asks[code]![1][i] !== 'n' || !a || typeof a !== 'object' || !('kind' in a) || a.id) return;
      a.id = this.free.pop() ?? this.next++;
      this.things.set(a.id, a);
    });
    const plain = args.map((a) => (a && typeof a === 'object' && 'id' in a ? a.id : a as Arg));
    const { bytes, files } = pack(thing.id, code, asks[code]![1], plain);
    this.line.send(bytes, files);
  }

  /** Handles what has come in, after waiting for it at most that long. */
  pump(ms = 0): void {
    if (this.gone) return;
    if (ms > 0) this.line.wait(ms);
    for (let got = this.line.receive(); got; got = this.line.receive()) {
      if (!got.bytes.length) { this.gone ||= 'it ended'; return; }
      this.files.push(...got.files);
      this.rest = this.rest.length ? Buffer.concat([this.rest, got.bytes]) : got.bytes;
      let at = 0;
      while (this.rest.length - at >= 8) {
        const id = this.rest.readUInt32LE(at), head = this.rest.readUInt32LE(at + 4), size = head >>> 16;
        if (size < 8 || this.rest.length - at < size) break;
        this.hear(id, head & 0xffff, this.rest.subarray(at + 8, at + size));
        at += size;
      }
      this.rest = Buffer.from(this.rest.subarray(at));
    }
  }

  private hear(id: number, code: number, body: Buffer): void {
    const thing = this.things.get(id), message = thing && SPEECH[thing.kind]!.tells[code];
    if (!message) return;
    const args: unknown[] = unpack(message[1], body, this.files);
    // Numbers of what the desktop makes itself come from another range.
    const born = message[1].indexOf('n');
    if (born >= 0) args[born] = this.add(BRINGS[thing.kind]!, {}, Number(args[born]));
    thing.on[message[0]]?.(...args);
  }

  /** Waits until everything that was asked has been answered. */
  roundtrip(ms = 3000): boolean {
    let done = false;
    const back = this.make('wl_callback', { done: () => { done = true; } }), end = Date.now() + ms;
    this.ask(this.display, 'sync', back);
    while (!done && !this.gone && Date.now() < end) this.pump(Math.max(1, end - Date.now()));
    return done;
  }

  // ---- What it has --------------------------------------------------------------------

  /** One of the things that the desktop offers, or null. The newest version that is spoken here. */
  bind(kind: string, version = 1, on: Hears = {}): Thing | null {
    const known = this.bound.get(kind), offer = this.offers.get(kind);
    if (known) return known;
    if (!offer) return null;
    const thing = this.make(kind, on);
    this.ask(this.registry, 'bind', offer.name, kind, Math.min(version, offer.version), thing);
    this.bound.set(kind, thing);
    return thing;
  }

  version(kind: string): number {
    return this.offers.get(kind)?.version ?? 0;
  }

  /** The mouse and the keyboard of whoever sits there. */
  seat(): Thing {
    this.seat_ ??= this.bind('wl_seat', 1, { capabilities: (has: number) => { this.has = has; this.onSeat?.(has); } });
    if (!this.seat_) throw new Error('This desktop has no mouse and no keyboard.');
    return this.seat_;
  }

  /** Says now and later whether there is a keyboard. Asking for one that is not there is an error, and GNOME breaks down over it. */
  followKeyboard(on: (there: boolean) => void): void {
    this.seat();
    this.onSeat = (has) => on((has & 2) !== 0);
    this.roundtrip(500);
    if (this.has) this.onSeat(this.has);
  }

  private addOutput(name: number, version: number): void {
    const screen: Screen = { output: null!, name: '', box: { x: 0, y: 0, width: 0, height: 0 }, pixels: { width: 0, height: 0 }, scale: 1, turned: 0 };
    screen.output = this.make('wl_output', {
      geometry: (x: number, y: number, _w: number, _h: number, _s: number, _a: string, _b: string, turned: number) => { Object.assign(screen.box, { x, y }); screen.turned = turned; },
      mode: (flags: number, width: number, height: number) => { if (flags & 1) screen.pixels = { width, height }; },
      scale: (n: number) => { screen.scale = n; },
      name: (n: string) => { screen.name = n; },
    });
    this.ask(this.registry, 'bind', name, 'wl_output', Math.min(version, 4), screen.output);
    this.outputs.set(name, screen);
    if (this.next > 4) this.placeOutputs();
  }

  private readonly placed = new Set<number>();
  /** Where the screens lie, counted as windows count, which differs from the pixels on a sharp screen. */
  private placeOutputs(): void {
    const manager = this.bind('zxdg_output_manager_v1', 3);
    if (!manager) return;
    for (const s of this.outputs.values()) {
      if (this.placed.has(s.output.id)) continue;
      this.placed.add(s.output.id);
      this.ask(manager, 'get_xdg_output', this.make('zxdg_output_v1', {
        logical_position: (x: number, y: number) => { Object.assign(s.box, { x, y }); },
        logical_size: (width: number, height: number) => { Object.assign(s.box, { width, height }); },
        name: (n: string) => { s.name ||= n; },
      }), s.output);
    }
  }

  screens(): Screen[] {
    return [...this.outputs.values()].filter((s) => s.pixels.width).map((s) => {
      if (s.box.width) return s;
      const { width, height } = s.pixels, across = s.turned % 2 === 1;
      return { ...s, box: { ...s.box, width: Math.round((across ? height : width) / s.scale), height: Math.round((across ? width : height) / s.scale) } };
    });
  }

  close(): void {
    this.gone ||= 'it was closed';
    this.line.close();
  }
}

/** The box around all screens. */
export function around(boxes: Box[]): Box {
  if (!boxes.length) return { x: 0, y: 0, width: 0, height: 0 };
  const x = Math.min(...boxes.map((b) => b.x)), y = Math.min(...boxes.map((b) => b.y));
  return { x, y, width: Math.max(...boxes.map((b) => b.x + b.width)) - x, height: Math.max(...boxes.map((b) => b.y + b.height)) - y };
}
