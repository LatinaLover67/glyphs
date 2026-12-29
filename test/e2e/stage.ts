import koffi from 'koffi';
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ALLOW, waylandPerson } from '../ci/person.ts';

/** What differs between the three systems: the window to operate, and the hands of the person at the desk. */
export const mac = process.platform === 'darwin', linux = process.platform === 'linux';
/** Set by test/ci/wayland.sh. */
export const wayland = linux && Boolean(process.env.DESK);

export function openTarget(root: string): ChildProcess {
  const file = (name: string): string => join(root, 'test', 'e2e', name);
  if (linux) return spawn('python3', [file('target.py')]);
  // Built by test/e2e/run.sh.
  if (mac) return spawn(file(join('output', 'bench')));
  return spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-STA', '-Command', readFileSync(file('target.ps1'), 'utf8')], { windowsHide: true });
}

export interface Person { nudge(): void; harmlessKey(): void; escape(): void; /** Says yes to the question of the desktop. */ allow?(): Promise<void> }

/** Input that does not carry the agent's marker. */
export function person(): Person {
  if (wayland) {
    const user = waylandPerson();
    return {
      nudge: () => { for (let i = 0; i < 4; i++) user.move(14, 6); },
      harmlessKey: () => user.tap('shift'),
      escape: () => user.tap('escape'),
      allow: async () => { for (const k of ALLOW[process.env.DESK!] ?? []) { user.tap(k); await new Promise((r) => setTimeout(r, 250)); } },
    };
  }
  if (linux) {
    const xdotool = (...args: string[]): void => { execFileSync('xdotool', args); };
    return {
      nudge: () => { for (let i = 0; i < 4; i++) xdotool('mousemove_relative', '14', '6'); },
      harmlessKey: () => xdotool('key', 'Scroll_Lock'),
      escape: () => xdotool('key', 'Escape'),
    };
  }
  if (mac) {
    const cg = koffi.load('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics');
    const At = koffi.struct('PersonPoint', { x: 'double', y: 'double' });
    const create = cg.func('void *CGEventCreate(void *src)'), where = cg.func('CGEventGetLocation', At, ['void *']);
    const mouse = cg.func('CGEventCreateMouseEvent', 'void *', ['void *', 'uint32', At, 'uint32']);
    const key = cg.func('void *CGEventCreateKeyboardEvent(void *src, uint16 code, bool down)'), post = cg.func('void CGEventPost(uint32 tap, void *e)');
    const press = (code: number): void => { for (const down of [true, false]) post(0, key(null, code, down)); };
    return {
      nudge: () => { for (let i = 1; i <= 4; i++) { const p = where(create(null)) as { x: number; y: number }; post(0, mouse(null, 5, { x: p.x + 14 * i, y: p.y + 6 * i }, 0)); } },
      harmlessKey: () => press(90), // F20
      escape: () => press(53),
    };
  }
  const user32 = koffi.load('user32.dll');
  const mouse = user32.func('void __stdcall mouse_event(uint32 f, int32 dx, int32 dy, uint32 d, uint64 x)');
  const key = user32.func('void __stdcall keybd_event(uint8 vk, uint8 scan, uint32 f, uint64 x)');
  const press = (vk: number): void => { key(vk, 0, 0, 0); key(vk, 0, 2, 0); };
  return {
    nudge: () => { for (let i = 0; i < 4; i++) mouse(1, 14, 6, 0, 0); },
    harmlessKey: () => press(0x87), // F24: does nothing, but it is a key press
    escape: () => press(0x1b),
  };
}

/** The whole screen as it is, taken by the system and not by the app. */
export function photograph(to: string): boolean {
  if (wayland) {
    execFileSync('bash', [join(process.cwd(), 'test', 'ci', 'shoot.sh'), '/tmp/desk.png'], { timeout: 9000 });
    if (!existsSync('/tmp/desk.png') || !readFileSync('/tmp/desk.png').subarray(-12).includes('IEND')) {
      console.log('no picture of the desktop:', readFileSync('/tmp/shoot.txt', 'utf8').slice(0, 400), existsSync('/tmp/desk.png') ? readFileSync('/tmp/desk.png', 'latin1').slice(-300).replace(/[^ -~]/g, '') : 'no file');
      return true;
    }
    execFileSync('convert', ['/tmp/desk.png', '-quality', '88', to]);
    return true;
  }
  if (linux) execFileSync('import', ['-window', 'root', '-quality', '88', to]);
  else if (mac) execFileSync('screencapture', ['-x', '-t', 'jpg', to]);
  else return false;
  return true;
}
