// End to end with all of Glyphs in Rust: real screen, controls, mouse, keyboard and microphone path, and a real window to
// work in. Only Claude and the speech model are stand-ins. It takes over the primary screen for about a minute.
// node test/e2e/whole.mjs <program> [voice.wav] [part of a name|another]
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { lines, openBench as open, person as somebody, wayland, windows } from './desk.mjs';

const [program, wav = '', only = ''] = process.argv.slice(2);
const shots = resolve('test/e2e/output');
mkdirSync(shots, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, probe, ms = 8000) {
  for (const end = Date.now() + ms; ;) {
    const v = await probe();
    if (v) return v;
    if (Date.now() > end) throw new Error(`Timed out waiting for: ${what}`);
    await sleep(15);
  }
}
// ---- The window it works in --------------------------------------------------------------------------------------------
const events = [];
let bench;
async function openBench() {
  bench = open();
  bench.on('exit', (code, signal) => errors.push(`the test bench ended with ${code ?? signal}`));
  lines(bench, (l) => l.startsWith('{') && events.push({ ...JSON.parse(l), at: Date.now() }));
  return (await until('test bench', () => last('ready'), 20_000)).data;
}
const last = (event) => events.findLast((e) => e.event === event);
const count = (event, data) => events.filter((e) => e.event === event && (data === undefined || e.data === data)).length;

// ---- Glyphs ----------------------------------------------------------------------------------------------------------------
const began = Date.now(), errors = [], traces = [], opened = [], chats = [], clips = [];
let steps = [], writes = '', cuts = 0, asked = 0;
const person = await somebody(program);
const app = spawn(program, ['proof', mkdtempSync(join(tmpdir(), 'glyphs-e2e-'))], { stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, ...((wayland || process.platform === 'darwin') && { GLYPHS_TRACE: '1' }), ...(wav && { GLYPHS_SOUND: resolve(wav) }) } });
let half = '';
app.stderr.setEncoding('utf8').on('data', (d) => { const all = (half + d).split(/\r?\n/); half = all.pop(); for (const l of all.filter(Boolean)) (l.startsWith('wayland:') ? traces : errors).push(l); });
let over = null;
app.on('exit', (code, signal) => { over = `${code ?? signal}`; for (const w of waiting.values()) w.no(new Error(`Glyphs ended with ${over}`)); });
const waiting = new Map();
const put = (v) => app.stdin.write(`${JSON.stringify(v)}\n`);
const ask = (t, more = {}) => new Promise((ok, no) => {
  if (over) return no(new Error(`Glyphs ended with ${over}`));
  waiting.set(++asked, { ok, no });
  put({ id: asked, t, ...more });
});
lines(app, async (l) => {
  let m;
  try { m = JSON.parse(l); } catch { return errors.push(l); }
  if (m.t === 'opened') return opened.push(m.what);
  if (m.t === 'cut') return cuts++;
  if (m.t === 'write') {
    const b = Buffer.from(m.wav, 'base64');
    let peak = 0;
    for (let i = 44; i + 1 < b.length; i += 2) peak = Math.max(peak, Math.abs(b.readInt16LE(i)));
    clips.push({ seconds: (b.length - 44) / 32_000, peak });
    return put({ t: 'answer', n: m.n, text: writes });
  }
  if (m.t === 'think') {
    chats.push(m);
    let r;
    try {
      if (m.image) writeFileSync(join(shots, 'what-the-model-sees.jpg'), Buffer.from(m.image, 'base64'));
      r = await (steps.shift() ?? (() => ({ text: 'Nothing left to do.' })))(m);
    } catch (e) { r = { text: `STAND-IN FAILED: ${e.message}` }; }
    return put({ t: 'answer', n: m.n, ...r, calls: (r.calls ?? []).map(([name, args]) => ({ name, args })) });
  }
  const w = waiting.get(m.id);
  waiting.delete(m.id);
  if (m.error !== undefined) w?.no(new Error(m.error)); else w?.ok(m.value);
});
const state = () => ask('state'), set = (patch) => ask('set', { patch }), panel = (...with_) => ask('panel', { with: with_.map(String) });
const dialog = (what, to = '') => ask('dialog', { do: what, what: to });
const idle = () => until('the task to finish', async () => !(await state()).running, 20_000);
const phase = async () => (await state()).phase;
const lastText = async () => (await state()).messages.at(-1)?.text ?? '';
const task = (text, ...s) => { steps = s; return ask('send', { text }); };
const press = (label) => until(`the ${label} button`, () => panel('press', label), 1500);
const save = (name) => panel('picture', join(shots, `${name}.png`));
const seen = (m) => { const f = join(shots, 'seen.jpg'); writeFileSync(f, Buffer.from(m.image, 'base64')); return person(`look ${f}`); };
/** Finds the magenta square in a picture, which is all Claude has to go on. */
async function findDot(m) {
  const s = await seen(m);
  if (s.n < 20) throw new Error(`The square is not visible in the screenshot (${s.n} px)`);
  return s;
}
const clickDot = async (m) => { const d = await findDot(m); return { text: 'Click the magenta square', calls: [['click', { x: (d.x / d.w) * 1000, y: (d.y / d.h) * 1000 }]] }; };

const results = [];
async function check(name, run) {
  if (over || (only && !only.split('|').some((o) => name.includes(o)))) return;
  const t = Date.now();
  traces.length = 0;
  try {
    const note = await run();
    results.push(true);
    console.log(`ok    ${name}  (${note ? `${note}; ` : ''}${Date.now() - t} ms)`);
  } catch (e) {
    results.push(false);
    const s = await state().catch((x) => ({ error: x.message }));
    try { copyFileSync(join(shots, 'what-the-model-sees.jpg'), join(shots, `failed-${String(results.length).padStart(2, '0')}-seen.jpg`)); } catch { /* it has seen nothing */ }
    if (!windows) await person(`shot ${join(shots, `failed-${String(results.length).padStart(2, '0')}.jpg`)}`).catch(() => {});
    console.log(`FAIL  ${name}\n      ${e.message.split('\n').slice(0, 12).join('\n      ')}\n${traces.slice(-14).map((l) => `      ${l.slice(0, 400)}\n`).join('')}      state: ${JSON.stringify({ phase: s.phase, status: s.status, question: s.question, voice: s.voice, rects: s.rects, messages: s.messages?.slice(-3).map((m) => m.text.slice(0, 600)), error: s.error })}\n      said: ${errors.slice(-6).join(' | ')}`);
  }
}
const finish = (code) => { for (const p of [app, bench, person]) p?.kill(); process.exit(code); };
setTimeout(() => { console.log(`FAIL  the run took too long; ${errors.slice(-8).join(' | ')}`); finish(2); }, windows ? 170_000 : 280_000).unref();

await until('the panel', async () => { const s = await state(); return s.visible && s.rects[0]?.height; }, 15_000);
console.log(`the panel was there after ${Date.now() - began} ms`);
await sleep(400);

await check('first run: it asks for Claude, and opens things even before that', async () => {
  assert.match((await panel('seen')).hint, /Connect Claude to start/);
  const s = await state();
  // The speech model is not made for a Mac with Intel.
  assert.deepEqual([s.claude.status, s.local.status], ['absent', process.platform === 'darwin' && process.arch === 'x64' ? 'unsupported' : 'absent']);
  if (process.platform !== 'linux') assert.ok(s.glass, 'the system does not blur what is behind the panel');
  await save('panel-first-run');
  await ask('send', { text: 'open google docs in my browser' });
  await idle();
  assert.deepEqual(opened, ['https://docs.google.com/document/']);
  assert.equal(await lastText(), 'Opened Google Docs.');
  assert.equal((await state()).watching.active, false, 'the screen was watched for that');
  await ask('call', { side: 'panel', what: 'agent:new' });
});
await check('at rest it takes little', async () => {
  const s = await person(`size ${app.pid}`);
  return `${s.all} MB: ${s.each.join(', ')}`;
});
await ask('there');

await check('what is taught in the chat is used, and Settings show it', async () => {
  await ask('send', { text: 'When I say homework, open Google Classroom' });
  await idle();
  assert.deepEqual((await ask('chosen')).lessons, [{ when: 'homework', then: 'open Google Classroom' }]);
  await ask('send', { text: 'Homework!' });
  await idle();
  assert.equal(opened.at(-1), 'https://classroom.google.com/');
  await ask('send', { text: 'When I say music, open Spotify in my browser' });
  await idle();
  assert.equal((await ask('chosen')).lessons.length, 2);
  await ask('settings', { section: 'memory' });
  await until('the settings', async () => (await dialog('section')) === 'privacy');
  await until('something to forget', () => dialog('use', 'Forget “homework”'));
  await until('it to be forgotten', async () => (await ask('chosen')).lessons.length === 1);
  await ask('call', { side: 'panel', what: 'agent:new' });
});

await check('windows can only make the calls meant for them', async () => {
  await panel('say', 'local:remove');
  await panel('say', 'constructor');
  await dialog('say', 'agent:approve');
  const no = ['panel: Not allowed: local:remove', 'panel: Not allowed: constructor', 'settings: Not allowed: agent:approve'];
  await until('it to be refused', () => no.every((n) => errors.includes(n)), 1500);
});

await check('closing the panel (Alt+F4) only puts it away', async () => {
  await panel('close');
  await until('it to be gone', async () => !(await state()).visible);
  await ask('show', { on: true });
  await until('it to be back', async () => { const s = await state(); return s.visible && s.rects.length; });
  await sleep(300);
});

await check('the settings close, and nothing of them stays', async () => {
  for (const id of ['model', 'voice', 'privacy']) {
    await ask('settings', { section: id });
    await until(id, async () => (await dialog('section')) === id);
    await sleep(400);
    await dialog('picture', join(shots, `settings-${id}.png`));
  }
  await dialog('close');
  await until('them to be closed', async () => !(await state()).settings);
});

if (wayland) await check('the desktop gives its permission', async () => {
  let all, control;
  // The keys that answer the question may come before all of it is there. Then it is asked once more, as anybody would.
  for (let n = 0; n < 2 && !/granted|not-needed/.test(control?.status); n++) {
    let done = false;
    const asked = ask('call', { side: 'settings', what: 'permissions:request', with: ['control'] }).finally(() => { done = true; });
    for (let i = 0; i < 8 && !done; i++) { await sleep(1500); if (!done) await person('allow'); }
    all = await Promise.race([asked, sleep(4000)]) ?? [];
    control = all.find((p) => p.id === 'control');
  }
  assert.match(control?.status ?? '', /granted|not-needed/, JSON.stringify(all));
  return all.map((p) => `${p.id}: ${p.status}`).join(', ');
});

const ready = await openBench();
await sleep(300);
await set({ ink: '#ff4f00', control: { cursorSpeed: 'natural' } }); // a colour that is nowhere else on the screen

await check('sees and clicks something that has no name, by looking only', async () => {
  let width = 0;
  await task('Click the magenta square', async (m) => { assert.match(m.told, /Glyphs test bench/); width = (await seen(m)).w; return clickDot(m); }, () => ({ text: 'Clicked the square.' }));
  await idle();
  assert.equal(await lastText(), 'Clicked the square.');
  const hit = await until('the click', () => last('dot'), 1000);
  const off = Math.hypot(hit.data.x - 20, hit.data.y - 20);
  assert.ok(off <= 3, `clicked ${off.toFixed(1)} px from the centre`);
  return `picture ${width} px wide, landed ${off.toFixed(1)} px from centre`;
});
await check('its own windows are invisible to the model', async () => {
  const { orange, spot, w, h } = await seen(chats.at(-1));
  // A Wayland desktop shows them to everybody, so there only the panel is covered.
  assert.ok(orange < (wayland ? 400 : 12), `${orange} orange pixels found${spot ? `, from ${spot.slice(0, 2)} to ${spot.slice(2)} of ${w} x ${h}` : ''}`);
});

const message = 'Hello from Glyphs! ñ é 漢字 🎉 "quotes" & <tags>';
await check('fills a form using control names, in one batch', async () => {
  const before = chats.length;
  await task('Write to Dana', () => ({ text: 'Fill in the form.', calls: [
    ['click', { called: 'To', why: 'Address it' }], ['type_text', { text: 'dana@example.com', why: 'Type the address' }],
    ['click', { called: 'Message body', why: 'Go to the message' }], ['type_text', { text: message, why: 'Write the message' }],
  ] }), () => ({ text: 'The message is ready.' }));
  await idle();
  assert.equal(await lastText(), 'The message is ready.');
  await until('the whole message', () => last('body')?.data === message, 3000).catch(() => {});
  assert.deepEqual([last('to')?.data, last('body')?.data, chats.length - before], ['dana@example.com', message, 2]);
});
await check('presses what has a name, and takes a picture on the way', async () => {
  let m;
  await task('Go through the fields', () => ({ text: 'Go through them.', calls: [['click', { called: 'to' }], ['look', {}], ['click', { called: 'Message body' }]] }), (s) => { m = s; return { text: 'Both are there.' }; });
  await idle();
  assert.equal(await lastText(), 'Both are there.');
  assert.equal(m.pictures, 2);
  assert.match(m.told, /The first picture was taken on the way/);
  assert.doesNotMatch(m.told, /Not clicked|Not run/);
});
await check('sending stops for approval; nothing can be clicked meanwhile; Allow sends once', async () => {
  await task('Send it', () => ({ calls: [['click', { called: 'Send message', why: 'Send the message' }]] }), () => ({ text: 'Sent.' }));
  await until('approval', async () => (await phase()) === 'approval');
  await sleep(350);
  await save('panel-approval');
  assert.equal(await ask('click', { x: ready.dotX, y: ready.dotY }), false, 'input was not locked');
  assert.equal(count('button', 'Send message'), 0);
  await press('Allow');
  await idle();
  await until('it to be sent', () => count('button', 'Send message') === 1, 1000);
});
await check('Don’t allow means it never happens', async () => {
  for (let i = 1; i <= 10; i++) {
    await task('Delete it', () => ({ calls: [['click', { called: 'Delete' }]] }), (m) => { assert.match(m.told, /declined/); return { text: 'I left it alone.' }; });
    await until(`approval, time ${i}`, async () => (await phase()) === 'approval');
    await press('Don’t allow');
    await idle();
    assert.equal(await lastText(), 'I left it alone.');
  }
  assert.equal(count('button', 'Delete'), 0);
});
await check('refuses to type into a password field', async () => {
  await task('Enter my PIN',
    async (m) => {
      const d = await findDot(m), k = d.w / m.seen.view.width; // The field is 570 pixels left of the square and 133 above it.
      return { calls: [['click', { x: ((d.x - 570 * k) / d.w) * 1000, y: ((d.y - 133 * k) / d.h) * 1000 }], ['type_text', { text: '1234' }]] };
    },
    (m) => ({ text: /password field/.test(m.told) ? 'Please type the PIN yourself.' : `WRONG: ${m.told.slice(-400)}` }));
  await idle();
  assert.equal(await lastText(), 'Please type the PIN yourself.');
  assert.equal(last('pin'), undefined);
});
await check('scrolls and uses shortcuts', async () => {
  await task('Look through the list',
    async (m) => {
      const d = await findDot(m), k = d.w / m.seen.view.width; // The list is below the square, and on a small Mac not much of it above the Dock.
      return { text: 'Scroll down.', calls: [['scroll', { x: ((d.x - 300 * k) / d.w) * 1000, y: ((d.y + (process.platform === 'darwin' && (await ask('screens'))[0].pixels.height < 900 ? 130 : 200) * k) / d.h) * 1000, direction: 'down', amount: 6 }]] };
    },
    () => ({ calls: [['click', { called: 'To' }], ['press_keys', { keys: [process.platform === 'darwin' ? 'cmd+a' : 'ctrl+a', 'delete'] }]] }), () => ({ text: 'Done.' }));
  await idle();
  await until('the list to scroll', () => (last('scrolled')?.data ?? 0) > 5, 1000);
  await until('the field to be empty', () => last('to')?.data === '', 3000);
});
await check('a nudge of the mouse makes it wait, then it carries on', async () => {
  const before = count('dot');
  await task('Click the square again', clickDot, (m) => { assert.match(m.told, wayland ? /moved the mouse|moving the mouse|handed control back/ : /moved the mouse|moving the mouse/); return clickDot(m); },
    // On Wayland word of the nudge can come late. Then Claude hears that nothing was clicked, and does it again.
    async (m) => { await sleep(100); if (count('dot') > before) return { text: 'Got it.' }; assert.match(m.told.slice(-300), /mouse|handed control back|[Nn]ot clicked/); return clickDot(m); }, () => ({ text: 'Got it.' }));
  await until('it to act', async () => (await phase()) === 'acting');
  await person('nudge');
  await until('it to give way', async () => ['yielding', 'user'].includes(await phase()) || steps.length <= 1);
  // Some Wayland desktops do not say where the pointer is. Then it cannot be told from a key, and the user has control.
  if (wayland) await until('it to go on', async () => { const s = await state(); if (s.phase === 'user') await panel('press', 'Hand back'); return !s.running; }, 20_000);
  await idle();
  assert.equal(await lastText(), 'Got it.');
  assert.equal(count('dot'), before + 1);
});
/** GNOME and KDE only tell that somebody is there, so one short press can drown in what Glyphs types itself. */
const vague = ['gnome', 'kde'].includes(wayland);
async function insist(key) {
  for (let n = 1; ; n++) {
    await person(key);
    if (!vague) await until('user control', async () => (await phase()) === 'user');
    else for (const end = Date.now() + 170; Date.now() < end && (await phase()) !== 'user';) await sleep(5);
    if ((await phase()) === 'user') return n;
    if (n < 6) continue;
    // A desktop that is late with everything tells of the last one later, too.
    await until('user control', async () => (await phase()) === 'user', 1000).catch(() => { throw new Error('six presses were not noticed'); });
    return n;
  }
}
await check('a key press takes control at once, mid-word; Hand back resumes', async () => {
  const start = count('body');
  await set({ control: { typingDelayMs: 20 } });
  await task('Write a long text', () => ({ calls: [['click', { called: 'Message body' }], ['press_keys', { keys: ['ctrl+end'] }], ['type_text', { text: 'abcdefghij'.repeat(40) }]] }),
    (m) => { assert.match(m.told, /handed control back/); return { text: 'You stopped me part way.' }; });
  await until('typing', () => count('body') > start + 25);
  const t = Date.now();
  const presses = await insist('key shift');
  const took = Date.now() - t;
  await sleep(80); // what was typed before that is still on its way
  const at = count('body');
  await sleep(350);
  assert.ok(count('body') - at <= 2, `${count('body') - at} more characters arrived`);
  await save('panel-you-have-control');
  await press('Hand back');
  await idle();
  assert.equal(await lastText(), 'You stopped me part way.');
  await set({ control: { typingDelayMs: 6 } });
  return `locked and shown within ${took} ms${vague ? `, ${presses} presses` : ''}`;
});
await check('Esc twice stops everything', async () => {
  const start = count('body');
  await task('Type forever', () => ({ calls: [['click', { called: 'Message body' }], ['type_text', { text: 'xyz '.repeat(400) }]] }), async () => { await sleep(1500); return { text: 'Too late.' }; });
  await until('typing', () => count('body') > start + 20);
  if (vague) {
    // There no app hears which key it was, so any key takes control at once, and the button stops it.
    const n = await insist('key escape');
    await ask('call', { side: 'panel', what: 'agent:stop' });
    await idle();
    assert.match(await lastText(), /^Stopped/);
    return `in the hands of the user after ${n} presses`;
  }
  await person('key escape');
  await sleep(60);
  const t = Date.now();
  await person('key escape');
  await idle();
  const took = Date.now() - t, at = count('body');
  await sleep(300);
  assert.equal(count('body'), at);
  assert.match(await lastText(), /^Stopped/);
  return `idle after ${took} ms`;
});
await check('a new instruction cuts off a slow reply', async () => {
  const [was, before] = [cuts, count('dot')];
  await task('Press Save draft', () => ({ text: 'Think about that for a while.', stall: true }), (m) => { assert.match(m.told, /the square instead/); return clickDot(m); }, () => ({ text: 'Square it is.' }));
  await until('the next move to show', async () => /for a while/.test((await state()).status));
  await ask('send', { text: 'No, click the square instead' });
  await idle();
  assert.equal(await lastText(), 'Square it is.');
  assert.deepEqual([count('dot'), count('button', 'Save draft'), cuts], [before + 1, 0, was + 1]);
});
await check('survives a crash of Claude', async () => {
  await task('Say hi', () => ({ broken: true }), () => ({ text: 'Hi, still here.' }));
  await idle();
  assert.equal(await lastText(), 'Hi, still here.');
});
await check('Claude thinks while the screen comes to rest, and nothing is done before that', async () => {
  let asked = 0, early = 0, before = 0;
  const vain = (m) => m.told.split('Nothing of your last answer was done').length;
  const click = async (m) => { asked = Date.now(); return clickDot(m); };
  // A picture that came too early is taken again, and then nothing is thought ahead.
  await task('Write and wait', (m) => { before = vain(m); return { calls: [['click', { called: 'Message body' }], ['press_keys', { keys: ['ctrl+end'] }], ['type_text', { text: ' thinking ahead'.repeat(5) }], ['wait', { seconds: 2 }]] }; },
    click, async (m) => { if (vain(m) === before) return { text: 'Done.' }; early++; return click(m); }, () => ({ text: 'Done.' }));
  await idle();
  assert.equal(await lastText(), 'Done.');
  const ahead = last('dot').at - asked;
  assert.ok(ahead > 0);
  if (!early) assert.ok(ahead > 300, `only ${ahead} ms`);
  return early ? 'the picture came too early' : `asked ${ahead} ms before the click`;
});
await check('clicks through its own panel when it is in the way', async () => {
  const [r] = (await state()).rects, [{ scale }] = await ask('screens');
  const move = (dx, dy) => panel('move', dx / scale, dy / scale);
  await move(ready.dotX - (r.x + r.width / 2), ready.dotY - (r.y + r.height / 2));
  await sleep(200);
  const [n] = (await state()).rects;
  assert.ok(ready.dotX > n.x && ready.dotX < n.x + n.width && ready.dotY > n.y && ready.dotY < n.y + n.height, `the panel is not covering the square: ${JSON.stringify([r, n, ready])}`);
  const before = count('dot');
  // Wayland cannot take a picture without the panel, so there it looks behind it first.
  await task('Click the square under you', ...(wayland ? [() => ({ calls: [['look', {}]] })] : []), clickDot, (m) => ({ text: `Done. ${count('dot') === before ? m.told.slice(-400) : ''}` }));
  await idle();
  await move(r.x - n.x, r.y - n.y);
  assert.equal(count('dot'), before + 1);
});
await check('blacks out private apps before the picture is sent', async () => {
  await set({ privacy: { hiddenApps: ['Glyphs test bench'] } });
  let m;
  await task('What is on screen?', (s) => { m = s; return { text: 'It is hidden.' }; });
  await idle();
  await set({ privacy: { hiddenApps: [] } });
  assert.equal((await seen(m)).lit, 0, 'pixels were not black');
  // After what was said before, which may have named them.
  assert.doesNotMatch(m.told.split('User: What is on screen?').at(-1), /Send message|Names of the controls/);
});
if (wav) await check('hears speech, shows captions, and acts on it', async () => {
  clips.length = 0;
  writes = 'Click the magenta square.';
  steps = [clickDot, () => ({ text: 'Clicked it for you.' })];
  const before = count('dot');
  let caption = '';
  await ask('voice', { do: 'toggle' });
  await until('the microphone', async () => (await state()).voice.status === 'listening', 9000);
  for (const end = Date.now() + 4000; Date.now() < end; await sleep(30)) caption ||= (await state()).voice.caption;
  await save('panel-listening');
  await ask('voice', { do: 'toggle' });
  await until('the click', () => count('dot') > before, 14_000);
  await idle();
  await ask('voice', { do: 'stop' });
  assert.ok((await state()).messages.some((m) => m.role === 'user' && m.text === writes));
  const clip = clips.at(-1);
  assert.ok(clip.seconds > 0.6 && clip.seconds < 12 && clip.peak > 1500, JSON.stringify(clip));
  assert.ok(caption, 'no live caption appeared');
  return `${clips.length} clips, final ${clip.seconds.toFixed(1)} s`;
});
await check('a part that is ended comes back', async () => {
  const before = count('dot');
  let gone = 0;
  await task('Click the magenta square', clickDot, async () => { gone = await person('end see'); return { text: '', calls: [['look', {}]] }; }, clickDot, () => ({ text: 'Done.' }));
  await idle();
  assert.deepEqual([gone, count('dot')], [1, before + 2]);
  await ask('call', { side: 'settings', what: 'voice:inputs' });
  assert.equal(await person('end hear'), 1);
  await sleep(300);
  assert.ok(await ask('call', { side: 'settings', what: 'voice:inputs' }));
});
await check('draws on the screen to teach', async () => {
  await set({ privacy: { visibleInRecordings: true } });
  let after;
  await task('Show me how to send this', async (m) => {
    const d = await findDot(m), k = d.w / m.seen.view.width, at = (x, y, w, h) => ({ x: ((d.x + x * k) / d.w) * 1000, y: ((d.y + y * k) / d.h) * 1000, width: ((w * k) / d.w) * 1000, height: ((h * k) / d.h) * 1000 });
    return { text: 'Show where to send it.', calls: [
      ['set_plan', { steps: [{ title: 'Add who it goes to', status: 'done' }, { title: 'Press Send message', status: 'todo' }] }],
      ['draw', { shapes: [{ kind: 'box', ...at(-680, -398, 740, 34), label: 'Who it goes to' }, { kind: 'circle', ...at(-680, -70, 190, 42), label: 'Press this when you are ready' }] }],
      ['wait', { seconds: 2 }],
    ] };
  }, (m) => { after = m; return { text: 'Want me to send it for you?' }; });
  await until('the drawing', async () => /Wait/.test((await state()).status));
  await sleep(1300);
  // The newest GNOME cannot save one in a container. What Claude gets comes from the desktop as well, and shows it now.
  const taken = await person(`shot ${join(shots, 'desktop-teaching.jpg')}`).then(() => true, (e) => { if (wayland !== 'gnome') throw e; });
  await idle();
  const { orange } = taken ? await person(`look ${join(shots, 'desktop-teaching.jpg')}`) : await seen(after);
  assert.equal(await lastText(), 'Want me to send it for you?');
  if (errors.some((l) => /nothing can be shown here/.test(l))) return 'an older Xwayland, where every click would land on it';
  assert.ok(orange > 300, `only ${orange} orange pixels on the screen`);
});
await check('light appearance', async () => {
  await set({ theme: 'light' });
  await ask('settings', { section: 'app' });
  await until('the settings', async () => (await dialog('section')) === 'app');
  await sleep(700);
  await dialog('picture', join(shots, 'light-settings.png'));
  await dialog('close');
  await task('Send it', () => ({ text: 'Send the message.', calls: [['click', { called: 'Send message' }]] }));
  await until('approval', async () => (await phase()) === 'approval');
  await sleep(400);
  await save('light-panel-approval');
  await ask('call', { side: 'panel', what: 'agent:stop' });
  await idle();
  assert.equal(count('button', 'Send message'), only ? 0 : 1);
});
await check('a text and a picture given to the panel are read', async () => {
  const say = (what, ...with_) => ask('call', { side: 'panel', what, with: with_ });
  const t = Date.now();
  await say('files:raw', 'Shopping.txt', 'here', Buffer.from('Milk and bread').toString('base64'));
  await say('files:raw', 'Panel.png', 'here', readFileSync(join(shots, 'light-panel-approval.png')).toString('base64'));
  await say('files:raw', 'Film.mp4', 'big');
  await say('files:end', 3);
  const files = await until('both files', async () => { const { files } = await state(); return files.length === 2 && files; });
  const ms = Date.now() - t;
  assert.deepEqual(files.map((f) => f.name), ['Shopping.txt', 'Panel.png']);
  assert.match(files[1].thumb ?? '', /^data:image\/jpeg/);
  assert.match(await lastText(), /“Film.mp4” is too big/);
  await sleep(500);
  await save('panel-files');
  steps = [() => ({ text: 'Milk and bread.' })];
  await panel('type', 'What is in it?');
  await panel('send');
  await until('the answer', async () => (await lastText()) === 'Milk and bread.');
  await idle();
  const s = await state();
  assert.deepEqual([s.messages.findLast((m) => m.role === 'user')?.files?.length, s.files.length], [2, 0]);
  assert.match(chats.at(-1).told, /Milk and bread/);
  return `${ms} ms for both`;
});
await check('put away it takes little again', async () => {
  await ask('show', { on: false });
  await sleep(1500);
  const s = await person(`size ${app.pid}`);
  return `${s.all} MB: ${s.each.join(', ')}`;
});
await check('it ends when it is asked to', async () => {
  app.stdin.end();
  await until('its end', () => over, 8000);
  assert.equal(over, '0');
});

const failed = results.filter((r) => !r).length;
console.log(`\n${results.length - failed} of ${results.length} passed${over && over !== '0' ? `; Glyphs ended with ${over}` : ''}\n${errors.slice(-12).join('\n')}`);
finish(failed || (over && over !== '0') ? 1 : 0);
