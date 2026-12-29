import { openGlib, quote, type Bus, type Value } from './gdbus.ts';

/**
 * The portals: how a program asks for something that a Wayland desktop only
 * gives with the user's consent. The desktop brings up its own question, and
 * the answer comes later.
 */
const PORTAL = 'org.freedesktop.portal.Desktop', AT = '/org/freedesktop/portal/desktop';
const IFACE = 'org.freedesktop.portal';

export const path = (p: string): string => `objectpath ${quote(p)}`;
/** Options in the notation of GLib. */
export const options = (o: Record<string, string>): string => {
  const list = Object.entries(o);
  return list.length ? `{${list.map(([k, v]) => `${quote(k)}: <${v}>`).join(', ')}}` : '@a{sv} {}';
};
/** A dictionary, as it comes in. */
export const entries = (v: Value | undefined): Record<string, Value> => Object.fromEntries((Array.isArray(v) ? v : []).filter(Array.isArray).map((e) => [String(e[0]), e[1]!]));

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

export class Portal {
  readonly bus: Bus;
  private seq = 0;
  private readonly answers = new Map<string, { code: number; results: Record<string, Value> }>();
  private readonly closed = new Set<string>();

  static open(): Portal | null {
    try {
      const bus = openGlib().session();
      return bus && new Portal(bus);
    } catch {
      return null;
    }
  }

  private constructor(bus: Bus) {
    this.bus = bus;
    bus.hear(`${IFACE}.Request`, 'Response', (_sender, at, v) => {
      const [code, results] = v as [number, Value];
      this.answers.set(at, { code, results: entries(results) });
    });
    bus.hear(`${IFACE}.Session`, 'Closed', (_sender, at) => this.closed.add(at));
    // Tells it which app this is, so that the question can say so. Older ones do not know that yet.
    bus.call(PORTAL, AT, 'org.freedesktop.host.portal.Registry', 'Register', `('glyphs', @a{sv} {})`, () => {}, 2000);
    bus.finish(Date.now() + 2000);
  }

  /** The number that a portal gives about itself, or 0 when there is none. */
  get(portal: string, what = 'version'): number {
    const v = this.bus.ask(PORTAL, AT, 'org.freedesktop.DBus.Properties', 'Get', `('${IFACE}.${portal}', '${what}')`, 5000) as [number] | null;
    return Number(v?.[0] ?? 0);
  }

  token = (): string => `glyphs${process.pid}_${++this.seq}`;

  hasClosed = (session: string): boolean => this.closed.has(session);

  /** Asks for something and waits for the user's answer. `args` come before the options. Null when it was refused. */
  async request(portal: string, method: string, args: string, o: Record<string, string>, patience = 10_000): Promise<Record<string, Value> | null> {
    const t = Date.now(), got = await this.wish(portal, method, args, o, patience);
    if (process.env.GLYPHS_TRACE) console.error('portal:', portal, method, got ? 'yes' : `no (${this.no})`, `after ${Date.now() - t} ms`);
    return got;
  }

  private no = '';
  private async wish(portal: string, method: string, args: string, o: Record<string, string>, patience: number): Promise<Record<string, Value> | null> {
    const token = this.token();
    this.no = 'nobody answered';
    let handle: string | null | undefined;
    this.bus.call(PORTAL, AT, `${IFACE}.${portal}`, method, `(${args}${args ? ', ' : ''}${options({ ...o, handle_token: quote(token) })}${args ? '' : ','})`, (v) => { handle = v ? String((v as [string])[0]) : null; }, 10_000);
    for (const end = Date.now() + patience; Date.now() < end; await sleep(8)) {
      this.bus.poll();
      if (handle === null) { this.no = 'refused at once'; return null; }
      const answer = handle && this.answers.get(handle);
      if (!answer) continue;
      this.answers.delete(handle!);
      this.no = `code ${answer.code}`;
      return answer.code === 0 ? answer.results : null;
    }
    if (handle) this.bus.call(PORTAL, handle, `${IFACE}.Request`, 'Close', '', () => {});
    return null;
  }

  /** Something small that needs no answer from the user. */
  send(portal: string, method: string, args: string, done: (ok: boolean) => void = () => {}): void {
    this.bus.call(PORTAL, AT, `${IFACE}.${portal}`, method, args, (v) => done(v !== null), 2000);
  }

  /**
   * The same, and waits until it has arrived. The portal works on several calls at once, so a
   * second one that is sent before that may overtake the first: a key would go up before it goes down.
   */
  tell(portal: string, method: string, args: string): boolean {
    return this.bus.ask(PORTAL, AT, `${IFACE}.${portal}`, method, args, 2000) !== null;
  }

  file(portal: string, method: string, args: string): number | null {
    return this.bus.file(PORTAL, AT, `${IFACE}.${portal}`, method, args);
  }

  close(session: string): void {
    this.bus.call(PORTAL, session, `${IFACE}.Session`, 'Close', '', () => {});
    this.bus.finish(Date.now() + 500);
  }
}
