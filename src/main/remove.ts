import koffi from 'koffi';
import { spawn } from 'node:child_process';
import { tmpdir } from 'node:os';

/** Otherwise the uninstaller's window would come up behind Settings. */
function letForward(): void {
  try { koffi.load('user32.dll').func('int __stdcall AllowSetForegroundWindow(uint32 pid)')(0xffffffff); } catch { /* it blinks in the taskbar then */ }
}

/** Opens the uninstaller. It asks once more in a window of its own, and closes Glyphs only after a yes. `instead` is for when it is not there anymore. */
export const openRemover = (exe: string, instead: () => void, forward = letForward, args: string[] = []) => (): void => {
  forward();
  // Not from inside the folder that it is about to take away.
  const child = spawn(exe, args, { cwd: tmpdir(), detached: true, stdio: 'ignore' });
  child.once('error', instead);
  child.unref();
};
