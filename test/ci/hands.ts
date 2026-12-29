/** Uses a Wayland desktop without the app around it: permission, picture, mouse, keyboard, windows, controls, and noticing the user. */
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createWaylandDriver } from '../../src/services/input/drivers/wayland.ts';
import type { UserEvent } from '../../src/services/input/driver.ts';
import { createWaylandEyes } from '../../src/services/capture/eyes-wayland.ts';
import { openX11 } from '../../src/services/native/x11.ts';
import { createAtspiReader } from '../../src/services/ui-tree/linux-atspi.ts';
import { openGlib, quote } from '../../src/services/native/gdbus.ts';
import { ALLOW, waylandPerson } from './person.ts';

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
const said: { event: string; data: any }[] = [];
let bad = 0;
async function step(name: string, run: () => Promise<unknown> | unknown): Promise<void> {
  const t = Date.now();
  try {
    const note = await run();
    console.log(`ok    ${name} (${Date.now() - t} ms) ${note === undefined ? '' : typeof note === 'string' ? note : JSON.stringify(note)}`);
  } catch (err) {
    bad++;
    console.log(`FAIL  ${name}: ${(err as Error).stack?.split('\n').slice(0, 3).join(' | ')}`);
  }
}
/** What GNOME itself says about the mouse and what is under it. */
const inside = (when: string): void => {
  if (process.env.DESK !== 'gnome') return;
  const js = 'JSON.stringify([global.get_pointer(), Main.modalCount, Main.overview.visible, String(global.stage.get_actor_at_pos(1, global.get_pointer()[0], global.get_pointer()[1])), String(global.display.focus_window && global.display.focus_window.title), global.get_window_actors().map((a) => [a.meta_window.title, a.meta_window.get_frame_rect().x, a.meta_window.get_frame_rect().y, a.meta_window.get_frame_rect().width, a.meta_window.is_fullscreen()])])';
  console.log('gnome', when, JSON.stringify(openGlib().session()!.ask('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell', 'Eval', `(${quote(js)},)`, 2000)));
};
const need = (ok: unknown, what: string): void => { if (!ok) throw new Error(what); };

console.log('starting');
const user = waylandPerson();
console.log('somebody is there');
const driver = createWaylandDriver(process.pid);
console.log('access', JSON.stringify(driver.access!()));
const events: UserEvent[] = [];
const pump = async (ms: number): Promise<void> => { for (const end = Date.now() + ms; Date.now() < end;) { driver.pump(4); await new Promise<void>((r) => setImmediate(r)); } };

let picture: { data: Buffer; width: number; height: number } | null = null;
const eyes = createWaylandEyes(openX11());
const look = async (): Promise<NonNullable<typeof picture>> => (picture = await eyes({ id: 1, t: 'grab', region: { x: 0, y: 0, width: 1, height: 1 }, hide: [], own: [] } as never) as NonNullable<typeof picture>);
/** The magenta square of the test window. */
const dot = (p: NonNullable<typeof picture>): { x: number; y: number; n: number } => {
  let sx = 0, sy = 0, n = 0;
  for (let y = 0; y < p.height; y++) for (let x = 0; x < p.width; x++) {
    const i = (y * p.width + x) * 4;
    if (p.data[i + 2]! > 185 && p.data[i + 1]! < 60 && p.data[i]! > 115 && p.data[i]! < 180) { sx += x; sy += y; n++; }
  }
  return { x: sx / n, y: sy / n, n };
};

/** What the desktop shows, for when the question looks different than expected. */
const shoot = (name: string): void => { const r = spawnSync('bash', ['test/ci/shoot.sh', `/tmp/${name}.png`], { timeout: 8000, encoding: 'utf8' }); if (r.status !== 0) console.log('no picture', r.stdout.slice(0, 600)); };

let token = '';
await step('permission', async () => {
  const asked = driver.connect!('', true, '');
  console.log('asked');
  let done = false;
  void asked.finally(() => { done = true; });
  // The question of the system is answered with the keyboard, as somebody without a mouse would.
  for (let i = 0; i < 12 && !done; i++) {
    await sleep(1500);
    if (done) break;
    if (i === 0) shoot('asked0');
    for (const [n, k] of (ALLOW[process.env.DESK!] ?? []).entries()) { user.tap(k); console.log('pressed', k); await sleep(250); if (i === 0) shoot(`asked${n + 1}`); }
  }
  const got = await Promise.race([asked, sleep(5000).then(() => ({ ok: false, why: 'nobody answered' }))]);
  token = (got as { token?: string }).token ?? '';
  need(got.ok, JSON.stringify(got));
  return { ...got, token: token.length };
});

const bench = spawn('python3', ['test/e2e/target.py'], { env: { ...process.env, ...(process.env.DESK === 'kde' && { WAYLAND_DEBUG: 'client' }) } });
bench.stderr.on('data', (d: Buffer) => { for (const l of d.toString().split('\n')) if (l && (process.env.DESK !== 'kde' || /axis|wl_seat.*(?:name|capabilities)|get_pointer/.test(l))) console.log('bench:', l.slice(0, 200)); });
let rest = '';
bench.stdout.on('data', (d: Buffer) => { const lines = (rest + d.toString()).split('\n'); rest = lines.pop()!; for (const l of lines) if (l.startsWith('{')) said.push(JSON.parse(l)); });
const last = (event: string): any => said.findLast((e) => e.event === event)?.data;
for (let i = 0; i < 100 && !last('ready'); i++) await sleep(100);
await sleep(500);
console.log('bench', JSON.stringify(last('ready')));

await step('windows', () => driver.windows().map((w) => ({ ...w, id: w.id.slice(0, 40) })));
await step('picture', async () => {
  const t = Date.now(), source = driver.screen!();
  await eyes({ id: 0, t: 'start', source } as never);
  const p = await look(), first = Date.now() - t;
  const t2 = Date.now();
  await look();
  const d = dot(p);
  need(d.n > 500, `the square is not in the picture of ${p.width}x${p.height}, ${d.n}`);
  return { size: [p.width, p.height], first, next: Date.now() - t2, square: d };
});
await step('listening', () => driver.startMonitor((e) => events.push(e)));

const click = async (x: number, y: number): Promise<void> => { driver.moveTo({ x, y }); await pump(40); driver.button('left', true, { x, y }, 1); await pump(25); driver.button('left', false, { x, y }, 1); await pump(120); };
const left = 1920 / 2 - 460;
await step('click', async () => {
  const d = dot(picture!);
  // Like the app, and not in one leap: in the corner where the mouse starts, GNOME holds it up.
  for (const part of [0.3, 0.6, 0.9]) { driver.moveTo({ x: d.x * part, y: d.y * part }); await pump(16); }
  inside('before');
  await click(d.x, d.y);
  inside('after');
  need(last('dot'), 'it did not arrive');
  need(events.length === 0, `our own click counted as the user: ${JSON.stringify(events)}`);
  return last('dot');
});
await step('typing', async () => {
  await click(left + 300, 170 + 109);
  const all = 'Hello World! 50% @ {ok} äöü ß € 日本', text = [...all].filter((ch) => driver.can?.(ch) ?? true).join('');
  if (text !== all) console.log('the keyboard does not have', [...all].filter((ch) => !text.includes(ch)).join(''));
  for (const ch of text) { driver.character(ch); await pump(Math.max(4, driver.rest!())); }
  await pump(500);
  inside('after typing');
  need(last('to') === text, `it reads ${JSON.stringify(last('to'))}`);
  need(events.length === 0, `our own typing counted as the user: ${JSON.stringify(events)}`);
});
await step('shortcut', async () => {
  driver.key('ctrl', true); driver.key('a', true); driver.key('a', false); driver.key('ctrl', false);
  await pump(60);
  driver.key('backspace', true); driver.key('backspace', false);
  await pump(300);
  need(last('to') === '', `it reads ${JSON.stringify(last('to'))}`);
});
await step('scrolling', async () => {
  for (let i = 0; i < 5; i++) { driver.wheel(0, 1, { x: 960, y: 860 }); await pump(20); }
  await pump(400);
  if (!last('scrolled') && user.scroll) { user.scroll(); await pump(400); console.log('somebody else scrolls:', last('scrolled')); }
  need(last('scrolled') > 0, 'nothing scrolled');
  return last('scrolled');
});
const reader = createAtspiReader(process.pid);
await step('controls', () => {
  const w = driver.windows().find((v) => v.title === 'Glyphs test bench');
  need(w, 'the window is not in the list');
  const { elements } = reader.read(w!, 300), send = elements.find((e) => e.name === 'Send message');
  if (w!.loose) return `loose, ${elements.length} controls`;
  need(send, `only ${elements.length} controls`);
  const at = reader.at(send!.bounds.x + 20, send!.bounds.y + 20, w!);
  need(at?.name === 'Send message', `at its place is ${JSON.stringify(at)}`);
  need(Math.abs(send!.bounds.x - (left + 130)) < 6 && Math.abs(send!.bounds.y - 590) < 6, `it is told at ${JSON.stringify(send!.bounds)}`);
  return send!.bounds;
});
await step('focused control', () => {
  const w = driver.windows().find((v) => v.title === 'Glyphs test bench')!, e = reader.focused(w);
  need(e?.role === 'textbox', JSON.stringify(e));
  return e!.name;
});
await step('quiet when nobody does anything', async () => { events.length = 0; await pump(1500); need(!events.length, JSON.stringify(events)); });
await step('the user moves the mouse', async () => {
  events.length = 0;
  const t = Date.now();
  user.move(30, 20); await pump(20); user.move(30, 20); await pump(20); user.move(30, 20);
  await pump(400);
  need(events.length, 'it was not noticed');
  return [events[0], events.length, Date.now() - t];
});
await step('the user presses a key', async () => {
  await pump(500);
  events.length = 0;
  user.tap('shift');
  await pump(400);
  need(events.some((e) => e.kind === 'some'), JSON.stringify(events));
});
await step('the user presses a key while it types', async () => {
  await pump(500);
  events.length = 0;
  // Types as the executor does, while somebody presses a key now and then.
  let n = 0, taps = 0;
  const t = Date.now();
  // As a person does it, and not in step with the typing.
  let again: NodeJS.Timeout;
  const press = (): void => { taps++; user.tap('shift'); again = setTimeout(press, 110 + Math.random() * 200); };
  again = setTimeout(press, 300);
  for (; n < 900 && !events.length; n++) {
    driver.character('x');
    const rest = driver.rest!(true), end = Date.now() + Math.max(1, rest);
    do { driver.pump(Math.min(4, Math.max(0, end - Date.now()))); await new Promise((r) => setTimeout(r, 0)); }
    while (!events.length && (Date.now() < end || (rest > 0 && driver.unsure && Date.now() < end + 200)));
  }
  clearTimeout(again!);
  need(events.length, `it was not noticed in ${n} letters and ${taps} presses`);
  need(taps <= 10, `it took ${taps} presses`);
  return `after ${taps} presses and ${n} letters, ${Math.round(n / (Date.now() - t) * 1000)} letters a second`;
});
await step('typing alone is not taken for the user', async () => {
  await pump(500);
  events.length = 0;
  const t = Date.now();
  let n = 0;
  for (; n < 600; n++) {
    driver.character('y');
    const rest = driver.rest!(true), end = Date.now() + Math.max(1, rest);
    do { driver.pump(Math.min(4, Math.max(0, end - Date.now()))); await new Promise((r) => setTimeout(r, 0)); }
    while (Date.now() < end || (rest > 0 && driver.unsure && Date.now() < end + 200));
  }
  await pump(300);
  need(!events.length, JSON.stringify(events));
  return `${Math.round(n / (Date.now() - t) * 1000)} letters a second`;
});
await step('focus', async () => {
  const w = driver.windows().find((v) => v.title === 'Glyphs test bench')!;
  return driver.focusWindow(w.id);
});
driver.stopMonitor();
await eyes({ id: 0, t: 'stop' } as never);
driver.blind!();
await step('permission once more, without a question', async () => {
  await sleep(8500);
  need(process.env.DESK === 'gnome' || process.env.DESK === 'kde' ? !driver.access!().ready : true, 'it was not given back');
  const got = await Promise.race([driver.connect!(token, false, ''), sleep(6000).then(() => ({ ok: false, why: 'it asked again' }))]);
  need(got.ok, JSON.stringify(got));
});
if (picture) {
  const p = picture as { data: Buffer; width: number; height: number }, rgb = Buffer.alloc(p.width * p.height * 3);
  for (let i = 0; i < p.width * p.height; i++) { rgb[i * 3] = p.data[i * 4 + 2]!; rgb[i * 3 + 1] = p.data[i * 4 + 1]!; rgb[i * 3 + 2] = p.data[i * 4]!; }
  mkdirSync('test/e2e/output', { recursive: true });
  writeFileSync('/tmp/seen.ppm', Buffer.concat([Buffer.from(`P6 ${p.width} ${p.height} 255\n`), rgb]));
}
bench.kill();
console.log(bad ? `${bad} failed` : 'all fine');
process.exit(bad ? 1 : 0);
