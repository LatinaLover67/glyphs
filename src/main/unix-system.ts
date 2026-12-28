import { execFile } from 'node:child_process';
import { mkdir, rmdir, stat } from 'node:fs/promises';
import { join } from 'node:path';
import type { Folder, SystemDo, SystemPort } from '../services/agent/ports.ts';

/** Volume, dark mode, folders and the lock on macOS and Linux, through the small programs that these systems bring for it. */
type Run = (program: string, args: string[]) => Promise<string>;
const start: Run = (program, args) => new Promise((ok, fail) => execFile(program, args, { timeout: 8000 }, (err, out) => (err ? fail(err) : ok(out.trim()))));

interface Sound { level(): Promise<number>; muted(): Promise<boolean>; set(level: number): Promise<unknown>; mute(on: boolean): Promise<unknown> }

function macSound(run: Run): Sound {
  const say = (script: string): Promise<string> => run('/usr/bin/osascript', ['-e', script]);
  return {
    level: async () => Number(await say('output volume of (get volume settings)')) || 0,
    muted: async () => (await say('output muted of (get volume settings)')) === 'true',
    set: (level) => say(`set volume output volume ${Math.round(level)}`),
    mute: (on) => say(`set volume output muted ${on}`),
  };
}

/** PulseAudio's program. PipeWire answers to it as well. */
function linuxSound(run: Run): Sound {
  const pactl = (...args: string[]): Promise<string> => run('pactl', args).catch(() => { throw new Error('The sound of this computer did not answer. It needs the program "pactl".'); });
  return {
    level: async () => Number(/(\d+)%/.exec(await pactl('get-sink-volume', '@DEFAULT_SINK@'))?.[1] ?? 0),
    muted: async () => /yes/i.test((await pactl('get-sink-mute', '@DEFAULT_SINK@')).split(':').at(-1)!),
    set: (level) => pactl('set-sink-volume', '@DEFAULT_SINK@', `${Math.round(level)}%`),
    mute: (on) => pactl('set-sink-mute', '@DEFAULT_SINK@', on ? '1' : '0'),
  };
}

export function unixSystem(folder: (which: Folder) => string, platform: NodeJS.Platform = process.platform, run: Run = start): SystemPort {
  const mac = platform === 'darwin', sound = mac ? macSound(run) : linuxSound(run);
  const dark = async (to?: boolean): Promise<boolean> => {
    const said = await run('/usr/bin/osascript', ['-e', `tell application "System Events" to tell appearance preferences to ${to === undefined ? 'get dark mode' : `set dark mode to ${to}`}`])
      .catch(() => { throw new Error('macOS did not let me. Allow Glyphs to control System Events in System Settings, under Privacy & Security, Automation.'); });
    return said === 'true';
  };

  return {
    async do(what: SystemDo) {
      switch (what.do) {
        case 'volume': {
          const back: SystemDo = { do: 'volume', to: await sound.level() };
          await sound.set(what.to);
          // Nobody asks for a volume in order to hear nothing.
          if (what.to > 0 && (await sound.muted())) await sound.mute(false);
          return { said: `The volume is at ${what.to}%.`, back };
        }
        case 'mute': {
          const said = what.on ? 'The sound is off.' : `The sound is on, at ${await sound.level()}%.`;
          if ((await sound.muted()) === what.on) return { said };
          await sound.mute(what.on);
          return { said, back: { do: 'mute', on: !what.on } };
        }
        case 'dark': {
          if (!mac) throw new Error('Every Linux desktop has its own switch for that. Ask me to find it in the settings.');
          const word = what.on ? 'dark' : 'light';
          if ((await dark()) === what.on) return { said: `Your Mac is ${word} already.` };
          await dark(what.on);
          return { said: `Your Mac is ${word} now.`, back: { do: 'dark', on: !what.on } };
        }
        case 'folder': {
          const path = join(folder(what.in), what.name), place = what.in === 'desktop' ? 'on your desktop' : `in your ${what.in} folder`;
          if (await stat(path).then(() => true, () => false)) return { said: `There is something called “${what.name}” ${place} already.` };
          await mkdir(path);
          return { said: `The folder “${what.name}” is ${place}.`, back: { do: 'unfolder', path } };
        }
        case 'unfolder': {
          await rmdir(what.path).catch(() => { throw new Error('Something is in the folder by now, so I left it there.'); });
          return { said: 'The folder is gone again.' };
        }
        case 'unfolder-here': throw new Error(`I did not find the folder “${what.name}” anymore, so I left everything as it is.`);
        case 'lock':
          await (mac ? run('/usr/bin/pmset', ['displaysleepnow']) : run('loginctl', ['lock-session'])).catch(() => { throw new Error('The system did not lock the screen.'); });
          return { said: mac ? 'The screen is off.' : 'Locked.' };
      }
    },
  };
}
