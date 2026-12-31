import { nativeTheme, systemPreferences } from 'electron';
import type { Lesson, Settings } from '../shared/settings.ts';
import { clock, type AppState } from '../shared/state.ts';
import { RustPart } from '../services/native/rust.ts';
import { letForward } from './rust-panel.ts';

interface Options {
  state: () => AppState;
  settings: () => Settings;
  /** The same calls the page makes, with the same limits. */
  call: (channel: string, args: unknown[]) => Promise<unknown>;
  onLesson: (lesson: Lesson) => void;
  /** It does not work here, so the page has to open. */
  onEnd: (section?: string) => void;
}

/** Only what the settings show. The times are written the way the system writes them. */
export function forSettings(s: AppState, now = Date.now()): object {
  const { until, ...claude } = s.claude, { checked, ...update } = s.update;
  return {
    claude: { ...claude, limited: until > now ? clock(until, now) : '' }, local: s.local, speaker: s.speaker,
    update: { ...update, when: checked ? clock(checked, now) : '' }, installed: s.installed,
  };
}

/** These change while the window is open. */
const LISTS = { memory: 'memory:list', timers: 'timers:list', permissions: 'permissions:list', displays: 'displays:list' };

/** The settings on Windows (rust/panel/src/settings_window.rs). Closed, there is nothing of them left in memory. */
export class RustSettings {
  isOpen = false;
  private readonly part: RustPart;
  private readonly d: Options;
  private section: string | undefined;
  private told = '';
  private due: NodeJS.Immediate | null = null;

  constructor(path: string | string[], d: Options) {
    this.d = d;
    this.part = new RustPart(path, {
      args: ['settings', process.execPath],
      onEvent: (e) => this.hear(e),
      onGone: () => {
        if (!this.isOpen) return;
        this.isOpen = false;
        this.show(this.section);
      },
    });
  }

  show(section?: string): void {
    if (this.part.broken) return this.d.onEnd(section);
    if (section) this.section = section;
    if (this.isOpen) {
      if (section) this.tell('go', { section });
      return this.front();
    }
    this.isOpen = true;
    this.told = '';
    this.look();
    this.settings();
    this.send();
    if (section) this.tell('go', { section });
    this.load(true);
    this.front();
  }

  private front(): void {
    void this.part.open().then(() => {
      letForward(this.part.pid);
      this.tell('front');
    }, () => {});
  }

  /** What goes wrong is told by the end of the program. */
  private tell(t: string, o: object = {}): void {
    if (this.isOpen) void this.part.ask(t, o).catch(() => {});
  }

  private load(all = false): void {
    for (const [name, channel] of Object.entries({ ...LISTS, ...(all && { mics: 'voice:inputs' }) })) {
      this.d.call(channel, []).then((list) => this.tell('set', { lists: { [name]: list ?? [] } }), (err: Error) => console.error('settings:', err.message));
    }
  }

  private hear(e: { t: string; what?: unknown; with?: unknown }): void {
    if (e.t === 'focus') return this.load();
    if (e.t === 'closed') return this.close();
    if (e.t !== 'do') return;
    const what = String(e.what), args = Array.isArray(e.with) ? e.with as unknown[] : [];
    if (what === 'lesson') {
      const { when, then } = (args[0] ?? {}) as Partial<Lesson>;
      return this.d.onLesson({ when: String(when ?? ''), then: String(then ?? '') });
    }
    this.d.call(what, args).then(() => {
      if (/^(memory|timers|permissions):/.test(what)) this.load();
    }, (err: Error) => console.error('settings:', err.message));
  }

  /** Many things change at once, so it hears about them together. */
  state(): void {
    if (this.isOpen) this.due ??= setImmediate(() => this.send());
  }

  private send(): void {
    if (this.due) clearImmediate(this.due);
    this.due = null;
    const state = forSettings(this.d.state()), now = JSON.stringify(state);
    if (now === this.told) return;
    this.told = now;
    this.tell('set', { state });
  }

  settings(): void {
    this.tell('set', { settings: this.d.settings() });
  }

  look(): void {
    const { motion } = this.d.settings();
    this.tell('look', {
      dark: nativeTheme.shouldUseDarkColors,
      still: motion === 'off' || (motion === 'system' && systemPreferences.getAnimationSettings().prefersReducedMotion),
      solid: nativeTheme.prefersReducedTransparency || nativeTheme.shouldUseHighContrastColors,
    });
  }

  close(): void {
    this.isOpen = false;
    this.section = undefined;
    this.part.end();
  }

  /** For the app's own tests: "names", "use", "type", "section", "say", "picture", "close". */
  ask<T>(act: string, what = ''): Promise<T> {
    return this.part.ask<T>('test', { do: act, what });
  }
}
