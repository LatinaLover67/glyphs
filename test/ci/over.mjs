/**
 * The agent's cursor and its drawings in Rust: node test/ci/over.mjs <program> <pictures|real>
 * "pictures" draws moments of them into files, on any system. "real" shows them (Windows, Linux with X11) and looks at the screen.
 */
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { cpu as spent, look as lookAt, use as used, windows } from './pc.mjs';

const [program, what] = process.argv.slice(2), wait = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync('shots', { recursive: true });
const on = { id: 1, x: 0, y: 0, width: 1280, height: 720, scale: 1 }, ink = '#8b3dff';
const style = { t: 'style', ink, still: false }, working = { t: 'mode', mode: 'working' };
const fly = (x, y, ms, label) => ({ t: 'cursor', x, y, ms, label, on });
const lesson = { t: 'draw', replace: true, on, shapes: [
  { kind: 'box', x: 200, y: 120, width: 360, height: 40, label: 'Who it goes to' },
  { kind: 'circle', x: 860, y: 420, rx: 90, ry: 36, label: 'Press this when you are ready, but only after you have read it all again' },
  { kind: 'arrow', x1: 300, y1: 560, x2: 560, y2: 420, label: 'From here' },
  { kind: 'text', x: 60, y: 640, text: 'Just a note' },
] };

if (what === 'pictures') {
  const start = [[0, style], [0, working], [0, fly(300, 560, 0, 'Looking')]];
  for (const [name, events, at] of [
    ['over-flies', [...start, [0.5, fly(900, 200, 500, 'Press Send message')]], 0.8],
    ['over-draws', [...start, [0.3, lesson]], 0.62],
    ['over-drawn', [...start, [0.3, lesson], [1.6, { t: 'press', x: 300, y: 560, count: 2, on }]], 1.75],
    ['over-asks', [...start, [0.2, fly(1240, 690, 300, 'Send the message to Pat')], [0.6, { t: 'typing', text: 'Dear Pat' }], [0.6, { t: 'mode', mode: 'asking' }], [0.6, { t: 'target', rect: { x: 700, y: 300, width: 160, height: 40 }, on }]], 1.22],
  ]) {
    writeFileSync(`shots/${name}.json`, JSON.stringify(events));
    console.log(name, execFileSync(program, ['drawn', `shots/${name}.json`, `shots/${name}.png`, '1280', '720', String(at)], { encoding: 'utf8' }).trim());
  }
} else {
  const p = spawn(program, ['draw'], { stdio: ['pipe', 'pipe', 'inherit'] }), waiting = new Map(), results = [];
  let id = 0, ready;
  const isReady = new Promise((r) => { ready = r; });
  createInterface({ input: p.stdout }).on('line', (l) => { const m = JSON.parse(l); if (m.id) waiting.get(m.id)?.(m); else ready(); });
  const ask = (t, o) => new Promise((r) => { waiting.set(++id, (m) => { if (m.error) console.log('BAD  it said', m.error); r(m.value); }); p.stdin.write(`${JSON.stringify({ ...o, id, t })}\n`); });
  const tell = (event) => ask('over', { event });
  const check = (name, ok, more = '') => { results.push(ok); console.log(ok ? 'ok  ' : 'BAD ', name, JSON.stringify(more)); };
  /** Other programs see everything on Linux. Glyphs takes its own windows out of its pictures itself. */
  const seenByGlyphs = async (places) => {
    const eyes = spawn(program, ['see'], { stdio: ['pipe', 'pipe', 'inherit'] }), lines = createInterface({ input: eyes.stdout })[Symbol.asyncIterator]();
    const ask = async (m) => {
      eyes.stdin.write(`${JSON.stringify(m)}\n`);
      for (;;) { const { value, done } = await lines.next(); if (done) throw new Error('It sees nothing.'); const a = JSON.parse(value); if (a.id === m.id) { if (a.error) throw new Error(a.error); return a.value; } }
    };
    await ask({ id: 1, t: 'start', area: { x: 0, y: 0, width: 1280, height: 720 } });
    const { jpeg } = await ask({ id: 2, t: 'grab', region: { x: 0, y: 0, width: 1, height: 1 }, frame: { width: 1280, height: 720 }, hide: [], quality: 0.95 });
    eyes.stdin.end();
    writeFileSync('shots/over-hidden.jpg', Buffer.from(jpeg, 'base64'));
    return places.map(([x, y]) => execFileSync('convert', ['shots/over-hidden.jpg', '-format', `%[fx:round(255*p{${x},${y}}.r)] %[fx:round(255*p{${x},${y}}.g)] %[fx:round(255*p{${x},${y}}.b)]`, 'info:'], { encoding: 'utf8' }).split(' ').map(Number));
  };
  const look = (places, name) => lookAt(places, p.pid, name && `${name}.jpg`);
  /** The cursor gets lighter towards one side. */
  const purple = ([r, g, b]) => r > 0x73 && r < 0xb8 && g > 0x25 && g < 0x80 && b > 220;
  const use = () => used(p.pid);
  await isReady;
  console.log('just started:', use());
  check('it can be kept out of pictures', await ask('protect', { on: true }) === true);
  for (const e of [style, working, fly(300, 300, 0, 'Looking'), lesson]) await tell(e);
  await wait(2000);
  // The upper edge of the box, a corner mark, and the middle of the cursor.
  const places = [[380, 115], [10, 40], [309, 309]];
  const hidden = windows ? look(places, 'over-hidden') : await seenByGlyphs(places);
  check('and then it is in none', !hidden.some(purple), hidden);
  check('it can be let into pictures again', await ask('protect', { on: false }) === true);
  await wait(300);
  const seen = look(places, 'over-real');
  check('the box, the marks and the cursor are there', seen.every(purple), seen);
  check('clicks go through all of it', seen.every((s) => s[3] === 0), seen);
  console.log('with drawings:', use());
  const cpu = () => spent(p.pid);
  const before = cpu();
  await wait(5000);
  check('at rest it does nothing', cpu() - before < 0.05, cpu() - before);
  await tell({ t: 'clear' });
  const moving = cpu();
  for (let i = 0; i < 10; i++) { await tell(fly(i % 2 ? 200 : 1100, 200 + i * 40, 450, `Step ${i}`)); await tell({ t: 'press', x: 640, y: 360, count: 1, on }); await wait(500); }
  console.log('five seconds of flying:', (cpu() - moving).toFixed(2), 's of processor,', use());
  await wait(700);
  const [end, box] = look([[209, 569], [380, 115]]);
  check('it has arrived', purple(end), end);
  check('the drawings are gone', !purple(box), box);
  await tell({ t: 'mode', mode: 'off' });
  await wait(900);
  const off = look([[209, 569], [10, 40]]);
  check('at the end nothing is left', !off.some(purple), off);
  const ended = new Promise((r) => p.once('exit', r));
  p.stdin.end();
  check('it ends with the app', await Promise.race([ended, wait(3000).then(() => 'still there')]) === 0);
  p.kill();
  if (results.includes(false)) process.exit(1);
  console.log('ALL GOOD');
}
