import { chmodSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { PermissionId, PermissionInfo } from '../../shared/ipc.ts';
import { APP_NAME } from '../../shared/brand.ts';
import { talkKey, talkKeyName } from '../../shared/talk.ts';
import type { Settings } from '../../shared/settings.ts';
import type { Access } from '../../services/input/driver.ts';
import type { InputController } from '../../services/input/controller.ts';
import type { Keys } from '../talk-key.ts';
import { addExtension, addTo, hasExtension, setGnome } from './extension.ts';
import { Shortcuts, triggerOf } from './shortcuts.ts';

/** What the desktop has already agreed to, so that it does not ask at every start. */
interface Kept { screen?: string; keys?: boolean }

const THINKING_MS = 120_000;
/** A key that no keyboard has. It stands for the one that the desktop tells about. */
const PORTAL_KEY = 9999;
const CUSTOM = '/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/glyphs/';
const MEDIA = 'org.gnome.settings-daemon.plugins.media-keys';

export interface WaylandDeps {
  dir: string;
  input: InputController;
  settings: () => Settings;
  /** The line that starts this app, for the settings of a desktop. */
  command: (arg: string) => string;
  onOpen: () => void;
  /** The window that a question belongs to, brought to the front. */
  over: () => string;
  env?: NodeJS.ProcessEnv;
}

/**
 * A Wayland desktop gives an app nothing by itself. This is about what Glyphs may
 * do there, and asks for it the way each desktop wants it.
 */
export class WaylandAccess {
  private readonly d: WaylandDeps;
  private readonly env: NodeJS.ProcessEnv;
  private kept: Kept = {};
  private access: Access | null = null;
  private shortcuts: Shortcuts | null | undefined;
  private held = false;
  private byHand = false;

  constructor(d: WaylandDeps) {
    this.d = d;
    this.env = d.env ?? process.env;
    try { this.kept = JSON.parse(readFileSync(this.file, 'utf8')) as Kept; } catch { /* nothing yet */ }
  }
  private get file(): string {
    return join(this.d.dir, 'desktop-access.json');
  }
  private keep(more: Kept): void {
    this.kept = { ...this.kept, ...more };
    writeFileSync(this.file, JSON.stringify(this.kept), { mode: 0o600 });
    chmodSync(this.file, 0o600);
  }

  readonly token = { get: (): string => this.kept.screen ?? '', set: (screen: string): void => this.keep({ screen }) };

  private get gnome(): boolean {
    return /GNOME/i.test(this.env.XDG_CURRENT_DESKTOP ?? '');
  }

  async start(): Promise<void> {
    this.access = await this.d.input.access();
    if (this.kept.keys) await this.bind(8000);
  }
  /** Whether the desktop would come up with its question now. */
  get asks(): boolean {
    return this.access?.way === 'asks' && !this.access.ready && !this.kept.screen;
  }
  stop(): void {
    this.shortcuts?.close();
  }

  /** Why nothing works here at all, or null. */
  missing(): string | null {
    return this.access?.way === 'none' ? this.access.why ?? 'This desktop does not allow it.' : null;
  }

  // ---- The key to talk, and the one that brings the panel -------------------------------------

  private open(): Shortcuts | null {
    if (this.shortcuts === undefined) {
      try {
        this.shortcuts = Shortcuts.open((id, down) => {
          if (id === 'talk') this.held = down;
          else if (down) this.d.onOpen();
        });
      } catch { this.shortcuts = null; }
    }
    return this.shortcuts;
  }

  private get key(): string {
    return talkKey(this.d.settings().voice.key, false);
  }

  private async bind(patience: number, over = ''): Promise<boolean> {
    const { shortcut } = this.d.settings();
    return (await this.open()?.bind([
      { id: 'talk', about: `Hold to talk to ${APP_NAME}`, keys: this.key },
      ...(shortcut ? [{ id: 'open', about: `Show ${APP_NAME}`, keys: shortcut }] : []),
    ], patience, over)) ?? false;
  }
  /** Another key was chosen. */
  async changed(): Promise<void> {
    if (this.kept.keys) await (this.open() ? this.bind(THINKING_MS) : this.gnomeKey());
  }

  /** The key counts as held while the desktop says so, or while one of our own windows sees it. */
  keys(own: Keys): Keys {
    return {
      ...own,
      isDown: (k) => (k === PORTAL_KEY ? this.held || own.isDown(own.number(this.key)) : own.isDown(k)),
      number: () => PORTAL_KEY,
      // Other keys are not known here, and the desktop takes care that this is no other shortcut.
      others: [], modifiers: [],
    };
  }

  /** Older GNOME has no such question, but its settings have a list of keys that start something. */
  private async gnomeKey(): Promise<void> {
    const trigger = triggerOf(this.key);
    if (!trigger) throw new Error('Choose another key first, for example F9. This one cannot be used by itself here.');
    await addTo(MEDIA, 'custom-keybindings', CUSTOM);
    const one = `${MEDIA}.custom-keybinding:${CUSTOM}`, words = (s: string): string => `'${s.replace(/[\\']/g, '\\$&')}'`;
    await setGnome(one, 'name', words(`Talk to ${APP_NAME}`));
    await setGnome(one, 'command', words(this.d.command('--talk')));
    await setGnome(one, 'binding', words(trigger));
  }

  // ---- For Settings ------------------------------------------------------------------------------

  async list(): Promise<PermissionInfo[]> {
    this.access = await this.d.input.access();
    const { way, ready, places, why } = this.access ?? { way: 'none' as const, ready: false, places: false, why: undefined };
    const name = talkKeyName(this.key, false), bound = this.shortcuts?.keys.get('talk');
    const list: PermissionInfo[] = [{
      id: 'control', title: 'Seeing and controlling the screen',
      why: why ?? (way === 'open' ? 'To see your screen and use the mouse and the keyboard while a task is running. This desktop offers it to every app.'
        : 'To see your screen and use the mouse and the keyboard while a task is running. Your desktop asks you. Choose all screens there and allow remote interaction.'),
      status: way === 'none' ? 'denied' : way === 'open' ? 'not-needed' : ready || this.kept.screen ? 'granted' : 'unknown',
      ...(way === 'asks' && (this.kept.screen ? { ask: 'Take back' } : !ready && { ask: 'Allow' })),
    }];
    if (this.gnome && way !== 'none' && !places) {
      const there = hasExtension();
      list.push({
        id: 'windows', title: 'Where windows are',
        why: there ? 'The extension is there. Log out and in again, and then GNOME uses it.'
          : `GNOME tells no app where its windows are. With a small extension from ${APP_NAME} it can also read buttons by their names, bring windows to the front, and hide only the private ones. It needs one new login.`,
        status: 'unknown', ...(!there && { ask: 'Add extension' }),
      });
    }
    const portal = this.open() !== null;
    list.push({
      id: 'keyboard', title: 'The key to talk',
      why: portal ? `${bound ? `Your desktop uses ${bound} for it.` : `To hear when you hold ${name}, whatever app is in front.`} You can change it in the settings of your desktop.`
        : this.gnome ? `This GNOME can start talking with ${name}. Press it once to talk and once more when you are done.`
          : `This desktop only takes keys from its own settings. Give one the command “${this.d.command('--talk')}”. Press it once to talk and once more when you are done.`,
      status: this.kept.keys && (bound || this.byHand || !portal) ? 'granted' : portal || this.gnome ? 'unknown' : 'not-needed',
      ...((portal || this.gnome) && !(this.kept.keys && (bound || !portal)) && { ask: 'Allow' }),
    });
    return list;
  }

  /** The user has pressed the button for it. */
  async request(id: PermissionId): Promise<PermissionInfo[]> {
    let problem = '';
    try {
      if (id === 'control' && this.kept.screen) {
        this.token.set('');
        problem = `Taken back. Your desktop asks again before ${APP_NAME} sees the screen.`;
      } else if (id === 'control') problem = (await this.d.input.connect(true)).why ?? '';
      else if (id === 'windows') await addExtension();
      else if (id === 'keyboard') {
        if (this.open()) {
          if (await this.bind(THINKING_MS, this.d.over())) this.keep({ keys: true });
        } else {
          await this.gnomeKey();
          this.byHand = true;
          this.keep({ keys: true });
        }
      }
    } catch (err) {
      problem = (err as Error).message;
    }
    const list = await this.list();
    return problem ? list.map((p) => (p.id === id ? { ...p, why: problem } : p)) : list;
  }
}
