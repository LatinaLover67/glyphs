/**
 * Input host: a separate process that is the only code able to move the mouse
 * or press keys. Started by InputController through Electron's utilityProcess.
 */
import type { MessageEvent } from 'electron';
import { createDarwinDriver } from './drivers/darwin.ts';
import { createLinuxDriver } from './drivers/linux.ts';
import { createWaylandDriver } from './drivers/wayland.ts';
import { createWin32Driver } from './drivers/win32.ts';
import { isWayland } from '../native/x11.ts';
import { InputExecutor, OpError } from './executor.ts';
import type { HostMessage, HostRequest } from './protocol.ts';

const port = process.parentPort;
const send = (m: HostMessage): void => port.postMessage(m);

const driver = process.platform === 'darwin' ? createDarwinDriver() : process.platform === 'linux' ? (isWayland() ? createWaylandDriver(Number(process.argv.at(-1))) : createLinuxDriver()) : createWin32Driver();
const executor = new InputExecutor(driver, send);

let looping = false;
function loop(): void {
  if (!executor.isWatching) {
    looping = false;
    return;
  }
  driver.pump(4);
  setImmediate(loop);
}

async function handle(req: HostRequest): Promise<void> {
  switch (req.t) {
    case 'arm':
      executor.arm();
      if (!looping) {
        looping = true;
        setImmediate(loop);
      }
      return;
    case 'disarm':
      return executor.disarm();
    case 'sleep':
      return executor.sleep();
    case 'zones':
      return executor.setZones(req.rects, req.focused);
    case 'talk-key':
      executor.talkKey = req.code;
      return;
    case 'windows':
      return send({ t: 'result', id: req.id, ok: true, value: driver.windows() });
    case 'cursor':
      return send({ t: 'result', id: req.id, ok: true, value: driver.cursor() });
    case 'missing':
      return send({ t: 'result', id: req.id, ok: true, value: driver.can ? [...new Set(req.text)].filter((ch) => ch >= ' ' && !driver.can!(ch)) : [] });
    case 'focus':
      return send({ t: 'result', id: req.id, ok: true, value: driver.focusWindow(req.window) });
    case 'access':
      return send({ t: 'result', id: req.id, ok: true, value: driver.access?.() });
    case 'connect':
      return send({ t: 'result', id: req.id, ok: true, value: (await driver.connect?.(req.token, req.ask, req.over)) ?? { ok: true } });
    case 'screen':
      return send({ t: 'result', id: req.id, ok: true, value: driver.screen?.() });
    case 'blind':
      return driver.blind?.();
    case 'op':
      await executor.run(req.op);
      return send({ t: 'result', id: req.id, ok: true });
  }
}

port.on('message', (e: MessageEvent) => {
  const req = e.data as HostRequest;
  handle(req).catch((err: unknown) => {
    const message = err instanceof Error ? err.message : String(err);
    if ('id' in req) {
      const known = err instanceof OpError;
      send({ t: 'result', id: req.id, ok: false, code: known ? err.code : 'failed', message, typed: known ? err.typed : undefined });
    } else send({ t: 'fault', message });
  });
});

process.on('exit', () => executor.sleep());
send({ t: 'ready' });
