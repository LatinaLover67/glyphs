import type { ToolCall, Turn } from '../../src/services/agent/conversation.ts';
import { tell, type Reply } from '../../src/services/claude/talk.ts';
import { ModelError } from '../../src/services/local/errors.ts';

/** What Claude would be sent, reduced to what a decision needs. */
export interface Seen {
  /** Everything in words except the fixed instructions. */
  told: string;
  /** The newest screenshot as a data URL. */
  image: string;
  /** How many there were, with those taken on the way. */
  pictures: number;
}

export type Step = (seen: Seen) => {
  /** With `calls` the announced next move, alone the final answer. */
  text?: string;
  /** Our own tools by name. */
  calls?: [string, object][];
  /** It breaks down instead of answering. */
  broken?: boolean;
  /** Announce something and then stay silent, to be interrupted. */
  stall?: boolean;
};

/** Stands in for Claude, and for the model that writes down speech. */
export class StandIn {
  steps: Step[] = [];
  /** It answers sooner than Claude could, and may choose controls by their id. So it waits until they are read. */
  ready: () => Promise<void> | undefined = () => undefined;
  transcripts: string[] = [];
  clips: { seconds: number; peak: number }[] = [];
  chats: Seen[] = [];
  aborted = 0;

  readonly next = async ({ turns, taught }: { turns: Turn[]; taught: string[] }, onNext: (next: string) => void, signal: AbortSignal, onMove?: (move: ToolCall) => void): Promise<Reply> => {
    const parts = tell(turns, { fresh: true, taught });
    const pictures = parts.filter((p) => p.type === 'image'), picture = pictures.at(-1);
    const seen: Seen = {
      told: parts.map((p) => (p.type === 'text' ? p.text : '')).join('\n'),
      image: picture?.type === 'image' ? `data:${picture.source.media_type};base64,${picture.source.data}` : '',
      pictures: pictures.length,
    };
    this.chats.push(seen);
    await this.ready();
    let reply: ReturnType<Step>;
    try {
      reply = this.steps.shift()?.(seen) ?? { text: 'Nothing left to do.' };
    } catch (err) {
      reply = { text: `STAND-IN FAILED: ${(err as Error).message}` };
    }
    await new Promise((r) => setTimeout(r, 60));
    if (reply.broken) throw new ModelError('stopped');
    const next = reply.calls || reply.stall ? reply.text ?? 'Go on' : '';
    if (next) onNext(next);
    if (reply.stall) {
      return new Promise<never>((_, reject) => signal.addEventListener('abort', () => {
        this.aborted++;
        reject(new ModelError('aborted'));
      }));
    }
    const calls = (reply.calls ?? []).map(([name, args], i): ToolCall => ({ id: `${this.chats.length}-${i}`, name, arguments: JSON.stringify(args) }));
    // Like the real one: the first move is known before the answer is complete.
    calls.slice(0, 1).forEach((c) => onMove?.(c));
    await new Promise((r) => setTimeout(r, 60));
    if (signal.aborted) throw new ModelError('aborted');
    return { text: next ? '' : reply.text ?? '', calls, next };
  };

  readonly transcribe = async (data: Uint8Array): Promise<string> => {
    const wav = Buffer.from(data);
    let peak = 0;
    for (let i = 44; i + 1 < wav.length; i += 2) peak = Math.max(peak, Math.abs(wav.readInt16LE(i)));
    this.clips.push({ seconds: (wav.length - 44) / 32_000, peak });
    return this.transcripts[0] ?? '';
  };
}
