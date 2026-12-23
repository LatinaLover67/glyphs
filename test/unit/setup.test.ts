import assert from 'node:assert/strict';
import { createServer, type Socket } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { installerIn, Setup } from '../../src/main/setup.ts';
import { defaultSettings, mergeSettings } from '../../src/shared/settings.ts';
import { initialState } from '../../src/shared/state.ts';

const name = `Glyphs.Setup.${'0123456789abcdef'.repeat(2)}`;
const until = async (ok: () => boolean): Promise<void> => {
  for (let i = 0; i < 300 && !ok(); i++) await new Promise((r) => setTimeout(r, 10));
  assert.ok(ok(), ok.toString());
};

test('only the installer’s own line is followed', () => {
  assert.equal(installerIn(['Glyphs.exe', '--hidden', `--setup=${name}`]), `\\\\.\\pipe\\${name}`);
  for (const bad of [[], ['--setup='], ['--setup=other'], [`--setup=..\\..\\host\\pipe\\${name}`], [`--setup=${name}\\x`]]) assert.equal(installerIn(bad), null);
});

test('it starts out purple, the cursor as well', () => {
  const { ink, cursorInk } = defaultSettings();
  assert.deepEqual([ink, cursorInk], ['#8b3dff', '']);
});

test('the installer is told how things stand, and may ask for a few things only', async () => {
  const path = process.platform === 'win32' ? `\\\\.\\pipe\\glyphs-test-${process.pid}` : join(tmpdir(), `glyphs-test-${process.pid}.sock`);
  let got = '', line: Socket | null = null, ended = 0;
  const server = createServer((s) => { line = s; s.setEncoding('utf8').on('data', (t) => { got += t; }); }).listen(path);
  await new Promise((r) => server.once('listening', r));
  const state = initialState(), did: string[] = [];
  let settings = mergeSettings(defaultSettings(), { cursorInk: '#00ff00' });
  const setup = new Setup(path, {
    state: () => state, settings: () => settings, set: (p) => { settings = mergeSettings(settings, p); },
    connect: () => did.push('connect'), cancel: () => did.push('cancel'), getVoice: () => did.push('voice'), open: () => did.push('open'), onEnd: () => { ended++; },
  });
  await until(() => got.includes('voice\t'));
  assert.ok(got.startsWith('look\t#8b3dff\t\nclaude\tabsent\t0\t0\t\t\n'), got);

  got = '';
  setup.tell(); // nothing new, nothing said
  state.claude = { ...state.claude, status: 'installing', done: 5, total: 10, error: 'two\nlines\tand a tab' };
  setup.tell();
  await until(() => got.includes('voice\t'));
  assert.equal(got.split('\n')[0], 'claude\tinstalling\t5\t10\t\ttwo lines and a tab');

  // Also when a line comes in pieces
  line!.write('ink #0a7cff\nkey F8\nconn');
  await until(() => settings.voice.key === 'F8');
  line!.write('ect\ncancel\nvoice\nopen\nink red\nkey KeyA\nkey\nset {"startup":false}\ndisconnect\n\n');
  await until(() => did.length === 4);
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(did, ['connect', 'cancel', 'voice', 'open']);
  assert.deepEqual([settings.ink, settings.cursorInk, settings.voice.key, settings.startup], ['#0a7cff', '', 'F8', true]);

  line!.destroy();
  await until(() => ended === 1);
  server.close();
});

test('without an installer at the other end it goes on by itself', async () => {
  const none = assert.fail as () => never;
  let ended = 0;
  new Setup(process.platform === 'win32' ? '\\\\.\\pipe\\glyphs-nobody' : '/nowhere/at/all', { state: () => initialState(), settings: defaultSettings, set: none, connect: none, cancel: none, getVoice: none, open: none, onEnd: () => { ended++; } });
  await until(() => ended === 1);
});
