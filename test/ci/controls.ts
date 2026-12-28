/** Reads the controls of the test window on Linux without the app around it, and says what came back and how fast. */
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { createLinuxDriver } from '../../src/services/input/drivers/linux.ts';
import { openGlib } from '../../src/services/native/gdbus.ts';
import { createAtspiReader } from '../../src/services/ui-tree/linux-atspi.ts';

const bench = spawn('python3', [join(import.meta.dirname, '..', 'e2e', 'target.py')]);
await new Promise<void>((done) => bench.stdout.once('data', () => done()));
try {
  const session = openGlib().session();
  console.log('accessibility bus:', session?.ask('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress', '', 3000));
  const window = createLinuxDriver().windows().find((w) => w.title === 'Glyphs test bench')!;
  console.log('window:', window);
  const reader = createAtspiReader(0);
  for (let i = 0; i < 3; i++) {
    const t = performance.now(), { elements, truncated } = reader.read(window, 300);
    console.log(`read ${i + 1}: ${elements.length} controls in ${Math.round(performance.now() - t)} ms${truncated ? ', cut short' : ''}`);
    if (!i) for (const e of elements.slice(0, 14)) console.log('  ', e.role, JSON.stringify(e.name), JSON.stringify(e.bounds), e.focused ? 'focused' : '', e.secret ? 'secret' : '');
    if (i === 2 && !elements.some((e) => e.name === 'Send message')) process.exitCode = 1;
  }
  let t = performance.now();
  console.log('focused:', reader.focused(), Math.round(performance.now() - t), 'ms');
  t = performance.now();
  console.log('at Send message:', reader.at(window.bounds.x + window.bounds.width / 2 - 460 + 200, window.bounds.y + 170 + 440), Math.round(performance.now() - t), 'ms');
} finally {
  bench.kill();
}
