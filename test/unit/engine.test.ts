import assert from 'node:assert/strict';
import { Timers } from '../../src/services/timers/timers.ts';
import { test } from 'node:test';
import { defaultSettings, mergeSettings, type Lesson } from '../../src/shared/settings.ts';
import { initialState, type AppState, type OverlayEvent } from '../../src/shared/state.ts';
import { called } from '../../src/services/agent/called.ts';
import { AgentEngine } from '../../src/services/agent/engine.ts';
import type { DesktopOp, Observation, OpResult, SystemDo, TimersPort } from '../../src/services/agent/ports.ts';
import { atRest } from '../../src/services/capture/rest.ts';
import type { Rect } from '../../src/services/input/protocol.ts';
import { readClaude, tell } from '../../src/services/claude/talk.ts';
import { askOf, Routines } from '../../src/services/agent/routines.ts';
import { ModelError } from '../../src/services/local/errors.ts';
import type { UiElement } from '../../src/services/ui-tree/types.ts';

/** `calls` are our own tools by name, a string is what Claude writes, word for word. */
type Reply = { text?: string; calls?: [string, object][]; done?: string; /** This many moves are handed over early. */ early?: number; /** And then the line goes dead. */ breaks?: boolean } | string | Error;

const el = (name: string, x: number, role = 'button', over: Partial<UiElement> = {}): UiElement =>
  ({ role, name, bounds: { x, y: 100, width: 80, height: 30 }, enabled: true, focused: false, secret: false, ...over });
const CLAUDE = { status: 'ready' as const, plan: 'pro', done: 0, total: 1, error: '', until: 0, models: [], model: 'sonnet' };
const OUT = { claude: { ...CLAUDE, status: 'signed-out' as const } };

interface Over { slow?: boolean; settings?: object; state?: Partial<AppState>; screen?: Rect; view?: Rect; noApps?: boolean; still?: boolean; drift?: number; plan?: { names: string[]; rest?: string; fails?: boolean; seek?: { what: string; site: string; anew: boolean } }; title?: string; routines?: Routines; system?: (what: SystemDo) => { said: string; back?: SystemDo }; app?: string; timers?: TimersPort }

function rig(script: Reply[], over: Over = {}) {
  let state: AppState = { ...initialState(), claude: CLAUDE, ...over.state };
  let rested = 0;
  const troubles: string[] = [];
  const settings = mergeSettings(defaultSettings(), over.settings ?? {});
  const ops: DesktopOp[] = [];
  const requests: string[] = [];
  const overlay: OverlayEvent[] = [];
  const locks: string[] = [];
  const statuses: string[] = [];
  const opened: string[] = [];
  const lessons: Lesson[] = [];
  const frames: unknown[] = [];
  const behinds: boolean[] = [];
  /** How much was done by the time of each picture on the way. */
  const passed: number[] = [];
  /** How much was done by the time each answer was complete. */
  const early: number[] = [];
  let armed = false;
  let watching = 0;
  let focused: UiElement | null = null;
  let perform: (op: DesktopOp) => Promise<OpResult> = async () => ({ ok: true });
  const elements = new Map([['e1', el('File', 100)], ['e2', el('Send', 300)], ['e3', el('Body', 500, 'textbox')]]);
  const front = { id: '9', title: over.title ?? 'Untitled', app: over.app ?? 'demo.exe', name: 'Demo', pid: 1, bounds: { x: 0, y: 0, width: 1000, height: 500 }, focused: true, minimized: false, protected: false };

  const engine = new AgentEngine({
    settings: () => settings,
    state: () => state,
    update: (p) => { state = { ...state, ...p }; if (p.status) statuses.push(p.status); },
    claude: {
      settled: async () => {},
      next: async ({ turns, taught }, onNext, signal, onMove) => {
        requests.push(JSON.stringify(tell(turns, { fresh: true, taught })));
        const r = script.shift() ?? { text: 'Done.' };
        if (r === 'hang') return new Promise<never>((_, reject) => signal.addEventListener('abort', () => reject(new ModelError('aborted'))));
        if (r instanceof Error) throw r;
        const reply = typeof r === 'string' ? readClaude(r)
          : r.calls ? { text: '', next: r.text ?? 'Go on', calls: r.calls.map(([name, args], i) => ({ id: `${requests.length}-${i}`, name, arguments: JSON.stringify(args) })) }
          : { text: r.text ?? '', next: '', calls: [] };
        if (reply.next) onNext(reply.next);
        if (typeof r === 'string') return reply;
        for (const c of reply.calls.slice(0, r.early ?? 0)) onMove?.(c);
        if (r.early) await new Promise((ok) => setTimeout(ok, 30));
        if (r.breaks) throw new ModelError('offline');
        early.push(ops.length);
        return { ...reply, ...(r.done && { done: r.done }) };
      },
      rest: () => { rested++; },
    },
    teach: (l) => lessons.push(l),
    ...(over.routines && { routines: over.routines }),
    ...(over.timers && { timers: over.timers }),
    ...(over.system && { system: { do: async (what) => over.system!(what) } }),
    trouble: (err) => troubles.push(err.kind),
    perception: {
      start: async () => { watching++; }, stop: () => {}, settle: async () => over.still !== true, drift: async () => over.drift ?? 0, controlAt: async (p) => (over.routines ? [...elements.values()].find((e) => p.x >= e.bounds.x && p.x <= e.bounds.x + e.bounds.width) ?? null : null),
      focusedControl: async () => focused, frontWindow: async () => front,
      controls: async (): Promise<Observation> => {
        const bounds = { x: 0, y: 0, width: 1000, height: 500 };
        return { screen: { id: '1', index: 1, count: 1, label: '', bounds }, view: bounds, image: { width: 0, height: 0 }, images: [], elements, truncated: false, windows: new Map([['w1', front]]), front, hidden: [] };
      },
      observe: async ({ frame, behind, passing }): Promise<Observation> => {
        if (passing) { passed.push(ops.length); return { images: [`data:image/jpeg;base64,way${passed.length}`] } as unknown as Observation; }
        frames.push(frame);
        behinds.push(Boolean(behind));
        const bounds = over.screen ?? { x: 0, y: 0, width: 1000, height: 500 };
        return { screen: { id: '1', index: 1, count: 1, label: '', bounds }, view: over.view ?? bounds, image: { width: 1000, height: 500 }, images: ['data:,x'], elements: new Map(elements), truncated: false, windows: new Map([['w1', front]]), front, hidden: [] };
      },
    },
    input: {
      arm: async () => { armed = true; locks.push('arm'); }, disarm: () => { armed = false; locks.push('disarm'); }, sleep: () => { armed = false; locks.push('sleep'); },
      perform: async (op) => { assert.ok(armed, 'acted while locked'); ops.push(op); return perform(op); },
      focusWindow: async () => true,
    },
    apps: {
      plan: async () => over.plan ? {
        things: over.plan.names.map((name) => ({ name, open: async () => { opened.push(name); return { ok: !over.plan!.fails, name, message: 'It would not open.' }; }, ...(over.plan!.seek && { seek: over.plan!.seek }) })), rest: over.plan.rest ?? '',
      } : null,
      open: async (name) => { opened.push(name); return over.noApps ? { ok: false, name, message: 'Not found.' } : { ok: true, name, message: `Opening ${name}.` }; },
    },
    overlay: { send: (e) => overlay.push(e) },
    speech: { say: () => {}, hush: () => {} },
    journal: { write: () => {} },
    sleep: async (ms, signal) => { if (over.slow) await new Promise((ok) => setTimeout(ok, ms)); if (signal?.aborted) throw new ModelError('aborted'); },
    platform: 'win32',
  });
  const until = async (ok: () => boolean, what: string): Promise<void> => {
    for (let i = 0; i < 400; i++) {
      if (ok()) return;
      await new Promise((r) => setTimeout(r, 5));
    }
    assert.fail(`never happened: ${what} (phase ${state.phase}, messages ${JSON.stringify(state.messages.map((m) => m.text))})`);
  };
  return {
    engine, behinds, ops, early, requests, passed, overlay, locks, until, elements, troubles, opened, lessons, frames, statuses,
    get state() { return state; }, get observations() { return frames.length; }, get armed() { return armed; }, get watching() { return watching; }, get rested() { return rested; },
    focus: (e: UiElement | null) => { focused = e; }, title: (t: string) => { front.title = t; }, onPerform: (f: typeof perform) => { perform = f; },
    idle: () => until(() => state.phase === 'idle' && !engine.isRunning, 'idle'),
    /** Everything the model was told in a request, the last one unless a number is given. */
    told: (i = -1): string => requests.at(i)!,
    texts: () => state.messages.map((m) => m.text),
  };
}

test('only a look that Claude asks for takes the panel out of the way', async () => {
  const r = rig([{ text: '', calls: [['click', { element: 'e1' }]] }, { text: '', calls: [['look', {}]] }, { text: '', calls: [['click', { element: 'e1' }]] }, { text: 'Done.' }]);
  r.engine.send('press what is behind the panel');
  await r.idle();
  assert.deepEqual(r.behinds, [false, false, true, false]);
});

test('several looks in one answer come together, in their order, before the screen as it is now', async () => {
  const drag: [string, object] = ['drag', { from: { x: 800, y: 500 }, to: { x: 200, y: 500 } }], look: [string, object] = ['look', {}];
  const r = rig([{ calls: [drag, look, drag, look, drag] }, { calls: [look, look] }, { text: 'Lyon.' }]);
  r.engine.send('where is this');
  await r.idle();
  assert.deepEqual(r.passed, [1, 2, 3], 'each one is taken after the move before it');
  assert.equal(r.requests.length, 3);
  assert.match(r.told(1), /way1[\s\S]*way2[\s\S]*The first 2 pictures were taken on the way/);
  assert.match(r.told(2), /The first picture was taken on the way/);
  const many = rig([{ calls: Array.from({ length: 24 }, (_, i) => (i % 2 ? look : drag)) }, { text: 'Lyon.' }]);
  many.engine.send('where is this');
  await many.idle();
  assert.equal(many.passed.length, 8, 'and not without end');
});

test('a click by name waits until the control is there, and only takes the one it means', async () => {
  const next = (name = 'Next', also: object = {}): [string, object] => ['click', { called: name, why: 'Go on', ...also }];
  const r = rig([{ calls: [['click', { element: 'e1' }], next()] }, { text: 'Done.' }], { slow: true });
  r.onPerform(async () => { if (r.ops.length === 1) setTimeout(() => r.elements.set('n', el('Next →', 700)), 5); return { ok: true }; });
  r.engine.send('guess and go on');
  await r.idle();
  assert.deepEqual(r.ops.map((o) => o.kind === 'click' && o.at.x), [140, 740]);
  assert.equal(r.requests.length, 2);
  const none = rig([{ calls: [next(), ['press_keys', { keys: 'enter' }]] }, { text: 'Done.' }]);
  none.engine.send('go on');
  await none.idle();
  assert.equal(none.ops.length, 0, 'and nothing after it is done');
  assert.match(none.told(1), /nothing called .+Next.+ can be clicked here\. These can: File, Send, Body/);
  const two = rig([{ calls: [next()] }, { text: 'Done.' }]);
  two.elements.set('a', el('Next', 500)).set('b', el('Next', 700));
  two.engine.send('go on');
  await two.idle();
  assert.equal(two.ops.length, 0);
  assert.match(two.told(1), /there are 2 things called/);
  // The page after it has a button in the same place, but Claude has never seen that one.
  const after = rig([{ calls: [next(), ['click', { x: 740, y: 230 }]] }, { text: 'Done.' }], { drift: 0.3, routines: memory() });
  after.elements.set('n', el('Next', 300)).delete('e2');
  after.onPerform(async () => { after.elements.delete('n'); after.elements.set('pay', el('Pay', 700)); return { ok: true }; });
  after.engine.send('go on');
  await after.idle();
  assert.equal(after.ops.length, 1);
  const grey = rig([{ calls: [next()] }, { text: 'Done.' }]);
  grey.elements.set('a', el('Next', 500, 'button', { enabled: false }));
  grey.engine.send('go on');
  await grey.idle();
  assert.equal(grey.ops.length, 0, 'one that is greyed out is not there yet');
});

test('a click by name asks first where any other click would', async () => {
  const r = rig([{ calls: [['click', { called: 'Send' }]] }, { text: 'Done.' }]);
  r.engine.send('send it');
  await r.until(() => r.state.phase === 'approval', 'approval');
  assert.equal(r.ops.length, 0);
  r.engine.approve(r.state.approval!.id, false);
  await r.idle();
  assert.equal(r.ops.length, 0);
});

test('names are compared by their words', () => {
  const box = (x: number, width: number) => ({ bounds: { x, y: 100, width, height: 30 } });
  const list = (...e: UiElement[]) => new Map(e.map((x, i) => [`e${i}`, x]));
  const ids = (m: Map<string, UiElement>, name: string) => called(m, name).map(([id]) => id);
  assert.deepEqual(ids(list(el('NEXT', 1), el('Next round', 200)), 'next'), ['e0']);
  assert.deepEqual(ids(list(el('Next', 1), el('Next...', 200)), 'Next'), ['e0'], 'the exact one of two');
  assert.deepEqual(ids(list(el('Next', 1, 'button', box(1, 100)), el('Next', 10, 'link', box(10, 40))), 'Next'), ['e0'], 'a link inside its button is no second one');
  assert.deepEqual(ids(list(el('Next', 1, 'button', box(1, 100)), el('Next', 1, 'button', box(1, 100))), 'Next'), ['e0']);
  assert.deepEqual(ids(list(el('+', 1), el('-', 200)), '-'), ['e1']);
  assert.deepEqual(ids(list(el('Next', 1, 'other'), el('Next', 200, 'textbox', { secret: true })), 'Next'), []);
});

test('the wait for a screen at rest', () => {
  const o = { since: 1000, quietMs: 100, maxMs: 900 }, none = { change: 0, big: 0 };
  assert.equal(atRest(o, 1000, 1150, none), null);
  assert.equal(atRest(o, 1000, 1230, none), false, 'nothing has reacted');
  assert.equal(atRest(o, 1000, 1150, { change: 1100, big: 0 }), null);
  assert.equal(atRest(o, 1000, 1210, { change: 1100, big: 0 }), true);
  assert.equal(atRest(o, 1000, 1900, { change: 1890, big: 1890 }), true, 'a video never rests');
  assert.equal(atRest(o, 1000, 1500, { change: 1490, big: 1200 }), true, 'a loading circle goes on turning');
  const big = { ...o, quietMs: 400, maxMs: 2000, big: true };
  assert.equal(atRest(big, 1000, 1350, { change: 1100, big: 0 }), null, 'a button that lights up is not the next page');
  assert.equal(atRest(big, 1000, 1700, { change: 1250, big: 1250 }), true);
  assert.equal(atRest(big, 1000, 1700, { change: 1690, big: 1250 }), null, 'something still turns there');
  assert.equal(atRest(big, 1000, 2600, { change: 2590, big: 1250 }), true, 'but that may go on for ever');
});

test('a plain task: look, click, look again, answer, then lock up', async () => {
  const r = rig([{ text: 'Open the File menu.', calls: [['click', { element: 'e1', why: 'Open the File menu' }]] }, { text: 'The menu is open.' }]);
  r.engine.send('open the file menu');
  await r.idle();
  assert.deepEqual(r.ops, [{ kind: 'click', at: { x: 140, y: 115 }, button: 'left', count: 1, modifiers: [] }]);
  assert.equal(r.observations, 2);
  assert.deepEqual(r.texts(), ['open the file menu', 'The menu is open.']);
  assert.equal(r.armed, false);
  assert.equal(r.state.task!.steps, 2);
});

test('the picture always has the size the model was trained on', async () => {
  const r = rig([{ calls: [['click', { element: 'e1' }]] }, { text: 'Done.' }]);
  r.engine.send('go');
  await r.idle();
  assert.deepEqual(r.frames, [{ width: 1920, height: 1080 }, { width: 1920, height: 1080 }]);
});

test('the next move is shown while the model is still writing it down', async () => {
  const r = rig([{ text: 'Open the File menu.', calls: [['click', { element: 'e1', why: 'x' }]] }, { text: 'Done.' }]);
  r.engine.send('go');
  await r.idle();
  assert.ok(r.statuses.includes('Open the File menu.'), JSON.stringify(r.statuses));
});

test('moves are made while the rest of the answer is still being written, once each, and in order', async () => {
  const r = rig([{ calls: [['click', { element: 'e1' }], ['press_keys', { keys: 'ctrl+end' }], ['type_text', { text: 'tea' }]], early: 2 }, { text: 'Done.' }]);
  r.engine.send('add tea');
  await r.idle();
  assert.deepEqual(r.early, [2, 3], 'two were made before the answer was complete');
  assert.deepEqual(r.ops.map((o) => o.kind), ['click', 'keys', 'type']);
  assert.equal(r.observations, 2);
});

test('an early move that needs a yes waits for it, and what follows waits, too', async () => {
  const r = rig([{ calls: [['click', { element: 'e2' }], ['type_text', { text: 'x' }]], early: 2 }, { text: 'Not sent.' }]);
  r.engine.send('send it');
  await r.until(() => r.state.phase === 'approval', 'approval');
  assert.equal(r.ops.length, 0);
  r.engine.approve(r.state.approval!.id, false);
  await r.idle();
  assert.equal(r.ops.length, 0);
  assert.match(r.told(), /declined/);
});

test('when the line goes dead after the first moves, they are not made again', async () => {
  const r = rig([{ calls: [['click', { element: 'e1' }]], text: 'Open the File menu', early: 1, breaks: true }, { text: 'Done.' }]);
  r.engine.send('go');
  await r.idle();
  assert.equal(r.ops.length, 1);
  assert.equal(r.observations, 2, 'it looks again first');
  assert.match(r.told(), /You did: Open the File menu/);
  assert.equal(r.texts().at(-1), 'Done.');
  const never = rig(Array.from({ length: 9 }, () => ({ calls: [['click', { element: 'e1' }]] as [string, object][], early: 1, breaks: true })));
  never.engine.send('go');
  await never.idle();
  assert.equal(never.ops.length, 3, 'and it does not go on like this for ever');
  assert.equal(never.state.messages.at(-1)!.role, 'error');
});

test('several clicks in one go, but only while their places look the same', async () => {
  const clicks = (): Reply => ({ calls: [['click', { x: 100, y: 100 }], ['click', { x: 200, y: 200 }]] });
  const same = rig([clicks(), { text: 'Done.' }]);
  same.engine.send('go');
  await same.idle();
  assert.equal(same.ops.length, 2);
  const other = rig([clicks(), { text: 'Done.' }], { drift: 0.3 });
  other.engine.send('go');
  await other.idle();
  assert.equal(other.ops.length, 1);
  assert.match(other.told(1), /Not clicked yet/);
});

test('stopping in the middle of an answer stops the moves', async () => {
  const r = rig([{ calls: [['click', { element: 'e1' }], ['press_keys', { keys: 'enter' }]], early: 2 }]);
  r.onPerform(async () => { r.engine.stop(); return { ok: true }; });
  r.engine.send('go');
  await r.idle();
  assert.equal(r.ops.length, 1);
  assert.equal(r.armed, false);
});

test('the last moves can bring the answer along, unless something went wrong or nothing happened', async () => {
  const click: [string, object][] = [['click', { element: 'e1' }]];
  const good = rig([{ calls: click, done: 'It is on.' }]);
  good.engine.send('turn it on');
  await good.idle();
  assert.deepEqual([good.requests.length, good.observations, good.texts().at(-1)], [1, 1, 'It is on.']);
  const missed = rig([{ calls: click, done: 'It is on.' }, { text: 'Now it is.' }], { still: true });
  missed.engine.send('turn it on');
  await missed.idle();
  assert.deepEqual([missed.requests.length, missed.texts().at(-1)], [2, 'Now it is.'], 'a click that changed nothing is looked at again');
  const failed = rig([{ calls: click, done: 'It is on.' }, { text: 'It would not.' }]);
  failed.onPerform(async () => ({ ok: false, code: 'blocked', message: 'no' }));
  failed.engine.send('turn it on');
  await failed.idle();
  assert.equal(failed.texts().at(-1), 'It would not.');
  const typed = rig([{ calls: [['type_text', { text: 'tea' }]], done: 'Added.' }], { still: true });
  typed.engine.send('type tea');
  await typed.idle();
  assert.equal(typed.requests.length, 1, 'typing one word may change too little to notice');
});

test('small things are done at once, without a picture and without Claude', async () => {
  const r = rig([], { state: OUT });
  r.engine.send('Hey Glyphs, please scroll down.');
  await r.idle();
  assert.deepEqual(r.ops, [{ kind: 'scroll', at: { x: 500, y: 250 }, dx: 0, dy: 6 }]);
  r.engine.send('press ctrl + s');
  await r.idle();
  assert.deepEqual(r.ops[1], { kind: 'keys', combos: [{ modifiers: ['ctrl'], key: 's' }] });
  assert.deepEqual([r.requests.length, r.observations, r.watching, r.armed], [0, 0, 0, false]);
  assert.deepEqual(r.texts().slice(-1), ['Pressed.']);
});

test('small things keep to the same rules', async () => {
  const r = rig([]);
  r.focus(el('Send', 300));
  r.engine.send('press enter');
  await r.until(() => r.state.phase === 'approval', 'approval');
  r.engine.approve(r.state.approval!.id, false);
  await r.idle();
  assert.equal(r.ops.length, 0);
  r.focus(el('Password', 300, 'textbox', { secret: true }));
  r.engine.send('type "hunter2"');
  await r.idle();
  assert.equal(r.ops.length, 0);
});

test('a risky click waits for approval with input locked', async () => {
  const r = rig([{ calls: [['click', { element: 'e2', effect: 'none' }]] }, { text: 'Sent.' }]);
  r.engine.send('send it');
  await r.until(() => r.state.phase === 'approval', 'approval');
  assert.equal(r.state.approval!.category, 'send');
  assert.match(r.state.approval!.action, /Click “Send” in Demo/);
  assert.equal(r.armed, false);
  assert.equal(r.ops.length, 0);
  r.engine.approve('some-other-id', true);
  assert.equal(r.state.phase, 'approval');
  r.engine.approve(r.state.approval!.id, true);
  await r.idle();
  assert.equal(r.ops.length, 1);
});

test('declining means it does not happen, and the model is told', async () => {
  const r = rig([{ calls: [['click', { element: 'e2' }], ['type_text', { text: 'x' }]] }, { text: 'Okay, not sent.' }]);
  r.engine.send('send it');
  await r.until(() => r.state.phase === 'approval', 'approval');
  r.engine.approve(r.state.approval!.id, false);
  await r.idle();
  assert.equal(r.ops.length, 0);
  assert.match(r.told(), /declined.*Not run/);
});

test('passwords are refused without asking', async () => {
  const r = rig([{ calls: [['type_text', { text: 'hunter2' }]] }, { text: 'Please type it.' }]);
  r.focus(el('Password', 0, 'textbox', { secret: true }));
  r.engine.send('log me in');
  await r.idle();
  assert.equal(r.ops.length, 0);
  assert.match(r.told(), /password field/);
});

test('a new message interrupts thinking and steers the task', async () => {
  const r = rig(['hang', { text: 'Using the blue one.' }]);
  r.engine.send('pick the red one');
  await r.until(() => r.requests.length === 1, 'first request');
  r.engine.send('no, the blue one');
  await r.idle();
  assert.match(r.told(1), /User: pick the red one.*User: no, the blue one/);
  assert.equal(r.texts().at(-1), 'Using the blue one.');
});

test('stop ends it from any state', async () => {
  for (const setup of ['thinking', 'approval', 'question', 'paused', 'user'] as const) {
    const first: Reply = setup === 'approval' ? { calls: [['click', { element: 'e2' }]] } : setup === 'question' ? { calls: [['ask_user', { question: 'Which?' }]] } : 'hang';
    const r = rig([first]);
    r.engine.send('go');
    await r.until(() => (setup === 'approval' || setup === 'question' ? r.state.phase === setup : r.requests.length === 1), setup);
    if (setup === 'paused') r.engine.pause();
    if (setup === 'user') r.engine.userTookOver();
    if (setup === 'paused' || setup === 'user') await r.until(() => r.state.phase === setup, setup);
    r.engine.stop();
    await r.idle();
    assert.equal(r.ops.length, 0, setup);
    assert.equal(r.state.approval, null, setup);
    assert.equal(r.armed, false, setup);
    assert.equal(r.texts().at(-1), 'Stopped', setup);
  }
});

test('takeover locks input until handed back, then looks again', async () => {
  const r = rig(['hang', { calls: [['click', { element: 'e1' }]] }, { text: 'Done.' }]);
  r.engine.send('go');
  await r.until(() => r.requests.length === 1, 'request');
  r.engine.userTookOver();
  await r.until(() => r.state.phase === 'user', 'user control');
  assert.equal(r.armed, false);
  await new Promise((res) => setTimeout(res, 40));
  assert.equal(r.requests.length, 1);
  const before = r.observations;
  r.engine.resume();
  await r.idle();
  assert.equal(r.ops.length, 1);
  assert.ok(r.observations > before);
  assert.match(r.told(1), /took over for a while/);
});

test('input works again after an approval is interrupted by a new message', async () => {
  const r = rig([{ calls: [['click', { element: 'e2' }]] }, { calls: [['click', { element: 'e1' }]] }, { text: 'Done.' }]);
  r.engine.send('send it');
  await r.until(() => r.state.phase === 'approval', 'approval');
  r.engine.send('actually open the file menu');
  await r.idle();
  assert.deepEqual(r.ops.map((o) => 'at' in o && o.at.x), [140]);
});

test('nothing starts while the user is speaking', async () => {
  const r = rig([{ calls: [['click', { element: 'e1' }]] }, { text: 'Done.' }]);
  r.engine.hold(true);
  r.engine.send('go');
  await new Promise((res) => setTimeout(res, 40));
  assert.equal(r.ops.length, 0);
  r.engine.hold(false);
  await r.idle();
  assert.equal(r.ops.length, 1);
});

test('a question waits for the answer and passes it on', async () => {
  const r = rig([{ calls: [['ask_user', { question: 'Red or blue?', options: ['Red', 'Blue'] }]] }, { text: 'Blue it is.' }]);
  r.engine.send('paint');
  await r.until(() => r.state.phase === 'question', 'question');
  r.engine.send('blue');
  await r.idle();
  assert.match(r.told(), /answered: blue/);
  assert.deepEqual(r.texts(), ['paint', 'Red or blue?', 'blue', 'Blue it is.']);
});

// ---- Without the model ---------------------------------------------------------------------

test('opening something takes no model, no picture of the screen and no hand on the mouse', async () => {
  const r = rig([], { plan: { names: ['Google Docs'] } });
  r.engine.send('open google docs in my browser');
  await r.idle();
  assert.deepEqual([r.opened, r.requests.length, r.watching, r.observations, r.ops.length], [['Google Docs'], 0, 0, 0, 0]);
  assert.ok(!r.locks.includes('arm'));
  assert.deepEqual(r.texts(), ['open google docs in my browser', 'Opened Google Docs.']);
  const two = rig([], { plan: { names: ['Gmail', 'YouTube', 'Spotify'] } });
  two.engine.send('open gmail, youtube and spotify');
  await two.idle();
  assert.equal(two.texts().at(-1), 'Opened Gmail, YouTube and Spotify.');
});

test('opening works even before Claude is there', async () => {
  const r = rig([], { plan: { names: ['Google Docs'] }, state: OUT });
  r.engine.send('open google docs');
  await r.idle();
  assert.equal(r.texts().at(-1), 'Opened Google Docs.');
});

test('"open it and do something there": it opens at once, and the model gets the rest', async () => {
  const r = rig([{ text: 'Written.' }], { plan: { names: ['Google Docs'], rest: 'write a poem' } });
  r.engine.send('open google docs and write a poem');
  await r.idle();
  assert.deepEqual(r.opened, ['Google Docs']);
  assert.match(r.told(0), /User: write a poem\\n\(Google Docs was just opened for this\.\)/);
  assert.deepEqual(r.texts(), ['open google docs and write a poem', 'Written.']);
});

test('what will not open is left to the model, as it was said', async () => {
  const r = rig([{ text: 'Found it.' }], { plan: { names: ['Thing'], fails: true } });
  r.engine.send('open thing');
  await r.idle();
  assert.match(r.told(0), /User: open thing/);
  assert.equal(r.texts().at(-1), 'Found it.');
});

test('a message in the middle of a task steers it and opens nothing by itself', async () => {
  const r = rig(['hang', { text: 'Done.' }]);
  r.engine.send('fill in the form');
  await r.until(() => r.requests.length === 1, 'request');
  r.engine.send('when I say work, open slack');
  await r.idle();
  assert.deepEqual(r.lessons, [{ when: 'work', then: 'open slack' }]);
  assert.doesNotMatch(r.told(1), /open slack/, 'a lesson for later is not part of this task');
  assert.deepEqual(r.opened, []);
});

// ---- What the user taught ------------------------------------------------------------------

test('teaching in the chat is kept and confirmed, without asking the model', async () => {
  const r = rig([]);
  r.engine.send('When I say homework, open Google Classroom');
  await r.idle();
  assert.deepEqual(r.lessons, [{ when: 'homework', then: 'open Google Classroom' }]);
  assert.equal(r.requests.length, 0);
  assert.deepEqual([r.state.messages.at(-1)!.text, r.state.messages.at(-1)!.fix], ['Got it. When you say “homework”, I will do this: open Google Classroom.', 'memory']);
});

test('what was taught replaces the request or goes along with it', async () => {
  const r = rig([{ text: 'Done.' }], { settings: { lessons: [{ when: 'tidy up', then: 'close every window except the browser' }, { when: '', then: 'never close my music' }] } });
  r.engine.send('Tidy up, please.');
  await r.idle();
  assert.match(r.told(0), /The user taught you this, so follow it:\\n- never close my music/);
  assert.match(r.told(0), /User: close every window except the browser/);
  assert.equal(r.texts()[0], 'Tidy up, please.', 'the conversation shows what was really said');
});

// ---- When the model fails --------------------------------------------------------------------

test('a model that stopped is started once more, and only once', async () => {
  const once = rig([new ModelError('stopped', 'It ended with code 3.'), { text: 'Hello.' }]);
  once.engine.send('hi');
  await once.idle();
  assert.equal(once.texts().at(-1), 'Hello.');
  const twice = rig([new ModelError('stopped'), new ModelError('stopped'), { text: 'Hello.' }]);
  twice.engine.send('hi');
  await twice.idle();
  assert.equal(twice.requests.length, 2);
  assert.deepEqual(twice.troubles, ['stopped', 'stopped']);
  assert.match(twice.texts().at(-1)!, /stopped working/);
});

test('without Claude it says so, and leads to where it is connected', async () => {
  const r = rig([], { state: OUT });
  r.engine.send('hi');
  await r.idle();
  assert.equal(r.requests.length, 0);
  assert.equal(r.watching, 0);
  assert.match(r.texts().at(-1)!, /not connected/);
  assert.equal(r.state.messages.at(-1)!.fix, 'model');
});

test('at the limit it says until when, and does not ask', async () => {
  const before = rig([], { state: { claude: { ...CLAUDE, until: Date.now() + 60_000 } } });
  before.engine.send('hi');
  await before.idle();
  assert.equal(before.requests.length, 0);
  assert.match(before.texts().at(-1)!, /limit is used up until \d/);
  const during = rig([move('Look around', ['key', 'tab']), new ModelError('limit')]);
  during.engine.send('hi');
  await during.idle();
  assert.equal(during.requests.length, 2, 'no second try, it would change nothing');
  assert.match(during.texts().at(-1)!, /limit is used up/);
  assert.equal(during.armed, false);
});

test('a moment without the internet is waited out, a longer one ends the task', async () => {
  const short = rig([new ModelError('offline'), '{"done":"Hello."}']);
  short.engine.send('hi');
  await short.idle();
  assert.deepEqual(short.texts(), ['hi', 'Hello.']);
  const long = rig([new ModelError('offline'), new ModelError('offline'), '{"done":"Hello."}']);
  long.engine.send('hi');
  await long.idle();
  assert.match(long.texts().at(-1)!, /Claude cannot be reached/);
  assert.equal(long.requests.length, 2);
});

test('replies that cannot be used end the task with plain words', async () => {
  const r = rig(['{}', '{}', '{}']);
  r.engine.send('sort the list');
  await r.idle();
  assert.equal(r.requests.length, 3);
  assert.match(r.texts().at(-1)!, /could not be used/);
});

// ---- The way Claude speaks -----------------------------------------------------------------

/** What Claude writes for a step. Places are in its picture of 1920 by 1080. */
const move = (say: string, ...actions: unknown[][]): string => JSON.stringify({ say, do: actions });
const done = (): string => '{"done":"Done."}';
/** A click, in thousandths of the picture. */
const click = (x: number, y: number, ...more: unknown[]): unknown[] => ['click', x * 1.92, y * 1.08, ...more];

test('its protocol never shows up in the conversation, and its clicks land where it says', async () => {
  const r = rig([move('Open the File menu', click(210, 250)), '{"done":"The menu is open."}']);
  r.engine.send('open the file menu');
  await r.idle();
  assert.deepEqual(r.ops, [{ kind: 'click', at: { x: 210, y: 125 }, button: 'left', count: 1, modifiers: [] }]);
  assert.ok(r.statuses.includes('Open the File menu'));
  assert.deepEqual(r.texts(), ['open the file menu', 'The menu is open.']);
  assert.match(r.told(1), /You did: Open the File menu/);
  assert.equal(r.rested, 1);
});

test('what Claude wants to send needs a yes', async () => {
  const r = rig([move('Send the reply', click(500, 800, 'send'))]);
  r.engine.send('reply yes');
  await r.until(() => r.state.approval !== null, 'an approval');
  assert.equal(r.state.approval!.category, 'send');
  assert.equal(r.ops.length, 0);
  r.engine.stop();
  await r.idle();
});

test('the model hears that saving worked, by key or by button', async () => {
  for (const keys of ['ctrl+s', 'ctrl+c', 'ctrl+shift+s']) {
    const r = rig([move('Go on', ['key', keys]), done()]);
    r.engine.send('go on');
    await r.idle();
    assert.equal(/Saved, unless/.test(r.told(1)), keys === 'ctrl+s', keys);
  }
  for (const name of ['Save', 'Save\tCtrl+S', 'Save as', 'Saved games', 'Open']) {
    const r = rig([{ calls: [['click', { element: 'e1' }]] }, done()]);
    r.elements.set('e1', el(name, 100, 'menuitem'));
    r.engine.send('go on');
    await r.idle();
    assert.equal(/Saved, unless/.test(r.told(1)), /^Save($|\t)/.test(name), name);
  }
});

test('the model hears that a window was closed, by key or by button', async () => {
  const keys = rig([move('Close it', ['key', 'alt+f4']), done()]);
  keys.engine.send('close it');
  await keys.idle();
  assert.match(keys.told(1), /closed now, unless/);
  for (const name of ['Close', 'Close window', 'Close tab', 'Closed captions']) {
    const r = rig([{ calls: [['click', { element: 'e1' }]] }, done()]);
    r.elements.set('e1', el(name, 100));
    r.engine.send('go on');
    await r.idle();
    assert.equal(/closed now, unless/.test(r.told(1)), ['Close', 'Close window'].includes(name), name);
  }
});

test('a field that has the cursor is not clicked, because that would undo what is selected in it', async () => {
  const name = (): Reply => ({ calls: [['click', { element: 'e3' }], ['type_text', { text: 'shopping' }]] });
  const kinds = async (focus: UiElement | null, reply = name()): Promise<string[]> => {
    const r = rig([reply, done()]);
    r.focus(focus);
    r.engine.send('call it shopping');
    await r.idle();
    return r.ops.map((o) => o.kind);
  };
  assert.deepEqual(await kinds(el('Body', 500, 'textbox')), ['type']);
  assert.deepEqual(await kinds(el('To', 300, 'textbox')), ['click', 'type'], 'another field has the cursor');
  assert.deepEqual(await kinds(null), ['click', 'type']);
  assert.deepEqual(await kinds(el('Body', 500, 'textbox'), { calls: [['click', { element: 'e3', count: 3 }]] }), ['click'], 'a triple click selects');
});

test('a step that types the same words again is held back once, then allowed', async () => {
  const add = (): Reply => move('Add coffee', ['key', 'ctrl+end'], ['type', 'coffee']);
  const typed = (r: ReturnType<typeof rig>): number => r.ops.filter((o) => o.kind === 'type').length;
  const once = rig([add(), add(), done()]);
  once.engine.send('add coffee');
  await once.idle();
  assert.equal(typed(once), 1);
  assert.equal(once.ops.length, 2, 'the keys before it were not pressed either');
  assert.match(once.told(2), /was typed here already/);

  const insists = rig([add(), add(), add(), add(), done()]);
  insists.engine.send('add coffee three times');
  await insists.idle();
  assert.equal(typed(insists), 3);

  const other = rig([add(), move('Add tea', ['type', 'tea']), done()]);
  other.engine.send('add coffee and tea');
  await other.idle();
  assert.equal(typed(other), 2);
});

test('the model hears that the cursor moved, which no picture shows', async () => {
  const end = (): Reply => move('Go to the end', ['key', 'ctrl+end']);
  const text = rig([end(), done()]);
  text.focus(el('Text editor', 0, 'document'));
  text.engine.send('add a line');
  await text.idle();
  assert.match(text.told(1), /text cursor is at the end now/);
  const list = rig([end(), done()]);
  list.focus(el('Files', 0, 'list'));
  list.engine.send('show me the last file');
  await list.idle();
  assert.doesNotMatch(list.told(1), /text cursor/);
});

test('what is no app is looked up in the Start menu, slowly enough for it', async () => {
  const search = move('Open the sound settings', ['open', 'sound']);
  const app = rig([search, done()]);
  app.engine.send('change where the sound comes out');
  await app.idle();
  assert.equal(app.ops.length, 0, 'an app opens without a key being pressed');
  assert.deepEqual(app.opened, ['sound']);

  const page = rig([search, done()], { noApps: true });
  page.engine.send('change where the sound comes out');
  await page.idle();
  assert.deepEqual(page.ops.map((o) => (o.kind === 'keys' ? o.combos.map((c) => c.key).join() : o.kind === 'type' ? o.text : o.kind)), ['meta', 'sound', 'enter']);
  assert.match(page.told(1), /Searched the Start menu/);
});

test('typing over a whole text is stopped once, then it is the user who decides', async () => {
  const over = move('Add tea', ['key', 'ctrl+a'], ['type', 'tea']);
  const r = rig([over, over, done()]);
  r.focus({ role: 'document', name: 'Text editor', bounds: { x: 0, y: 0, width: 900, height: 400 }, enabled: true, focused: true, secret: false });
  r.engine.send('add tea to the list');
  await r.until(() => r.state.approval !== null, 'an approval');
  assert.match(r.told(1), /press ctrl\+end first/);
  assert.equal(r.state.approval!.category, 'delete');
  assert.ok(!r.ops.some((o) => o.kind === 'type'), 'nothing typed without a yes');
  r.engine.approve(r.state.approval!.id, false);
  await r.idle();
  assert.ok(!r.ops.some((o) => o.kind === 'type'));
});

test('going in circles: first it hears about it, then the user is asked', async () => {
  const r = rig(Array.from({ length: 7 }, (_, i) => move(`Press it, try ${i}`, click(700 + (i % 2), 700))));
  r.engine.send('go');
  await r.until(() => r.state.question !== null, 'a question');
  assert.equal(r.ops.length, 6);
  assert.match(r.state.question!.text, /same thing six times/);
  assert.doesNotMatch(r.told(2), /a different way/);
  assert.match(r.told(3), /done exactly this 3 times/);
  r.engine.stop();
  await r.idle();

  const scroll = rig([...Array.from({ length: 7 }, () => move('Scroll down', ['scroll', 960, 540, 'down', 5])), done()]);
  scroll.engine.send('read it all');
  await scroll.idle();
  assert.equal(scroll.ops.length, 7, 'reading on is not going in circles');
});

test('a position beside the screen is refused, not squeezed onto it', async () => {
  const r = rig([move('Click it', click(500, 990)), done()], { screen: { x: 0, y: 0, width: 1366, height: 768 }, view: { x: 0, y: 0, width: 1920, height: 1080 } });
  r.engine.send('go');
  await r.idle();
  assert.equal(r.ops.length, 0);
  assert.match(r.told(1), /outside the screen/);
});

test('bad tool calls go back to the model as errors', async () => {
  const r = rig([{ calls: [['click', { element: 'e99' }], ['click', { element: 'e1' }]] }, { calls: [['click', { x: 5000, y: 2 }]] }, { text: 'Sorry.' }]);
  r.engine.send('go');
  await r.idle();
  assert.equal(r.ops.length, 0);
  assert.match(r.told(1), /not in the latest list.*Not run/);
  assert.match(r.told(2), /outside the screen/);
});

test('partial typing is reported when the user steps in', async () => {
  const r = rig([{ calls: [['type_text', { text: 'hello world', submit: true }]] }, { text: 'Checked.' }]);
  r.onPerform(async () => ({ ok: false, code: 'user', message: 'x', typed: 4 }));
  r.engine.send('type');
  await r.idle();
  assert.equal(r.ops.length, 1); // Enter was not pressed
  assert.match(r.told(), /4 characters had already been typed/);
});

// ---- Files ---------------------------------------------------------------------------------

test('files go along with the request, and what is shown of them is only their name', async () => {
  const r = rig([{ text: 'On Thursday.' }], { plan: { names: ['Notepad'] } });
  const note = { name: 'n.txt', kind: 'text' as const, text: 'Hand in on Thursday' };
  r.engine.send('Open Notepad', [note]);
  await r.idle();
  // Opening is not all there is to it when a file came with it.
  assert.deepEqual(r.opened, ['Notepad']);
  assert.match(r.told(), /Hand in on Thursday/);
  assert.deepEqual(r.state.messages[0]!.files!.map(({ name, kind }) => [name, kind]), [['n.txt', 'text']]);
  assert.ok(!JSON.stringify(r.state).includes('Hand in'));
});

test('a file without a word is enough, and nothing at all is not', async () => {
  const r = rig(['{"done":"A note about homework."}']);
  r.engine.send('  ');
  assert.equal(r.engine.isRunning, false);
  r.engine.send('', [{ name: 'n.txt', kind: 'text', text: 'Hand in on Thursday' }]);
  await r.idle();
  assert.match(r.told(), /What is this\?/);
  assert.deepEqual(r.texts(), ['', 'A note about homework.']);
});

test('a file given with an answer reaches the model right after it', async () => {
  const r = rig(['{"ask":"Which list?"}', done()]);
  r.engine.send('sort my list');
  await r.until(() => r.state.question !== null, 'the question');
  r.engine.send('this one', [{ name: 'list.txt', kind: 'text', text: 'pears' }]);
  await r.idle();
  assert.equal(r.state.messages.filter((m) => m.role === 'user').length, 2);
  assert.match(r.told(), /pears/);
  assert.equal(r.observations, 2);
});

// ---- From memory ---------------------------------------------------------------------------

const memory = () => new Routines([], () => {});
const DARK: Reply = { calls: [['click', { element: 'e1', why: 'Switch it on' }]], done: 'Dark mode is on.' };
/** A window with one switch. It goes on and off with every click. */
function lamp(script: Reply[], routines: Routines, on = false, over: Over = {}) {
  const r = rig(script, { routines, ...over });
  const set = (v: boolean): void => void (on = v, r.elements.set('e1', el('Dark mode', 100, 'button', { state: on ? '1' : '0' })));
  set(on);
  r.onPerform(async (op) => { if (op.kind === 'click') set(!on); return { ok: true }; });
  return { r, get on() { return on; }, set };
}

test('memory: what worked is done again without the model, in the same words or politer ones', async () => {
  const m = memory(), first = lamp([DARK], m);
  first.r.engine.send('Turn on dark mode');
  await first.r.idle();
  assert.equal(m.list.length, 1);
  const again = lamp([], m);
  again.r.engine.send('hey glyphs, turn on dark mode please');
  await again.r.idle();
  assert.equal(again.on, true);
  assert.equal(again.r.requests.length, 0);
  assert.equal(again.r.observations, 0);
  assert.deepEqual(again.r.texts().slice(1), ['Done.']);
  assert.equal(m.list[0]!.used, 2);
  assert.equal(again.r.armed, false);
});

test('memory: a switch that is on already is not switched off again, and the model is asked', async () => {
  const m = memory(), first = lamp([DARK], m);
  first.r.engine.send('Turn on dark mode');
  await first.r.idle();
  const again = lamp([{ text: 'It is on already.' }], m, true);
  again.r.engine.send('Turn on dark mode');
  await again.r.idle();
  assert.equal(again.on, true);
  assert.equal(again.r.ops.length, 0);
  assert.equal(again.r.requests.length, 1);
});

test('memory: the model goes on where something is different, and hears what was done', async () => {
  const m = memory(), one = rig([{ calls: [['click', { element: 'e1', why: 'Open File' }]] }, { calls: [['click', { element: 'e2', why: 'Next' }]], done: 'Set.' }], { routines: m });
  one.elements.set('e2', el('Next page', 300));
  one.engine.send('Set up the page');
  await one.idle();
  assert.equal(m.list[0]!.steps.length, 2);
  const two = rig([{ text: 'The page is gone.' }], { routines: m });
  two.elements.delete('e2');
  two.engine.send('Set up the page');
  await two.idle();
  assert.equal(two.ops.length, 1);
  assert.match(two.told(), /steps are done already.*File/);
});

test('memory: a question is looked at every time, even when the way there is known', async () => {
  const m = memory(), go: Reply = { calls: [['click', { element: 'e1' }]] };
  const one = rig([go, { text: 'It says 5.' }], { routines: m });
  one.engine.send('What does the file menu say');
  await one.idle();
  const two = rig([{ text: 'It says 7.' }], { routines: m });
  two.engine.send('What does the file menu say');
  await two.idle();
  assert.equal(two.ops.length, 1);
  assert.equal(two.texts().at(-1), 'It says 7.');
});

test('memory: what has consequences is never done from memory, also when it is allowed for good', async () => {
  for (const send of ['ask', 'allow']) {
    const m = memory(), r = rig([{ calls: [['click', { element: 'e1' }]] }, { calls: [['click', { element: 'e2', why: 'Press it' }]] }, { text: 'Done.' }], { routines: m, settings: { approvals: { send } } });
    r.engine.send('Press the send button');
    if (send === 'ask') {
      await r.until(() => Boolean(r.state.approval), 'approval');
      r.engine.approve(r.state.approval!.id, true);
    }
    await r.idle();
    assert.equal(r.ops.length, 2);
    assert.deepEqual([m.list[0]!.steps.length, m.list[0]!.whole], [1, false]);
  }
});

test('memory: of several things with one name it takes the same one, or none', async () => {
  const files = (...names: string[]) => new Map(names.map((value, i) => [`f${i}`, el('Name', 100 + i * 200, 'textbox', { value })]));
  const put = (r: ReturnType<typeof rig>, ...names: string[]): void => { r.elements.clear(); for (const [k, v] of files(...names)) r.elements.set(k, v); };
  const m = memory(), one = rig([{ calls: [['click', { element: 'f1' }]] }, { text: 'Chosen.' }], { routines: m });
  put(one, 'a.txt', 'report.txt');
  one.engine.send('Select report');
  await one.idle();
  assert.doesNotMatch(JSON.stringify(m.list), /report\.txt/);
  const two = rig([{ text: 'Chosen.' }], { routines: m });
  put(two, 'report.txt', 'a.txt');
  two.engine.send('Select report');
  await two.idle();
  assert.deepEqual(two.ops.map((o) => o.kind === 'click' && o.at.x), [140]);
  const three = rig([{ text: 'There is none.' }], { routines: m });
  put(three, 'b.txt', 'a.txt');
  three.engine.send('Select report');
  await three.idle();
  assert.equal(three.ops.length, 0);
});

test('memory: when nothing on the screen shows that it worked, the model looks', async () => {
  const m = memory(), key: Reply = { calls: [['press_keys', { keys: 'alt+2' }]], done: 'Switched.' };
  const one = rig([key], { routines: m });
  one.engine.send('Switch the view to wide');
  await one.idle();
  const two = rig([{ text: 'It is there.' }], { routines: m });
  two.engine.send('Switch the view to wide');
  await two.idle();
  assert.deepEqual([one.ops.length, two.ops.length, two.requests.length], [1, 1, m.list.length ? 1 : 0]);
});

test('memory: nothing is kept of a task that failed, was undone or stopped, and "wrong" forgets it', async () => {
  const click: [string, object] = ['click', { element: 'e1' }];
  for (const script of [[{ calls: [click] }, { text: 'I could not find it.' }], [{ calls: [click] }, { calls: [['press_keys', { keys: 'ctrl+z' }]] }, { text: 'Done.' }]] as Reply[][]) {
    const m = memory(), r = rig(script, { routines: m });
    r.engine.send('Open the file menu');
    await r.idle();
    assert.equal(m.list.length, 0);
  }
  const m = memory(), a = lamp([DARK], m);
  a.r.engine.send('Turn on dark mode');
  await a.r.idle();
  const b = lamp([{ text: 'Sorry.' }], m);
  b.r.engine.send('Turn on dark mode');
  await b.r.idle();
  b.r.engine.send('no, that is wrong');
  await b.r.idle();
  assert.equal(m.list.length, 0);
});

test('memory: only the user\'s own words are kept, and switched off it keeps nothing', async () => {
  const say = (text: string): Reply[] => [{ calls: [['type_text', { text }]] }, { text: 'Done.' }];
  const m = memory(), own = rig(say('tea'), { routines: m });
  own.engine.send('Add tea to the list');
  await own.idle();
  assert.equal(m.list.length, 1);
  const made = rig(say('Dear Sam, thank you'), { routines: m });
  made.engine.send('Write a thank you note to Sam');
  await made.idle();
  assert.equal(m.list.length, 1);
  assert.doesNotMatch(JSON.stringify(m.list), /Dear/);
  const none = memory(), off = lamp([DARK], none, false, { settings: { remember: false } });
  off.r.engine.send('Turn on dark mode');
  await off.r.idle();
  assert.equal(none.list.length, 0);
});

test('memory: what means something else tomorrow, or is a secret, has no name to be kept by', () => {
  assert.equal(askOf('Please turn on dark mode'), 'turn on dark mode');
  assert.equal(askOf('Work out 18 * 240 in the calculator'), 'work out 18 240 in the calculator');
  for (const s of ['close it', 'open the last one', 'log in with password hunter2', 'type 4111 1111 1111 1111 there', 'stop']) assert.equal(askOf(s), null, s);
});

test('the keys of a keypad are pressed one after the other, anything else is looked at again when its place has changed', async () => {
  const at = (x: number): [string, object] => ['click', { x, y: 230 }];
  // A button that is still the same one may look different. A file may be another one.
  for (const [width, role, made] of [[80, 'button', 2], [200, 'button', 2], [200, 'listitem', 1]] as const) {
    const r = rig([{ calls: [at(140), at(340)] }, { text: 'Done.' }], { routines: memory(), drift: 0.3 });
    r.elements.set('e1', el('One', 100));
    r.elements.set('e2', el('Two', 300, role, { bounds: { x: 300, y: 100, width, height: 30 } }));
    r.engine.send('press one and two');
    await r.idle();
    assert.equal(r.ops.length, made);
  }
});

/** Two files. The chosen one gets the name that is typed, once Enter is pressed. */
function folder(script: Reply[], routines: Routines, names = ['report.txt', 'notes.txt'], over: Over = {}) {
  const r = rig(script, { routines, ...over });
  let chosen = 0, typed = '';
  const show = (): void => names.forEach((value, i) => r.elements.set(`f${i}`, el('Name', 600 + i * 100, 'textbox', { value })));
  show();
  r.onPerform(async (op) => {
    if (op.kind === 'click') { chosen = op.at.x > 700 ? 1 : 0; r.focus(r.elements.get(`f${chosen}`)!); }
    if (op.kind === 'type') typed = op.text;
    if (op.kind === 'keys' && op.combos.at(-1)!.key === 'enter') { names[chosen] = typed; show(); r.focus(r.elements.get(`f${chosen}`)!); }
    return { ok: true };
  });
  return { r, names };
}
const RENAMED: Reply = { calls: [['click', { element: 'f0', why: 'Choose report' }], ['press_keys', { keys: 'f2' }], ['type_text', { text: 'summary.txt', why: 'Rename it' }], ['press_keys', { keys: 'enter' }]] };

test('memory: with other names it is done at once, too, and kept only once', async () => {
  const m = memory(), one = folder([RENAMED, { text: 'It is called summary now.' }], m);
  one.r.engine.send('rename report to summary');
  await one.r.idle();
  assert.deepEqual(one.names, ['summary.txt', 'notes.txt']);
  const two = folder([], m);
  two.r.engine.send('Please rename the notes to Big Ideas');
  await two.r.idle();
  assert.deepEqual(two.names, ['report.txt', 'Big Ideas.txt']);
  assert.equal(two.r.requests.length, 0);
  assert.equal(two.r.texts().at(-1), 'Done.');
  assert.deepEqual(m.list.map((r) => [r.ask, r.used]), [['rename report to summary', 2]]);
});

test('memory: a file that is not there, or of another kind, is for the model', async () => {
  const m = memory(), one = folder([RENAMED, { text: 'It is called summary now.' }], m);
  one.r.engine.send('rename report to summary');
  await one.r.idle();
  for (const names of [['report.txt', 'other.txt'], ['report.txt', 'notes.md'], ['notes.txt', 'notes.txt']]) {
    const two = folder([{ text: 'I need to look.' }], m, [...names]);
    two.r.engine.send('rename notes to ideas');
    await two.r.idle();
    assert.equal(two.r.ops.length, 0, names.join());
    assert.deepEqual(two.names, names);
    assert.equal(two.r.requests.length, 1);
  }
});

test('memory: "wrong" after other names keeps it from guessing again, and its own names still work', async () => {
  const m = memory(), one = folder([RENAMED, { text: 'It is called summary now.' }], m);
  one.r.engine.send('rename report to summary');
  await one.r.idle();
  const two = folder([{ text: 'Sorry.' }, { text: 'Asked Claude.' }], m);
  two.r.engine.send('rename notes to ideas');
  await two.r.idle();
  two.r.engine.send('no, wrong');
  await two.r.idle();
  assert.equal(m.list[0]!.stiff, true);
  const three = folder([{ text: 'Asked.' }], m);
  three.r.engine.send('rename notes to ideas');
  await three.r.idle();
  assert.equal(three.r.ops.length, 0);
  const four = folder([], m);
  four.r.engine.send('rename report to summary');
  await four.r.idle();
  assert.equal(four.names[0], 'summary.txt');
});

test('memory: another name that has consequences is not pressed from memory, even when that is allowed', async () => {
  const m = memory(), one = rig([{ calls: [['click', { element: 'e1' }]] }, { text: 'Pressed.' }], { routines: m });
  one.engine.send('press file');
  await one.idle();
  const two = rig([{ text: 'Shall I?' }], { routines: m, settings: { approvals: { send: 'allow' } } });
  two.engine.send('press send');
  await two.idle();
  assert.equal(two.ops.length, 0);
  assert.match(two.told(), /consequences/);
});

// ---- Without the model, and back again ----------------------------------------------------------

test('what Windows can be told is done without a look, and goes back exactly', async () => {
  const told: SystemDo[] = [];
  const r = rig([], { system: (w) => { told.push(w); return w.do === 'volume' ? { said: `The volume is at ${w.to}%.`, back: { do: 'volume', to: 55 } } : { said: 'Done.' }; } });
  r.engine.send('Set the volume to 30');
  await r.idle();
  assert.equal(r.texts().at(-1), 'The volume is at 30%.');
  r.engine.send('undo');
  await r.idle();
  assert.deepEqual(told, [{ do: 'volume', to: 30 }, { do: 'volume', to: 55 }]);
  assert.match(r.texts().at(-1)!, /^Undone: Set the volume to 30/);
  assert.equal(r.requests.length + r.ops.length + r.observations, 0);
  r.engine.send('take that back');
  await r.idle();
  assert.match(r.texts().at(-1)!, /nothing of mine/, 'once is enough');
});

test('what the system refuses is said, and nothing is there to undo', async () => {
  const r = rig([], { system: () => { throw new Error('No speakers.'); } });
  r.engine.send('mute');
  await r.idle();
  assert.equal(r.texts().at(-1), 'No speakers.');
  r.engine.send('undo');
  await r.idle();
  assert.deepEqual(r.ops.map((o) => o.kind), ['keys'], 'a plain undo is the one of the app');
});

test('a folder gets its name once there is a field for it, and the model steps in when there is none', async () => {
  const field = el('Name', 900, 'textbox', { value: 'New folder' });
  const r = rig([], { app: 'explorer.exe', routines: memory() });
  r.onPerform(async (op) => { if (op.kind === 'keys' && op.combos[0]!.key === 'n') r.focus(field); return { ok: true }; });
  r.engine.send('Make a new folder called Holiday here');
  await r.idle();
  assert.deepEqual(r.ops.map((o) => (o.kind === 'type' ? o.text : o.kind === 'keys' ? o.combos.map((c) => c.key).join() : o.kind)), ['n', 'Holiday', 'enter']);
  assert.equal(r.requests.length, 0);
  r.elements.set('e9', el('holiday', 900, 'listitem'));
  r.engine.send('Make a new folder called Holiday here');
  await r.idle();
  assert.match(r.texts().at(-1)!, /already/);
  assert.equal(r.ops.length, 3);
  const none = rig([{ text: 'This is no place for a folder.' }], { app: 'explorer.exe' });
  none.engine.send('make a folder called Holiday');
  await none.idle();
  assert.equal(none.requests.length, 1);
});

test('undo: the model gets every step with what was there before, and what was sent stays sent', async () => {
  const m = memory(), r = rig([
    { calls: [['click', { element: 'e1', why: 'Switch it off' }], ['type_text', { text: 'tea', why: 'Write tea' }], ['click', { element: 'e2', why: 'Send it' }]] }, { text: 'Sent.' },
    { calls: [['click', { element: 'e1', why: 'Switch it on again' }]] }, { text: 'It is on again.' },
  ], { routines: m, settings: { approvals: { send: 'allow' } } });
  r.elements.set('e1', el('Night light', 100, 'button', { state: '1,,' }));
  r.focus(el('Body', 500, 'textbox', { value: 'milk' }));
  r.engine.send('switch it off, write tea and send it');
  await r.idle();
  assert.equal(r.state.messages.at(-1)!.fix, 'undo', 'there is a button for it');
  r.engine.send('Undo what you just did');
  await r.idle();
  const told = r.told(2);
  assert.match(told, /Night light.{0,40}which was on/);
  assert.match(told, /Typed ..tea.{0,60}which held ..milk/);
  assert.match(told, /Send.{0,120}cannot be taken back/);
  assert.match(r.texts().at(-1)!, /^It is on again\. I cannot take this back: Clicked "Send"/);
  assert.equal(r.state.messages.at(-1)!.fix, undefined);
  assert.equal(m.list.length, 0);
});

test('undo: a question changes nothing, and a new conversation forgets', async () => {
  const r = rig([{ text: 'It says 5.' }, { calls: [['click', { element: 'e1' }]] }, { text: 'Clicked.' }]);
  r.engine.send('what does it say');
  await r.idle();
  assert.equal(r.state.messages.at(-1)!.fix, undefined);
  r.engine.send('click file');
  await r.idle();
  await r.engine.newConversation();
  r.engine.send('undo what you did');
  await r.idle();
  assert.match(r.texts().at(-1)!, /nothing of mine/);
});

const alarmClock = () => {
  const t = new Timers([], { save: () => {}, due: () => {} });
  return { hear: (s: string) => t.hear(s), drop: (id: string) => t.drop(id), t };
};

test('a reminder is noted without the model, also in the middle of a task, and can be undone', async () => {
  const timers = alarmClock(), r = rig([{ calls: [['click', { element: 'e1' }]] }, { text: 'Finished.' }], { timers });
  r.onPerform(async () => { r.engine.send('remind me tomorrow at 5 to call Mom'); return { ok: true }; });
  r.engine.send('click file');
  await r.idle();
  assert.equal(timers.t.list[0]!.what, 'call Mom');
  assert.equal(r.requests.length, 2, 'the task went on as if nothing had been said');
  assert.equal(r.texts().at(-1), 'Finished.');
  r.engine.send('set a timer for 10 minutes');
  assert.equal(r.engine.isRunning, false);
  assert.equal(r.state.messages.at(-1)!.fix, 'timers');
  r.engine.send('undo');
  await r.idle();
  assert.deepEqual(timers.t.list.map((x) => x.what), ['call Mom']);
  timers.t.stop();
});

test('what the user taught comes before a reminder', async () => {
  const timers = alarmClock(), r = rig([{ text: 'Looked.' }], { timers, settings: { lessons: [{ when: 'my reminders', then: 'look at the list on the wall' }] } });
  r.engine.send('my reminders');
  await r.idle();
  assert.equal(r.requests.length, 1);
  timers.t.stop();
});

test('a task whose time has come asks before it sends, also when that is allowed for good', async () => {
  const script = (): Reply[] => [{ calls: [['click', { element: 'e2' }]] }, { text: 'Sent.' }];
  const now = rig(script(), { settings: { approvals: { send: 'allow' } } });
  now.engine.send('press send');
  await now.idle();
  assert.equal(now.ops.length, 1);
  const later = rig(script(), { settings: { approvals: { send: 'allow' } } });
  later.engine.begin('press send');
  await later.until(() => later.state.approval !== null, 'the question');
  assert.equal(later.ops.length, 0);
  assert.ok(!later.state.messages.some((m) => m.role === 'user'), 'nobody said that just now');
  later.engine.approve(later.state.approval!.id, true);
  await later.idle();
  assert.equal(later.ops.length, 1);
});

test('nothing from a private app gets into what is remembered or undone', async () => {
  const m = memory(), r = rig([DARK, { text: 'I had a look.' }], { routines: m, settings: { privacy: { hiddenApps: ['demo'] } } });
  r.elements.set('e1', el('Secret plan', 100, 'button', { state: '0', value: 'hush' }));
  r.engine.send('turn on dark mode');
  await r.idle();
  r.engine.send('undo what you did');
  await r.idle();
  const told = r.told(1);
  assert.match(told, /These were your steps/);
  assert.doesNotMatch(told.slice(told.indexOf('These were your steps'), told.indexOf('Take them back')), /Secret plan|hush|Untitled/);
  assert.equal(m.list.length, 0);
});

test('undo: a folder made in a window goes by its place, and never with the undo of the file manager', async () => {
  const told: SystemDo[] = [], field = el('Name', 900, 'textbox', { value: 'New folder' });
  const r = rig([], { app: 'explorer.exe', system: (w) => { told.push(w); return { said: 'Gone.' }; } });
  r.onPerform(async (op) => { if (op.kind === 'keys' && op.combos[0]!.key === 'n') r.focus(field); return { ok: true }; });
  r.engine.send('make a folder called Holiday');
  await r.idle();
  const n = r.ops.length;
  r.engine.send('undo');
  await r.idle();
  assert.equal(r.ops.length, n);
  assert.deepEqual(told.map((t) => t.do === 'unfolder-here' && [t.window, t.name]), [['9', 'Holiday']]);

  const files = rig([{ calls: [['press_keys', { keys: 'f2' }], ['type_text', { text: 'ideas' }]] }, { text: 'Renamed.' }, { calls: [['press_keys', { keys: 'ctrl+z' }]] }, { text: 'By hand, then.' }], { app: 'explorer.exe' });
  files.engine.send('call it ideas');
  await files.idle();
  const before = files.ops.length;
  files.engine.send('undo what you did');
  await files.idle();
  assert.equal(files.ops.length, before, 'it could take back something of the user');
  assert.match(files.told(3), /also reaches what the user did/);
  // Asked for by the user, it is their own undo.
  const own = rig([], { app: 'explorer.exe' });
  own.engine.send('undo');
  await own.idle();
  assert.equal(own.ops.length, 1);
});

test('before something is deleted with a key, the question names it', async () => {
  const r = rig([{ calls: [['press_keys', { keys: 'delete' }]] }, { text: 'It stays.' }], { app: 'explorer.exe' });
  r.focus(el('lists', 100, 'listitem'));
  r.engine.send('get rid of it');
  await r.until(() => r.state.approval !== null, 'the question');
  assert.match(r.state.approval!.detail!, /^“lists”/);
  r.engine.approve(r.state.approval!.id, false);
  await r.idle();
  assert.equal(r.ops.length, 0);
});

/** A website with a search bar. `after` is the title once something was looked up. */
function website(over: Over, after: string | null, script: Reply[] = []) {
  const bar = el('Search', 400, 'combobox'), r = rig(script, { app: 'chrome.exe', ...over });
  r.elements.set('bar', el('Address and search bar', 0, 'textbox')).set('search', bar);
  let words = '';
  r.onPerform(async (op) => {
    if (op.kind === 'click') r.focus({ ...bar, focused: true, value: words });
    if (op.kind === 'type') r.focus({ ...bar, focused: true, value: words = op.text });
    if (op.kind === 'keys' && op.combos[0]!.key === 'enter' && after) r.title(after);
    return { ok: true };
  });
  return r;
}
const did = (ops: DesktopOp[]): string[] => ops.map((o) => (o.kind === 'type' ? o.text : o.kind === 'keys' ? o.combos.map((c) => [...c.modifiers, c.key].join('+')).join(' ') : `${o.kind} ${o.kind === 'click' ? o.at.x : ''}`));

test('a website is searched with its own search bar, without Claude', async () => {
  const r = website({ title: 'YouTube - Google Chrome', plan: { names: ['YouTube'], seek: { what: 'funny cats', site: 'YouTube', anew: true } } }, 'funny cats - YouTube - Google Chrome');
  r.engine.send('search for funny cats on youtube in chrome');
  await r.idle();
  assert.deepEqual([r.opened, did(r.ops), r.requests.length], [['YouTube'], ['click 440', 'funny cats', 'enter'], 0]);
  assert.equal(r.texts().at(-1), 'Looked up “funny cats” on YouTube.');
  assert.equal(r.armed, false);
});

test('a page that is in front already is not opened again, and old words are replaced', async () => {
  const r = website({ title: 'YouTube - Google Chrome', plan: { names: ['YouTube'], seek: { what: 'dogs', site: 'YouTube', anew: false }, rest: 'play the first one' } }, 'dogs - YouTube - Google Chrome', [{ text: 'It plays.' }]);
  const { onPerform } = r;
  assert.ok(onPerform);
  r.elements.set('search', el('Search', 400, 'combobox', { value: 'cats' }));
  r.onPerform(async (op) => {
    if (op.kind === 'click') r.focus(el('Search', 400, 'combobox', { value: 'cats' }));
    if (op.kind === 'type') r.focus(el('Search', 400, 'combobox', { value: op.text }));
    if (op.kind === 'keys' && op.combos[0]!.key === 'enter') r.title('dogs - YouTube - Google Chrome');
    return { ok: true };
  });
  r.engine.send('search for dogs and play the first one');
  await r.idle();
  assert.deepEqual([r.opened, did(r.ops)], [[], ['click 440', 'ctrl+a', 'dogs', 'enter']]);
  assert.match(r.told(), /play the first one/);
  assert.match(r.told(), /The results for “dogs” on YouTube are on the screen/);
});

test('when the search bar does nothing or is not there, Claude goes on, and is told to use the one of the site', async () => {
  const still = website({ title: 'YouTube - Google Chrome', plan: { names: ['YouTube'], seek: { what: 'dogs', site: 'YouTube', anew: false } } }, null, [{ text: 'Here they are.' }]);
  still.engine.send('search for dogs');
  await still.idle();
  assert.match(still.told(), /look for “dogs” on YouTube with the search bar of the site itself/);
  assert.equal(still.texts().at(-1), 'Here they are.');
  const off = website({ title: 'YouTube - Google Chrome', settings: { capture: { readControls: false } }, plan: { names: ['YouTube'], seek: { what: 'dogs', site: 'YouTube', anew: false } } }, null, [{ text: 'Here they are.' }]);
  off.engine.send('search for dogs');
  await off.idle();
  assert.deepEqual([off.ops.length, off.requests.length], [0, 1]);
});

test('looking something up on a site where people also write asks nothing', async () => {
  const r = website({ title: 'Reddit - The heart of the internet - Google Chrome', plan: { names: ['Reddit'], seek: { what: 'cats', site: 'Reddit', anew: false } } }, 'cats - Reddit Search! - Google Chrome');
  r.engine.send('search for cats');
  await r.idle();
  assert.deepEqual([did(r.ops).at(-1), r.state.approval, r.requests.length], ['enter', null, 0]);
});
