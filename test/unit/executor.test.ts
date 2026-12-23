import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { InputDriver, UserEvent } from '../../src/services/input/driver.ts';
import { InputExecutor, OpError } from '../../src/services/input/executor.ts';
import type { HostMessage } from '../../src/services/input/protocol.ts';

function rig() {
  const log: string[] = [];
  const sent: HostMessage[] = [];
  let listener: ((e: UserEvent) => void) | null = null;
  let onPump: (() => void) | null = null;
  const driver: InputDriver = {
    moveTo: (p) => log.push(`move ${Math.round(p.x)},${Math.round(p.y)}`),
    button: (b, down) => log.push(`${b} ${down ? 'down' : 'up'}`),
    wheel: (dx, dy) => log.push(`wheel ${dx},${dy}`),
    key: (k, down) => log.push(`${k} ${down ? 'down' : 'up'}`),
    character: (c) => log.push(`char ${c}`),
    cursor: () => ({ x: 0, y: 0 }),
    windows: () => [],
    focusWindow: () => true,
    startMonitor: (cb) => { listener = cb; },
    pump: () => onPump?.(),
    stopMonitor: () => { listener = null; },
  };
  const ex = new InputExecutor(driver, (m) => sent.push(m));
  return { ex, log, sent, user: (e: UserEvent) => listener?.(e), onPump: (f: (() => void) | null) => { onPump = f; } };
}
const code = async (p: Promise<void>): Promise<string> => p.then(() => 'ok', (e: unknown) => (e instanceof OpError ? e.code : `other: ${e}`));
const click = { kind: 'click', at: { x: 5, y: 6 }, button: 'left', count: 1, modifiers: [] } as const;

test('refuses everything until armed, and again after disarm', async () => {
  const r = rig();
  assert.equal(await code(r.ex.run({ ...click, modifiers: [] })), 'disarmed');
  r.ex.arm();
  assert.equal(await code(r.ex.run({ ...click, modifiers: [] })), 'ok');
  r.ex.disarm();
  r.log.length = 0;
  assert.equal(await code(r.ex.run({ ...click, modifiers: [] })), 'disarmed');
  assert.deepEqual(r.log, []);
});

test('a key press by the user stops typing at once and reports how far it got', async () => {
  const r = rig();
  r.ex.arm();
  let pumps = 0;
  r.onPump(() => { if (++pumps === 4) r.user({ kind: 'key', x: 0, y: 0 }); });
  const err = await r.ex.run({ kind: 'type', text: 'abcdefghij', delayMs: 0 }).catch((e: OpError) => e);
  assert.ok(err instanceof OpError);
  assert.equal(err.code, 'user');
  assert.equal(err.typed, 4);
  assert.equal(r.log.length, 4);
  assert.ok(r.sent.some((m) => m.t === 'takeover'));
  // Locked: nothing more can be injected until the main process arms it again.
  assert.equal(await code(r.ex.run({ kind: 'type', text: 'x', delayMs: 0 })), 'disarmed');
});

test('never leaves a button or modifier held down', async () => {
  const r = rig();
  r.ex.arm();
  r.onPump(() => { if (r.log.includes('left down')) r.user({ kind: 'button', x: 900, y: 900 }); });
  await code(r.ex.run({ kind: 'click', at: { x: 5, y: 6 }, button: 'left', count: 1, modifiers: ['ctrl'] }));
  const count = (s: string): number => r.log.filter((l) => l === s).length;
  assert.equal(count('left down'), count('left up'));
  assert.equal(count('ctrl down'), count('ctrl up'));
});

test('small jitter is ignored; a real movement makes the agent give way without locking it', async () => {
  const r = rig();
  r.ex.arm();
  for (let i = 0; i < 5; i++) r.user({ kind: 'move', x: 100 + (i % 2), y: 100 });
  assert.equal(r.sent.length, 0);
  r.user({ kind: 'move', x: 160, y: 100 });
  assert.deepEqual(r.sent.map((m) => m.t), ['yield']);
  assert.equal(await code(r.ex.run({ ...click, modifiers: [] })), 'user');
  await new Promise((res) => setTimeout(res, 140));
  assert.equal(await code(r.ex.run({ ...click, modifiers: [] })), 'ok');
});

test('Esc twice is an emergency stop; Esc once is not', async () => {
  const r = rig();
  r.ex.arm();
  r.user({ kind: 'key', x: 0, y: 0, escape: true });
  assert.ok(!r.sent.some((m) => m.t === 'panic'));
  r.user({ kind: 'key', x: 0, y: 0, escape: true });
  assert.ok(r.sent.some((m) => m.t === 'panic'));
  assert.equal(await code(r.ex.run({ ...click, modifiers: [] })), 'disarmed');
});

test('clicks and keys inside our own panel are not a takeover', () => {
  const r = rig();
  r.ex.arm();
  r.ex.setZones([{ x: 0, y: 0, width: 50, height: 50 }], true);
  r.user({ kind: 'button', x: 10, y: 10 });
  r.user({ kind: 'key', x: 0, y: 0 });
  assert.ok(!r.sent.some((m) => m.t === 'takeover'));
  r.user({ kind: 'button', x: 60, y: 10 });
  assert.ok(r.sent.some((m) => m.t === 'takeover'));
});

test('Esc Esc works even while locked for an approval', () => {
  const r = rig();
  r.ex.arm();
  r.ex.disarm();
  r.user({ kind: 'key', x: 0, y: 0, escape: true });
  r.user({ kind: 'key', x: 0, y: 0, escape: true });
  assert.ok(r.sent.some((m) => m.t === 'panic'));
});

test('holding the key to talk is not taking over', () => {
  const r = rig();
  r.ex.talkKey = 0xa3;
  r.ex.arm();
  r.user({ kind: 'key', x: 0, y: 0, code: 0xa3 });
  assert.deepEqual(r.sent, []);
  r.user({ kind: 'key', x: 0, y: 0, code: 0x41 });
  assert.deepEqual(r.sent, [{ t: 'takeover', by: 'keyboard' }]);
});
