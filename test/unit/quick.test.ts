import assert from 'node:assert/strict';
import { test } from 'node:test';
import { parseSequence } from '../../src/services/input/keys.ts';
import { readQuick } from '../../src/services/agent/quick.ts';
import { Moves, readClaude } from '../../src/services/claude/talk.ts';

const does = (text: string, app = 'chrome.exe', platform: NodeJS.Platform = 'win32'): string => {
  const q = readQuick(text, { app, name: app === 'chrome.exe' ? 'Google Chrome' : 'Notepad' }, platform);
  return q ? q.keys?.join(' ') ?? (q.type === undefined ? String(q.scroll) : `type ${q.type}`) : 'Claude';
};

test('small things: said in the usual ways, and only when they are all that is said', () => {
  for (const [said, what] of [
    ['scroll down', '6'], ['Glyphs, scroll up please', '-6'], ['Can you scroll down a little?', '2'], ['scroll down a little', '2'], ['go to the top of the page', 'ctrl+home'], ['scroll all the way down to the bottom', 'ctrl+end'], ['scroll to the bottom', 'ctrl+end'],
    ['go back', 'alt+left'], ['New tab.', 'ctrl+t'], ['close this tab', 'ctrl+w'], ['next tab', 'ctrl+tab'], ['refresh', 'ctrl+r'], ['pause the music', 'playpause'], ['skip this song', 'nexttrack'],
    ['turn up the volume', Array(5).fill('volumeup').join(' ')], ['copy that', 'ctrl+c'], ['show desktop', 'win+d'], ['press enter', 'enter'], ['hit the escape key', 'escape'], ['press Ctrl + Shift + T', 'ctrl+shift+t'], ['press page down', 'pagedown'], ['type "hello, World"', 'type hello, World'],
    ['scroll down and click the first one', 'Claude'], ['go back to the email from Sam', 'Claude'], ['press play', 'Claude'], ['press next', 'Claude'], ['press the send button', 'Claude'], ['type a reply to Sam', 'Claude'], ['write "thanks" to Sam', 'Claude'], ['copy the first paragraph', 'Claude'], ['close this', 'alt+f4'], ['close chrome', 'alt+f4'], ['Close the Google Chrome window', 'alt+f4'], ['close spotify', 'Claude'], ['close the door', 'Claude'], ['close the email from Sam', 'Claude'], ['new table', 'Claude'], ['stop', 'Claude'], ['', 'Claude'], ['now', 'Claude'],
  ] as const) assert.equal(does(said), what, said);
});

test('small things: some only mean the same in a browser, some only on Windows', () => {
  assert.equal(does('go back', 'spotify.exe'), 'Claude');
  assert.equal(does('new tab', 'notepad.exe'), 'Claude');
  assert.equal(does('scroll down', 'notepad.exe'), '6');
  assert.equal(does('new tab', 'Google Chrome', 'darwin'), 'cmd+t');
  assert.equal(does('turn up the volume', 'Safari', 'darwin'), 'Claude');
  for (const said of ['go back', 'zoom in', 'louder', 'pause the music', 'next song', 'previous song', 'redo']) for (const p of ['win32', 'darwin'] as const) {
    const q = readQuick(said, { app: 'safari', name: 'Safari' }, p);
    if (q?.keys) assert.ok(parseSequence(q.keys).length, `${said}: every key has to exist`);
  }
});

test('the moves in an answer are known while it is still being written, however it is cut up', () => {
  const answer = '{"say":"Adding \\"tea\\" [now]","do":[["click",960,540],["type","a ] b \\" [ c\\\\"],["key","ctrl+s"]],"done":"Added."}';
  const whole = readClaude(answer);
  assert.equal(whole.done, 'Added.');
  for (const size of [1, 2, 3, 7, 1000]) {
    const m = new Moves(), at: number[] = [];
    for (let i = 0; i < answer.length; i += size) for (const _ of m.hear(answer.slice(i, i + size))) at.push(i);
    assert.deepEqual(m.calls.map((c) => [c.name, c.arguments]), whole.calls.map((c) => [c.name, c.arguments]), `in pieces of ${size}`);
    if (size === 1) assert.ok(at[0]! < answer.indexOf('["type"'), 'the first one long before the end');
  }
});

test('what is no move is not made early', () => {
  const early = (s: string): string[] => { const m = new Moves(); for (const c of s) m.hear(c); return m.calls.map((c) => c.name); };
  assert.deepEqual(early('{"done":"I would do: \\"do\\":[[\\"click\\",1,2]]"}'), []);
  assert.deepEqual(early('{"ask":"Which?","options":["a","b"]}'), []);
  assert.deepEqual(early('{"say":"x","do":[["click",1,2],["dance"],["click",3,4]]}'), ['click'], 'nothing after one that makes no sense');
  assert.deepEqual(early('{"say":"x","do":[]}'), []);
  assert.deepEqual(early('```json\n{"say":"x","do":[["key","enter","send"]]}\n```'), ['press_keys']);
  const last = readClaude('{"say":"x","do":[["click",1,2],["dance"]],"done":"All done."}');
  assert.deepEqual([last.calls.length, last.done], [1, undefined], 'an answer that was not carried out whole is not the last one');
});
