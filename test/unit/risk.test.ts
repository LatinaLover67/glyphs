import assert from 'node:assert/strict';
import { test } from 'node:test';
import { assess, followSelection, isMessaging, type RiskInput } from '../../src/services/agent/risk.ts';
import { parseSequence } from '../../src/services/input/keys.ts';

const click = (name: string, role = 'button', extra: Partial<RiskInput> = {}) =>
  assess({ kind: 'click', app: 'app.exe', title: 'Window', target: { role, name }, ...extra } as RiskInput);
const category = (v: ReturnType<typeof assess>): string => (v.action === 'ask' ? v.category : v.action);

test('command buttons ask in the right category', () => {
  const cases: [string, string][] = [
    ['Send', 'send'], ['Reply all', 'send'], ['Post', 'send'], ['Buy now', 'purchase'], ['Pay $20.00', 'purchase'],
    ['Place your order', 'purchase'], ['Delete', 'delete'], ['Empty Recycle Bin', 'delete'], ["Don't save", 'delete'],
    ['Share', 'share'], ['Install', 'system'], ['Allow', 'system'], ['Shut down', 'system'],
  ];
  for (const [name, expected] of cases) assert.equal(category(click(name)), expected, name);
});

test('ordinary navigation does not ask', () => {
  for (const name of ['File', 'Open', 'Next', 'Search', 'Sent items', 'Compose', 'Save', 'Settings', 'Back', 'Close tab']) assert.equal(click(name).action, 'allow', name);
});

test('content that mentions a risky word is not a command', () => {
  assert.equal(click('Pay rent by Friday', 'listitem').action, 'allow');
  assert.equal(click('Delete old files', 'textbox').action, 'allow');
  assert.equal(click('How to buy a house: the complete guide to mortgages, deposits and everything else', 'link').action, 'allow');
});

test('the model can make the policy stricter but never looser', () => {
  assert.equal(category(click('Continue', 'button', { declared: 'purchase' })), 'purchase');
  assert.equal(category(click('Send', 'button', { declared: 'none' })), 'send');
  assert.equal(category(click('Delete', 'button', { declared: 'share' })), 'delete');
  assert.equal(category(click('Send', 'button', { declared: 'purchase' })), 'purchase');
  assert.equal(click('Open', 'button', { declared: 'nonsense' }).action, 'allow');
});

test('password fields are refused outright', () => {
  const v = assess({ kind: 'type', app: 'chrome.exe', title: 'Sign in', text: 'hunter2', focused: { role: 'textbox', name: 'Password', secret: true }, declared: 'none' });
  assert.equal(v.action, 'refuse');
});

test('card numbers ask, other long numbers do not', () => {
  const type = (text: string) => assess({ kind: 'type', app: 'a', title: 'b', text, focused: null });
  assert.equal(category(type('4242 4242 4242 4242')), 'credentials');
  assert.equal(type('1234 5678 9012 3456').action, 'allow');
  assert.equal(type('call 555 0100').action, 'allow');
});

test('Enter sends in chat apps, and only there', () => {
  const enter = (app: string, title: string, keys = 'enter') =>
    assess({ kind: 'keys', app, title, combos: parseSequence(keys), focused: { role: 'textbox', name: 'Message' } });
  assert.equal(category(enter('Discord.exe', '#general')), 'send');
  assert.equal(category(enter('chrome.exe', 'Inbox (3) - Gmail - Google Chrome')), 'send');
  assert.equal(enter('Discord.exe', '#general', 'shift+enter').action, 'allow');
  assert.equal(enter('chrome.exe', 'Weather - Google Chrome').action, 'allow');
  assert.equal(category(assess({ kind: 'type', app: 'slack.exe', title: 'x', text: 'hi\n', focused: null })), 'send');
});

test('Enter on a focused risky button asks', () => {
  const v = assess({ kind: 'keys', app: 'a.exe', title: 'Dialog', combos: parseSequence('enter'), focused: { role: 'button', name: 'Delete' } });
  assert.equal(category(v), 'delete');
});

test('running commands asks; typing them does not', () => {
  const base = { app: 'WindowsTerminal.exe', title: 'PowerShell', focused: null };
  assert.equal(assess({ kind: 'type', text: 'dir', ...base }).action, 'allow');
  assert.equal(category(assess({ kind: 'type', text: 'dir\n', ...base })), 'system');
  assert.equal(category(assess({ kind: 'keys', combos: parseSequence('enter'), ...base })), 'system');
  assert.equal(category(assess({ kind: 'keys', combos: parseSequence('enter'), app: 'explorer.exe', title: 'Run', focused: null })), 'system');
  assert.equal(category(assess({ kind: 'open', name: 'Windows PowerShell', app: '', title: '' })), 'system');
  assert.equal(assess({ kind: 'open', name: 'Notepad', app: '', title: '' }).action, 'allow');
});

test('Delete in the file manager asks, unless renaming', () => {
  const del = (role: string) => assess({ kind: 'keys', app: 'explorer.exe', title: 'Documents', combos: parseSequence('delete'), focused: { role, name: 'report.docx' } });
  assert.equal(category(del('listitem')), 'delete');
  assert.equal(del('textbox').action, 'allow');
});

test('replacing a whole text asks, replacing a file name or adding to a text does not', () => {
  const text = { role: 'document', name: 'Text editor', bounds: { height: 600 } }, line = { role: 'textbox', name: 'File name', bounds: { height: 28 } };
  const base = { app: 'notepad.exe', title: 'Shopping list' };
  const type = (focused: typeof text | null, selected: boolean) => category(assess({ kind: 'type', text: 'tea', focused, selected, ...base }));
  assert.equal(type(text, true), 'delete');
  assert.equal(type({ ...line, bounds: { height: 200 } }, true), 'delete', 'a large box holds a text too');
  assert.equal(type(null, true), 'delete', 'unknown field: better ask');
  assert.equal(type(line, true), 'allow');
  assert.equal(type(text, false), 'allow');

  const keys = (k: string[], selected = false) => category(assess({ kind: 'keys', combos: parseSequence(k), focused: text, selected, ...base }));
  assert.equal(keys(['ctrl+a', 'delete']), 'delete');
  assert.equal(keys(['ctrl+a', 'ctrl+s', 'ctrl+v']), 'delete');
  assert.equal(keys(['enter'], true), 'delete');
  assert.equal(keys(['ctrl+a', 'ctrl+c']), 'allow');
  assert.equal(keys(['ctrl+end', 'enter'], true), 'allow');
  assert.equal(keys(['ctrl+a', 'end', 'enter']), 'allow');
  assert.deepEqual(followSelection(parseSequence(['ctrl+a', 'ctrl+c'])), { selected: true, replaced: false });
});

test('closing a window is fine, but not when there is none: that would shut down the computer', () => {
  const close = (app: string, title: string) => category(assess({ kind: 'keys', combos: parseSequence('alt+f4'), focused: null, app, title }));
  assert.equal(close('notepad.exe', 'Untitled - Notepad'), 'allow');
  assert.equal(close('explorer.exe', 'Holiday photos'), 'allow');
  for (const title of ['Program Manager', '']) assert.equal(close('explorer.exe', title), 'refuse');
  assert.equal(close('', ''), 'refuse');
  const base = { app: 'explorer.exe', title: 'Shut Down Windows' };
  assert.equal(category(assess({ kind: 'keys', combos: parseSequence('enter'), focused: { role: 'combobox', name: 'What do you want the computer to do?' }, ...base })), 'system');
  assert.equal(category(assess({ kind: 'click', target: { role: 'button', name: 'OK' }, ...base })), 'system');
  assert.equal(category(assess({ kind: 'click', target: { role: 'button', name: 'Cancel' }, ...base })), 'allow');
});

test('dragging to the bin asks', () => {
  assert.equal(category(assess({ kind: 'drag', app: 'explorer.exe', title: '', target: { role: 'listitem', name: 'Recycle Bin' } })), 'delete');
});

test('messaging detection', () => {
  assert.ok(isMessaging('ms-teams.exe', ''));
  assert.ok(isMessaging('msedge.exe', 'WhatsApp'));
  assert.ok(!isMessaging('notepad.exe', 'notes.txt'));
});
