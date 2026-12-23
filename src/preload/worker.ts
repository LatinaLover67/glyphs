import { contextBridge, ipcRenderer } from 'electron';

/** For the hidden capture and voice windows: answer calls from the main process and emit events. */
contextBridge.exposeInMainWorld('worker', {
  serve(methods: Record<string, (...args: unknown[]) => Promise<unknown>>) {
    ipcRenderer.on('rpc', async (_e, m: { id: number; method: string; args: unknown[] }) => {
      try {
        const fn = methods[m.method];
        if (!fn) throw new Error(`No method ${m.method}`);
        ipcRenderer.send('rpc:reply', { id: m.id, value: await fn(...m.args) });
      } catch (err) {
        const e = err as Error;
        ipcRenderer.send('rpc:reply', { id: m.id, error: `${e?.name && e.name !== 'Error' ? `${e.name}: ` : ''}${e?.message ?? err}` });
      }
    });
    ipcRenderer.send('worker:ready');
  },
  emit: (event: unknown) => ipcRenderer.send('worker:event', event),
});
