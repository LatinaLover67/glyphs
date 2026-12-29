import { quote, type Value } from '../../services/native/gdbus.ts';
import { path, Portal } from '../../services/native/portal.ts';

/** A name of a key as this app writes it, in the words of the portal: https://specifications.freedesktop.org/shortcuts-spec. */
export function triggerOf(keys: string): string | null {
  const parts = keys.split('+'), key = parts.pop()!;
  const mods = parts.map((m) => ({ CommandOrControl: 'CTRL', Control: 'CTRL', Alt: 'ALT', Shift: 'SHIFT', Meta: 'LOGO', Super: 'LOGO' })[m]);
  // One that is only held together with others, such as the right Ctrl, cannot be a shortcut by itself there.
  if (mods.some((m) => !m) || /^(?:Control|Alt|Shift|Meta)(?:Left|Right)$/.test(key)) return null;
  const name = { Space: 'space', ScrollLock: 'Scroll_Lock', PageUp: 'Prior', PageDown: 'Next', Enter: 'Return' }[key] ?? (key.length === 1 ? key.toLowerCase() : key);
  return [...mods, name].join('+');
}

export interface Shortcut { id: string; about: string; keys: string }

/**
 * Keys that work in every app, on Wayland. The desktop shows the user which ones
 * Glyphs wants, and only tells about those: when they go down and when they are
 * let go.
 */
export class Shortcuts {
  private readonly portal: Portal;
  private readonly on: (id: string, down: boolean) => void;
  private session = '';
  private timer: NodeJS.Timeout | undefined;
  /** What the desktop calls the keys that the user agreed to. */
  readonly keys = new Map<string, string>();

  static open(on: (id: string, down: boolean) => void): Shortcuts | null {
    const portal = Portal.open();
    return portal && portal.get('GlobalShortcuts') > 0 ? new Shortcuts(portal, on) : null;
  }

  private constructor(portal: Portal, on: (id: string, down: boolean) => void) {
    this.portal = portal;
    this.on = on;
    for (const [signal, down] of [['Activated', true], ['Deactivated', false]] as const) {
      portal.bus.hear('org.freedesktop.portal.GlobalShortcuts', signal, (_sender, _path, v) => {
        const [session, id] = v as [string, string];
        if (session === this.session) this.on(id, down);
      });
    }
  }

  /** The user is only asked about those that the desktop does not know yet. */
  async bind(wanted: Shortcut[], patience: number, over = ''): Promise<boolean> {
    if (this.session) this.portal.close(this.session);
    this.session = '';
    this.timer ??= setInterval(() => this.portal.bus.poll(), 16);
    const made = await this.portal.request('GlobalShortcuts', 'CreateSession', '', { session_handle_token: quote(this.portal.token()) });
    this.session = String(made?.session_handle ?? '');
    if (!this.session) return false;
    const list = wanted.map(({ id, about, keys }) => {
      const trigger = triggerOf(keys);
      return `(${quote(id)}, {'description': <${quote(about)}>${trigger ? `, 'preferred_trigger': <${quote(trigger)}>` : ''}})`;
    });
    const bound = await this.portal.request('GlobalShortcuts', 'BindShortcuts', `${path(this.session)}, [${list.join(', ')}], ${quote(over)}`, {}, patience);
    this.keys.clear();
    for (const [id, more] of (bound?.shortcuts ?? []) as [string, [string, Value][]][]) this.keys.set(id, String(more.find(([k]) => k === 'trigger_description')?.[1] ?? ''));
    return this.keys.size > 0;
  }

  close(): void {
    clearInterval(this.timer);
    if (this.session) this.portal.close(this.session);
    this.session = '';
  }
}
