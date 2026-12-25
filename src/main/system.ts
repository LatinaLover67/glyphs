import { execFile } from 'node:child_process';
import { mkdir, rmdir, stat } from 'node:fs/promises';
import { join } from 'node:path';
import koffi from 'koffi';
import type { Folder, SystemDo, SystemPort } from '../services/agent/ports.ts';

/**
 * Volume, dark mode, folders and the lock, asked of Windows itself. That takes
 * a few milliseconds, and leaves the mouse and the window in front alone.
 */

type Ptr = bigint;
const THEME = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize';
const reg = (...args: string[]): Promise<string> =>
  new Promise((ok, fail) => execFile(join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'reg.exe'), args, { windowsHide: true, timeout: 5000 }, (err, out) => (err ? fail(err) : ok(out))));

function guid(text: string): Buffer {
  const b = Buffer.from(text.replace(/-/g, ''), 'hex');
  b.subarray(0, 4).reverse();
  b.subarray(4, 6).reverse();
  b.subarray(6, 8).reverse();
  return b;
}

/** The volume of whatever the sound comes out of right now. Slot numbers are from endpointvolume.h and mmdeviceapi.h. */
function speakers() {
  const ole32 = koffi.load('ole32.dll');
  const CoCreateInstance = ole32.func('int32 __stdcall CoCreateInstance(const uint8 *clsid, void *outer, uint32 ctx, const uint8 *iid, _Out_ void **out)');
  // Electron has done this already. Once more does no harm, whatever the answer.
  ole32.func('int32 __stdcall CoInitializeEx(void *r, uint32 flags)')(null, 2);
  const P = {
    release: koffi.proto('uint32 __stdcall SndRelease(void *self)'),
    endpoint: koffi.proto('int32 __stdcall SndEndpoint(void *self, int32 flow, int32 role, _Out_ void **out)'),
    activate: koffi.proto('int32 __stdcall SndActivate(void *self, const uint8 *iid, uint32 ctx, void *params, _Out_ void **out)'),
    setLevel: koffi.proto('int32 __stdcall SndSetLevel(void *self, float level, void *context)'),
    getLevel: koffi.proto('int32 __stdcall SndGetLevel(void *self, _Out_ float *level)'),
    setMute: koffi.proto('int32 __stdcall SndSetMute(void *self, int32 on, void *context)'),
    getMute: koffi.proto('int32 __stdcall SndGetMute(void *self, _Out_ int32 *on)'),
  };
  const call = (obj: Ptr, index: number, proto: ReturnType<typeof koffi.proto>, ...args: unknown[]): number =>
    koffi.call(koffi.decode(koffi.decode(obj, 'void *') as Ptr, index * 8, 'void *') as Ptr, proto, obj, ...args) as number;
  const must = (hr: number): void => { if (hr < 0) throw new Error('Windows did not let me at the volume.'); };

  /** Asked anew each time, because a headset may have been plugged in. */
  return <T>(use: (v: { level: number; muted: boolean; set(level: number): void; mute(on: boolean): void }) => T): T => {
    const held: Ptr[] = [];
    const get = (f: (out: [Ptr | null]) => number): Ptr => {
      const out: [Ptr | null] = [null];
      must(f(out));
      held.push(out[0]!);
      return out[0]!;
    };
    try {
      const all = get((o) => CoCreateInstance(guid('bcde0395-e52f-467c-8e3d-c4579291692e'), null, 23, guid('a95664d2-9614-4f35-a746-de8db63617e6'), o) as number);
      const device = get((o) => call(all, 4, P.endpoint, 0, 1, o));
      const v = get((o) => call(device, 3, P.activate, guid('5cdf2c82-841e-4546-9722-0cf74078229a'), 23, null, o));
      const level = new Float32Array(1), muted = new Int32Array(1);
      must(call(v, 9, P.getLevel, level));
      must(call(v, 15, P.getMute, muted));
      return use({
        level: Math.round(level[0]! * 100), muted: muted[0] !== 0,
        set: (to) => must(call(v, 7, P.setLevel, Math.max(0, Math.min(100, to)) / 100, null)),
        mute: (on) => must(call(v, 14, P.setMute, on ? 1 : 0, null)),
      });
    } finally {
      for (const p of held.reverse()) call(p, 2, P.release);
    }
  };
}

/** Takes a folder away, which only works while it is empty. */
const unfold = (path: string): Promise<string> =>
  rmdir(path).then(() => 'The folder is gone again.', () => { throw new Error('Something is in the folder by now, so I left it there.'); });

/** What a window of File Explorer shows, one path for each of its tabs. */
const openFolders = (window: string): Promise<string[]> => new Promise((ok, fail) => {
  const script = `[Console]::OutputEncoding=[Text.Encoding]::UTF8; foreach ($w in (New-Object -ComObject Shell.Application).Windows()) { if ("$($w.HWND)" -eq '${/^\d+$/.exec(window)?.[0] ?? ''}') { $w.Document.Folder.Self.Path } }`;
  execFile(join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe'), ['-NoProfile', '-NonInteractive', '-Command', script], { windowsHide: true, timeout: 8000 },
    (err, out) => (err ? fail(new Error('Windows did not tell me which folder that was.')) : ok(out.split(/\r?\n/).filter((p) => /^(?:[a-z]:\\|\\\\)/i.test(p)))));
});

async function isDark(): Promise<boolean> {
  // Not written down yet means light, the way Windows comes.
  return /AppsUseLightTheme\s+REG_DWORD\s+0x0\b/i.test(await reg('query', THEME, '/v', 'AppsUseLightTheme').catch(() => ''));
}

export function windowsSystem(folder: (which: Folder) => string): SystemPort {
  let sound: ReturnType<typeof speakers> | null = null;
  let user32: { broadcast(): Promise<void>; lock(): boolean } | null = null;
  const windows = () => (user32 ??= (() => {
    const lib = koffi.load('user32.dll');
    const send = lib.func('intptr __stdcall SendMessageTimeoutW(intptr hwnd, uint32 msg, uintptr w, str16 l, uint32 flags, uint32 ms, _Out_ uintptr *result)');
    const lock = lib.func('int32 __stdcall LockWorkStation()');
    return {
      // Every open window hears of the new colours. One that hangs is not waited for.
      broadcast: () => new Promise<void>((done) => { send.async(0xffff, 0x001a, 0, 'ImmersiveColorSet', 2, 100, [0], () => done()); }),
      lock: () => lock() !== 0,
    };
  })());

  return {
    async do(what: SystemDo) {
      switch (what.do) {
        case 'volume': return (sound ??= speakers())((v) => {
          const back: SystemDo = { do: 'volume', to: v.level };
          v.set(what.to);
          // Nobody asks for a volume in order to hear nothing.
          if (v.muted && what.to > 0) v.mute(false);
          return { said: `The volume is at ${what.to}%.`, back };
        });
        case 'mute': return (sound ??= speakers())((v) => {
          const said = what.on ? 'The sound is off.' : `The sound is on, at ${v.level}%.`;
          if (v.muted === what.on) return { said };
          v.mute(what.on);
          return { said, back: { do: 'mute', on: !what.on } };
        });
        case 'dark': {
          const said = `Windows is ${what.on ? 'dark' : 'light'} now.`;
          if ((await isDark()) === what.on) return { said: `Windows is ${what.on ? 'dark' : 'light'} already.` };
          for (const name of ['AppsUseLightTheme', 'SystemUsesLightTheme']) await reg('add', THEME, '/v', name, '/t', 'REG_DWORD', '/d', what.on ? '0' : '1', '/f');
          await windows().broadcast();
          return { said, back: { do: 'dark', on: !what.on } };
        }
        case 'folder': {
          const path = join(folder(what.in), what.name), place = what.in === 'desktop' ? 'on your desktop' : `in your ${what.in} folder`;
          if (await stat(path).then(() => true, () => false)) return { said: `There is something called “${what.name}” ${place} already.` };
          await mkdir(path);
          return { said: `The folder “${what.name}” is ${place}.`, back: { do: 'unfolder', path } };
        }
        case 'unfolder': return { said: await unfold(what.path) };
        case 'unfolder-here': {
          // A window may hold several tabs. Only one of them can have an empty folder of this name that is this new.
          const found: string[] = [];
          for (const open of new Set(await openFolders(what.window))) {
            const path = join(open, what.name), s = await stat(path).catch(() => null);
            if (s?.isDirectory() && s.birthtimeMs >= what.since - 2000) found.push(path);
          }
          if (found.length !== 1) throw new Error(`I did not find the folder “${what.name}” anymore, so I left everything as it is.`);
          return { said: await unfold(found[0]!) };
        }
        case 'lock':
          if (!windows().lock()) throw new Error('Windows did not lock the screen.');
          return { said: 'Locked.' };
      }
    },
  };
}
