import assert from 'node:assert/strict';
import { test } from 'node:test';
import { triggerOf } from '../../src/main/wayland/shortcuts.ts';
import { extensionFiles } from '../../src/main/wayland/extension.ts';
import type { UserEvent } from '../../src/services/input/driver.ts';
import { Ears } from '../../src/services/input/wayland/ears.ts';
import { CODES, Keymap } from '../../src/services/input/wayland/keyboard.ts';
import { Layout, placesOf } from '../../src/services/input/wayland/layout.ts';
import { IdleNotice, IdleTime } from '../../src/services/input/wayland/idle.ts';
import { notchInKde } from '../../src/services/input/wayland/portal-hands.ts';
import { portions } from '../../src/services/input/portions.ts';
import { wishes } from '../../src/services/native/pipewire.ts';
import { entries, options } from '../../src/services/native/portal.ts';
import { around, pack, unpack, Wayland } from '../../src/services/native/wayland.ts';

test('messages to a Wayland desktop arrive as they were sent', () => {
  const args = [7, -5, 1.5, 'wl_seat', Buffer.from([1, 2, 3, 4, 5]), 42];
  const { bytes, files } = pack(3, 2, 'uifsah', args);
  assert.deepEqual(files, [42]);
  assert.equal(bytes.readUInt32LE(0), 3);
  assert.equal(bytes.readUInt32LE(4) & 0xffff, 2);
  assert.equal(bytes.readUInt32LE(4) >>> 16, bytes.length);
  assert.equal(bytes.length % 4, 0);
  assert.deepEqual(unpack('uifsah', bytes.subarray(8), files), args);
  // The one that every program begins with: get_registry with the new number 2.
  assert.equal(pack(1, 1, 'n', [2]).bytes.toString('hex'), '0100000001000c0002000000');
});

test('new things are numbered in the order in which the desktop hears of them', () => {
  // A desktop that offers a seat and answers when it is asked whether it is done.
  const kinds = new Map([[1, 'display']]), news: number[] = [], waiting: Buffer[] = [];
  const line = {
    send(bytes: Buffer) {
      const id = bytes.readUInt32LE(0), code = bytes.readUInt32LE(4) & 0xffff;
      const fresh = (at: number, kind: string): void => { const n = bytes.readUInt32LE(at); news.push(n); kinds.set(n, kind); };
      if (kinds.get(id) === 'display' && code === 1) { fresh(8, 'registry'); for (const [n, k] of ['wl_seat', 'zwlr_virtual_pointer_manager_v1'].entries()) waiting.push(pack(news.at(-1)!, 0, 'usu', [n + 1, k, 1]).bytes); }
      else if (kinds.get(id) === 'display') { fresh(8, 'back'); waiting.push(pack(news.at(-1)!, 0, 'u', [0]).bytes, pack(1, 1, 'u', [news.at(-1)!]).bytes); }
      else fresh(bytes.length - 4, 'other');
    },
    wait: () => true, close() {},
    receive: () => (waiting.length ? { bytes: waiting.shift()!, files: [] } : null),
  };
  const wl = new (Wayland as unknown as new (l: unknown) => Wayland)(line);
  // It is made first, but the others are told first.
  const mouse = wl.make('zwlr_virtual_pointer_v1');
  wl.ask(wl.bind('zwlr_virtual_pointer_manager_v1')!, 'create_virtual_pointer', wl.seat(), mouse);
  assert.ok(wl.roundtrip(200));
  let highest = 1;
  for (const n of news) { assert.ok(n <= highest + 1, `${n} came after ${highest}`); highest = Math.max(highest, n); }
  assert.ok(mouse.id > wl.seat().id);
});

test('the box around all screens', () => {
  assert.deepEqual(around([{ x: 0, y: 0, width: 1920, height: 1080 }, { x: -1280, y: 200, width: 1280, height: 1024 }]), { x: -1280, y: 0, width: 3200, height: 1224 });
  assert.deepEqual(around([]), { x: 0, y: 0, width: 0, height: 0 });
});

test('the keyboard has every character, and only learns the rare ones', () => {
  const k = new Keymap();
  assert.deepEqual(k.find('a'), { code: 30, shifted: false, fresh: false });
  assert.deepEqual(k.find('A'), { code: 30, shifted: true, fresh: false });
  assert.deepEqual(k.find('"'), { code: 40, shifted: true, fresh: false });
  assert.deepEqual(k.find(' '), { code: CODES.space, shifted: false, fresh: false });
  const odd = k.find('漢');
  assert.equal(odd.fresh, true);
  assert.deepEqual(k.find('漢'), { ...odd, fresh: false });
  assert.match(k.text(), new RegExp(`key <K${odd.code}> \\{ \\[ U6F22 \\] \\};`));
  assert.match(k.text(), /key <K30> \{ \[ U0061, U0041 \] \};/);
  // More of them than there are free keys: the oldest gives its place away.
  for (let i = 0; i < 60; i++) k.find(String.fromCodePoint(0x4e00 + i));
  assert.equal(k.find('漢').fresh, true);
  assert.ok(new Set([...k.text().matchAll(/<K(\d+)> = /g)].map((m) => m[1])).size === [...k.text().matchAll(/<K(\d+)> = /g)].length, 'a key is there twice');
});

test('on Wayland it tells the user from itself', () => {
  let now = 1000;
  const heard: UserEvent[] = [], ears = new Ears(() => now), pass = (ms: number): void => { now += ms; ears.tick(); };
  ears.start((e) => heard.push(e));
  // Its own click, and what the desktop says about it right after.
  ears.acting({ x: 10, y: 10 });
  ears.used();
  ears.done();
  pass(20);
  ears.used();
  ears.at({ x: 10, y: 10 });
  pass(200);
  assert.equal(heard.length, 0);
  // A key: something was used, and the pointer stays where it is.
  ears.used();
  pass(30);
  const kinds = (): string[] => heard.map((e) => e.kind);
  assert.deepEqual(kinds(), []);
  pass(40);
  assert.deepEqual(kinds(), ['some']);
  // The mouse: the news comes first, the movement a moment later. That is no key.
  pass(500);
  heard.length = 0;
  ears.used();
  pass(30);
  ears.at({ x: 60, y: 10 });
  pass(200);
  assert.deepEqual(heard, [{ kind: 'move', x: 60, y: 10, from: { x: 10, y: 10 } }]);
  // Trembling is nothing, and after the end nobody listens.
  heard.length = 0;
  pass(500);
  ears.at({ x: 61, y: 11 });
  ears.stop();
  ears.used();
  pass(200);
  assert.deepEqual(heard, []);
});

test('where the news come in order, it hears the user right after its own letters', () => {
  let now = 1000;
  const heard: UserEvent[] = [], ears = new Ears(() => now), pass = (ms: number): void => { now += ms; ears.tick(); };
  ears.start((e) => heard.push(e));
  ears.acting();
  ears.used(now, true);
  assert.equal(ears.wondering, false, 'that was its own');
  ears.done();
  pass(25);
  ears.used(now, false);
  assert.equal(ears.wondering, false, 'that could still be its own');
  ears.used(now, true);
  assert.equal(ears.wondering, true);
  pass(70);
  assert.deepEqual(heard.map((e) => e.kind), ['some']);
  assert.equal(ears.wondering, false);
});

test('keys in the words of the desktop', () => {
  for (const [ours, theirs] of [['F9', 'F9'], ['CommandOrControl+Alt+G', 'CTRL+ALT+g'], ['Super+Space', 'LOGO+space'], ['ScrollLock', 'Scroll_Lock']] as const) assert.equal(triggerOf(ours), theirs);
  // By itself it only does something together with others.
  assert.equal(triggerOf('ControlRight'), null);
});

test('what the portal is asked and answers', () => {
  assert.match(options({ types: 'uint32 3' }), /^\{'types': <uint32 3>\}$/);
  assert.deepEqual(entries([['restore_token', 'abc'], ['devices', 3]]), { restore_token: 'abc', devices: 3 });
  assert.deepEqual(entries(undefined), {});
  // Each one is a whole object: a length, and then so many bytes, in steps of eight.
  for (const pod of wishes()) assert.ok(pod.length % 8 === 0 && pod.readUInt32LE(0) + 8 === pod.length, `${pod.readUInt32LE(0)} of ${pod.length}`);
});

test('the extension for GNOME fits old and new versions, and answers nobody without the key', () => {
  for (const major of [42, 44, 45, 49, 50]) {
    const files = extensionFiles(major) as Record<string, string>;
    const meta = JSON.parse(files['metadata.json']!) as { uuid: string; 'shell-version': string[] };
    assert.equal(meta.uuid, 'windows@glyphs.app');
    assert.ok(meta['shell-version'].includes(String(major)));
    assert.equal(/^import /m.test(files['extension.js']!), major >= 45);
    assert.equal(/imports\.gi/.test(files['extension.js']!), major < 45);
    assert.equal([...files['extension.js']!.matchAll(/this\._check\(key\)/g)].length, 3);
  }
});

test('letters are looked up on the user’s own keyboard', () => {
  const us: Record<number, string> = { 2: '1!', 30: 'aA', 21: 'yY', 44: 'zZ' }, de: Record<number, string> = { 2: '1!', 30: 'aA', 21: 'zZ', 44: 'yY', 16: 'qQ@' };
  const on = (...l: Record<number, string>[]) => (code: number, layout: number, level: number): string => [...(l[layout]![code] ?? '')][level] ?? '';
  const german = placesOf(1, true, on(de));
  assert.deepEqual(german.get('Z'), { code: 21, shift: true, altgr: false });
  assert.deepEqual(german.get('@'), { code: 16, shift: false, altgr: true });
  // Without an AltGr key nobody gets to what it would give.
  assert.equal(placesOf(1, false, on(de)).has('@'), false);
  // With two languages only what is at the same place in both is certain.
  const both = placesOf(2, true, on(us, de));
  assert.equal(both.has('z'), false);
  assert.deepEqual(both.get('A'), { code: 30, shift: true, altgr: false });
  assert.deepEqual(Layout.keys({ code: 16, shift: true, altgr: true }), [100, 42, 16]);
});

test('only words with letters the keyboard does not have are pasted, and in one go', () => {
  assert.deepEqual(portions('Hello World', []), [{ text: 'Hello World', paste: false }]);
  assert.deepEqual(portions('Say café now', ['é']), [{ text: 'Say ', paste: false }, { text: 'café', paste: true }, { text: ' now', paste: false }]);
  assert.deepEqual(portions('a 日本 語 b', ['日', '本', '語']), [{ text: 'a ', paste: false }, { text: '日本 語', paste: true }, { text: ' b', paste: false }]);
  const text = '  one\n\ntwo ß ß\tthree ß ';
  assert.equal(portions(text, ['ß']).map((p) => p.text).join(''), text);
});

test('a notch of the wheel in KDE', () => {
  const about = (v: string): string => `==========================\n\nKWin version: ${v}\nQt Version: 6.9.0\n`;
  for (const v of ['5.27.11', '6.3.6', '6.6.4', '6.8.0', '6.8.5']) assert.equal(notchInKde(about(v)), 15, v);
  for (const v of ['6.8.80', '6.9.0', '7.0.0']) assert.equal(notchInKde(about(v)), 1, v);
  assert.equal(notchInKde('null'), 15);
});

test('a busy GNOME that answers late does not turn what Glyphs did into the user', (t) => {
  t.mock.timers.enable({ apis: ['Date'], now: 100_000 });
  const ears = new Ears(), heard: unknown[] = [];
  ears.start((e) => heard.push(e));
  let answer: ((v: unknown) => void) | null = null;
  const watch = new IdleTime({ call: (...a: unknown[]) => { answer = a[5] as typeof answer; } } as never, ears);
  watch.start();
  const wait = (ms: number): void => { for (let i = 0; i < ms; i += 5) { t.mock.timers.tick(5); ears.tick(); } };
  wait(300);
  ears.acting(); ears.done();
  wait(10);
  watch.pump();
  // It looked at once, 10 ms after our key, but says so 300 ms later.
  wait(300);
  answer!([10]);
  wait(200);
  assert.deepEqual(heard, []);
  // While it lags, our own key reaches it late.
  ears.acting(); ears.done();
  wait(150);
  watch.pump();
  answer!([0]);
  wait(200);
  assert.deepEqual(heard, []);
  // It is quick again, and now somebody has pressed a key.
  wait(600);
  watch.pump();
  answer!([0]);
  wait(200);
  assert.equal(heard.length, 1);
});

test('while Glyphs types and GNOME lags, a key of the user is still heard', (t) => {
  t.mock.timers.enable({ apis: ['Date'], now: 100_000 });
  const ears = new Ears(), heard: unknown[] = [];
  ears.start((e) => heard.push(e));
  const LAG = 120, open: { at: number; answer: (v: unknown) => void }[] = [];
  let touched = 0;
  const watch = new IdleTime({ call: (...a: unknown[]) => { open.push({ at: Date.now(), answer: a[5] as (v: unknown) => void }); } } as never, ears);
  watch.start();
  const wait = (ms: number): void => {
    for (let i = 0; i < ms; i += 5) {
      t.mock.timers.tick(5);
      watch.pump();
      while (open[0] && open[0].at <= Date.now() - LAG) open.shift()!.answer([Date.now() - touched]);
      ears.tick();
    }
  };
  // What Glyphs types reaches GNOME late as well.
  const late: number[] = [];
  const burst = (): void => { for (let i = 0; i < 8; i++) { ears.acting(); ears.done(); late.push(Date.now() + LAG); wait(5); while (late[0]! <= Date.now()) touched = late.shift()!; } };
  // Like the executor, which waits on while it is unsure.
  const listen = (ms: number): void => { for (let i = 0; i < ms || (watch.unsure && i < ms + 1000); i += 5) { wait(5); while (late[0]! <= Date.now()) touched = late.shift()!; } };
  touched = Date.now();
  wait(400);
  for (let n = 0; n < 12; n++) { burst(); listen(170 + watch.behind); }
  assert.deepEqual(heard, [], 'took itself for the user');
  assert.ok(watch.behind >= LAG && watch.behind <= 400, `behind ${watch.behind}`);
  assert.ok(watch.heard > Date.now() - 200, 'would not have heard the user');
  // The user presses towards the end of a pause, and Glyphs already types on when GNOME tells.
  burst();
  listen(150 + watch.behind);
  touched = Date.now();
  listen(20);
  for (let n = 0; n < 2; n++) { burst(); listen(170 + watch.behind); }
  assert.equal(heard.length, 1);
});

test('GNOME stands still for a second while Glyphs acts, and an answer gets lost', (t) => {
  t.mock.timers.enable({ apis: ['Date'], now: 100_000 });
  const ears = new Ears(), heard: unknown[] = [];
  ears.start((e) => heard.push(e));
  let still = false, lose = false, touched = Date.now();
  const open: { at: number; answer: (v: unknown) => void }[] = [];
  const watch = new IdleTime({ call: (...a: unknown[]) => { if (!lose) open.push({ at: Date.now(), answer: a[5] as (v: unknown) => void }); } } as never, ears);
  watch.start();
  const wait = (ms: number): void => {
    for (let i = 0; i < ms; i += 5) {
      t.mock.timers.tick(5);
      watch.pump();
      // After 400 ms nobody waits for an answer any more.
      while (open[0] && (!still || open[0].at <= Date.now() - 400)) open.shift()!.answer(still ? null : [Date.now() - touched]);
      ears.tick();
    }
  };
  wait(300);
  still = true;
  wait(50);
  ears.acting(); ears.done();
  wait(1000);
  assert.ok(watch.unsure, 'was sure while GNOME said nothing');
  // Now it gets to what Glyphs did.
  still = false;
  touched = Date.now();
  wait(300);
  assert.deepEqual(heard, [], 'took itself for the user');
  wait(1500);
  assert.ok(!watch.unsure && watch.behind === 0);
  lose = true;
  wait(30);
  lose = false;
  wait(900);
  touched = Date.now();
  wait(200);
  assert.equal(heard.length, 1, 'has gone deaf');
});

test('a desktop that stands still is not taken for somebody at the keys', (t) => {
  t.mock.timers.enable({ apis: ['Date'], now: 100_000 });
  const ears = new Ears(), heard: unknown[] = [];
  ears.start((e) => heard.push(e));
  let still = false, tells: Record<string, () => void> = {};
  const watch = new IdleNotice({ bind: () => ({}), make: (_: string, on: typeof tells) => { tells = on; return {}; }, ask: () => {}, version: () => 2, seat: () => ({}), roundtrip: () => !still } as never, ears, true);
  watch.start();
  const wait = (ms: number): void => { for (let i = 0; i < ms; i += 5) { t.mock.timers.tick(5); watch.pump(); ears.tick(); } };
  wait(20);
  tells.idled!();
  wait(300);
  ears.acting(); ears.done(); watch.noise();
  still = true;
  wait(600);
  assert.deepEqual(heard, []);
  still = false;
  wait(10);
  tells.idled!();
  wait(300);
  assert.deepEqual(heard, []);
  // It answers, but never says that it is quiet: somebody types on and on.
  ears.acting(); ears.done(); watch.noise();
  wait(400);
  assert.ok(heard.length > 0);
});
