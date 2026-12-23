import { z } from 'zod';
import { CUT, LIMITS, type Chip, type Given } from '../shared/files.ts';

const jpeg = z.string().max(12_000_000).startsWith('data:image/jpeg;base64,');
// Names end up between quotation marks in what the model reads.
const name = z.string().transform((n) => n.replace(/[\p{C}"<>]/gu, ' ').trim().slice(0, 120) || 'File');
const schema = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('text'), name, text: z.string().max(LIMITS.text + CUT.length) }),
  z.object({ kind: z.literal('image'), name, image: jpeg, thumb: jpeg }),
  z.object({ kind: z.literal('pdf'), name, pdf: z.base64().max(LIMITS.pdf * 1.4) }),
]);

export const chip = (id: string, f: Given): Chip => ({ id, name: f.name, kind: f.kind, ...(f.kind === 'image' && { thumb: f.thumb }) });

/** What the user has given and not sent yet. */
export class Attachments {
  private readonly files = new Map<string, Given>();
  private count = 0;
  private readonly onChange: (chips: Chip[]) => void;

  constructor(onChange: (chips: Chip[]) => void) {
    this.onChange = onChange;
  }

  private show(): void {
    this.onChange([...this.files].map(([id, f]) => chip(id, f)));
  }

  /** Returns what the user should hear about it, if anything. */
  add(raw: unknown): string {
    const files = z.array(schema).parse(raw);
    const room = LIMITS.files - this.files.size;
    for (const f of files.slice(0, room)) this.files.set(`f${this.count++}`, f);
    if (files.length) this.show();
    return files.length > room ? `Glyphs takes ${LIMITS.files} files at a time. The others were left out.` : '';
  }

  remove(id: string): void {
    if (this.files.delete(id)) this.show();
  }

  /** They go along with the request that is sent now. */
  take(): Given[] {
    const files = [...this.files.values()];
    if (!files.length) return files;
    this.files.clear();
    this.show();
    return files;
  }
}
