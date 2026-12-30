import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Intake } from '../../src/main/intake.ts';
import { LIMITS, notOpened, tooBig, tooMany, type Given } from '../../src/shared/files.ts';

const make = (read = async (name: string, data: string): Promise<Given> => ({ name, kind: 'text', text: data })) => {
  const done: [Given[], string[]][] = [];
  return { done, intake: new Intake({ read, done: (given, problems) => { done.push([given, problems]); } }) };
};

test('files come one by one and are handed on together, in their order', async () => {
  const { done, intake } = make(async (name, data) => {
    await new Promise((r) => setTimeout(r, name === 'slow.txt' ? 20 : 0));
    return { name, kind: 'text', text: data };
  });
  intake.file('slow.txt', 'here', 'a');
  intake.file('quick.txt', 'here', 'b');
  await intake.end(2);
  assert.deepEqual(done, [[[{ name: 'slow.txt', kind: 'text', text: 'a' }, { name: 'quick.txt', kind: 'text', text: 'b' }], []]]);
});

test('what could not be read is said, and does not hold up the others', async () => {
  const { done, intake } = make(async (name, data) => {
    if (name === 'odd.bin') throw new Error('No.');
    return { name, kind: 'text', text: data };
  });
  intake.file('film.mp4', 'big', '');
  intake.file('folder', 'gone', '');
  intake.file('odd.bin', 'here', 'x');
  intake.file('fine.txt', 'here', 'y');
  await intake.end(4);
  assert.deepEqual(done, [[[{ name: 'fine.txt', kind: 'text', text: 'y' }], [tooBig('film.mp4'), notOpened('folder'), 'No.']]]);
});

test('only so many at a time, and the next ones start afresh', async () => {
  const { done, intake } = make();
  for (let i = 0; i < LIMITS.files + 3; i++) intake.file(`${i}`, 'here', '');
  await intake.end(LIMITS.files + 3);
  intake.file('next', 'here', '');
  await intake.end(1);
  assert.equal(done[0]![0].length, LIMITS.files);
  assert.deepEqual(done[0]![1], [tooMany]);
  assert.deepEqual(done[1], [[{ name: 'next', kind: 'text', text: '' }], []]);
});
