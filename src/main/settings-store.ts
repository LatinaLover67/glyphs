import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { defaultSettings, mergeSettings, type Settings } from '../shared/settings.ts';

export class SettingsStore {
  private readonly file: string;
  private value: Settings;
  private readonly listeners = new Set<(s: Settings, previous: Settings) => void>();

  constructor(dir: string) {
    this.file = join(dir, 'settings.json');
    this.value = defaultSettings();
    if (existsSync(this.file)) {
      try {
        this.value = mergeSettings(this.value, JSON.parse(readFileSync(this.file, 'utf8')));
      } catch (err) {
        // Keep the unreadable file for the user instead of overwriting it with defaults.
        renameSync(this.file, `${this.file}.damaged`);
        console.error('settings: could not be read, starting from defaults:', (err as Error).message);
      }
    }
  }

  get = (): Settings => this.value;

  set(patch: unknown): Settings {
    const previous = this.value;
    this.value = mergeSettings(previous, patch);
    mkdirSync(dirname(this.file), { recursive: true });
    const temp = `${this.file}.tmp`;
    writeFileSync(temp, JSON.stringify(this.value, null, 2));
    renameSync(temp, this.file);
    for (const l of this.listeners) l(this.value, previous);
    return this.value;
  }

  onChange(listener: (s: Settings, previous: Settings) => void): void {
    this.listeners.add(listener);
  }
}
