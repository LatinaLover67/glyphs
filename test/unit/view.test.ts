import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cover, isCoarse, viewOf } from '../../src/services/capture/view.ts';

const FRAME = { width: 1920, height: 1080 };

test('view: lies around the window in use, unshrunk whenever that fits', () => {
  const wide = { x: 0, y: 0, width: 3440, height: 1440 };
  assert.deepEqual(viewOf(wide, { x: 1500, y: 300, width: 800, height: 600 }, FRAME), { x: 940, y: 60, ...FRAME });
  assert.deepEqual(viewOf(wide, { x: 3000, y: 900, width: 440, height: 500 }, FRAME), { x: 1520, y: 360, ...FRAME }, 'stays on the screen');
  const half = viewOf(wide, { x: 1720, y: 0, width: 1720, height: 1392 }, FRAME);
  assert.ok(isCoarse(half, FRAME) && half.width >= 1720 && half.height === 1392 && half.x + half.width === 3440, JSON.stringify(half));
  assert.deepEqual(viewOf(wide, null, FRAME), { x: 0, y: 0, width: 3440, height: 1935 }, 'the whole screen, with a black edge below');
  assert.deepEqual(viewOf(wide, { x: 9000, y: 0, width: 10, height: 10 }, FRAME), viewOf(wide, null, FRAME), 'a window that is not here');
});

test('view: an ordinary screen is shown whole, and a small one is not enlarged', () => {
  const plain = { x: 0, y: 0, ...FRAME }, second = { x: 1920, y: -200, width: 1366, height: 768 };
  // A maximised window reaches a little over the edges of its screen.
  assert.deepEqual(viewOf(plain, { x: -8, y: -8, width: 1936, height: 1056 }, FRAME), plain);
  assert.deepEqual(viewOf(second, { x: 2000, y: 0, width: 300, height: 300 }, FRAME), { x: 1920, y: -200, ...FRAME });
  assert.equal(isCoarse(plain, FRAME), false);
});

test('a private window is covered in whole pixels, and a little beyond its edges', () => {
  // A full 3440x1440 screen in a 1920x1080 picture ends between rows 803 and 804.
  assert.deepEqual(cover({ x: 0, y: 0, width: 1920, height: 803.72 }), { x: -2, y: -2, width: 1924, height: 808 });
  assert.deepEqual(cover({ x: 10.6, y: 20.2, width: 5, height: 5 }), { x: 8, y: 18, width: 10, height: 10 });
  assert.deepEqual(cover({ x: 10, y: 20, width: 5, height: 5 }), { x: 8, y: 18, width: 9, height: 9 });
});

