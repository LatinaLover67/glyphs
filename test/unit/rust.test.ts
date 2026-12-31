import assert from 'node:assert/strict';
import { join } from 'node:path';
import { afterEach, test } from 'node:test';
import { RustEyes } from '../../src/services/capture/rust-eyes.ts';
import { RustVoice } from '../../src/services/voice/rust-voice.ts';
import type { VoiceCalls, VoiceEvent } from '../../src/services/voice/service.ts';

const program = [process.execPath, join(import.meta.dirname, 'fake-rust.mjs')];
const open: { dispose(): void }[] = [];
afterEach(() => { for (const o of open.splice(0)) o.dispose(); delete process.env.FAKE_RUST; });

function voice(): { v: RustVoice; events: VoiceEvent[]; gone: number[]; page: string[] } {
  const events: VoiceEvent[] = [], gone: number[] = [], page: string[] = [];
  const v = new RustVoice({
    path: program, onEvent: (e) => events.push(e), onGone: () => gone.push(1), chosen: async (id) => id,
    page: async () => ({ start: async () => { page.push('start'); } }) as unknown as VoiceCalls,
  });
  open.push(v);
  return { v, events, gone, page };
}
const start = { deviceId: '', captions: true, noise: true };

test('rust: a picture comes back as it was sent', async () => {
  const eyes = new RustEyes(program, () => {});
  open.push(eyes);
  await eyes.start({ sourceId: '', rate: 8, width: 10, height: 10, area: { x: 0, y: 0, width: 10, height: 10 } });
  const p = await eyes.grab({ quality: 0.9, region: { x: 0, y: 0, width: 1, height: 1 }, frame: { width: 4, height: 3 }, hide: [] });
  assert.deepEqual([Buffer.from(p.jpeg).toString(), p.width, p.height], ['jpeg', 4, 3]);
  await eyes.stop();
  assert.ok(eyes.works);
});

test('rust: recordings and what it notices are turned back into bytes', async () => {
  const { v, events } = voice();
  await v.start(start);
  const clip = await v.finish();
  assert.deepEqual([Buffer.from(clip.wav).toString(), clip.pause], ['abc', 1]);
  assert.equal(await v.attend(start), true);
  const [e] = events;
  assert.ok(e?.t === 'heard' && Buffer.from(e.head).toString() === 'hey' && e.all === null);
  // Its own number and the one of the text do not get mixed up.
  assert.deepEqual(await v.play({ id: 9, pcm: Uint8Array.of(1, 2), last: true }) as unknown, { n: 9, pcm: 'AQI=', last: true });
});

test('rust: a microphone that is not allowed is told, anything else is tried by the page', async () => {
  const { v, page } = voice();
  await assert.rejects(v.start({ ...start, deviceId: 'mute' }), /NotAllowedError/);
  assert.ok(v.works && !page.length);
  process.env.FAKE_RUST = 'blind';
  const other = voice();
  await other.v.start(start);
  assert.ok(!other.v.works && other.page.length === 1);
  const eyes = new RustEyes(program, () => {});
  await assert.rejects(eyes.start({ sourceId: '', rate: 8, width: 1, height: 1 }), /No picture/);
  assert.equal(eyes.works, false);
});

test('rust: one that breaks off is started anew, and given up when that keeps happening', async () => {
  const { v, gone } = voice();
  for (let i = 1; i <= 3; i++) {
    await v.start(start);
    await assert.rejects(v.cancel(), /stopped/);
    assert.deepEqual([gone.length, v.works], [i, i < 3]);
  }
  process.env.FAKE_RUST = 'dead';
  const dead = voice();
  await assert.rejects(dead.v.prepare());
  assert.equal(dead.v.works, false, 'one that does not even start is not tried again');
});

test('rust: a file that cannot even be started is given up', async () => {
  const eyes = new RustEyes(['\0'], () => {});
  open.push(eyes);
  await assert.rejects(eyes.start({ sourceId: '', rate: 8, width: 1, height: 1 }));
  await new Promise(setImmediate);
  assert.equal(eyes.works, false);
});
