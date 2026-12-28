import { contextBridge, ipcRenderer } from 'electron';

/** The whole surface our interface can reach. The main process checks each call against the calling window. */
contextBridge.exposeInMainWorld('bridge', {
  call: (channel: string, ...args: unknown[]) => ipcRenderer.invoke('call', channel, args),
  on: (channel: string, listener: (value: unknown) => void) => {
    if (!['state', 'settings', 'overlay', 'level', 'section', 'focus', 'panel'].includes(channel)) throw new Error('Unknown channel');
    const handler = (_e: Electron.IpcRendererEvent, value: unknown): void => listener(value);
    ipcRenderer.on(channel, handler);
    return () => ipcRenderer.off(channel, handler);
  },
  platform: process.platform,
  wayland: process.platform === 'linux' && (process.env.XDG_SESSION_TYPE === 'wayland' || (process.env.XDG_SESSION_TYPE !== 'x11' && Boolean(process.env.WAYLAND_DISPLAY))),
});
