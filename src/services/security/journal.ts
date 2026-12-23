import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Settings } from '../../shared/settings.ts';
import type { JournalEntry, JournalPort } from '../agent/ports.ts';

const DAY = 86_400_000;
const ERRORS = 'errors.txt';

/**
 * Optional local record of what the agent did, one JSON object per line.
 * Off by default. Screenshots are only stored if the user turns that on too.
 */
export class Journal implements JournalPort {
  readonly dir: string;
  private readonly settings: () => Settings;

  constructor(dir: string, settings: () => Settings) {
    this.dir = join(dir, 'history');
    this.settings = settings;
  }

  write(entry: JournalEntry): void {
    const { history, keepScreenshots } = this.settings().privacy;
    if (history === 'off') return;
    try {
      mkdirSync(this.dir, { recursive: true });
      const now = new Date();
      const { screenshot, ...rest } = entry;
      const record: Record<string, unknown> = { at: now.toISOString(), ...rest };
      if (keepScreenshots && screenshot && entry.kind === 'action') {
        const name = `${now.toISOString().replace(/[:.]/g, '-')}.jpg`;
        writeFileSync(join(this.dir, name), Buffer.from(screenshot.slice(screenshot.indexOf(',') + 1), 'base64'));
        record.screenshot = name;
      }
      appendFileSync(join(this.dir, `${now.toISOString().slice(0, 10)}.jsonl`), `${JSON.stringify(record)}\n`);
    } catch (err) {
      console.error('history:', (err as Error).message);
    }
  }

  /**
   * Notes that the model did not answer, and why. Kept even without a history,
   * or nobody could find out what went wrong. Never what was said or shown, and
   * only the last 100.
   */
  trouble(err: { kind: string; detail: string }): void {
    try {
      mkdirSync(this.dir, { recursive: true });
      const path = join(this.dir, ERRORS);
      const before = existsSync(path) ? readFileSync(path, 'utf8').split('\n').filter(Boolean).slice(-99) : [];
      writeFileSync(path, [...before, `${new Date().toISOString()}  ${err.kind}  ${err.detail.replace(/\s+/g, ' ').slice(0, 200)}`, ''].join('\n'));
    } catch (e) {
      console.error('errors:', (e as Error).message);
    }
  }

  /** Deletes our own records that are older than the chosen period. */
  prune(now = Date.now()): void {
    if (!existsSync(this.dir)) return;
    const { history } = this.settings().privacy;
    const keep = history === 'off' ? 0 : Number.parseInt(history, 10) * DAY;
    for (const f of this.files()) {
      const path = join(this.dir, f);
      if (now - statSync(path).mtimeMs > keep) rmSync(path, { force: true });
    }
  }

  clear(): void {
    if (existsSync(this.dir)) for (const f of [...this.files(), ERRORS]) rmSync(join(this.dir, f), { force: true });
  }

  private files(): string[] {
    return readdirSync(this.dir).filter((f) => /^\d{4}-\d{2}-\d{2}.*\.(jsonl|jpg)$/.test(f));
  }
}
