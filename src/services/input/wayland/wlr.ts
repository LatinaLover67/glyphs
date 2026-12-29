import type { Granted, MouseButton, Point, ScreenSource } from '../driver.ts';
import { libc, shared } from '../../native/socket.ts';
import { around, type Thing, type Wayland } from '../../native/wayland.ts';
import type { Ears } from './ears.ts';
import type { Hands } from './hands.ts';
import { IdleNotice } from './idle.ts';
import { BUTTONS, CODES, Keymap, MASKS } from './keyboard.ts';

/**
 * Sway, Hyprland, labwc, river, Wayfire, niri and others offer a mouse, a
 * keyboard and pictures of the screen to every program in the session, and also
 * say when somebody was there. Nothing is asked first, so there is no question.
 */
export class WlrHands implements Hands {
  private readonly wl: Wayland;
  private readonly ears: Ears;
  private readonly pointer: Thing;
  private readonly keyboard: Thing;
  private readonly keys = new Keymap();
  private held = 0;
  private readonly idle: IdleNotice;
  private cursors = false;
  readonly ready = true;
  readonly sure = true;

  static able = (wl: Wayland): boolean => ['zwlr_virtual_pointer_manager_v1', 'zwp_virtual_keyboard_manager_v1'].every((k) => wl.offers.has(k));
  constructor(wl: Wayland, ears: Ears) {
    this.wl = wl;
    this.ears = ears;
    this.idle = new IdleNotice(wl, ears, true);
    this.pointer = wl.make('zwlr_virtual_pointer_v1');
    wl.ask(wl.bind('zwlr_virtual_pointer_manager_v1', 1)!, 'create_virtual_pointer', wl.seat(), this.pointer);
    this.keyboard = wl.make('zwp_virtual_keyboard_v1');
    wl.ask(wl.bind('zwp_virtual_keyboard_manager_v1', 1)!, 'create_virtual_keyboard', wl.seat(), this.keyboard);
    this.handOut();
  }

  async connect(): Promise<Granted> {
    return { ok: true };
  }
  screen(): ScreenSource {
    return { streams: [] };
  }

  private handOut(): void {
    const text = Buffer.from(`${this.keys.text()}\0`), memory = shared(text.length);
    libc().into(memory.at, text, text.length);
    this.wl.ask(this.keyboard, 'keymap', 1 /* XKB */, memory.fd, text.length);
    memory.free();
  }

  /** Does something, and notes when the desktop has seen it. */
  private act(run: (time: number) => void, to?: Point): void {
    // What the user did until now has to be read first, or it would be taken for our own.
    if (!this.ears.busy) this.wl.pump(0);
    this.ears.acting(to);
    run(Math.trunc(performance.now()) >>> 0);
    const back = this.wl.make('wl_callback', { done: () => this.ears.done() });
    this.wl.ask({ id: 1, kind: 'wl_display', on: {} }, 'sync', back);
    this.idle.noise();
  }

  moveTo(p: Point): void {
    const all = around(this.wl.screens().map((s) => s.box));
    this.act((t) => {
      this.wl.ask(this.pointer, 'motion_absolute', t, Math.max(0, Math.round(p.x - all.x)), Math.max(0, Math.round(p.y - all.y)), all.width, all.height);
      this.wl.ask(this.pointer, 'frame');
    }, p);
  }

  button(button: MouseButton, down: boolean): void {
    this.act((t) => {
      this.wl.ask(this.pointer, 'button', t, BUTTONS[button], down ? 1 : 0);
      this.wl.ask(this.pointer, 'frame');
    });
  }

  wheel(dx: number, dy: number): void {
    this.act((t) => {
      for (const [axis, n] of [[0, dy], [1, dx]] as const) {
        if (!n) continue;
        this.wl.ask(this.pointer, 'axis_source', 0 /* a wheel */);
        this.wl.ask(this.pointer, 'axis_discrete', t, axis, n * 15, n);
        this.wl.ask(this.pointer, 'frame');
      }
    });
  }

  key(code: number, down: boolean): void {
    const mask = Object.entries(CODES).find(([, c]) => c === code)?.[0];
    this.act((t) => {
      this.wl.ask(this.keyboard, 'key', t, code, down ? 1 : 0);
      if (mask && MASKS[mask]) {
        this.held = down ? this.held | MASKS[mask]! : this.held & ~MASKS[mask]!;
        this.wl.ask(this.keyboard, 'modifiers', this.held, 0, 0, 0);
      }
    });
  }

  sign(ch: string, down: boolean): void {
    const { code, shifted, fresh } = this.keys.find(ch);
    if (fresh) this.handOut();
    if (shifted && down) this.key(CODES.shift!, true);
    this.key(code, down);
    if (shifted && !down) this.key(CODES.shift!, false);
  }

  character(ch: string): void {
    const { code, shifted, fresh } = this.keys.find(ch);
    if (fresh) this.handOut();
    if (shifted) this.key(CODES.shift!, true);
    this.key(code, true);
    this.key(code, false);
    if (shifted) this.key(CODES.shift!, false);
  }

  can(): boolean {
    return true;
  }

  get heard(): number {
    return this.idle.heard;
  }
  get unsure(): boolean {
    return this.idle.unsure || this.ears.wondering;
  }
  pump(ms: number): void {
    this.wl.pump(ms);
    this.idle.pump();
  }
  listen(on: boolean): void {
    if (!on) return this.idle.stop();
    this.watchPointer();
    this.idle.start();
  }

  /** Newer desktops tell where the pointer is, as a part of taking pictures of it. */
  private watchPointer(): void {
    if (this.cursors) return;
    this.cursors = true;
    const manager = this.wl.bind('ext_image_copy_capture_manager_v1', 1), sources = this.wl.bind('ext_output_image_capture_source_manager_v1', 1);
    if (!manager || !sources) return;
    const mouse = this.wl.make('wl_pointer');
    this.wl.ask(this.wl.seat(), 'get_pointer', mouse);
    for (const s of this.wl.screens()) {
      const source = this.wl.make('ext_image_capture_source_v1');
      this.wl.ask(sources, 'create_source', source, s.output);
      this.wl.ask(manager, 'create_pointer_cursor_session', this.wl.make('ext_image_copy_capture_cursor_session_v1', {
        position: (x: number, y: number) => this.ears.at({ x: s.box.x + (x / s.pixels.width) * s.box.width, y: s.box.y + (y / s.pixels.height) * s.box.height }, true),
      }), source, mouse);
    }
  }

  rest(): void { /* nothing was lent */ }
}
