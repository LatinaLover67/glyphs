import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { z } from 'zod';
import { MODEL } from '../../shared/settings.ts';
import { EFFORTS, ONLY_WORDS, type Model } from './spec.ts';

const listed = z.array(z.object({
  value: z.string(),
  displayName: z.string().max(60),
  resolvedModel: z.string().regex(MODEL).optional(),
  /** Not among the first ones: a predecessor. */
  overflow: z.boolean().optional(),
  supportedEffortLevels: z.array(z.string()).optional(),
}));

/** From the program's own list to ours: each model once, the current ones first. */
export function readModels(raw: unknown): Model[] {
  const all = (listed.safeParse(raw).data ?? []).filter((m) => MODEL.test(m.value)).map((m): Model => ({
    id: m.value, name: m.displayName, is: m.resolvedModel ?? m.value, older: m.overflow === true,
    efforts: EFFORTS.filter((e) => m.supportedEffortLevels?.includes(e)),
  }));
  const current = all.filter((m) => !m.older);
  return [...current, ...all.filter((m) => m.older && !current.some((c) => c.is === m.is))];
}

/** Asks Claude Code which models there are for this account. That is only a greeting: no model is asked, and nothing counts towards the limit. */
export function listModels(p: { exe: string; args: string[] }, cwd: string, env: NodeJS.ProcessEnv): Promise<Model[]> {
  return new Promise((resolve, reject) => {
    const child = spawn(p.exe, [...p.args, '-p', ...ONLY_WORDS], { cwd, env, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'], timeout: 20_000 });
    child.once('error', reject);
    child.once('exit', () => reject(new Error('It did not say.')));
    child.stdin.on('error', () => {});
    createInterface({ input: child.stdout }).on('line', (line) => {
      try {
        const e = JSON.parse(line) as { type?: string; response?: { response?: { models?: unknown } } };
        if (e.type !== 'control_response') return;
        resolve(readModels(e.response?.response?.models));
        child.kill();
      } catch { /* not for us */ }
    });
    child.stdin.write(`${JSON.stringify({ type: 'control_request', request_id: 'models', request: { subtype: 'initialize' } })}\n`);
  });
}
