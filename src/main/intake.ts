import { LIMITS, notOpened, tooBig, tooMany, type Given } from '../shared/files.ts';

interface Deps {
  /** Done by a hidden page that is locked away from the rest of the computer, because a file can come from anywhere. */
  read: (name: string, data: string) => Promise<Given>;
  done: (given: Given[], problems: string[]) => void;
}

/** What was dropped on the panel in Rust, pasted into it or chosen there. It comes file by file and unread. */
export class Intake {
  private given: Given[] = [];
  private problems: string[] = [];
  private queue: Promise<void> = Promise.resolve();
  private readonly d: Deps;

  constructor(d: Deps) {
    this.d = d;
  }

  file(name: string, kind: string, data: string): void {
    this.queue = this.queue.then(async () => {
      if (this.given.length + this.problems.length >= LIMITS.files) return;
      if (kind !== 'here') return void this.problems.push(kind === 'big' ? tooBig(name) : notOpened(name));
      try {
        this.given.push(await this.d.read(name, data));
      } catch (err) {
        this.problems.push(err instanceof Error ? err.message : String(err));
      }
    });
  }

  /** That was all of them. Returns when they are handed on. */
  end(count: number): Promise<void> {
    return this.queue = this.queue.then(() => {
      const { given, problems } = this;
      [this.given, this.problems] = [[], []];
      this.d.done(given, count > LIMITS.files ? [tooMany, ...problems] : problems);
    });
  }
}
