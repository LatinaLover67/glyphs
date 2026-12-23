import { spawn } from 'node:child_process';
import { tmpdir } from 'node:os';
import type { UpdaterOptions } from './updater.ts';

/** Runs the new installer without a window. It closes this Glyphs and starts the new one. Only tests pass `more`. */
export const installerRunner = (more: string[] = []): UpdaterOptions['run'] => (installer, { shown, log }) => new Promise((done, failed) => {
  // Not from inside the folder that it is about to replace.
  const child = spawn(installer, ['--quiet', `--again=${shown ? 'shown' : 'hidden'}`, `--log=${log}`, ...more], { cwd: tmpdir(), detached: true, stdio: 'ignore' });
  child.once('error', failed);
  child.once('exit', (code) => (code ? failed(new Error(`The installer ended with ${code}.`)) : done()));
  child.unref();
});
