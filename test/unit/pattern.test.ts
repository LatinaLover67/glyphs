import assert from 'node:assert/strict';
import { test } from 'node:test';
import { vary } from '../../src/services/agent/pattern.ts';
import type { Routine, Step } from '../../src/services/agent/routines.ts';

const app = 'explorer.exe';
const click = (on: object): Step => ({ do: 'click', app, button: 'left', count: 1, modifiers: [], why: 'Click it', on: { role: 'button', name: 'x', state: '', ...on } });
const type = (text: string, why = 'Type'): Step => ({ do: 'type', app, text, submit: false, into: 'textbox|', why });
const learnt = (ask: string, ...steps: Step[]): Routine => ({ ask, steps, whole: true, rules: '', used: 1, at: 0 });
/** The names in the steps, or why not. */
const now = (r: Routine, text: string): string => {
  const v = vary(r, text);
  return !v ? 'Claude' : !v.varied ? 'the same' : v.steps.map((s) => (s.do === 'type' ? s.text : s.do === 'click' ? `[${s.on.says ?? (s.on.about ? s.on.about + s.on.ext! : s.on.name)}]` : '')).filter(Boolean).join(' ');
};

const RENAME = learnt('rename report to summary', click({ role: 'textbox', name: 'name', holds: 'abc', about: 'report', ext: '.txt' }), type('summary.txt', 'Rename report to summary'));

test('other names in the same request go to the same places', () => {
  for (const [said, what] of [
    ['rename notes to ideas', '[notes.txt] ideas.txt'], ['Hey Glyphs, please rename the notes to Big Ideas.', '[notes.txt] Big Ideas.txt'], ['rename my shopping list to Sam’s list', '[shopping list.txt] Sam’s list.txt'],
    ['rename the report to summary', 'the same'], ['Rename report to Summary please', 'the same'], ['rename report to ideas', '[report.txt] ideas.txt'],
  ] as const) assert.equal(now(RENAME, said), what, said);
  assert.equal(vary(RENAME, 'rename notes to ideas')!.steps[1]!.why, 'Rename notes to ideas', 'the line it shows says so, too');
  assert.equal(vary(RENAME, 'rename summary to Big Ideas')!.steps[1]!.why, 'Rename summary to Big Ideas', 'a new name that was an old one stays');
  assert.equal(RENAME.steps[1]!.do === 'type' && RENAME.steps[1]!.text, 'summary.txt', 'what was learnt stays as it is');
});

test('whatever asks for more, or can be read in two ways, is for Claude', () => {
  for (const said of [
    'rename notes', 'rename notes to ideas and delete the report', 'rename notes to ideas in the documents folder', 'rename notes to something funny', 'rename notes to a better name', 'rename notes to ideas.md',
    'rename the photos to to', 'rename a to b to c', 'move notes to ideas', 'do not rename notes to ideas', 'rename notes to my dog', 'rename notes to one two three four five six seven', '', 'to',
  ]) assert.equal(now(RENAME, said), 'Claude', said || '(nothing)');
  const poem = learnt('type hello', type('hello'));
  for (const said of ['type poetry', 'type a poem', 'type goodbye']) assert.equal(now(poem, said), 'Claude', said);
});

test('switches and searches, in other words for the same', () => {
  const night = learnt('turn on night light', click({ name: 'night light', state: '0' }));
  assert.equal(now(night, 'switch HDR on'), '[hdr]');
  assert.equal(now(night, 'enable bluetooth'), '[bluetooth]');
  assert.equal(now(night, 'activate the night light'), 'the same');
  assert.equal(now(night, 'turn off bluetooth'), 'Claude', 'the other way round is something else');
  const look = learnt('search for cats', click({ role: 'textbox', name: 'search' }), type('cats'));
  assert.equal(now(look, 'search for black dogs'), '[search] black dogs');
  assert.equal(now(look, 'search for dogs on youtube'), 'Claude');
});

test('only words whose place in the steps is known may change', () => {
  // The file was clicked without a name to know it by, so it has to be that one.
  const blind = learnt('rename report to summary', click({ role: 'textbox', name: 'name', holds: 'abc' }), type('summary'));
  assert.equal(now(blind, 'rename notes to ideas'), 'Claude');
  assert.equal(now(blind, 'rename report to ideas'), '[name] ideas');
  assert.equal(now(learnt('call it summary report', type('report summary')), 'call it summary notes'), 'Claude', 'its words in another order');
  assert.equal(now(learnt('rename a to a', type('a')), 'rename b to b'), 'Claude', 'twice the same');
  assert.equal(now(learnt('scroll to 5', click({ name: 'page #' })), 'scroll to 6'), 'Claude');
  assert.equal(now(learnt('open settings'), 'open settings'), 'the same');
});
