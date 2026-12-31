/**
 * End-to-end test. Runs the real app against a real native window: real screen
 * capture, real accessibility tree, real mouse and keyboard, real microphone
 * path (fed from a sound file). Only Claude and the speech model are stand-ins, and what the
 * app would open is written down instead of opened.
 *
 * Takes over the primary screen for well under a minute. Run: npm run test:e2e
 */
import { app, nativeImage, screen, systemPreferences, type BrowserWindow } from 'electron';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync, type ChildProcess } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { registerScheme, startApp, type RunningApp } from '../../src/main/app.ts';
import { RustPanel } from '../../src/main/rust-panel.ts';
import type { Observation } from '../../src/services/agent/ports.ts';
import { StandIn, type Seen } from './mock-model.ts';
import { linux, mac, openTarget, person, photograph, wayland } from './stage.ts';

const root = join(__dirname, '..');
const shots = join(root, 'test', 'e2e', 'output');
const wav = process.env.E2E_VOICE_FILE;
const only = process.env.E2E_ONLY;

app.setName('Glyphs E2E');
app.setPath('userData', mkdtempSync(join(tmpdir(), 'glyphs-e2e-')));
if (wav) {
  app.commandLine.appendSwitch('use-fake-device-for-media-stream');
  app.commandLine.appendSwitch('use-file-for-fake-audio-capture', `${wav}%noloop`);
  // It may not read files there otherwise.
  if (mac) app.commandLine.appendSwitch('disable-features', 'AudioServiceSandbox');
}
registerScheme();

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
async function until<T>(what: string, probe: () => T | Promise<T>, ms = 8000): Promise<NonNullable<T>> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await probe();
    if (v) return v as NonNullable<T>;
    if (Date.now() > end) throw new Error(`Timed out waiting for: ${what}`);
    await sleep(15);
  }
}

// ---- The window under test ------------------------------------------------------------

class Bench {
  readonly events: { event: string; data: any; at: number }[] = [];
  private child!: ChildProcess;

  async open(): Promise<{ pid: number; dotX: number; dotY: number }> {
    this.child = openTarget(root);
    let buffer = '';
    this.child.stdout!.on('data', (d: Buffer) => {
      buffer += d.toString();
      const lines = buffer.split(/\r?\n/);
      buffer = lines.pop()!;
      for (const l of lines) if (l.startsWith('{')) this.events.push({ ...JSON.parse(l), at: Date.now() });
    });
    this.child.stderr!.on('data', (d: Buffer) => console.error('bench:', d.toString().trim()));
    return (await until('test bench', () => this.last('ready'), 20_000)).data;
  }

  last(event: string): { data: any; at: number } | undefined {
    return this.events.findLast((e) => e.event === event);
  }
  count(event: string, data?: string): number {
    return this.events.filter((e) => e.event === event && (data === undefined || e.data === data)).length;
  }
  close(): void {
    this.child?.kill();
  }
}

/** Finds the magenta square in a screenshot, which is all Claude has to go on. */
function findDot(dataUrl: string): { x: number; y: number; width: number; height: number } {
  const img = nativeImage.createFromDataURL(dataUrl);
  const { width, height } = img.getSize();
  const px = img.toBitmap();
  let sx = 0, sy = 0, n = 0;
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const i = (y * width + x) * 4;
    if (px[i + 2]! > 185 && px[i + 1]! < 60 && px[i]! > 115 && px[i]! < 180) { sx += x; sy += y; n++; }
  }
  if (n < 20) throw new Error(`The square is not visible in the screenshot (${n} px)`);
  return { x: Math.round(sx / n), y: Math.round(sy / n), width, height };
}

function clickDot(s: Seen): { text: string; calls: [string, object][] } {
  const at = findDot(s.image);
  return { text: 'Click the magenta square', calls: [['click', { x: (at.x / at.width) * 1000, y: (at.y / at.height) * 1000 }]] };
}

// ---- Runner ------------------------------------------------------------------------------

const results: { name: string; ok: boolean; ms: number; note?: string; error?: string }[] = [];
let abortAll = false;
/** What to know about the app when a check fails. */
let state = (): string => '';

async function check(name: string, run: () => Promise<string | void>): Promise<void> {
  if (abortAll || (only && !only.split('|').some((o) => name.includes(o)))) return;
  const t = Date.now();
  try {
    const note = await run();
    results.push({ name, ok: true, ms: Date.now() - t, note: note || undefined });
    console.log(`ok    ${name}${note ? `  (${note})` : ''}`);
  } catch (err) {
    results.push({ name, ok: false, ms: Date.now() - t, error: (err as Error).message });
    console.log(`FAIL  ${name}\n      ${(err as Error).message.split('\n').slice(0, 14).join('\n      ')}\n      state: ${state()}`);
    if (linux && process.env.GLYPHS_TRACE) {
      console.log(under(1000, 400));
      if (process.env.SWAYSOCK) console.log(execFileSync('bash', ['-c', `swaymsg -t get_tree | grep -E '"(name|focused|app_id|window|fullscreen_mode|visible)"' | paste -sd' ' | sed 's/ \\+/ /g' | cut -c1-1500`], { encoding: 'utf8' }));
    }
    if (wayland) try { photograph(join(shots, `failed-${String(results.length).padStart(2, '0')}.jpg`)); } catch { /* the words have to do */ }
  }
}

/** Which windows would get a click there. */
const under = (x: number, y: number): string => spawnSync('python3', [join(root, 'test', 'ci', 'stack.py'), String(x), String(y)], { encoding: 'utf8', timeout: 5000 }).stdout;

async function main(): Promise<void> {
  mkdirSync(shots, { recursive: true });
  const mock = new StandIn();
  const opened: string[] = [];
  const note = async (what: string): Promise<void> => { opened.push(what); };
  console.log(`accessibility of what it starts: ${process.env.NO_AT_BRIDGE ? 'switched off by Chromium' : 'on'}`);
  const f: RunningApp = await startApp({
    dist: __dirname, dataDir: app.getPath('userData'), registerShortcut: false, sound: wav,
    launch: { openUrl: note, openFolder: note, start: (_exe, args) => { opened.push(args.join(' ')); } },
  });
  if (process.env.E2E_AS_ADMINISTRATOR) {
    const look = f.input.windows.bind(f.input);
    f.input.windows = async () => (await look()).map((w) => ({ ...w, protected: false }));
  }
  const bench = new Bench();
  const user = person();
  const phase = (): string => f.store.get().phase;
  state = () => {
    const { phase, status, question, messages } = f.store.get();
    return JSON.stringify({ phase, status, question, messages: messages.slice(-3).map((m) => m.text.slice(0, 900)), pressed: bench.events.filter((e) => e.event === 'button').map((e) => e.data) });
  };
  const js = <T>(win: BrowserWindow, code: string): Promise<T> => win.webContents.executeJavaScript(code) as Promise<T>;
  const save = async (win: BrowserWindow, name: string): Promise<void> => {
    // Content protection works: even Electron's own page capture is refused until it is lifted.
    const hidden = win === f.panel.page && !f.settings.get().privacy.visibleInRecordings;
    if (hidden) win.setContentProtection(false);
    try {
      writeFileSync(join(shots, `${name}.png`), (await win.webContents.capturePage()).toPNG());
    } catch (err) {
      console.log(`      (no picture of ${name}: ${(err as Error).message})`);
    } finally {
      if (hidden) win.setContentProtection(true);
    }
  };
  const savePanel = async (name: string): Promise<void> => {
    if (f.panel.page) return save(f.panel.page, name);
    if (!await f.panel.program!.ask('picture', join(shots, `${name}.png`))) console.log(`      (no picture of ${name})`);
  };
  const idle = (): Promise<unknown> => until('the task to finish', () => !f.engine.isRunning, 20_000);
  const lastText = (): string => f.store.get().messages.at(-1)?.text ?? '';
  mock.ready = () => (f.engine as unknown as { observation: Observation | null }).observation?.ready;
  const task = async (text: string, ...steps: StandIn['steps']): Promise<void> => {
    mock.steps = steps;
    f.engine.send(text);
  };
  /** Id of a control in what the app saw last. */
  const find = (role: string, name: string): string => {
    const { elements, front, truncated } = (f.engine as unknown as { observation: Observation }).observation;
    const id = [...elements].find(([, e]) => e.role === role && e.name === name)?.[0];
    if (!id) throw new Error(`No ${role} "${name}" in ${[...elements.values()].map((e) => `${e.role} "${e.name}"`).join(', ')}\n${JSON.stringify({ front, truncated, reads: f.settings.get().capture.readControls })}`);
    return id;
  };
  const clickInPanel = (label: string): Promise<boolean> => until(`the ${label} button`, () => (f.panel.page
    ? js<boolean>(f.panel.page, `(() => { const b = [...document.querySelectorAll('button')].find(b => !b.closest('[inert]') && b.textContent.trim() === ${JSON.stringify(label)}); b?.click(); return !!b; })()`)
    : f.panel.program!.ask<boolean>('press', label)), 1500);
  console.log(`the panel: ${f.panel.page ? 'a page' : 'in Rust'}`);
  if (process.env.E2E_PANEL) assert.equal(f.panel.page ? 'page' : 'rust', process.env.E2E_PANEL);

  // ---- Setup without the agent ----------------------------------------------------------
  await until('the panel', () => f.panel.visible && f.panel.rects.length, 15_000);
  await sleep(400);

  await check('first run: it asks for Claude, and opens things even before that', async () => {
    const hint = f.panel.page ? await js<string>(f.panel.page, `document.querySelector('textarea').placeholder`) : (await f.panel.program!.ask<{ hint: string }>('seen')).hint;
    assert.match(hint, /Connect Claude to start/);
    assert.equal(f.store.get().claude.status, 'absent');
    assert.equal(f.store.get().local.status, 'absent');
    if (!linux) assert.ok(f.store.get().glass, 'the system blur behind the panel did not start');
    await savePanel('panel-first-run');
    f.engine.send('open google docs in my browser');
    await idle();
    assert.deepEqual(opened, ['https://docs.google.com/document/']);
    assert.equal(lastText(), 'Opened Google Docs.');
    assert.equal(f.store.get().watching.active, false, 'the screen was watched for that');
    await f.engine.newConversation();
  });

  // From here on both are "there".
  Object.assign(f.claude, { next: mock.next, wake: () => {}, rest: () => {} });
  Object.assign(f.local, { transcribe: mock.transcribe, wake: () => {} });
  f.store.update({
    claude: { status: 'ready', plan: 'pro', done: 0, total: 1, error: '', until: 0, models: [], model: 'sonnet' },
    local: { status: 'ready', hears: true, done: 1, total: 504_000_000, error: '' },
  });

  await check('what is taught in Settings or in the chat is used', async () => {
    f.openSettings('teach');
    const drawn = f.drawnSettings;
    if (drawn) {
      await until('the settings', () => drawn.ask<string>('section').then((s) => s === 'teach'));
      for (const [name, text] of [['When I say', 'homework'], ['Do this', 'open Google Classroom']] as const) {
        assert.ok(await drawn.ask('use', name));
        await drawn.ask('type', text);
      }
      await drawn.ask('enter');
    }
    const win = drawn ? null : await until('settings', f.getSettingsWindow);
    if (win) await until('settings page', () => js<boolean>(win, `!!document.querySelector('#then')`).catch(() => false));
    if (win) await js(win, `(() => {
      const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      for (const [id, v] of [['when', 'homework'], ['then', 'open Google Classroom']]) { const i = document.getElementById(id); set.call(i, v); i.dispatchEvent(new Event('input', { bubbles: true })); }
    })()`);
    await sleep(80);
    if (win) await js(win, `document.querySelector('form.teach').requestSubmit()`);
    await until('the lesson', () => f.settings.get().lessons.length === 1);
    assert.deepEqual(f.settings.get().lessons, [{ when: 'homework', then: 'open Google Classroom' }]);
    f.engine.send('Homework!');
    await idle();
    assert.equal(opened.at(-1), 'https://classroom.google.com/');
    f.engine.send('When I say music, open Spotify in my browser');
    await idle();
    assert.equal(f.settings.get().lessons.length, 2);
    await savePanel('panel-taught');
    await f.engine.newConversation();
  });

  await check('windows can only make the calls meant for them', async () => {
    const attempt = (win: BrowserWindow, channel: string, args = '[]'): Promise<string> => js(win, `window.bridge.call(${JSON.stringify(channel)}, ...${args}).then(() => 'allowed', e => e.message)`);
    /** What the app says no to while something is tried. */
    const refused = async (tried: () => Promise<unknown>, count: number): Promise<string[]> => {
      const said: string[] = [], was = console.error;
      console.error = (...a: unknown[]) => { said.push(a.join(' ')); };
      await tried().then(() => until('it to be refused', () => said.length === count, 1500)).finally(() => { console.error = was; });
      return said;
    };
    const { page, program } = f.panel;
    if (page) {
      assert.match(await attempt(page, 'local:remove'), /Not allowed/);
      assert.match(await attempt(page, 'constructor'), /Not allowed/);
      assert.equal(await js(page, `typeof require + typeof process`), 'undefinedundefined');
    } else {
      assert.deepEqual(await refused(async () => {
        await program!.ask('say', 'local:remove');
        await program!.ask('say', 'constructor');
      }, 2), ['panel: Not allowed: local:remove', 'panel: Not allowed: constructor']);
    }
    const win = f.getSettingsWindow();
    if (win) {
      assert.match(await attempt(win, 'agent:approve', '["1",true]'), /Not allowed/);
      assert.equal(await js(win, `typeof require + typeof process`), 'undefinedundefined');
    } else assert.deepEqual(await refused(() => f.drawnSettings!.ask('say', 'agent:approve'), 1), ['settings: Not allowed: agent:approve']);
  });

  await check('closing the panel (Alt+F4) only puts it away', async () => {
    if (f.panel.page) f.panel.page.close();
    else await f.panel.program!.ask('close');
    await until('it to be gone', () => !f.panel.visible && !f.panel.page?.isVisible());
    f.panel.show(false);
    await until('it to be back', () => f.panel.visible && f.panel.rects.length);
    await sleep(300);
  });

  const win = f.getSettingsWindow(), drawn = f.drawnSettings;
  if (drawn?.isOpen) await check('the settings in Rust close, and nothing of them stays', async () => {
    for (const id of ['model', 'teach', 'voice', 'control', 'privacy']) {
      f.openSettings(id);
      await until(id, () => drawn.ask<string>('section').then((s) => s === id));
      await sleep(500);
      await drawn.ask('picture', join(shots, `settings-${id}.png`));
    }
    await drawn.ask('close');
    await until('them to be closed', () => !drawn.isOpen);
  });
  if (win) {
    for (const id of ['model', 'teach', 'voice', 'control', 'privacy']) {
      await js(win, `document.getElementById('${id}').scrollIntoView({ block: 'start', behavior: 'instant' })`);
      await sleep(200);
      await save(win, `settings-${id}`);
    }
    await js(win, `document.querySelector('nav button').click()`);
    win.close();
  }

  if (wayland) await check('the desktop gives its permission', async () => {
    const before = await f.wayland!.list();
    const asked = f.wayland!.request('control');
    let done = false;
    void asked.finally(() => { done = true; });
    for (let i = 0; i < 8 && !done; i++) {
      await sleep(1500);
      if (!done) await user.allow?.();
    }
    const after = await Promise.race([asked, sleep(4000).then(() => before)]), control = after.find((p) => p.id === 'control');
    assert.match(control?.status ?? '', /granted|not-needed/, JSON.stringify(after));
    return after.map((p) => `${p.id}: ${p.status}`).join(', ');
  });

  // ---- With the bench on screen -------------------------------------------------------------
  const ready = await bench.open();
  await sleep(300);
  const dotDip = f.desktop.rectFromNative({ x: ready.dotX, y: ready.dotY, width: 1, height: 1 });
  f.settings.set({ ink: '#ff4f00', control: { cursorSpeed: 'natural' } }); // a colour that is nowhere else on the screen

  let reactions: number[] = [];
  await check('sees and clicks something that has no name, by looking only', async () => {
    let width = 0;
    await task('Click the magenta square',
      (s) => {
        width = nativeImage.createFromDataURL(s.image).getSize().width;
        assert.match(s.told, /Glyphs test bench/);
        return clickDot(s);
      },
      () => ({ text: 'Clicked the square.' }));
    await idle();
    assert.equal(lastText(), 'Clicked the square.');
    const hit = bench.last('dot');
    assert.ok(hit, 'the square was not clicked');
    const off = Math.hypot(hit.data.x - 20, hit.data.y - 20);
    assert.ok(off <= 3, `clicked ${off.toFixed(1)} px from the centre`);
    return `picture ${width} px wide, landed ${off.toFixed(1)} px from centre`;
  });

  await check('its own windows are invisible to the model', async () => {
    // The dark cursor label and the orange corner marks must not be in the picture, though both were on screen.
    const img = nativeImage.createFromDataURL(mock.chats.at(-1)!.image);
    const { width, height } = img.getSize();
    const px = img.toBitmap();
    let orange = 0;
    // The pictures in the Dock of a Mac have such colours of their own.
    const rows = mac ? Math.round(screen.getPrimaryDisplay().size.height * 0.85) : height;
    for (let i = 0; i < width * Math.min(rows, height) * 4; i += 4) if (px[i + 2]! > 230 && px[i + 1]! > 50 && px[i + 1]! < 110 && px[i]! < 50) orange++;
    writeFileSync(join(shots, 'what-the-model-sees.jpg'), img.toJPEG(85));
    // A Wayland desktop shows them to everybody, so there only the panel is covered.
    if (!wayland) assert.ok(orange < 12, `${orange} orange pixels found`);
    assert.doesNotMatch(mock.chats.at(-1)!.told, /Glyphs E2E/);
  });

  const message = 'Hello from Glyphs! ñ é 漢字 🎉 "quotes" & <tags>';
  await check('fills a form using control names, in one batch', async () => {
    const before = mock.chats.length;
    await task('Write to Dana',
      () => ({ text: 'Fill in the form.', calls: [
        ['click', { element: find('textbox', 'To'), why: 'Address it' }], ['type_text', { text: 'dana@example.com', why: 'Type the address' }],
        ['click', { element: find('textbox', 'Message body'), why: 'Go to the message' }], ['type_text', { text: message, why: 'Write the message' }],
      ] }),
      () => ({ text: 'The message is ready.' }));
    await idle();
    assert.equal(lastText(), 'The message is ready.');
    assert.equal(bench.last('to')?.data, 'dana@example.com');
    // The window says what it has after every letter, and is slower at that than Glyphs types. A letter that got lost never comes.
    const t = Date.now();
    await until('the whole message', () => bench.last('body')?.data === message, 3000).catch(() => {});
    assert.equal(bench.last('body')?.data, message);
    assert.equal(mock.chats.length - before, 2);
    return Date.now() - t > 20 ? `the window was ${Date.now() - t} ms behind` : undefined;
  });

  await check('presses what has a name, and takes a picture on the way', async () => {
    let seen: Seen | null = null;
    await task('Go through the fields',
      () => ({ text: 'Go through them.', calls: [['click', { called: 'to' }], ['look', {}], ['click', { called: 'Message body' }]] }),
      (s) => { seen = s; return { text: 'Both are there.' }; });
    await idle();
    assert.equal(lastText(), 'Both are there.', seen ? (seen as Seen).told : '');
    assert.equal(seen!.pictures, 2);
    assert.match(seen!.told, /The first picture was taken on the way/);
    assert.doesNotMatch(seen!.told, /Not clicked|Not run/);
  });

  await check('sending stops for approval; nothing can be clicked meanwhile; Allow sends once', async () => {
    await task('Send it', () => ({ calls: [['click', { element: find('button', 'Send message'), why: 'Send the message' }]] }), () => ({ text: 'Sent.' }));
    await until('approval', () => phase() === 'approval');
    await sleep(350);
    await savePanel('panel-approval');
    const forced = await f.input.perform({ kind: 'click', at: dotDip, button: 'left', count: 1, modifiers: [] }, 'forced', new AbortController().signal);
    assert.equal(forced.ok, false, 'input was not locked');
    assert.equal(bench.count('button', 'Send message'), 0);
    assert.ok(await clickInPanel('Allow'));
    await idle();
    assert.equal(bench.count('button', 'Send message'), 1);
  });

  await check('Don’t allow means it never happens', async () => {
    const times = Number(process.env.E2E_TIMES) || 1;
    for (let i = 1; i <= times; i++) {
      await task('Delete it', () => ({ calls: [['click', { element: find('button', 'Delete') }]] }), (s) => {
        assert.match(s.told, /declined/);
        return { text: 'I left it alone.' };
      });
      await until(`approval, time ${i}`, () => phase() === 'approval');
      assert.ok(await clickInPanel('Don’t allow'));
      await idle();
      assert.equal(bench.count('button', 'Delete'), 0);
      assert.equal(lastText(), 'I left it alone.');
    }
    return times > 1 ? `${times} times` : undefined;
  });

  await check('refuses to type into a password field', async () => {
    await task('Enter my PIN',
      () => ({ calls: [['click', { element: find('textbox', 'PIN') }], ['type_text', { text: '1234' }]] }),
      (s) => ({ text: /password field/.test(s.told) ? 'Please type the PIN yourself.' : `WRONG: ${s.told.slice(-400)}` }));
    await idle();
    assert.equal(bench.last('pin'), undefined);
    assert.equal(lastText(), 'Please type the PIN yourself.');
  });

  await check('scrolls and uses shortcuts', async () => {
    await task('Look through the list',
      (s) => {
        // The list is 200 native pixels below the square. On a small Mac the Dock lies over its lower part.
        const below = mac ? 120 : 200;
        const at = findDot(s.image), { view } = (f.engine as unknown as { observation: { view: { width: number } } }).observation;
        const scale = at.width / (view.width * (mac ? 1 : screen.getPrimaryDisplay().scaleFactor));
        return { text: 'Scroll down.', calls: [['scroll', { x: ((at.x - 300 * scale) / at.width) * 1000, y: ((at.y + below * scale) / at.height) * 1000, direction: 'down', amount: 6 }]] };
      },
      () => ({ calls: [['click', { element: find('textbox', 'To') }], ['press_keys', { keys: [mac ? 'cmd+a' : 'ctrl+a', 'delete'] }]] }),
      () => ({ text: 'Done.' }));
    await idle();
    assert.ok((bench.last('scrolled')?.data ?? 0) > 5, `the list only scrolled by ${bench.last('scrolled')?.data ?? 0}`);
    // A slow computer is still busy with the keys when Glyphs is done.
    await until('the field to be empty', () => bench.last('to')?.data === '', 3000);
  });

  await check('a nudge of the mouse makes it wait, then it carries on', async () => {
    const before = bench.count('dot');
    await task('Click the square again',
      clickDot,
      (s) => { assert.match(s.told, wayland ? /moved the mouse|moving the mouse|handed control back/ : /moved the mouse|moving the mouse/); return clickDot(s); },
      () => ({ text: 'Got it.' }));
    await until('it to act', () => phase() === 'acting');
    user.nudge();
    await until('it to give way', () => ['yielding', 'user'].includes(phase()) || mock.steps.length <= 1);
    // Some Wayland desktops do not say where the pointer is. Then it cannot be told from a key, and the user has control.
    if (wayland) await until('it to go on', async () => { if (phase() === 'user') await clickInPanel('Hand back'); return !f.engine.isRunning; }, 20_000);
    await idle();
    assert.equal(lastText(), 'Got it.');
    assert.equal(bench.count('dot'), before + 1);
  });

  /** On Wayland the desktop only tells that somebody is there, so one short press can drown in what Glyphs types itself. */
  const insist = async (press: () => void): Promise<number> => {
    for (let n = 1; ; n++) {
      press();
      if (!wayland) await until('user control', () => phase() === 'user');
      else for (const end = Date.now() + 170; Date.now() < end && phase() !== 'user';) await sleep(5);
      if (phase() === 'user') return n;
      if (n === 6) throw new Error('six presses were not noticed');
    }
  };
  await check('a key press takes control at once, mid-word; Hand back resumes', async () => {
    const start = bench.count('body');
    f.settings.set({ control: { typingDelayMs: 20 } });
    await task('Write a long text',
      () => ({ calls: [['click', { element: find('textbox', 'Message body') }], ['press_keys', { keys: [mac ? 'cmd+down' : 'ctrl+end'] }], ['type_text', { text: 'abcdefghij'.repeat(40) }]] }),
      (s) => { assert.match(s.told, /handed control back/); return { text: 'You stopped me part way.' }; });
    await until('typing', () => bench.count('body') > start + 25);
    const t = Date.now();
    const presses = await insist(user.harmlessKey);
    const reacted = Date.now() - t;
    reactions.push(reacted);
    const at = bench.count('body');
    await sleep(350);
    assert.ok(bench.count('body') - at <= 2, `${bench.count('body') - at} more characters arrived`);
    await savePanel('panel-you-have-control');
    assert.ok(await clickInPanel('Hand back'));
    await idle();
    f.settings.set({ control: { typingDelayMs: 6 } });
    return `locked and shown within ${reacted} ms${wayland ? `, ${presses} presses` : ''}`;
  });

  await check('Esc twice stops everything', async () => {
    await task('Type forever', () => ({ calls: [['click', { element: find('textbox', 'Message body') }], ['type_text', { text: 'xyz '.repeat(400) }]] }));
    const start = bench.count('body');
    await until('typing', () => bench.count('body') > start + 20);
    const t = Date.now();
    if (!wayland) user.escape();
    else {
      // There no app hears which key it was, so any key takes control at once, and the button stops it.
      await insist(user.escape);
      f.engine.stop();
      await idle();
      assert.equal(lastText(), 'Stopped');
      return `in the hands of the user ${Date.now() - t} ms after the first press`;
    }
    await sleep(60);
    user.escape();
    await idle();
    const took = Date.now() - t - 60;
    reactions.push(took);
    const at = bench.count('body');
    await sleep(300);
    assert.equal(bench.count('body'), at);
    assert.equal(lastText(), 'Stopped');
    return `idle ${took} ms after the second press`;
  });

  await check('a new instruction cuts off a slow reply', async () => {
    const aborted = mock.aborted;
    await task('Press Save draft', () => ({ text: 'Think about that for a while.', stall: true }),
      (s) => { assert.match(s.told, /the square instead/); return clickDot(s); }, () => ({ text: 'Square it is.' }));
    await until('the next move to show', () => /for a while/.test(f.store.get().status));
    const before = bench.count('dot');
    f.engine.send('No, click the square instead');
    await idle();
    assert.equal(lastText(), 'Square it is.');
    assert.equal(bench.count('dot'), before + 1);
    assert.equal(bench.count('button', 'Save draft'), 0);
    assert.ok(mock.aborted > aborted, 'the old request was left running');
  });

  await check('survives a crash of Claude', async () => {
    await task('Say hi', () => ({ broken: true }), () => ({ text: 'Hi, still here.' }));
    await idle();
    assert.equal(lastText(), 'Hi, still here.');
  });

  await check('clicks through its own panel when it is in the way', async () => {
    const r = f.panel.rects[0]!, home = { x: r.x, y: r.y };
    f.panel.move(dotDip.x - (r.x + r.width / 2), dotDip.y - (r.y + r.height / 2));
    await sleep(150);
    const now = f.panel.rects[0]!;
    assert.ok(dotDip.x > now.x && dotDip.x < now.x + now.width && dotDip.y > now.y && dotDip.y < now.y + now.height, 'the panel is not covering the square');
    const before = bench.count('dot');
    // Wayland cannot take a picture without the panel, so there it looks behind it first.
    await task('Click the square under you', ...(wayland ? [() => ({ text: '', calls: [['look', {}]] as [string, object][] })] : []), clickDot, () => ({ text: 'Done.' }));
    await idle();
    // Back the way it came. Not every desktop moves a window because its app says so.
    f.panel.move(home.x - f.panel.rects[0]!.x, home.y - f.panel.rects[0]!.y);
    assert.equal(bench.count('dot'), before + 1);
  });

  await check('blacks out private apps before the picture is sent', async () => {
    f.settings.set({ privacy: { hiddenApps: ['Glyphs test bench'] } });
    let seen: Seen | null = null;
    await task('What is on screen?', (s) => { seen = s; return { text: 'It is hidden.' }; });
    await idle();
    f.settings.set({ privacy: { hiddenApps: [] } });
    const img = nativeImage.createFromDataURL(seen!.image);
    const px = img.toBitmap();
    let lit = 0;
    for (let i = 0; i < px.length; i += 4) if (px[i]! + px[i + 1]! + px[i + 2]! > 30) lit++;
    assert.equal(lit, 0, `${lit} pixels were not black`);
    assert.doesNotMatch(seen!.told, /Send message|Names of the controls/);
  });

  // ---- Voice --------------------------------------------------------------------------------------
  if (wav) await check('hears speech, shows captions, and acts on it', async () => {
    mock.clips = [];
    mock.transcripts = ['Click the magenta square.'];
    mock.steps = [clickDot, () => ({ text: 'Clicked it for you.' })];
    const before = bench.count('dot');
    let caption = '';
    const watch = setInterval(() => { caption ||= f.store.get().voice.caption; }, 10);
    f.voice.toggle();
    await until('the microphone', () => f.store.get().voice.status === 'listening', 9000).catch((err: Error) => {
      const allowed = linux ? 'no such list' : systemPreferences.getMediaAccessStatus('microphone');
      throw new Error(`${err.message}\n${JSON.stringify({ voice: f.store.get().voice, allowed, said: f.store.get().messages.slice(-2).map((m) => m.text) })}`);
    });
    await sleep(4000);
    await savePanel('panel-listening');
    f.voice.toggle();
    await until('the click', () => bench.count('dot') > before, 14_000);
    await idle();
    clearInterval(watch);
    f.voice.stop();
    assert.ok(f.store.get().messages.some((m) => m.role === 'user' && m.text === 'Click the magenta square.'));
    const clip = mock.clips.at(-1)!;
    assert.ok(clip.seconds > 0.6 && clip.seconds < 12 && clip.peak > 1500, JSON.stringify(clip));
    assert.ok(caption, 'no live caption appeared');
    return `${mock.clips.length} clips, final ${clip.seconds.toFixed(1)} s`;
  });

  if (f.hears?.works) await check('what sees and hears comes back when somebody ends it, and the page takes over in the end', async () => {
    const end = (what: string): number => Number(execFileSync('powershell', ['-NoProfile', '-Command', `$p=@(Get-CimInstance Win32_Process -Filter "Name='glyphs-panel.exe'" | ? { $_.CommandLine -match ' ${what}( |$)' }); $p | % { Stop-Process -Id $_.ProcessId -Force }; $p.Count`], { encoding: 'utf8' }));
    const dots = bench.count('dot');
    await task('Click the magenta square', clickDot, () => { assert.equal(end('see'), 1); return { text: '', calls: [['look', {}]] }; }, clickDot, () => ({ text: 'Done.' }));
    await idle();
    assert.equal(bench.count('dot'), dots + 2);
    await f.hears!.inputs();
    for (let i = 1; i <= 3; i++) {
      assert.equal(end('hear'), 1);
      await sleep(300);
      assert.equal(f.hears!.works, i < 3);
      if (i < 3) await f.hears!.inputs();
    }
    const page = await f.worker<{ prepare(): Promise<void> }>('voice');
    await page.prepare();
    return 'ended four times';
  });

  // ---- Pictures for design review ---------------------------------------------------------------------
  await check('draws on the screen to teach', async () => {
    f.settings.set({ privacy: { visibleInRecordings: true } });
    await task('Show me how to send this',
      () => ({ text: 'Show where to send it.', calls: [
        ['set_plan', { steps: [{ title: 'Add who it goes to', status: 'done' }, { title: 'Write the message', status: 'doing' }, { title: 'Press Send message', status: 'todo' }] }],
        ['draw', { shapes: [
          { kind: 'box', element: find('textbox', 'To'), label: 'Who it goes to' },
          { kind: 'circle', element: find('button', 'Send message'), label: 'Press this when you are ready' },
        ] }],
        ['move', { element: find('button', 'Save draft'), why: 'Point at Save draft' }],
        ['wait', { seconds: 2 }],
      ] }), () => ({ text: 'Want me to send it for you?' }));
    await until('the drawing', () => phase() === 'acting' && /Wait|Point/.test(f.store.get().status));
    await sleep(1300);
    if (!photograph(join(shots, 'desktop-teaching.jpg'))) {
      const worker = await f.look();
      const { jpeg } = await worker.grab({ region: { x: 0, y: 0, width: 1, height: 1 }, frame: screen.getPrimaryDisplay().size, quality: 0.92, hide: [] });
      writeFileSync(join(shots, 'desktop-teaching.jpg'), jpeg);
    }
    await savePanel('panel-working');
    await idle();
    await sleep(300);
    await savePanel('panel-finished');
  });

  await check('light appearance', async () => {
    f.settings.set({ theme: 'light' });
    f.engine.newConversation();
    f.openSettings('app');
    const drawn = f.drawnSettings;
    if (drawn) {
      await until('the settings', () => drawn.ask<string>('section').then((s) => s === 'app'));
      await sleep(900);
      await drawn.ask('picture', join(shots, 'light-settings.png'));
      drawn.close();
    }
    const win = drawn ? null : await until('settings', f.getSettingsWindow);
    if (win) await until('settings page', () => js<boolean>(win, `!!document.querySelector('#app')`).catch(() => false));
    await sleep(900);
    if (win) {
      assert.equal(await js(win, `document.querySelector('nav [aria-current]').textContent`), 'App');
      await save(win, 'light-settings');
    }
    await savePanel('light-panel-empty');
    win?.close();
    await task('Send it', () => ({ text: 'Send the message.', calls: [['click', { element: find('button', 'Send message') }]] }));
    await until('approval', () => phase() === 'approval');
    await sleep(400);
    await savePanel('light-panel-approval');
    f.engine.stop();
    await idle();
    assert.equal(bench.count('button', 'Send message'), only ? 0 : 1);
  });

  if (mac || linux) {
    // On these two the app sets itself up, and this is what people see first.
    await check('first steps', async () => {
      f.openSettings('welcome');
      const win = await until('settings', f.getSettingsWindow);
      await until('the page', () => js<boolean>(win, `!!document.querySelector('.welcome footer button')`).catch(() => false));
      await sleep(1200);
      await photograph(join(shots, 'first-steps.jpg'));
      win.close();
    });
  }

  if (f.panel.program) {
    await check('a text and a picture given to the panel are read in a page of their own', async () => {
      const say = (what: string, ...args: unknown[]): void => (f.panel.program as unknown as { hear: (line: string) => void }).hear(JSON.stringify({ do: what, with: args }));
      const picture = nativeImage.createFromPath(join(shots, 'light-panel-empty.png'));
      assert.ok(!picture.isEmpty());
      const t = Date.now();
      say('files:raw', 'Shopping.txt', 'here', Buffer.from('Milk and bread').toString('base64'));
      say('files:raw', 'Panel.png', 'here', picture.toPNG().toString('base64'));
      say('files:raw', 'Film.mp4', 'big');
      say('files:end', 3);
      await until('both files', () => f.store.get().files.length === 2);
      const ms = Date.now() - t, { files } = f.store.get();
      assert.deepEqual(files.map((x) => x.name), ['Shopping.txt', 'Panel.png']);
      assert.match(files[1]!.thumb ?? '', /^data:image\/jpeg/);
      assert.match(lastText(), /“Film.mp4” is too big/);
      await sleep(500);
      await savePanel('panel-files');
      mock.steps = [() => ({ text: 'Milk and bread.' })];
      await f.panel.program!.ask('type', 'What is in it?');
      await f.panel.program!.ask('send');
      await until('the answer', () => lastText() === 'Milk and bread.');
      await idle();
      assert.equal(f.store.get().messages.findLast((m) => m.role === 'user')?.files?.length, 2);
      assert.equal(f.store.get().files.length, 0, 'they went along with the request');
      return `${ms} ms`;
    });

    await check('a panel that hangs or ends comes back, and a page takes over from one that keeps ending', async () => {
      const program = f.panel.program!, back = async (was: number | undefined): Promise<number> => {
        await until('the next one', () => program.pid !== was && f.panel.visible && f.panel.rects.length, 6000);
        return program.pid!;
      };
      f.panel.show(false);
      await until('the panel', () => f.panel.rects.length);
      const first = program.pid;
      // Standing still, it would take the click that is meant for what lies under it.
      execFileSync('powershell', ['-NoProfile', '-Command', `Add-Type -Name N -Namespace U -MemberDefinition '[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(System.IntPtr h);'; [U.N]::NtSuspendProcess((Get-Process -Id ${first}).Handle)`]);
      const r = f.panel.rects[0]!, t = Date.now();
      const undo = await f.panel.stepAside([{ x: r.x + r.width / 2, y: r.y + r.height / 2 }]);
      const gone = Date.now() - t;
      assert.ok(gone < 1500, `it stood in the way for ${gone} ms`);
      const second = await back(first);
      undo();
      f.store.update({ messages: [{ id: 'kept', role: 'agent', text: 'Still here.' }] });
      process.kill(second);
      const third = await back(second);
      assert.ok(f.panel.program, 'given up too early');
      process.kill(third);
      process.kill(await back(third));
      const page = await until('the page', () => f.panel.page, 6000);
      await until('it to be shown', () => page.isVisible(), 8000);
      await until('where it takes clicks', () => f.panel.rects.length);
      await until('what was said', () => js<boolean>(page, `document.body.innerText.includes('Still here.')`));
      await save(page, 'panel-page-took-over');
      return `${gone} ms out of the way when it hung`;
    });

    await check('a program that cannot be started gives way at once', async () => {
      const broken = join(shots, 'broken.exe');
      writeFileSync(broken, 'This is no program.');
      const why = await new Promise<string>((done) => {
        new RustPanel(broken, { state: f.store.get, settings: f.settings.get, call: () => {}, onFile: () => {}, onFiles: () => {}, onLayout: () => {}, onGlass: () => {}, onEnd: done });
      });
      assert.ok(why);
      return why;
    });
  }

  // ---- Report ----------------------------------------------------------------------------------------------
  bench.close();
  const failed = results.filter((r) => !r.ok);
  const latency = `reactions ${reactions.join(', ')} ms`;
  console.log(`\n${results.length - failed.length} of ${results.length} passed; ${latency}`);
  for (const r of failed) console.log(`failed: ${r.name}: ${r.error?.split('\n').slice(0, 4).join(' ').slice(0, 300)}`);
  writeFileSync(join(shots, 'results.json'), JSON.stringify({ at: new Date().toISOString(), results }, null, 2));
  app.exit(failed.length ? 1 : 0);
}

app.on('window-all-closed', () => {});
const deadline = setTimeout(() => { console.log('FAIL  the run took too long'); app.exit(2); }, mac || linux ? 330_000 : 130_000);
deadline.unref();
app.whenReady().then(main).catch((err: Error) => { console.error(err); app.exit(1); });
app.on('quit', () => {
  const dir = app.getPath('userData');
  if (/glyphs-e2e-/.test(dir) && readdirSync(dir).length) try { rmSync(dir, { recursive: true, force: true }); } catch { /* still in use; it is in the temp folder */ }
});
