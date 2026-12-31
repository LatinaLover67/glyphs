/**
 * The panel in Rust. Draws every moment of it (any system), or runs it for real (Windows, Linux with X11): node test/ci/panel.mjs <program> <pictures|real>
 */
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { clip, drag, hands, photo, together, use as used } from './pc.mjs';
import { states } from '../../rust/panel/tests/states.mjs';

const [program, what] = process.argv.slice(2), wait = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync('shots', { recursive: true });

if (what === 'pictures') {
  for (const [name, s] of Object.entries(states)) {
    writeFileSync(`shots/${name}.json`, JSON.stringify(s));
    for (const look of ['light', 'dark']) {
      console.log(name, look, execFileSync(program, ['picture', `shots/${name}.json`, `shots/${name}-${look}.png`, '1.25', look, '#8b3dff', '1.6'], { encoding: 'utf8' }).trim());
    }
  }
} else {
  const p = spawn(program, [], { stdio: ['pipe', 'pipe', 'inherit'] });
  const said = [];
  createInterface({ input: p.stdout }).on('line', (l) => said.push(JSON.parse(l)));
  p.on('exit', (code) => { console.log('ended with', code); });
  const tell = (o) => p.stdin.write(`${JSON.stringify(o)}\n`);
  const use = () => used(p.pid);
  const shot = (name) => photo(`${name}.png`, 660, 330, 600, 720);
  const click = async (x, y) => { hands([x, y]); await wait(120); };
  const heard = async (what, ms = 4000) => {
    for (const end = Date.now() + ms; Date.now() < end; await wait(30)) {
      const i = said.findIndex((s) => s.do === what && !s.seen);
      if (i >= 0) return said[i].seen = true, said[i].with;
    }
    return null;
  };
  /** Asks the panel itself: where something is, what it says, or to press something. */
  const ask = async (...test) => { tell({ test }); return (await heard('test'))?.[0]; };
  const middle = async (label) => { const [x, y, w, h] = await ask('where', label); return [Math.round(x + w / 2), Math.round(y + h / 2)]; };
  const keys = async (k) => { hands(k); await wait(120); };
  const results = [];
  const check = (name, ok, more = '') => { results.push(ok); console.log(ok ? 'ok  ' : 'BAD ', name, ok ? '' : JSON.stringify(more)); };
  const got = (d, w) => said.some((s) => s.do === d && JSON.stringify(s.with) === JSON.stringify(w));
  const at = () => said.findLast((s) => s.do === 'at')?.with;

  console.log('ready', await heard('ready'));
  tell({ look: { dark: false, ink: '#8b3dff', key: 'F2' }, state: states.rest, shown: true });
  await wait(1500);
  shot('real-rest');
  console.log('at rest:', use(), at());
  await wait(3000);
  console.log('three seconds later:', use());
  await click(...await middle('Settings'));
  check('a click on the gear', got('settings:open', []));
  const [ex, ey, ew, eh] = await ask('field');
  await click(ex + ew / 2, ey + eh / 2);
  check('a click gives the field the keyboard', got('panel:typing', [true]) && at()[1] === true, at());
  await keys('Open YouTubr{BACKSPACE}e');
  shot('real-typed');
  check('writing is told', got('panel:writing', []));
  await keys('{ENTER}');
  check('Enter sends it', got('agent:send', ['Open YouTube']), said.slice(-4));
  tell({ state: states.works });
  await wait(1500);
  shot('real-works');
  console.log('working:', use());
  await wait(3000);
  console.log('three seconds later:', use());

  tell({ state: states.list, focus: true });
  await wait(600);
  await click(...await middle('Model'));
  await wait(400);
  shot('real-list');
  check('the list is told as a place of its own', at()[0].length === 2, at());
  await keys('{DOWN}{ENTER}');
  check('the arrow keys choose a model', got('settings:set', [{ claude: { model: 'haiku' } }]));
  await wait(300);
  await click(...await middle('Model'));
  await wait(400);
  await click(...await middle('Sonnet 5.6'));
  check('a click chooses a model', got('settings:set', [{ claude: { model: 'sonnet' } }]));

  writeFileSync('shots/A note.txt', 'Milk and bread');
  clip({ file: 'shots/A note.txt' });
  tell({ focus: true });
  await wait(200);
  await keys('^v');
  check('a file is pasted', JSON.stringify(await heard('files:raw')) === JSON.stringify(['A note.txt', 'here', Buffer.from('Milk and bread').toString('base64')]) && (await heard('files:end'))?.[0] === 1, said.slice(-3));
  clip({ picture: true });
  await wait(300);
  await keys('^v');
  const image = await heard('files:raw');
  check('a picture is pasted', /^Picture\.(png|bmp)$/.test(image?.[0]) && image[2].length > 100, image?.slice(0, 2));
  clip({ text: 'two words' });
  await wait(300);
  await keys('^v');
  for (let i = 0; i < 20 && (await ask('seen')).typed !== 'two words'; i++) await wait(100);
  check('text is pasted', (await ask('seen')).typed === 'two words', said.slice(-3).map((s) => JSON.stringify(s).slice(0, 200)));
  await keys('^z');
  await wait(200);
  check('and taken back', (await ask('seen')).typed === '');

  const [[x, y]] = at()[0];
  const steps = (n, f) => Array.from({ length: n }, (_, i) => f(i + 1).map(Math.round));
  const [gx, gy] = [Math.round(ex + 60), Math.round(ey + 20)];
  drag([gx, gy], ...steps(10, (i) => [gx - 30 * i, gy - 20 * i]));
  await wait(120);
  const [[x2, y2]] = at()[0];
  check('it can be dragged', x - x2 === 300 && y - y2 === 200, [x, y, x2, y2]);
  drag([gx - 300, gy - 200], ...steps(12, (i) => [Math.max(1, gx - 300 - 60 * i), Math.max(1, gy - 200 - 70 * i)]));
  await wait(120);
  check('it stays on the screen', at()[0][0][0] >= 12 && at()[0][0][1] >= 8, at());
  tell({ state: states.asks });
  await wait(1200);
  check('it comes down when it grows', at()[0][0][1] >= 8, at());

  tell({ aside: true });
  check('it steps aside', await heard('aside') !== null);
  shot('real-aside');
  const before = said.length;
  await click(at()[0][0][0] + 60, at()[0][0][1] + at()[0][0][3] - 80);
  check('and then takes no click', !said.slice(before).some((s) => /^agent:/.test(s.do)), said.slice(before));
  tell({ aside: false });
  tell({ protect: true });
  check('it is kept out of pictures', (await heard('protect'))?.[1] === true);
  await wait(300);
  photo('real-kept.png', 0, 0, 700, 700);
  tell({ protect: false });
  await heard('protect');
  tell({ look: { dark: true } });
  await wait(300);
  photo('real-asks.png', 0, 0, 700, 700);
  await click(...await middle('Allow'));
  check('Allow is pressed', got('agent:approve', ['a', true]));
  tell({ ping: 1 });
  check('it answers', await heard('pong') !== null);
  tell({ focus: true });
  await wait(200);
  await keys('{ESC}');
  check('Escape stops the task', got('agent:stop', []));
  tell({ shown: false });
  await wait(600);
  check('it is gone', at()[0].length === 0, at());
  console.log('out of sight:', use());
  together(['typed', 'works', 'list', 'aside', 'kept', 'asks'].map((n) => `real-${n}.png`), 'real.jpg');
  p.stdin.end();
  await wait(700);
  check('it ends with the app', p.exitCode === 0, p.exitCode);
  const good = results.every(Boolean);
  console.log(good ? 'ALL GOOD' : 'NOT GOOD');
  process.exit(good ? 0 : 1);
}
