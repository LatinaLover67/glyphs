import { systemPreferences, type Display } from 'electron';
import type { Settings } from '../shared/settings.ts';
import type { OverlayEvent } from '../shared/state.ts';
import type { OverlayPort } from '../services/agent/ports.ts';
import { RustPart } from '../services/native/rust.ts';
import type { Desktop } from './desktop.ts';
import { onDisplay, type Overlays } from './windows.ts';

/** After this long without anything to show there is nothing of it left in memory. */
const LINGER_MS = 20_000;

/** The agent's cursor and its drawings on Windows (rust/panel/src/over.rs). Where that does not work, the pages do it. */
export class RustOverlays implements OverlayPort {
  readonly able = true;
  private readonly part: RustPart;
  private readonly page: () => Overlays;
  private readonly settings: () => Settings;
  private readonly desktop: Desktop;
  private pages: Overlays | null = null;
  private mode: Extract<OverlayEvent, { t: 'mode' }>['mode'] = 'off';
  private drawings = false;
  private closing: NodeJS.Timeout | undefined;

  constructor(path: string | string[], settings: () => Settings, desktop: Desktop, page: () => Overlays) {
    this.part = new RustPart(path, { args: ['draw'], onGone: () => {} });
    this.settings = settings;
    this.desktop = desktop;
    this.page = page;
  }

  /** Every window of ours there is, which are only pages. */
  get all(): Overlays['all'] {
    return this.pages?.all ?? [];
  }

  private place(d: Display): object {
    return { id: d.id, ...this.desktop.rectToNative(d.bounds), scale: d.scaleFactor };
  }

  private ask(event: object, was?: OverlayEvent): void {
    void this.part.ask('over', { event }).catch((err: Error) => {
      if (this.part.broken) return void (was && this.fall().send(was));
      console.error('draw:', err.message);
    });
  }

  private fall(): Overlays {
    return this.pages ??= this.page();
  }

  private style(): object {
    const s = this.settings();
    return { t: 'style', ink: s.cursorInk || s.ink, still: s.motion === 'off' || (s.motion === 'system' && systemPreferences.getAnimationSettings().prefersReducedMotion) };
  }

  protect(on: boolean): void {
    if (this.pages) return this.pages.protect(on);
    if (!this.part.runs) return;
    this.part.ask<boolean>('protect', { on }).then((done) => {
      // Whoever records the screen would see it, and the user was promised otherwise.
      if (on && !done) this.part.giveUp('it could not be kept out of recordings');
    }, () => {});
  }

  send(event: OverlayEvent): void {
    if (this.part.broken) return this.fall().send(event);
    if (event.t === 'draw' && !event.shapes.length) event = { t: 'clear' };
    if (event.t === 'mode') this.mode = event.mode;
    if (event.t === 'draw' || event.t === 'clear') this.drawings = event.t === 'draw';
    clearTimeout(this.closing);
    this.closing = setTimeout(() => {
      if (this.mode === 'off' && !this.drawings) this.part.end();
    }, LINGER_MS).unref();

    const [local, display] = onDisplay(event, this.desktop);
    if (!this.part.runs) {
      // There is nothing to change as long as there is nothing to see.
      if (!display) return;
      void this.part.open().catch(() => {});
      this.protect(!this.settings().privacy.visibleInRecordings);
      this.ask(this.style());
      if (this.mode !== 'off') this.ask({ t: 'mode', mode: this.mode });
    }
    this.ask(event.t === 'style' ? this.style() : { ...local, ...(display && { on: this.place(display) }) }, event);
  }

  dispose(): void {
    clearTimeout(this.closing);
    this.part.end();
  }
}
