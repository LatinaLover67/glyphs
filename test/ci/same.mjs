// Asks the rules in TypeScript and those in Rust the same things, and wants the same answers.
//   node test/ci/same.mjs <glyphs-panel>
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import * as keys from '../../src/services/input/keys.ts';
import * as lessons from '../../src/services/agent/lessons.ts';
import { sum } from '../../src/services/agent/sums.ts';
import { readQuick } from '../../src/services/agent/quick.ts';
import * as risk from '../../src/services/agent/risk.ts';
import * as when from '../../src/services/timers/when.ts';
import * as timers from '../../src/services/timers/timers.ts';
import * as places from '../../src/services/apps/places.ts';
import * as bars from '../../src/services/apps/searchbar.ts';
import { nameOf, readRequest } from '../../src/services/apps/request.ts';
import { parseCall } from '../../src/services/agent/tools.ts';
import * as routines from '../../src/services/agent/routines.ts';
import { bare, vary } from '../../src/services/agent/pattern.ts';
import * as undo from '../../src/services/agent/undo.ts';
import { called, namesOf, sameName } from '../../src/services/agent/called.ts';
import { describe } from '../../src/services/agent/describe.ts';
import * as talk from '../../src/services/claude/talk.ts';
import { readModels } from '../../src/services/claude/models.ts';
import { familyOf, included } from '../../src/services/claude/spec.ts';
import { cover, isCoarse, viewOf } from '../../src/services/capture/view.ts';
import { isHiddenApp } from '../../src/services/capture/hidden.ts';
import { atRest } from '../../src/services/capture/rest.ts';
import * as intents from '../../src/services/voice/intents.ts';
import * as aloud from '../../src/services/voice/aloud.ts';
import { defaultSettings, mergeSettings } from '../../src/shared/settings.ts';

// ---- What is asked ----------------------------------------------------------------------------------------

/** Everything that stands in quotes in the tests and in the rules themselves. */
const heard = new Set();
const read = (dir) => readdirSync(dir).filter((f) => f.endsWith('.ts')).map((f) => readFileSync(`${dir}/${f}`, 'utf8'));
for (const text of [...read('test/unit'), ...read('src/services/agent'), ...read('src/services/apps'), ...read('src/services/timers')]) {
  for (const m of text.matchAll(/'((?:[^'\\\n]|\\.)*)'|"((?:[^"\\\n]|\\.)*)"|`((?:[^`\\$]|\\.)*)`/g)) {
    const s = (m[1] ?? m[2] ?? m[3]).replace(/\\u([0-9a-f]{4})/gi, (_, h) => String.fromCharCode(parseInt(h, 16))).replace(/\\n/g, '\n').replace(/\\(.)/g, '$1');
    if (s.length < 700) heard.add(s);
  }
}
/** Always the same chance, so that a difference can be found again. */
let seed = 7;
const roll = (n) => { seed = (seed * 48271) % 2147483647; return seed % n; };
const one = (a) => a[roll(a.length)];
const mix = (n, make) => Array.from({ length: n }, make);

const AT = ['at 5', 'at 7 am', 'at half past 4', 'at quarter to one', 'tomorrow', 'tonight', 'tonight at 1', 'in an hour and a half', 'in 10 minutes', 'in 2 days and 3 hours', 'every weekday at 9', 'every monday and friday evening', 'on the 31st', 'on february 30th', 'jan 5 at noon',
  'day after tomorrow at 14:30', 'next sunday', 'this evening', 'at 12', 'at midnight', 'around 3 o’clock', '17h30', 'at 25', 'every weekend at 10 am', 'on fridays at 6 pm', 'in 9999 weeks', 'today at 9 am', 'in the morning', 'daily at 8', '5.30 pm', 'wednesday the', 'in a minute'];
const DO = ['call Mom', 'open YouTube', 'turn off the lights', 'set the volume to 30%', 'write to Sam that we meet', 'close Chrome', 'the meeting', 'play music', 'check my mail', 'take out the trash', ''];
const LEAD = ['remind me to', 'remind me', 'set a reminder to', 'reminder:', 'set a timer for', 'wake me up', 'set an alarm for', '', 'please', 'from now on', 'Hey Glyphs,'];
const timed = mix(1500, () => { const [l, d, a] = [one(LEAD), one(DO), one(AT)]; return one([`${l} ${d} ${a}`, `${a} ${l} ${d}`, `${l} ${a} to ${d}`, `${l} ${a}`, `${l} ${a} ${one(AT)} ${d}`]).trim().replace(/ +/g, ' '); });
const PLACE = ['Google Docs', 'youtube', 'my downloads', 'the bluetooth settings', 'example dot com', 'https://a.com/x?y=1', 'a new google doc', 'display', 'videos', 'spotify in firefox', 'Gmail', 'wikipedia', 'some game', 'github.com/a/b'];
const THEN = ['and', ', then', '. Then', 'and then', ',', ';'];
const MORE = ['search for cats', 'write a poem', 'play the first one', 'google the weather', 'look up owls on wikipedia', 'search youtube for black cats', 'find me shoes on amazon', 'thanks', 'open twitch', 'search for the word owl', 'search for owls online in chrome'];
const opened = mix(1500, () => `${one(['open ', 'Hey Glyphs, can you please go to ', 'launch ', '', 'create ', 'show me ', 'start '])}${one(PLACE)} ${one(THEN)} ${one([...MORE, ...PLACE])}${one(['', ` ${one(THEN)} ${one([...MORE, ...PLACE])}`, ' please', '.'])}`);
const LONG = [...heard, ...timed, ...opened].map((s) => s.slice(0, 700));
const asked = [...new Set(LONG)];
const short = asked.filter((s) => s.length <= 200);

const FRONTS = [null, { app: 'chrome.exe', name: 'Google Chrome', title: 'Cats - YouTube - Google Chrome' }, { app: 'explorer.exe', name: 'File Explorer', title: 'Program Manager' }, { app: 'explorer.exe', name: 'File Explorer', title: 'Documents' }, { app: 'Discord.exe', name: 'Discord', title: 'general' }, { app: 'notepad.exe', name: 'Notepad', title: '' }];
const NOW = new Date(2026, 11, 30, 14, 5).getTime(), NIGHT = new Date(2027, 1, 28, 23, 50).getTime();

const ROLES = ['button', 'link', 'textbox', 'combobox', 'document', 'listitem', 'checkbox', 'other', 'menuitem'];
const NAMES = ['Send', 'Pay now', 'Delete file', 'OK', 'Share', 'Search', 'Search YouTube', 'Address and search bar', 'Recycle Bin', 'Allow', 'Next', 'Name', 'report.txt', 'Night light', 'Page 3 of 12', '', 'Don’t save', 'Search with Google or enter address', 'Open search', 'Clear search',
  'A very long name that goes on and on, because a whole card can be clicked, and it says pay', 'Поиск', 'Write a message', 'Search in this channel'];
const VALUES = [undefined, '', 'report.txt', 'notes', 'https://www.youtube.com/results?search_query=black+cats', 'summary'];
const element = () => {
  const role = one(ROLES), value = one(VALUES), state = one([undefined, '', '1', '0', '10']);
  return { role, name: one(NAMES), ...(value !== undefined && { value }), ...(state !== undefined && { state }), bounds: { x: roll(900), y: roll(700), width: roll(400), height: roll(120) }, enabled: roll(8) > 0, focused: false, secret: roll(12) === 0 };
};
const maybe = () => (roll(5) ? element() : null);
const APPS = ['chrome.exe', 'explorer.exe', 'cmd.exe', 'Discord.exe', 'notepad.exe', 'WINWORD.EXE', 'nautilus', 'OUTLOOK.EXE', ''];
const TITLES = ['Inbox - Gmail', 'Cats - YouTube and 3 more pages - Personal - Microsoft\u200b Edge', 'Run', 'Shut Down Windows', 'Program Manager', '', 'Home / X', '(3) WhatsApp', 'Amazon.com. Spend less.', 'YouTube - Google Docs', 'example.com: Search'];
const COMBOS = ['enter', 'ctrl+a', 'delete', 'ctrl+a, delete', 'alt+f4', 'shift+delete', 'space', 'ctrl+a, ctrl+c, a', 'ctrl+a ctrl+v', 'meta+backspace', 'shift+enter', 'tab tab enter', 'ctrl+a right b'];
const EFFECT = ['none', undefined, 'send', 'purchase', 'share', 'delete', 'system', 'credentials', 'nonsense'];
const riskInput = () => ({
  app: one(APPS), title: one(TITLES), ...(roll(2) && { declared: one(EFFECT) }), ...(roll(3) === 0 && { selected: true }),
  ...one([() => ({ kind: 'click', target: maybe() }), () => ({ kind: 'drag', target: maybe() }), () => ({ kind: 'type', text: one(['hello', 'a\nb', '4111 1111 1111 1111', '4111-1111-1111-1112', '']), focused: maybe() }), () => ({ kind: 'keys', combos: keys.parseSequence(one(COMBOS)), focused: maybe() }), () => ({ kind: 'open', name: one(['cmd', 'Terminal', 'Command Prompt', 'Paint', 'regedit.exe']) })])(),
});
const windowOf = () => (roll(6) ? { id: 'w1', pid: 1, app: one(APPS), title: one(TITLES), name: one(['Google Chrome', 'Notepad', '']), bounds: { x: 0, y: 0, width: 9, height: 9 }, focused: true, minimized: false, protected: false } : null);

const ASKS = ['rename report to summary', 'turn on night light', 'search for cats', 'open notes and type hello world', 'make a folder called big ideas', 'type report', 'rename a to b', 'open settings', 'launch the summary'];
const SAID = [...ASKS, 'rename notes to ideas', 'Hey Glyphs, please rename my shopping list to Sam’s list.', 'switch HDR on', 'enable bluetooth', 'activate the night light', 'search for black dogs', 'rename notes to ideas.md', 'rename notes to my dog', 'create a directory named cats', 'rename to', '', 'type goodbye', 'rename summary to report',
  'open cats and type hello world', 'turn off night light', 'rename the report to the summary please', 'open notes and type hello', 'rename one two three four five six seven to x', 'make a folder called small ideas now'];
const click = () => ({ do: 'click', app: 'explorer.exe', button: 'left', count: 1, modifiers: [], why: one(['Click it', 'Rename report to summary', 'Open  Notes']), on: { role: 'textbox', name: one(['name', 'report', 'night light', 'page #', 'big ideas', 'x']), state: '', ...one([{}, {}, { about: 'report', ext: '.txt' }, { holds: 'abc' }]) } });
const typed = () => ({ do: 'type', app: 'explorer.exe', text: one(['summary.txt', 'summary', 'cats', 'hello world', 'Big Ideas', 'b', 'report summary']), submit: false, into: 'textbox|', why: 'Type' });
const step = () => one([click, typed, () => ({ do: 'open', name: 'notes', why: '' }), () => ({ do: 'keys', app: 'explorer.exe', keys: ['ctrl+l'], into: '', why: 'x', along: true })])();
const routine = () => ({ ask: one(ASKS), steps: mix(roll(3) + 1, step), whole: true, rules: '', used: 1, at: 0 });

const why = () => one([{}, { why: 'Open the File menu' }, { why: 'x'.repeat(200) }, { why: null }]);
const effect = () => { const e = one(EFFECT); return e === undefined ? {} : { effect: e }; };
const at = () => one([{}, { x: 10, y: 20.5 }, { x: '10', y: ' 20 ' }, { coordinate: [3, '4'] }, { x: [5, 6] }, { element: 'e12' }, { point: [1, 2, 3] }, { x: 'left' }]);
const CALLS = {
  click: () => ({ ...at(), ...why(), ...effect(), ...one([{}, { button: 'right', count: 2 }, { count: '3', modifiers: 'ctrl+shift' }, { count: 4 }, { count: 1.5 }, { modifiers: ['ctrl'], called: 'Save' }, { button: 'up' }]) }),
  move: () => ({ ...at(), ...why() }),
  drag: () => ({ from: one([[1, 2], { x: 1, y: 2 }, [1], null]), to: one([[3, '4'], { x: 3, y: 4 }]), ...why(), ...effect() }),
  scroll: () => ({ ...at(), direction: one(['up', 'down', 'left', 'sideways']), ...one([{}, { amount: 3 }, { amount: '31' }, { amount: 0.5 }]) }),
  type_text: () => ({ text: one(['hello', 'a "b" \n c', 'report', 'Report.txt', 5, 'x'.repeat(8001)]), ...one([{}, { submit: true }, { submit: 'yes' }]), ...why(), ...effect() }),
  press_keys: () => ({ ...one([{ keys: ['ctrl+s', 'enter'] }, { keys: 'tab' }, { key: 'escape' }, { keys: [] }, { keys: [1] }, {}]), ...why(), ...effect() }),
  open_app: () => ({ name: one(['Paint', '', 'x'.repeat(101)]), ...why() }),
  focus_window: () => ({ window: one(['w2', 2]), ...why() }),
  look: () => one([{}, { screen: 2 }, { screen: '1' }, { screen: 1.5 }]),
  wait: () => one([{}, { seconds: 2 }, { seconds: 31 }, { seconds: '0.5' }]),
  draw: () => ({ shapes: one([[{ kind: 'box', element: 'e1', label: 'Here' }, { kind: 'circle', x: 1, y: 2, x2: 3, y2: 4 }], [{ kind: 'star' }], [], Array(13).fill({ kind: 'text' })]), ...one([{}, { keep: true }]) }),
  set_plan: () => ({ steps: one([[{ title: 'One', status: 'doing' }], [{ title: 'x'.repeat(81), status: 'todo' }], [{ title: 'One' }], 'none']) }),
  ask_user: () => ({ question: one(['Which one?', 'x'.repeat(301)]), ...one([{}, { options: ['A', 'B'] }, { options: ['1', '2', '3', '4', '5'] }]) }),
  fly: () => ({}),
};
const call = () => { const name = one(Object.keys(CALLS)); return [name, CALLS[name]()]; };
const fine = (names) => { for (;;) { const name = one(names), args = CALLS[name](); try { parseCall(name, JSON.stringify(args)); return { name, args }; } catch { /* Another one. */ } } };
const touched = () => (roll(6) ? { front: windowOf(), control: maybe(), ...(roll(2) && { among: roll(3) }), ...(roll(2) && { scene: one(['s1', 's2']) }) } : null);
const task = () => mix(roll(4) + 1, () => (roll(5) ? { ...fine(['click', 'click', 'type_text', 'press_keys', 'open_app', 'drag', 'wait', 'look']), touched: touched(), along: roll(3) === 0 } : { scene: one(['s1', 's3']), shape: 'p1', control: maybe() }));
const PATCHES = [{}, null, { voice: { key: 'F2', rate: 1.5 } }, { voice: { key: 'A' } }, { ink: '#FF0000' }, { ink: 'red' }, { cursorInk: '' }, { approvals: { send: 'allow', purchase: 'allow' } }, { approvals: { send: 'never' } }, { lessons: [{ when: 'a', then: 'b' }] }, { lessons: [{ when: 'a', then: '' }] }, { claude: { model: 'claude-opus-5-5', effort: 'xhigh' } }, { claude: { model: 'default' } },
  { privacy: { history: '7d', hiddenApps: ['X'], keepScreenshots: true } }, { control: { cursorSpeed: 'instant', typingDelayMs: 81 } }, { maxSteps: 500, unknown: { a: 1 } }, { voice: null }, { theme: 'dark', motion: 'system', autoUpdate: false, startup: false, welcomed: true }, { voice: { who: 'system', speak: 'off' } }, { capture: { rate: 0 } }, { capture: { readControls: false, display: '2' } }];

// ---- What TypeScript says ---------------------------------------------------------------------------------------

const tried = (f) => { try { return f(); } catch { return { error: true }; } };
const find = (t) => (t.kind === 'search' ? places.searchFor(t.what, t.on) : places.findPlace(t.what, { platform: 'win32', loose: false, create: t.create }) ?? guess(t));
const guess = (t) => { const a = places.readAddress(nameOf(t)); return a && { kind: 'web', name: a.hostname, url: a.href }; };
const { FRAME } = talk;
const move = (c) => [c.name, JSON.parse(c.arguments)];
const RULES = {
  parseCombo: (s) => tried(() => keys.parseCombo(s)),
  parseSequence: (s) => tried(() => keys.parseSequence(s)),
  formatCombo: keys.formatCombo,
  words: lessons.words,
  core: lessons.core,
  readLesson: lessons.readLesson,
  learn: lessons.learn,
  apply: lessons.apply,
  sum: (s) => { const v = sum(s); return v === null ? null : [v, v.toLocaleString('en', { maximumFractionDigits: 8 })]; },
  readQuick: (s, front, platform, now) => readQuick(s, front, platform, new Date(now)),
  assess: (i) => [risk.assess(i), risk.wipes(i)],
  isMessaging: risk.isMessaging,
  followSelection: risk.followSelection,
  readWhen: (s, now) => {
    const w = when.readWhen(s, 0);
    const settle = (morning) => { const t = when.settle(w.when, now, morning); return t === 'over' ? null : [t.at, t.every ?? null, when.sayWhen(t.at, t.every, now)]; };
    return w && [w.when, w.end, settle(false), settle(true)];
  },
  readTimer: timers.readTimer,
  timers: (all, now) => {
    let time = now, due = [];
    const t = new timers.Timers([], { save: () => {}, due: (x) => due.push(x.what), now: () => time });
    const said = all.map((s, i) => { time = now + i * 1000; const a = t.hear(s); time += 500; due = []; t.check(); return [a && [a.said, a.id !== undefined], due]; });
    t.stop();
    return [said, t.list.map((x) => [x.kind, x.what, x.at])];
  },
  findPlace: (s, windows, loose, create) => places.findPlace(s, { platform: windows ? 'win32' : 'linux', loose, create }),
  searchFor: places.searchFor,
  readAddress: (s) => { const a = places.readAddress(s); return a && [a.href, places.isHarmless(a)]; },
  siteIn: places.siteIn,
  shows: places.shows,
  bareName: places.bareName,
  readRequest: (s, here) => readRequest(s, async (t) => find(t), guess, (p) => (p.kind === 'web' ? p.name : null), here),
  searchBar: (all) => { const f = (p) => bars.findSearchBar(all, p), a = f(false); return [all.map(bars.isSearchBar), bars.addressIn(all), a && [[a.at.x, a.at.y], a.on.name, a.button], f(true)?.on.name ?? null]; },
  landed: bars.landed,
  parseCall: (name, args) => tried(() => parseCall(name, JSON.stringify(args))),
  askOf: routines.askOf,
  bare,
  vary,
  trace: (ask, taught, steps, said) => {
    const t = new routines.Trace(ask, taught);
    for (const s of steps) if (s.name) t.add(parseCall(s.name, JSON.stringify(s.args)), s.touched, s.along); else t.settled(s);
    const r = t.result(said, 5);
    return [r, r && routines.speaksForItself(r)];
  },
  scene: (front, elements, c, s) => {
    const o = { front, elements: new Map(elements) };
    return [routines.sceneAt(o, c), routines.count(o, c), routines.lookOf(c), routines.fits(s, c), routines.hit(c)?.name ?? null, routines.match(s, o, c)];
  },
  readUndo: undo.readUndo,
  deedOf: (name, args, t, category) => undo.deedOf(parseCall(name, JSON.stringify(args)), t, category),
  askBack: (d) => [undo.askBack(d), undo.stays(d.deeds)],
  instructions: talk.instructions,
  tell: (turns, fresh, taught) => talk.tell(turns, { fresh, taught }),
  announcedBy: talk.announcedBy,
  readClaude: (s) => { const r = talk.readClaude(s); return [r.text, r.calls.map(move), r.next, r.done]; },
  moves: (parts) => { const m = new talk.Moves(); return parts.map((p) => m.hear(p).map(move)); },
  describe: (front, elements, hidden, width, note, before) => describe({ front, elements: new Map(elements), hidden, view: { width }, image: FRAME }, note, before),
  called: (all, name) => [called(new Map(all), name).map((e) => e[0]), namesOf(new Map(all))],
  sameName,
  readModels,
  included: (id, plan) => [included(id, plan), familyOf(id)],
  viewOf: (screen, focus) => { const v = viewOf(screen, focus, FRAME); return [v, isCoarse(v, FRAME)]; },
  cover,
  isHiddenApp,
  atRest: ([since, quietMs, maxMs, begun, now, change, big], only) => atRest({ since, quietMs, maxMs, big: only }, begun, now, { change, big }),
  heard: (s) => [intents.wakes(s), intents.dropName(s), intents.readIntent(s), intents.isPhantom(s)],
  aloud: (s) => [aloud.isEnglish(s), aloud.spoken(s), aloud.parts(aloud.spoken(s))],
  mergeSettings: (p) => tried(() => mergeSettings(defaultSettings(), p)),
};

const PLACES = [[960, 540], ['100', 200.5], ['Next'], ['  Save  '], [1], ['x', 'y'], [null, 2], ['']];
const ACTIONS = [...PLACES.flatMap((p) => ['click', 'double', 'triple', 'right', 'move'].flatMap((k) => [[k, ...p], [k, ...p, 'send'], [k, ...p, 'sent']])), ['type', 'send'], ['type', 'a', 'send'], ['type', 5], ['type', true, 'delete'], ['type'], ['type', 'x ] " \\ é 😀\n'], ['key', 'ctrl+a', 'delete'],
  ['key', 'ctrl+a', 'delete', 'delete'], ['key'], ['scroll', 1, 2, 'up', 3], ['scroll', 1, 2, 'sideways', 99], ['scroll', 1, 2], ['scroll', 1, 2, 'down', 2.5], ['drag', 1, 2, 3, 4], ['drag', 1, 2, 3], ['drag', 1, 2, 3, 4, 'share'], ['look'], ['wait'], ['wait', 99], ['wait', '2'], ['wait', 0],
  ['open', 'Paint'], ['open', ''], ['open', 0], ['open', 'x'.repeat(120), 'system'], ['fly', 1], 'click', [], [['a']], ['click', 1e9, -5]];
const reply = () => {
  const o = { ...(roll(5) && { say: one(['Click it', ' Type [it] in ', 'x'.repeat(90), 5, '', 'Say "yes" \\ é']) }), ...(roll(8) && { do: mix(roll(5), () => one(ACTIONS)) }), ...(roll(2) && { done: one(['There.', ' ', '', 7]) }), ...(roll(9) === 0 && { ask: one(['Which?', '', 'x'.repeat(300)]), options: one([undefined, ['a', 1, null, [1, 2], 'e'], 'a']) }) };
  const s = JSON.stringify(o, null, roll(4) ? 0 : 1);
  return one([s, s, s, '```json\n' + s + '\n```', `Sure: ${s}`, s.slice(0, roll(s.length) + 1), s.replace(']', ']]')]);
};
const pieces = (s) => { const out = []; for (let at = 0; at < s.length;) { const n = roll(12) + 1; out.push(s.slice(at, at + n).replace(/[\ud800-\udbff]$/, '')); at += out.at(-1).length || 2; } return out; };
const PICTURE = 'data:image/jpeg;base64,/9j/4AAQ';
const GIVEN = [{ name: 'a.txt', kind: 'text', text: 'x </file> <FILE name>' }, { name: 'b.png', kind: 'image', image: PICTURE, thumb: PICTURE }, { name: 'c.pdf', kind: 'pdf', pdf: 'JVBERi0=' }, { name: 'long.txt', kind: 'text', text: 'word '.repeat(30_000) }, { name: 'odd', kind: 'image', image: 'data:text/plain,x', thumb: '' }];
const turn = () => one([
  () => ({ role: 'user', text: one(['hello', '[It is late.]', '[a] b', 'x'.repeat(8100), '[two\nlines]']), ...(roll(3) === 0 && { files: mix(roll(3) + 1, () => one(GIVEN)) }) }),
  () => ({ role: 'assistant', text: one(['', 'Fine.', 'y'.repeat(500)]), calls: mix(roll(3), () => ({ id: 'c1', name: 'click', args: {}, arguments: '{}' })), ...(roll(2) && { did: one(['', 'Click it']) }) }),
  () => ({ role: 'tool', callId: 'c1', name: 'click', text: one(['Clicked.', 'Error: no', 'Typed 5 characters.', 'z'.repeat(700), 'Not run: x']) }),
  () => ({ role: 'observation', text: one(['', 'The window in front is "a".']), images: mix(roll(3), () => one([PICTURE, PICTURE, 'data:image/png;base64,', 'nothing'])) }),
])();
const box = () => ({ x: roll(4000) - 1000, y: roll(3000) - 800, width: roll(4000) / 2, height: roll(2400) / 2 });
const listed = () => ({ value: one(['opus', 'default', 'claude-opus-5-5', 'Odd!', 'sonnet', 'haiku']), displayName: one(['Opus 5.6', 'Older']), ...(roll(2) && { resolvedModel: one(['claude-opus-5-6', 'claude-opus-5-5', 'claude-sonnet-5-6']) }), ...(roll(2) && { overflow: roll(2) > 0 }), ...(roll(2) && { supportedEffortLevels: one([['high', 'low'], ['low', 'medium', 'high', 'xhigh', 'max', 'ultra'], []]) }) });

const questions = [];
const put = (f, ...a) => questions.push([f, JSON.parse(JSON.stringify(a))]);
for (const s of asked) {
  for (const f of ['words', 'core', 'readLesson', 'sum', 'askOf', 'bare', 'readUndo', 'bareName', 'readAddress', 'siteIn']) put(f, s);
  put('readQuick', s, one(FRONTS), one(['win32', 'win32', 'linux', 'darwin']), NOW);
  put('readTimer', s, one([NOW, NIGHT]));
  put('readWhen', s, one([NOW, NIGHT]));
  put('readRequest', s, one([null, null, 'YouTube']));
  put('findPlace', s, roll(4) > 0, roll(2) > 0, roll(5) === 0);
  put('isMessaging', s, one(TITLES));
}
const HAILS = ['', 'Hey Glyphs, ', 'hey, glyphs. Wake up! ', 'Um, ok glifs wake-up and ', 'Hi clips ', 'Glyphs: ', 'Hey glyphs wake up my ', 'glyphssomething '];
for (const s of [...asked, 'stop', 'Stop it, please!', 'hold on a second', 'no no', "don't send it", 'Thank you.', '♪♪', '[Music]', '…', 'ok', '']) { for (const c of HAILS) put('heard', c + s); put('heard', `${s}, Glyphs.`); put('aloud', s); }
for (let i = 0; i < 1500; i++) put('aloud', mix(roll(6) + 1, () => one([...asked, 'Dr. Who is 5 km away.', 'It is 20 °C, or 3.5 m², and 7x8 = 56', 'See https://www.example.com/a?b=1 or [notes](x.txt).', 'Press Ctrl+S\nor Cmd + Shift+ 4', 'summary.txt is done… 😀', 'at 9 a.m. on Friday', 'Привет', '“Fine,” said Mr. X; so it is', '10 ÷ 2 kg GB 5GB'])).join(one([' ', '. ', ', and ', '\n\n']))));
// All names of sites and settings, and what is said the same way everywhere, in every kind of window.
const names = [...new Set([...heard].flatMap((s) => s.split('|')).map((s) => s.replace('!', '')))].filter((s) => s.length < 90);
for (const s of names) {
  for (const f of FRONTS) put('readQuick', s, f, one(['win32', 'linux', 'darwin']), NOW);
  put('findPlace', s, true, true, false);
  put('findPlace', `${s} settings`, true, false, false);
  put('siteIn', `Cats - ${s} - Personal - Microsoft Edge`);
}
for (const s of short) { put('parseCombo', s); put('parseSequence', s); }
for (const s of [...COMBOS, 'Control-Shift-T', 'cmd+S', 'ctrl++', '-', 'f24', 'f25', 'Return', 'a+b', 'ctrl+ctrl+a', 'page_down']) { put('parseSequence', s); try { for (const p of ['win32', 'darwin', 'linux']) for (const c of keys.parseSequence(s)) put('formatCombo', c, p); } catch { /* That is asked above. */ } }
for (const s of AT) for (const n of [NOW, NIGHT]) put('readWhen', s, n);
for (const s of ['3+4*2', '2^3^2', '1,234 plus 6', '15% of 80', '7 x 6', '1/3', '2/3', '1e5+1', '0.000000005+0', '10/0', '-(3+4)', '((2))+1', '99999999*99999999', '1 2+3', '0.1+0.2', '3-3', '1-1.0000001', '5 over 2', '12 divided by 5 minus 1', '1000000*1.5']) put('sum', s);
for (const s of TITLES) for (const n of ['YouTube', 'example.com', 'Amazon', 'WhatsApp', 'Google Docs', 'X', 'www.example.com']) put('shows', s, n);
for (const [what, on] of [['cats & dogs', 'google'], ['cats', 'youtube'], [' ', 'google'], ['a', 'netflix'], ['a', 'instagram'], ['ü "x"', 'bing'], ['a', 'www.example.com'], ['a', 'nowhere']]) put('searchFor', what, on);
for (const t of [...TITLES, 'black cats - YouTube', 'Just a moment...']) for (const v of ['https://x.com/search?q=black+cats', 'https://a.com/black%20cats', '100%', '']) put('landed', 'Black Cats', t, v);
const LESSONS = [{ when: 'homework', then: 'open Google Classroom' }, { when: '', then: 'always answer in German' }, { when: 'my music', then: 'open Spotify.' }, { when: '', then: 'x'.repeat(490) }, { when: '', then: 'y'.repeat(490) }, { when: 'Homework!', then: 'open Khan Academy' }];
for (const s of ['homework', 'Please, homework', 'open my music in chrome', 'do it', ...ASKS]) for (let n = 0; n <= LESSONS.length; n++) put('apply', s, LESSONS.slice(0, n));
for (const l of LESSONS) put('learn', LESSONS, l);
for (const i of mix(4000, riskInput)) put('assess', i);
for (const s of COMBOS) for (const on of [true, false]) put('followSelection', keys.parseSequence(s), on);
for (let i = 0; i < 1500; i++) put('searchBar', mix(roll(6), element));
for (const [name, args] of mix(4000, call)) put('parseCall', name, args);
for (let i = 0; i < 3000; i++) put('vary', routine(), one(SAID));
for (let i = 0; i < 3000; i++) put('trace', one(ASKS), one([[], ['b', 'a', 'Ä']]), task(), one(['Done.', 'I could not do it', 'It is not there.']));
for (let i = 0; i < 2000; i++) { const all = mix(roll(5) + 1, element).map((e, n) => [`e${n + 1}`, e]), c = roll(4) ? one(all)[1] : null; const s = step(); put('scene', windowOf(), all, roll(3) && c ? { ...c, within: element() } : c, roll(2) && c && s.do === 'click' ? { ...s, app: 'chrome.exe', on: { ...s.on, role: c.role, name: c.name.toLowerCase(), state: c.state ?? '' } } : s); }
for (let i = 0; i < 1500; i++) { const c = fine(['click', 'type_text', 'press_keys', 'open_app', 'drag', 'wait']); put('deedOf', c.name, c.args, touched(), one([null, 'send', 'delete', 'purchase'])); }
for (const ask of ['', 'send it']) put('askBack', { ask, at: 0, deeds: [{ text: 'Typed "a"' }, { text: 'Clicked "Send", to send it', gone: true }] });
for (const p of ['win32', 'darwin', 'linux']) put('instructions', p);
for (const s of [...asked.filter((s) => s.includes('{')), 'Fine.', '', ...mix(4000, reply)]) { put('readClaude', s); put('announcedBy', s); put('moves', pieces(s)); }
for (let i = 0; i < 1500; i++) put('tell', mix(roll(i % 50 ? 9 : 90) + 1, turn), roll(2) > 0, one([[], ['Be brief', 'homework: open it']]));
const named = () => mix(roll(9), element).map((e, n) => [`e${n + 1}`, roll(3) ? e : { ...e, name: one(['Next', 'next →', 'NEXT', '→', '+', ' Next ', 'Next page']), bounds: one([{ x: 1, y: 1, width: 9, height: 9 }, { x: 0, y: 0, width: 20, height: 20 }, { x: 50, y: 50, width: 9, height: 9 }]) }]);
for (let i = 0; i < 3000; i++) {
  put('called', named(), one(['Next', 'next', '→', '+', 'Search', 'OK', '']));
  put('describe', roll(5) ? { ...FRONTS[1], ...windowOf(), title: one([...TITLES, 'x'.repeat(100)]), protected: roll(4) === 0 } : null, named(), one([[], ['1Password'], ['your own panel'], ['KeePass', 'your own panel']]), one([1920, 2560]), one(['', 'Try it.']), roll(4));
  put('viewOf', { x: 0, y: 0, width: one([1920, 2560, 1366]), height: one([1080, 1440, 768]) }, roll(5) ? box() : null);
  put('cover', box());
  put('atRest', [1000, one([0, 60, 100, 300, 600]), one([600, 900, 3000]), 1000 + roll(100), 1000 + roll(4000), 900 + roll(3000), 900 + roll(3000)], roll(2) > 0);
}
for (const w of [...FRONTS.slice(1), { app: 'KeePass.exe', name: 'KeePass', title: '' }, { app: '1password beta.app', name: '', title: '' }, { app: 'chrome.exe', name: 'Chrome', title: 'Vault - BITWARDEN' }]) for (const h of [['1Password', 'Bitwarden', 'KeePass'], [], [' x ', 'a'], ['Discord.exe']]) put('isHiddenApp', w, h);
for (let i = 0; i < 400; i++) put('readModels', roll(20) ? mix(roll(6), listed) : one([null, 'x', [{ value: 1 }]]));
for (const id of ['opus', 'claude-opus-5-5', 'fable', 'claude-fable-5-2', 'haiku', 'mythos', 'claude-']) for (const plan of ['', 'pro', 'max', 'Max 20x', 'team', 'ultra', 'enterprise']) put('included', id, plan);
for (const p of PATCHES) put('mergeSettings', p);
for (let i = 0; i < 300; i++) put('timers', [...mix(4, () => one(timed)), one(['snooze', 'remind me again in 5 minutes', 'cancel all timers', 'what reminders do i have', 'cancel the reminder to call mom', 'cancel my timer']), 'remind me in 1 second to stand up', 'x', 'snooze for 2 minutes', 'list my reminders'], NOW);

// ---- Are they the same? ------------------------------------------------------------------------------------------

/** The order of keys means nothing, nor does the kind of space in "5:00 PM". */
const flat = (v) => JSON.stringify(v ?? null, (_, x) => (x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x)).replace(/[\u202f\u00a0]/g, ' ');
let start = performance.now();
const here = [];
for (const [f, a] of questions) here.push(flat(await RULES[f](...structuredClone(a))));
console.log(`${questions.length} questions, TypeScript took ${Math.round(performance.now() - start)} ms`);
if (process.argv[2]) {
  start = performance.now();
  const ran = spawnSync(process.argv[2], ['same'], { input: questions.map((q) => JSON.stringify(q)).join('\n'), maxBuffer: 1 << 30, encoding: 'utf8' });
  if (ran.status !== 0) console.log(`Rust ended with ${ran.status}: ${ran.error ?? ran.stderr.slice(0, 2000)}`);
  const there = (ran.stdout ?? '').trimEnd().split('\n').map((l) => { try { return flat(JSON.parse(l)); } catch { return l; } });
  console.log(`Rust took ${Math.round(performance.now() - start)} ms`);
  const bad = new Map();
  questions.forEach(([f, a], i) => { if (here[i] !== there[i]) bad.set(f, [...(bad.get(f) ?? []), `${JSON.stringify(a).slice(0, 500)}\n     was  ${here[i].slice(0, 400)}\n     is   ${(there[i] ?? 'nothing').slice(0, 400)}`]); });
  for (const [f, all] of bad) console.log(`${f}: ${all.length} of ${questions.filter((q) => q[0] === f).length} differ\n${all.slice(0, 5).map((s) => `  ${s}`).join('\n')}`);
  console.log(bad.size || ran.status !== 0 ? 'NOT the same' : 'All the same');
  process.exitCode = bad.size || ran.status !== 0 ? 1 : 0;
} else {
  const told = {};
  questions.forEach(([f], i) => { told[f] ??= [0, 0]; told[f][0]++; if (here[i] !== 'null' && here[i] !== '{"error":true}') told[f][1]++; });
  console.log(Object.entries(told).map(([f, [n, m]]) => `${f} ${n} (${m} with an answer)`).join('\n'));
}
