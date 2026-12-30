import type { BrowserWindow } from 'electron';
import { existsSync } from 'node:fs';
import type { Pushes } from '../shared/ipc.ts';
import type { Undo } from '../services/input/controller.ts';
import type { Point } from '../services/input/driver.ts';
import type { Rect } from '../services/input/protocol.ts';
import { RustPanel, type PanelHooks } from './rust-panel.ts';
import type { PanelWindow } from './windows.ts';

interface Options extends Omit<PanelHooks, 'onEnd'> {
  /** The panel in Rust, where there is one. */
  program?: string;
  /** The panel as a page: everywhere else, and wherever that program does not work. */
  page: () => PanelWindow;
}

/** The floating assistant, whichever way it is drawn. */
export class Panel {
  private view: PanelWindow | RustPanel;
  private readonly d: Options;
  private ok: () => void = () => {};
  /** It can be shown now. */
  readonly ready: Promise<void> = new Promise((r) => { this.ok = r; });
  /** It came or went, however that happened. */
  onVisible: () => void = () => {};
  onFront: (() => void) | null = null;

  constructor(d: Options) {
    this.d = d;
    this.view = d.program && process.platform === 'win32' && process.env.GLYPHS_PANEL !== 'page' && existsSync(d.program)
      ? new RustPanel(d.program, { ...d, onEnd: (why) => this.fall(why) })
      : d.page();
    this.follow();
  }

  private follow(): void {
    const { view } = this;
    view.onVisible = () => this.onVisible();
    if (!(view instanceof RustPanel)) view.onFront = () => this.onFront?.();
    void view.ready.then(() => { if (view === this.view) this.ok(); });
  }

  /** What it showed is kept by the app, so the page takes over where the program left. */
  private fall(why: string): void {
    console.error(`panel: ${why}. The page takes over.`);
    // One that gives up while it is being started has not been put in place yet.
    setImmediate(() => {
      const { visible } = this.view, page = this.d.page();
      this.view = page;
      this.follow();
      this.d.onGlass(page.hasGlass);
      if (visible) void page.ready.then(() => page.show(false));
    });
  }

  /** Null while the program in Rust draws it. */
  get page(): BrowserWindow | null {
    return this.view instanceof RustPanel ? null : this.view.win;
  }
  get program(): RustPanel | null {
    return this.view instanceof RustPanel ? this.view : null;
  }
  get pid(): number | undefined {
    return this.program?.pid;
  }
  get visible(): boolean {
    return this.view.visible;
  }
  get focused(): boolean {
    return this.view.focused;
  }
  get hasGlass(): boolean {
    return this.view.hasGlass;
  }
  get rects(): Rect[] {
    return this.view.rects;
  }

  push<K extends keyof Pushes>(channel: K, value: Pushes[K]): void {
    const { program, page } = this;
    if (page) {
      if (!page.isDestroyed()) page.webContents.send(channel, value);
    } else if (channel === 'state') program!.state();
    else if (channel === 'settings') program!.look();
    else if (channel === 'level') program!.level(value as number);
  }

  /** Light or dark, and what the system says about movement and glass. */
  look(): void {
    this.program?.look();
  }

  show(focus: boolean): void {
    this.view.show(focus);
  }
  hide(): void {
    this.view.hide();
  }
  stepAside(points: Point[]): Promise<Undo> {
    return this.view.stepAside(points);
  }
  protect(on: boolean): void {
    if (this.view instanceof RustPanel) this.view.protect(on);
    else this.view.win.setContentProtection(on);
  }
  stop(): void {
    this.program?.stop();
  }

  // ---- What only the page needs from outside. The program does it by itself. -------------
  private get window(): PanelWindow | null {
    return this.view instanceof RustPanel ? null : this.view;
  }
  setLayout(...a: Parameters<PanelWindow['setLayout']>): void {
    this.window?.setLayout(...a);
  }
  setFocusable(on: boolean): void {
    this.window?.setFocusable(on);
  }
  /** The keyboard writes into it. */
  front(): void {
    this.window?.win.focus();
  }
  grab(): void {
    this.window?.grab();
  }
  drag(dx: number, dy: number): void {
    this.window?.drag(dx, dy);
  }
  drop(): void {
    this.window?.drop();
  }
  move(dx: number, dy: number): void {
    if (this.program) void this.program.ask('move', String(dx), String(dy));
    else this.window!.move(dx, dy);
  }
  lift(): Promise<() => void> {
    return this.window?.lift() ?? Promise.resolve(() => {});
  }
}

