/** Reads the controls of the test window on Linux without the app around it, and says what came back and how fast. */
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { createLinuxDriver } from '../../src/services/input/drivers/linux.ts';
import { openGlib } from '../../src/services/native/gdbus.ts';
import { openX11 } from '../../src/services/native/x11.ts';
import { createAtspiReader } from '../../src/services/ui-tree/linux-atspi.ts';

const bench = spawn('python3', [join(import.meta.dirname, '..', 'e2e', 'target.py')]);
await new Promise<void>((done) => bench.stdout.once('data', () => done()));
try {
  const session = openGlib().session();
  console.log('accessibility bus:', session?.ask('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress', '', 3000));
  const window = createLinuxDriver().windows().find((w) => w.title === 'Glyphs test bench')!;
  console.log('window:', window);
  // Every step by itself, to see where it ends.
  const A = 'org.a11y.atspi', address = (session!.ask('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress', '', 3000) as [string])[0];
  const b = openGlib().at(address)!;
  const apps = b.ask(`${A}.Registry`, '/org/a11y/atspi/accessible/root', `${A}.Accessible`, 'GetChildren', '', 3000);
  console.log('apps:', JSON.stringify(apps));
  for (const [to, path] of ((apps as [[string, string][]] | null)?.[0] ?? [])) {
    console.log('  ', to, path, 'pid', JSON.stringify(b.ask('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'GetConnectionUnixProcessID', `('${to}',)`, 3000)));
    const tops = b.ask(to, path, `${A}.Accessible`, 'GetChildren', '', 3000);
    console.log('   children:', JSON.stringify(tops));
    for (const [cto, cpath] of ((tops as [[string, string][]] | null)?.[0] ?? [])) {
      for (const [iface, method, args] of [[`${A}.Accessible`, 'GetRole', ''], [`${A}.Accessible`, 'GetState', ''], ['org.freedesktop.DBus.Properties', 'Get', `('${A}.Accessible', 'Name')`], [`${A}.Component`, 'GetExtents', '(uint32 0,)'], [`${A}.Accessible`, 'GetChildren', '']] as const) {
        console.log('     ', method, JSON.stringify(b.ask(cto, cpath, iface, method, args, 3000)));
      }
    }
  }
  const reader = createAtspiReader(0);
  for (let i = 0; i < 3; i++) {
    const t = performance.now(), { elements, truncated } = reader.read(window, 300);
    console.log(`read ${i + 1}: ${elements.length} controls in ${Math.round(performance.now() - t)} ms${truncated ? ', cut short' : ''}`);
    if (!i) for (const e of elements.slice(0, 14)) console.log('  ', e.role, JSON.stringify(e.name), JSON.stringify(e.bounds), e.focused ? 'focused' : '', e.secret ? 'secret' : '');
    if (i === 2 && !elements.some((e) => e.name === 'Send message')) process.exitCode = 1;
  }
  const x = openX11()!;
  for (const name of ['_NET_CLIENT_LIST_STACKING', '_NET_CLIENT_LIST']) console.log(name, x.property(x.root, name)?.numbers);
  for (const id of x.clients()) console.log(id, x.look(id), x.property(id, '_NET_WM_PID')?.numbers);
  let t = performance.now();
  console.log('focused:', reader.focused(), Math.round(performance.now() - t), 'ms');
  t = performance.now();
  console.log('at Send message:', reader.at(window.bounds.x + window.bounds.width / 2 - 460 + 200, window.bounds.y + 170 + 440), Math.round(performance.now() - t), 'ms');
  if (reader.at(window.bounds.x + window.bounds.width / 2 - 460 + 200, window.bounds.y + 170 + 440)?.name !== 'Send message') process.exitCode = 1;
} finally {
  bench.kill();
}
