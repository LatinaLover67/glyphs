import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { TimerDesk } from '../../src/main/timers.ts';
import { readTimer, Timers, type Timer } from '../../src/services/timers/timers.ts';

/** Friday, 25 December 2026, five past two in the afternoon. */
const NOW = new Date(2026, 11, 25, 14, 5).getTime();
const at = (text: string, now = NOW): string => {
  const h = readTimer(text, now);
  if (!h) return 'no';
  if (h.t === 'say') return `? ${h.text}`;
  if (h.t !== 'set') return h.t === 'drop' ? `drop ${h.all ? 'all ' : ''}${h.kind} ${h.about}`.trim() : h.t;
  const d = new Date(h.at), two = (n: number): string => String(n).padStart(2, '0');
  return `${h.kind} ${h.every ? `[${h.every.days.join('')}] ` : ''}${d.getMonth() + 1}/${d.getDate()} ${two(d.getHours())}:${two(d.getMinutes())} ${h.what}`.trim();
};

test('reminders in the ways people say them', () => {
  for (const [said, what] of [
    ['Remind me at 5 to call Mom', 'reminder 12/25 17:00 call Mom'], ['hey Glyphs, remind me to call Mom at 5 please.', 'reminder 12/25 17:00 call Mom'], ['remind me at 5:30 pm to call Mom', 'reminder 12/25 17:30 call Mom'], ['remind me to call Mom at 5 p.m.', 'reminder 12/25 17:00 call Mom'],
    ['remind me in 20 minutes to check the oven', 'reminder 12/25 14:25 check the oven'], ['remind me in an hour and a half to stretch', 'reminder 12/25 15:35 stretch'], ['remind me in half an hour about the pizza', 'reminder 12/25 14:35 the pizza'], ['remind me in 1 hour and 15 minutes to go', 'reminder 12/25 15:20 go'], ['remind me in twenty minutes to go', 'reminder 12/25 14:25 go'],
    ['remind me tomorrow at 9 to pack', 'reminder 12/26 09:00 pack'], ['remind me tomorrow to pack', 'reminder 12/26 09:00 pack'], ['remind me tomorrow to pack at 6', 'reminder 12/26 18:00 pack'], ['remind me tomorrow morning at 6 to pack', 'reminder 12/26 06:00 pack'], ['remind me tonight to lock up', 'reminder 12/25 20:00 lock up'],
    ['remind me on Monday at 8 am to hand it in', 'reminder 12/28 08:00 hand it in'], ['remind me next friday to pay rent', 'reminder 1/1 09:00 pay rent'], ['remind me on January 5 about the dentist', 'reminder 1/5 09:00 the dentist'], ['remind me on the 3rd of March at noon to sing', 'reminder 3/3 12:00 sing'],
    ['remind me at half past 4 to eat', 'reminder 12/25 16:30 eat'], ['remind me at quarter to 5 to eat', 'reminder 12/25 16:45 eat'], ['remind me at 1 to eat', 'reminder 12/26 13:00 eat'], ['remind me at 11 to sleep', 'reminder 12/26 11:00 sleep'], ['remind me at 11 pm to sleep', 'reminder 12/25 23:00 sleep'],
    ['remind me every day at 8 am to take my pills', 'reminder [0123456] 12/26 08:00 take my pills'], ['remind me to feed the cat every weekday at 7 pm', 'reminder [12345] 12/25 19:00 feed the cat'], ['remind me every Monday and Thursday at 4 to train', 'reminder [14] 12/28 16:00 train'],
    ['remind me that the meeting at 5 is off in 10 minutes', 'reminder 12/25 14:15 the meeting at 5 is off'],
    ['remind me what the plan was', 'no'], ['remind me how this works', 'no'], ['this reminds me of home at 5', 'no'],
  ] as const) assert.equal(at(said), what, said);
  assert.match(at('remind me to call Mom'), /^\? When/);
  assert.match(at('remind me at 5'), /^\? What/);
  assert.match(at('remind me today at 1 pm to eat'), /^\? That time is over/);
  assert.match(at('remind me every 10 minutes to drink'), /^\? I can remind you once/);
  assert.equal(at('remind me at 11 to sleep', new Date(2026, 11, 25, 21, 30).getTime()), 'reminder 12/25 23:00 sleep', 'soon is meant');
});

test('timers and alarms', () => {
  for (const [said, what] of [
    ['set a timer for 10 minutes', 'timer 12/25 14:15 10 minutes'], ['10 minute timer', 'timer 12/25 14:15 10 minutes'], ['start a 5-minute timer', 'timer 12/25 14:10 5 minutes'], ['timer for an hour', 'timer 12/25 15:05 hour'], ['set a timer for 10 minutes called pizza', 'timer 12/25 14:15 pizza'],
    ['set an alarm for 7', 'alarm 12/26 07:00'], ['set an alarm for 6:30 am tomorrow', 'alarm 12/26 06:30'], ['wake me up at 6', 'alarm 12/26 06:00'], ['set an alarm for tomorrow at 8', 'alarm 12/26 08:00'], ['alarm every weekday at 7 am', 'alarm [12345] 12/28 07:00'],
    ['set the timer settings', 'no'], ['open the timer app', 'no'],
  ] as const) assert.equal(at(said), what, said);
  assert.match(at('set a timer'), /^\? For how long/);
});

test('things to do later', () => {
  for (const [said, what] of [
    ['open my homework every weekday at 4', 'task [12345] 12/25 16:00 open my homework'], ['every weekday at 4 open my homework', 'task [12345] 12/25 16:00 open my homework'], ['at 6 pm, open YouTube', 'task 12/25 18:00 open YouTube'], ['open YouTube at 6', 'task 12/25 18:00 open YouTube'],
    ['in 10 minutes close Chrome', 'task 12/25 14:15 close Chrome'], ['turn on night light at 9 pm', 'task 12/25 21:00 turn on night light'], ['set the volume to 20 at 10 pm', 'task 12/25 22:00 set the volume to 20'], ['send Sam good morning every day at 8 am', 'task [0123456] 12/26 08:00 send Sam good morning'], ['tomorrow at 9 send Sam a reminder', 'task 12/26 09:00 send Sam a reminder'],
  ] as const) assert.equal(at(said), what, said);
});

test('a time that belongs to something else is left alone', () => {
  for (const said of [
    'write Sam that we meet at 5', 'send Sam a message that I come at 5', 'type see you tomorrow at 5', 'add yoga every Monday at 9 to my calendar', 'add an event tomorrow at 5', 'book a table tomorrow at 7 pm', 'change the meeting to 5 pm', 'what is on TV tonight at 8', 'is the shop open at 5?', 'set the volume at 5', 'turn the brightness to 5', 'open the email from 5 minutes ago',
    'open YouTube', 'today open YouTube', 'find flights on January 5', 'scroll down', 'open the document from Monday', 'play the third video in 4k', 'what did I do on Monday', 'show me my tasks', 'open task manager', 'delete the task at the top', 'cancel my subscription', 'zoom in', 'open notes at once', '', 'at 5', 'tomorrow', 'open the 5 pm meeting',
  ]) assert.equal(at(said), 'no', said || '(nothing)');
});

test('asking for them and cancelling them', () => {
  for (const [said, what] of [['what reminders do I have?', 'list'], ['show my reminders', 'list'], ['list my timed tasks', 'list'], ['do I have any alarms', 'list'], ['my reminders', 'list'], ['cancel my reminders', 'drop all reminder'], ['delete all timers', 'drop all timer'], ['cancel the timer', 'drop timer'], ['delete the reminder to call Mom', 'drop reminder call Mom'], ['cancel the 5 pm reminder', 'drop reminder 5 pm']] as const) assert.equal(at(said), what, said);
});

function clock(all: unknown = []) {
  let now = NOW, saved: Timer[] = [];
  const due: string[] = [];
  const t = new Timers(all, { save: (a) => { saved = a; }, due: (x) => due.push(x.what), now: () => now });
  return { t, due, get saved() { return saved; }, pass: (min: number) => { now += min * 60_000; t.check(); } };
}

test('each one comes once, and those with a day come back', () => {
  const c = clock();
  assert.match(c.t.hear('remind me in 10 minutes to stretch')!.said, /remind you today at 2:15\sPM: stretch\.$/);
  assert.match(c.t.hear('open my homework every day at 4')!.said, /every day at 4:00\sPM I will do this: open my homework/);
  c.pass(9);
  assert.deepEqual(c.due, []);
  c.pass(1);
  c.pass(1);
  assert.deepEqual(c.due, ['stretch']);
  c.pass(120);
  assert.deepEqual(c.due, ['stretch', 'open my homework']);
  assert.deepEqual(c.saved.map((x) => [x.what, new Date(x.at).getDate()]), [['open my homework', 26]]);
  // The computer was off for three days: it comes once, not three times.
  c.pass(3 * 24 * 60);
  assert.equal(c.due.length, 3);
  c.t.stop();
  const later = clock([{ id: 'x', kind: 'reminder', what: 'late', at: NOW - 5 }, { nonsense: true }, null]);
  later.t.start();
  assert.deepEqual(later.due, ['late']);
  later.t.stop();
});

test('cancelling takes the right one, and asks when it is not clear', () => {
  const c = clock();
  for (const s of ['remind me at 5 to call Mom', 'remind me at 6 to call Dad', 'set a timer for 10 minutes']) c.t.hear(s);
  assert.match(c.t.hear('what reminders do I have')!.said, /10 minutes[^]*call Mom[^]*call Dad/);
  assert.match(c.t.hear('cancel the reminder')!.said, /^Which one\?/);
  assert.match(c.t.hear('cancel the reminder about Bob')!.said, /^I found no/);
  assert.equal(c.t.list.length, 3);
  assert.equal(c.t.hear('cancel the reminder to call mom')!.said, 'Cancelled: call Mom.');
  assert.equal(c.t.hear('cancel the timer')!.said, 'Cancelled: timer, 10 minutes.');
  const { id } = c.t.hear('remind me at 7 to eat')!;
  c.t.drop(id!);
  assert.deepEqual(c.t.list.map((x) => x.what), ['call Dad']);
  assert.equal(c.t.hear('cancel my reminders')!.said, 'Cancelled: call Dad.');
  assert.match(c.t.hear('my reminders')!.said, /no reminders/);
  c.t.stop();
});

test('snooze brings the last one back', () => {
  const c = clock();
  assert.match(c.t.hear('snooze')!.said, /nothing/);
  c.t.hear('remind me in 1 minute to stretch');
  c.pass(1);
  assert.match(c.t.hear('snooze for 5 minutes')!.said, /2:11\sPM: stretch/);
  assert.match(c.t.hear('remind me again in half an hour')!.said, /2:36\sPM: stretch/);
  assert.match(c.t.hear('snooze')!.said, /2:16\sPM/);
  assert.equal(c.t.list.length, 3);
  c.t.stop();
});

test('the desk: tasks wait their turn, and nothing is done long after its time', () => {
  const dir = mkdtempSync(join(tmpdir(), 'glyphs-timers-'));
  let now = NOW, busy = true;
  const told: string[] = [], ran: string[] = [];
  const open = () => new TimerDesk({ dir, now: () => now, busy: () => busy, tell: (t) => told.push(t), run: (t) => ran.push(t) });
  const a = open();
  for (const s of ['remind me in 5 minutes to stretch', 'in 5 minutes open YouTube', 'in 5 minutes close Paint', 'set an alarm for 3 pm']) a.timers.hear(s);
  assert.equal(a.soon, false);
  now += 5 * 60_000;
  a.start();
  assert.deepEqual([told, ran], [['Reminder: stretch.'], []], 'the reminder does not wait for the computer to be free');
  assert.equal(a.soon, true);
  busy = false;
  a.start();
  a.stop();
  now += 3 * 60 * 60_000;
  const b = open(); // after a restart
  assert.deepEqual(b.said.map((x) => x.what), ['alarm']);
  b.start();
  assert.match(told.at(-1)!, /^This was for today at 3:00\sPM, while the computer was off or asleep: alarm\.$/);
  b.timers.hear('at 7 pm open YouTube');
  now += 6 * 60 * 60_000;
  b.start();
  assert.match(told.at(-1)!, /^I did not do this today at 7:00\sPM.*open YouTube/);
  assert.deepEqual(ran, []);
  b.stop();
  rmSync(dir, { recursive: true });
});
