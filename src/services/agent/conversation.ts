import type { Given } from '../../shared/files.ts';

export interface ToolCall {
  id: string;
  name: string;
  /** Raw JSON text. */
  arguments: string;
}

export type Turn =
  | { role: 'user'; text: string; files?: Given[] }
  /** `did` is what the calls were for, in its own words. */
  | { role: 'assistant'; text: string; calls: ToolCall[]; did?: string }
  | { role: 'tool'; callId: string; name: string; text: string }
  | { role: 'observation'; text: string; images: string[] };

/** What was said and done so far. Only the newest screenshot is kept: the model never sees an older one again. */
export class Conversation {
  readonly turns: Turn[] = [];

  add(turn: Turn): void {
    if (turn.role === 'observation') for (const t of this.turns) if (t.role === 'observation') t.images = [];
    this.turns.push(turn);
  }

  clear(): void {
    this.turns.length = 0;
  }

  /** The last reply may hold calls that never ran. The model has to hear that they did not. */
  closeOpenCalls(reason: string): void {
    const i = this.turns.findLastIndex((t) => t.role === 'assistant');
    const a = this.turns[i];
    if (!a || a.role !== 'assistant') return;
    const answered = new Set(this.turns.slice(i + 1).flatMap((t) => (t.role === 'tool' ? [t.callId] : [])));
    const missing = a.calls.filter((c) => !answered.has(c.id)).map((c): Turn => ({ role: 'tool', callId: c.id, name: c.name, text: reason }));
    // Results directly follow the calls, before any other turn.
    this.turns.splice(i + 1 + answered.size, 0, ...missing);
  }
}
