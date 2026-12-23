import { connect } from 'node:net';
import type { Settings } from '../shared/settings.ts';
import type { AppState } from '../shared/state.ts';
import { TALK_KEY } from '../shared/talk.ts';

/** The installer starts Glyphs with this, and with the name of the line it listens on. */
export const SETUP = '--setup=';

/** Where the installer listens. Only a name the installer gives, so it can be nothing on another computer. */
export function installerIn(argv: readonly string[], prefix = '\\\\.\\pipe\\'): string | null {
  const name = argv.find((a) => a.startsWith(SETUP))?.slice(SETUP.length) ?? '';
  return /^Glyphs\.Setup\.[0-9a-f]{32}$/.test(name) ? prefix + name : null;
}

export interface SetupDeps {
  state: () => Pick<AppState, 'claude' | 'local'>;
  settings: () => Settings;
  set: (patch: unknown) => void;
  connect: () => void;
  cancel: () => void;
  getVoice: () => void;
  open: () => void;
  /** The installer is gone, or was never there. */
  onEnd: () => void;
}

const line = (...parts: (string | number)[]): string => `${parts.map((p) => String(p).replace(/[\t\r\n]+/g, ' ')).join('\t')}\n`;

/**
 * Glyphs while the installer's window sets it up. The installer shows the steps;
 * what they do is done here, by the same parts that Settings uses. It is told how
 * Claude and the voice are coming along, and may ask for the few things below and
 * for nothing else. Neither side ever sees a password: that stays in the browser.
 */
export class Setup {
  private readonly d: SetupDeps;
  private readonly socket;
  private told = '';
  private rest = '';

  constructor(path: string, deps: SetupDeps) {
    this.d = deps;
    this.socket = connect(path);
    this.socket.setEncoding('utf8');
    this.socket.on('connect', () => {
      const { ink, voice } = deps.settings();
      this.socket.write(line('look', ink, voice.key));
      this.tell();
    });
    this.socket.on('data', (text: string) => {
      const lines = (this.rest + text).split('\n');
      this.rest = lines.pop()!.slice(0, 200);
      for (const l of lines) this.hear(l.trim());
    });
    this.socket.on('error', () => { /* 'close' follows */ });
    this.socket.once('close', () => deps.onEnd());
  }

  /** To be called whenever the state may have changed. */
  tell(): void {
    if (this.socket.readyState !== 'open') return;
    const { claude: c, local: v } = this.d.state();
    const now = line('claude', c.status, c.done, c.total, c.plan, c.error) + line('voice', v.status, v.done, v.total, v.error);
    if (now !== this.told) this.socket.write(this.told = now);
  }

  end(): void {
    this.socket.destroy();
  }

  private hear(said: string): void {
    const [what, value = ''] = said.split(' ');
    switch (what) {
      // One choice for both: the cursor goes along with the accent.
      case 'ink': return void (/^#[0-9a-f]{6}$/i.test(value) && this.d.set({ ink: value, cursorInk: '' }));
      case 'key': return void (TALK_KEY.test(value) && this.d.set({ voice: { key: value } }));
      case 'connect': return this.d.connect();
      case 'cancel': return this.d.cancel();
      case 'voice': return this.d.getVoice();
      case 'open': return this.d.open();
    }
  }
}
