import type { Bridge } from '../shared/ipc.ts';

declare global {
  interface Window {
    bridge: Bridge;
    worker: {
      serve(methods: Record<string, (...args: never[]) => Promise<unknown>>): void;
      emit(event: unknown): void;
    };
  }
}
