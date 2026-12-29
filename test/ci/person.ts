/** Somebody at the desk of a Wayland desktop, for tests: input that does not come from Glyphs. */
import { openGlib, type Bus } from '../../src/services/native/gdbus.ts';
import { SPEECH, Wayland } from '../../src/services/native/wayland.ts';
import { Ears } from '../../src/services/input/wayland/ears.ts';
import { WlrHands } from '../../src/services/input/wayland/wlr.ts';
import { CODES } from '../../src/services/input/wayland/keyboard.ts';

export interface WaylandPerson {
  /** Moves the mouse by this much. */
  move(dx: number, dy: number): void;
  tap(...keys: string[]): void;
  click(): void;
  scroll?(): void;
}

/** The keys that say yes to the question of each desktop. Here only computers without anybody at them are asked. */
export const ALLOW: Record<string, string[]> = { gnome: ['tab', 'tab', 'space', 'tab', 'tab', 'tab', 'enter'], kde: ['enter'] };

const sleep = (ms: number): void => { Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms); };

/** GNOME's own remote control, which it only offers inside of the session. */
function gnome(bus: Bus): WaylandPerson {
  const M = 'org.gnome.Mutter.RemoteDesktop', S = `${M}.Session`;
  const at = (bus.ask(M, '/org/gnome/Mutter/RemoteDesktop', M, 'CreateSession', '', 4000) as [string] | null)?.[0];
  if (!at) throw new Error('GNOME gives no person.');
  if (bus.ask(M, at, S, 'Start', '', 4000) === null) console.log('GNOME does not start the person');
  const say = (method: string, args: string): void => { if (bus.ask(M, at, S, method, args, 2000) === null) console.log(`GNOME refuses ${method}${args}`); };
  return {
    move: (dx, dy) => say('NotifyPointerMotionRelative', `(${dx.toFixed(1)}, ${dy.toFixed(1)})`),
    tap: (...keys) => { for (const down of [true, false]) for (const k of keys) { say('NotifyKeyboardKeycode', `(uint32 ${CODES[k]}, ${down})`); sleep(15); } },
    click: () => { for (const down of [true, false]) { say('NotifyPointerButton', `(272, ${down})`); sleep(15); } },
  };
}

/** The one KDE has for tests. */
function kde(wl: Wayland): WaylandPerson {
  const none = (n: number): [string, string][] => Array.from({ length: n }, (_, i) => [`unused_${i}`, '']);
  SPEECH.org_kde_kwin_fake_input = { asks: [['authenticate', 'ss'], ['pointer_motion', 'ff'], ['button', 'uu'], ['axis', 'uf'], ...none(6), ['keyboard_key', 'uu']], tells: [] };
  const fake = wl.bind('org_kde_kwin_fake_input', 4)!;
  const say = (name: string, ...args: (string | number)[]): void => { wl.ask(fake, name, ...args); wl.roundtrip(500); };
  say('authenticate', 'Test', 'Test');
  return {
    move: (dx, dy) => say('pointer_motion', dx, dy),
    scroll: () => { for (let i = 0; i < 5; i++) say('axis', 0, 15); },
    tap: (...keys) => { for (const down of [1, 0]) for (const k of keys) { say('keyboard_key', CODES[k]!, down); sleep(15); } },
    click: () => { for (const down of [1, 0]) { say('button', 272, down); sleep(15); } },
  };
}

export function waylandPerson(): WaylandPerson {
  const desk = process.env.DESK;
  if (desk === 'gnome') return gnome(openGlib().session()!);
  const wl = Wayland.open()!;
  if (desk === 'kde') return kde(wl);
  const hands = new WlrHands(wl, new Ears());
  let at = { x: 900, y: 500 };
  return {
    move: (dx, dy) => { at = { x: at.x + dx, y: at.y + dy }; hands.moveTo(at); wl.roundtrip(500); },
    tap: (...keys) => { for (const down of [true, false]) for (const k of keys) { hands.key(CODES[k]!, down); wl.roundtrip(500); sleep(15); } },
    click: () => { for (const down of [true, false]) { hands.button('left', down); wl.roundtrip(500); sleep(15); } },
  };
}
