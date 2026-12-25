import assert from 'node:assert/strict';
import { test } from 'node:test';
import { parseSequence } from '../../src/services/input/keys.ts';
import { readQuick } from '../../src/services/agent/quick.ts';
import { sum } from '../../src/services/agent/sums.ts';
import { readUndo } from '../../src/services/agent/undo.ts';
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

test('Windows is told directly, but only what is meant without a doubt', () => {
  const say = (text: string, app = 'notepad.exe', title = ''): unknown => { const q = readQuick(text, { app, name: 'X', title }, 'win32', new Date(2026, 11, 25, 16, 5)); return q ? q.system ? Object.values(q.system).join(' ') : q.fill ? `${q.keys} ${q.fill}` : q.keys?.join() ?? q.said : 'Claude'; };
  for (const [said, what] of [
    ['volume to 30', 'volume 30'], ['Set the volume to 30%.', 'volume 30'], ['turn the volume down to 15 percent', 'volume 15'], ['volume 0', 'volume 0'], ['full volume', 'volume 100'], ['set volume to max', 'volume 100'], ['volume to 130', 'Claude'], ['turn the volume up 10', 'Claude'],
    ['mute', 'mute true'], ['unmute my computer', 'mute false'], ['turn off the sound', 'mute true'], ['turn on sound', 'mute false'], ['mute Sam', 'Claude'], ['mute the tab', 'Claude'],
    ['turn on dark mode', 'dark true'], ['dark mode off', 'dark false'], ['switch to light mode', 'dark false'], ['turn light mode off', 'dark true'], ['enable dark mode', 'dark true'], ['dark mode', 'dark true'], ['turn on dark mode in YouTube', 'Claude'], ['is dark mode on', 'Claude'],
    ['lock my computer', 'lock'], ['lock the door', 'Claude'], ['take a screenshot', 'win+printscreen'], ['take a screenshot and send it to Sam', 'Claude'], ['save this', 'ctrl+s'], ['save the picture', 'Claude'],
    ['make a new folder called Trip on my desktop', 'folder Trip desktop'], ['create a folder in documents called Tax 2026', 'folder Tax 2026 documents'], ['make a folder named "My Stuff" in my downloads folder', 'folder My Stuff downloads'], ['make a folder called Trip', 'Claude'], ['make a folder called a/b on my desktop', 'Claude'], ['make a folder called .. on my desktop', 'Claude'], ['make a folder called Trip and put the photos in it', 'Claude'], ['make a folder called con on my desktop', 'Claude'],
    ['what time is it?', 'It is 4:05\u202fPM.'], ['what’s the date today', 'It is Friday, December 25, 2026.'], ['what is 18 times 240', '4,320.'], ['18*240=', '4,320.'], ['what time is it in Tokyo', 'Claude'],
  ] as const) assert.equal(String(say(said)).replace(/4:05\s/, '4:05\u202f'), what, said);
  assert.equal(say('mute', 'zoom.exe'), 'Claude', 'it may be the microphone');
  assert.equal(say('make a folder called Trip here', 'explorer.exe', 'Photos'), 'ctrl+shift+n Trip');
  assert.equal(say('make a folder called Trip', 'explorer.exe', 'Program Manager'), 'folder Trip desktop');
  assert.equal(say('find black tea on this page', 'msedge.exe'), 'ctrl+f black tea');
  assert.equal(say('find black tea on this page'), 'Claude');
  assert.equal(say('save this', 'msedge.exe'), 'Claude', 'a browser would save the page as a file');
});

test('sums', () => {
  for (const [said, v] of [['18*240', 4320], ['15% of 80', 12], ['(3 + 4) / 2', 3.5], ['2^3^2', 512], ['-3 + 5', 2], ['1,200 plus 34', 1234], ['0.1+0.2', 0.3], ['10 - 2 - 3', 5], ['20 divided by 4 times 5', 25], ['3 x 4', 12],
    ['5', null], ['5 apples + 3', null], ['24/12/2026', null], ['2026-12-25', null], ['555-1234', null], ['1/0', null], ['(3+4', null], ['3 4 + 1', null], ['1..2+3', null], ['', null]] as const) assert.equal(sum(said), v, said);
});

test('undo: the app’s own, or the whole task', () => {
  for (const [said, what] of [['undo', 'bare'], ['Undo that please', 'that'], ['undo what you just did', 'task'], ['Glyphs, undo everything', 'task'], ['take that back', 'task'], ['put it back the way it was', 'task'], ['change it back', 'task'], ['undo the last sentence', null], ['take the book back', null], ['turn back', null], ['undo and then save', null]] as const) assert.equal(readUndo(said), what, said);
});
