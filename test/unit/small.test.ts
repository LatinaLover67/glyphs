import assert from 'node:assert/strict';
import { test } from 'node:test';
import { startWithSystem } from '../../src/main/startup.ts';
import { Conversation } from '../../src/services/agent/conversation.ts';
import { parseCall } from '../../src/services/agent/tools.ts';
import { formatCombo, parseCombo, parseSequence } from '../../src/services/input/keys.ts';
import { isPhantom, readIntent, wakes } from '../../src/services/voice/intents.ts';
import { defaultSettings, mergeSettings } from '../../src/shared/settings.ts';

test('key combos in the dialects models use', () => {
  assert.deepEqual(parseCombo('Ctrl+Shift+T'), { modifiers: ['ctrl', 'shift'], key: 't' });
  assert.deepEqual(parseCombo('cmd+Return'), { modifiers: ['meta'], key: 'enter' });
  assert.deepEqual(parseCombo('Control-a'), { modifiers: ['ctrl'], key: 'a' });
  assert.deepEqual(parseCombo('ctrl++'), { modifiers: ['ctrl'], key: '=' });
  assert.deepEqual(parseCombo('win'), { modifiers: [], key: 'meta' });
  assert.deepEqual(parseCombo('-'), { modifiers: [], key: '-' });
  assert.deepEqual(parseSequence('ctrl+a, delete').map((c) => c.key), ['a', 'delete']);
  assert.deepEqual(parseSequence(['tab', 'tab']).length, 2);
  assert.throws(() => parseCombo('a+b'), /not a modifier/);
  assert.throws(() => parseCombo('florp'), /Unknown key/);
  assert.equal(formatCombo(parseCombo('cmd+shift+s'), 'darwin'), '⌘⇧S');
});

test('tool arguments are repaired, then validated', () => {
  assert.deepEqual(parseCall('click', '{"coordinate":[10,"20"],"why":"Go"}').args, { x: 10, y: 20, button: 'left', count: 1, modifiers: [], why: 'Go', effect: 'none' });
  assert.equal((parseCall('press_keys', '{"key":"enter"}').args as { keys: string }).keys, 'enter');
  assert.deepEqual((parseCall('drag', '{"from":[1,2],"to":[3,4]}').args as { to: object }).to, { x: 3, y: 4 });
  assert.equal((parseCall('click', '{"x":1,"y":2,"effect":"explode"}').args as { effect: string }).effect, 'none');
  assert.throws(() => parseCall('rm_rf', '{}'), /no tool called/);
  assert.throws(() => parseCall('click', '{bad'), /valid JSON/);
  assert.throws(() => parseCall('scroll', '{"x":1,"y":1}'), /direction/);
  assert.throws(() => parseCall('constructor', '{}'), /no tool called/);
});

test('interrupted calls are always answered, in order', () => {
  const c = new Conversation();
  c.add({ role: 'assistant', text: '', calls: [{ id: 'a', name: 'click', arguments: '{}' }, { id: 'b', name: 'wait', arguments: '{}' }] });
  c.add({ role: 'tool', callId: 'a', name: 'click', text: 'ok' });
  c.add({ role: 'user', text: 'wait, no' });
  c.closeOpenCalls('Not run');
  assert.deepEqual(c.turns.map((t) => (t.role === 'tool' ? t.callId : t.role)), ['assistant', 'a', 'b', 'user']);
  c.closeOpenCalls('Not run');
  assert.equal(c.turns.length, 4);
});

test('voice commands only when they are the whole utterance', () => {
  const cases: [string, ReturnType<typeof readIntent>][] = [
    ['Stop.', 'stop'], ['stop it now', 'stop'], ['Cancel that!', 'stop'], ['Hold on a second', 'pause'], ['Wait.', 'pause'],
    ['Keep going', 'resume'], ['Yes, please', 'yes'], ["No, don't do that", 'no'],
    ["Don't send it", 'no'], ['Nope', 'no'], ['please', null], ['', null],
    ['Stop at the next page', null], ['Wait until it loads and then click', null], ['Send it to Dana', null], ['No, use the blue one', null],
  ];
  for (const [said, want] of cases) assert.equal(readIntent(said), want, said);
});

test('"Hey Glyphs" is understood however it was written down, and only when it comes first', () => {
  const cases: [string, string | null][] = [
    ['Hey Glyphs.', ''], ['Hey Glyphs, wake up.', ''], ['Um, hey glyphs wake up!', ''], ['Heglyphs. Wake-up!', ''], ['Hey Glips, please wake up', ''], ['Okay, Glyph', ''], ['Hey, clips. Wake up.', ''],
    ['Hey Glyphs, wake up. Open Paint.', 'Open Paint.'], ['Hey glyphs. Stop.', 'Stop.'], ['Hey Glyphs, what time is it?', 'what time is it?'], ['Hey Glyphs, wake up and open Paint', 'open Paint'],
    ['Hey Glyphs, wake up my laptop at seven', 'wake up my laptop at seven'],
    ['Glyphs are little pictures.', null], ['I said hey Glyphs to it yesterday.', null], ['Wake up!', null], ['Hey, wake up.', null], ['Hey guys, what is up?', null], ['Hey Glenn, how are you?', null], ['He clipped it.', null], ['Hello there.', null], ['', null],
  ];
  for (const [said, rest] of cases) assert.equal(wakes(said), rest, said);
});

test('invented phrases are filtered out', () => {
  assert.ok(isPhantom('Thank you for watching!'));
  assert.ok(isPhantom(' . '));
  assert.ok(!isPhantom('Open Spotify'));
});

test('only the newest screenshot is kept', () => {
  const c = new Conversation();
  for (let i = 0; i < 4; i++) c.add({ role: 'observation', text: `s${i}`, images: ['x'] });
  assert.deepEqual(c.turns.map((t) => t.role === 'observation' && t.images.length), [0, 0, 0, 1]);
});

test('settings merge deeply, validate, and resist prototype tricks', () => {
  const s = mergeSettings(defaultSettings(), { capture: { rate: 15 } });
  assert.equal(s.capture.rate, 15);
  assert.equal(s.capture.readControls, true);
  assert.throws(() => mergeSettings(s, { capture: { rate: 999 } }));
  mergeSettings(s, JSON.parse('{"__proto__":{"polluted":1}}'));
  assert.equal(({} as Record<string, unknown>).polluted, undefined);
});

test('settings from earlier versions still load, without what is gone', () => {
  const s = mergeSettings(defaultSettings(), { version: 2, brain: 'local', model: 'openrouter/free', fallbackModels: ['a/b'], budgetUsd: 1, theme: 'dark', capture: { maxEdge: 1568, fps: 15 }, voice: { model: 'x/y', language: 'en', filter: 'standard', pauseMs: 400 } });
  assert.deepEqual([s.theme, s.capture.rate, s.voice.language, s.voice.wake, s.lessons], ['dark', 30, 'en', true, []]);
  assert.doesNotMatch(JSON.stringify(s), /openrouter|maxEdge|budget|x\/y|filter|pauseMs|brain/);
});

test('starting with the computer: added once, taken off when unwanted, and a choice made in Windows is respected', () => {
  let there = false;
  const calls: boolean[] = [];
  const items = {
    getLoginItemSettings: () => ({ openAtLogin: there }),
    setLoginItemSettings: (o: { openAtLogin: boolean; args?: string[] }) => { calls.push(there = o.openAtLogin); assert.deepEqual(o.args, ['--hidden']); },
  };
  const start = (on: boolean, asked = false): void => startWithSystem(items, 'Glyphs.exe', on, asked);
  start(true); start(true);
  assert.deepEqual(calls, [true]);
  start(true, true);
  start(false, true); start(false);
  assert.deepEqual(calls, [true, true, false]);
});
