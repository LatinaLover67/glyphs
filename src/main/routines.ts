import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Known } from '../shared/ipc.ts';
import { Routines } from '../services/agent/routines.ts';

/** What worked before, in a file of its own on this computer. It is sent nowhere. */
export function openRoutines(dir: string): Routines {
  const file = join(dir, 'routines.json');
  let all: unknown = [];
  try {
    all = JSON.parse(readFileSync(file, 'utf8'));
  } catch {
    // There is none yet, or it is damaged. It only holds what can be found out again.
  }
  return new Routines(all, (now) => {
    try {
      mkdirSync(dir, { recursive: true });
      writeFileSync(`${file}.tmp`, JSON.stringify(now));
      renameSync(`${file}.tmp`, file);
    } catch (err) {
      console.error('memory: could not be saved:', (err as Error).message);
    }
  });
}

/** For people to read. */
export const sayRoutines = (r: Routines): Known[] => r.list.toReversed().map(({ ask, steps, used }) => ({
  ask, used, steps: steps.map((s) => s.why || (s.do === 'open' ? `Open ${s.name}` : s.do === 'click' ? `Click ${s.on.name}` : s.do === 'type' ? 'Type' : `Press ${s.keys.join(' ')}`)),
}));
