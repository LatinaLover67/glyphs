import { ipcMain, type WebContents } from 'electron';

type AsyncMethods<T> = { [K in keyof T]: T[K] extends (...a: infer A) => Promise<infer R> ? (...a: A) => Promise<R> : never };

/**
 * Calls from the main process into a hidden worker window. Electron's IPC only
 * has request/response in the other direction, so this adds ids and timeouts.
 */
export function createRpc<T extends object>(contents: WebContents, channel: string, timeoutMs = 10_000): AsyncMethods<T> & { dispose(): void } {
  let seq = 0;
  const waiting = new Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();

  const onReply = (e: Electron.IpcMainEvent, m: { id: number; value?: unknown; error?: string }): void => {
    if (e.sender !== contents) return;
    const w = waiting.get(m.id);
    waiting.delete(m.id);
    if (m.error !== undefined) w?.reject(new Error(m.error));
    else w?.resolve(m.value);
  };
  ipcMain.on(`${channel}:reply`, onReply);

  const dispose = (): void => {
    ipcMain.off(`${channel}:reply`, onReply);
    for (const w of waiting.values()) w.reject(new Error('The worker window closed.'));
    waiting.clear();
  };

  return new Proxy({} as AsyncMethods<T> & { dispose(): void }, {
    get(_t, method: string) {
      if (method === 'dispose') return dispose;
      if (method === 'then') return undefined;
      return (...args: unknown[]) =>
        new Promise((resolve, reject) => {
          if (contents.isDestroyed()) return reject(new Error('The worker window closed.'));
          const id = ++seq;
          const timer = setTimeout(() => {
            waiting.delete(id);
            reject(new Error(`${channel}.${method} took too long.`));
          }, timeoutMs);
          waiting.set(id, {
            resolve: (v) => { clearTimeout(timer); resolve(v); },
            reject: (e) => { clearTimeout(timer); reject(e); },
          });
          contents.send(channel, { id, method, args });
        });
    },
  });
}
