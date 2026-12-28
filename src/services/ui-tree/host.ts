/**
 * Accessibility host. Reading another app's control tree is a cross-process
 * call that can hang when that app hangs, so it gets its own process that the
 * main process can time out and replace.
 */
import type { MessageEvent } from 'electron';
import { createAxReader } from './darwin-ax.ts';
import { createAtspiReader } from './linux-atspi.ts';
import { createUiaReader } from './win32-uia.ts';

export type UiRequest =
  | { id: number; t: 'read'; window: { id: string; pid: number }; limit: number }
  | { id: number; t: 'focused' }
  | { id: number; t: 'at'; x: number; y: number };

const reader = process.platform === 'darwin' ? createAxReader() : process.platform === 'linux' ? createAtspiReader(Number(process.argv.at(-1))) : createUiaReader();

process.parentPort.on('message', (e: MessageEvent) => {
  const req = e.data as UiRequest;
  try {
    const value =
      req.t === 'read' ? reader.read(req.window, req.limit) : req.t === 'at' ? reader.at(req.x, req.y) : reader.focused();
    process.parentPort.postMessage({ id: req.id, value });
  } catch (err) {
    console.error('Reading the controls failed:', err);
    process.parentPort.postMessage({ id: req.id, error: err instanceof Error ? err.message : String(err) });
  }
});
