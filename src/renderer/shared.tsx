import { useEffect, useRef, useState } from 'react';
import type { Api } from '../shared/ipc.ts';
import type { Settings } from '../shared/settings.ts';
import type { AppState } from '../shared/state.ts';
import { setMotion } from './still.ts';

export const { bridge } = window;
export const mac = bridge.platform === 'darwin', windows = bridge.platform === 'win32', wayland = bridge.wayland;

/** Fire a call whose failure has nowhere better to go than the console. */
export function send<K extends keyof Api>(channel: K, ...args: Parameters<Api[K]>): void {
  bridge.call(channel, ...args).catch((e: Error) => console.error(channel, e.message));
}

export function useAppState(): AppState | null {
  const [state, setState] = useState<AppState | null>(null);
  useEffect(() => {
    void bridge.call('app:state').then(setState);
    return bridge.on('state', setState);
  }, []);
  return state;
}

function applyLook(s: Settings): void {
  setMotion(s.motion);
  const root = document.documentElement.style;
  root.setProperty('--ink', s.ink);
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(s.ink.slice(i, i + 2), 16) / 255) as [number, number, number];
  // Dark or light lettering on the signal colour, whichever reads better.
  root.setProperty('--on-ink', 0.2126 * r ** 2.2 + 0.7152 * g ** 2.2 + 0.0722 * b ** 2.2 > 0.18 ? '#1c0b02' : '#ffffff');
}

export function useSettings(): [Settings | null, (patch: unknown) => Promise<void>] {
  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => {
    const take = (s: Settings): void => {
      applyLook(s);
      setSettings(s);
    };
    void bridge.call('settings:get').then(take);
    return bridge.on('settings', take);
  }, []);
  return [settings, async (patch) => setSettings(await bridge.call('settings:set', patch))];
}

/** Keeps a ref to the newest value for use inside long-lived listeners. */
export function useLatest<T>(value: T): { readonly current: T } {
  const ref = useRef(value);
  ref.current = value;
  return ref;
}

const PATHS = {
  mic: 'M10 2.5a2.6 2.6 0 0 0-2.6 2.6v4.4a2.6 2.6 0 0 0 5.2 0V5.100A2.6 2.6 0 0 0 10 2.500ZM4.800 9.200a5.200 5.200 0 0 0 10.400 0M10 14.400v3.100',
  gear: 'M8.62 4.26L8.76 2.20A7.900 7.900 0 0 1 11.24 2.20L11.38 4.26A5.900 5.900 0 0 1 13.08 4.97L13.08 4.97L14.64 3.61A7.900 7.900 0 0 1 16.39 5.36L15.03 6.92A5.900 5.900 0 0 1 15.74 8.62L15.74 8.62L17.80 8.76A7.900 7.900 0 0 1 17.80 11.24L15.74 11.38A5.900 5.900 0 0 1 15.03 13.08L15.03 13.08L16.39 14.64A7.900 7.900 0 0 1 14.64 16.39L13.08 15.03A5.900 5.900 0 0 1 11.38 15.74L11.38 15.74L11.24 17.80A7.900 7.900 0 0 1 8.76 17.80L8.62 15.74A5.900 5.900 0 0 1 6.92 15.03L6.92 15.03L5.36 16.39A7.900 7.900 0 0 1 3.61 14.64L4.97 13.08A5.900 5.900 0 0 1 4.26 11.38L4.26 11.38L2.20 11.24A7.900 7.900 0 0 1 2.20 8.76L4.26 8.62A5.900 5.900 0 0 1 4.97 6.92L4.97 6.92L3.61 5.36A7.900 7.900 0 0 1 5.36 3.61L6.92 4.97A5.900 5.900 0 0 1 8.62 4.26ZM10 7.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5Z',
  send: 'M10 16V4.500M5.200 9.200 10 4.400l4.800 4.800',
  chevron: 'm6 8 4 4 4-4',
  check: 'm4.500 10.500 3.700 3.700 7.300-8',
  down: 'M10 3.500v9M6 8.800l4 4 4-4M4.500 16.300h11',
  close: 'm5.500 5.500 9 9M14.500 5.500l-9 9',
  plus: 'M10 4.500v11M4.500 10h11',
  clip: 'm16.800 9.300-6.620 6.620a4.320 4.320 0 0 1-6.110-6.110l6.620-6.620a2.880 2.880 0 0 1 4.080 4.080l-6.620 6.620a1.440 1.440 0 0 1-2.040-2.040l6.110-6.110',
  doc: 'M5 2.500h6.500L15 6v11.500H5V2.500ZM11.500 2.500V6H15M7.800 10h4.400M7.800 13.200h4.400',
  play: 'M7 4.800v10.400l8.200-5.200L7 4.800Z',
  pause: 'M7.200 5v10M12.800 5v10',
} as const;

export function Icon({ name, size = 20 }: { name: keyof typeof PATHS; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.600" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}
