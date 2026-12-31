import { utilityProcess } from 'electron';

/** A process of its own that does one job and talks in messages. */
export interface Helper {
  post(m: object): void;
  kill(): void;
  onMessage(f: (m: unknown) => void): void;
  onExit(f: (code: number) => void): void;
}

export function startHelper(path: string, args: string[], serviceName: string): Helper {
  const p = utilityProcess.fork(path, args, { serviceName, stdio: 'inherit' });
  return {
    post: (m) => p.postMessage(m),
    kill: () => void p.kill(),
    onMessage: (f) => void p.on('message', f),
    onExit: (f) => void p.once('exit', f),
  };
}
