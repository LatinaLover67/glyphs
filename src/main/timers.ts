import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Planned } from '../shared/ipc.ts';
import { Timers, sayWhat, type Timer } from '../services/timers/timers.ts';
import { sayWhen } from '../services/timers/when.ts';

/** Later than this, a reminder says when it was meant for. */
const MISSED_MS = 2 * 60_000;
/** Later than this, a task is not done anymore. By now it may be the wrong moment for it. */
const TOO_LATE_MS = 10 * 60_000;
const RINGS: Record<Timer['kind'], number> = { reminder: 2, timer: 6, alarm: 15, task: 1 };

export interface TimerDeskDeps {
  dir: string;
  /** Something is going on, or nobody could step in. A task waits for its end, a reminder does not. */
  busy: () => boolean;
  /** Shows it, rings and says it. */
  tell: (text: string, rings: number) => void;
  run: (task: string) => void;
  now?: () => number;
}

/** Reminders and timed tasks, in a file of their own on this computer. */
export class TimerDesk {
  readonly timers: Timers;
  private readonly d: TimerDeskDeps;
  private readonly waiting: Timer[] = [];
  private poll: NodeJS.Timeout | null = null;

  constructor(deps: TimerDeskDeps) {
    this.d = deps;
    const file = join(deps.dir, 'timers.json');
    let all: unknown = [];
    try {
      all = JSON.parse(readFileSync(file, 'utf8'));
    } catch {
      // There are none yet.
    }
    this.timers = new Timers(all, {
      now: deps.now,
      save: (now) => {
        try {
          mkdirSync(deps.dir, { recursive: true });
          writeFileSync(`${file}.tmp`, JSON.stringify(now));
          renameSync(`${file}.tmp`, file);
        } catch (err) {
          console.error('timers: could not be saved:', (err as Error).message);
        }
      },
      due: (t) => this.due(t),
    });
  }

  private get now(): number {
    return this.d.now?.() ?? Date.now();
  }

  /** One is about to come, so this is no moment to restart. */
  get soon(): boolean {
    const next = this.timers.list[0];
    return this.waiting.length > 0 || Boolean(next && next.at - this.now < 2 * 60_000);
  }

  private due(t: Timer): void {
    if (t.kind === 'task') {
      this.waiting.push(t);
      return this.next();
    }
    if (this.now - t.at > MISSED_MS) return this.d.tell(`This was for ${sayWhen(t.at, undefined, this.now)}, while the computer was off or asleep: ${sayWhat(t)}.`, RINGS.reminder);
    this.d.tell(t.kind === 'reminder' ? `Reminder: ${t.what}.` : t.kind === 'timer' ? `Time is up: ${t.what}.` : `Your alarm: it is ${new Date(t.at).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}.`, RINGS[t.kind]);
  }

  /** One after the other, each as soon as nothing else is going on. */
  private next(): void {
    for (const t of this.waiting.filter((w) => this.now - w.at > TOO_LATE_MS)) {
      this.waiting.splice(this.waiting.indexOf(t), 1);
      this.d.tell(`I did not do this ${sayWhen(t.at, undefined, this.now)}, because the computer was off, locked or busy: ${t.what}. Say it again if you still want it.`, RINGS.task);
    }
    if (this.waiting.length && !this.d.busy()) this.d.run(this.waiting.shift()!.what);
    if (this.poll) clearTimeout(this.poll);
    this.poll = this.waiting.length ? setTimeout(() => this.next(), 1500).unref() : null;
  }

  start(): void {
    this.timers.start();
  }

  stop(): void {
    this.timers.stop();
    if (this.poll) clearTimeout(this.poll);
  }

  /** For people to read. */
  get said(): Planned[] {
    return this.timers.list.map((t) => ({ id: t.id, when: sayWhen(t.at, t.every, this.now), what: sayWhat(t), task: t.kind === 'task' }));
  }
}
