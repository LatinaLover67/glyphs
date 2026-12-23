/**
 * What the user gives Glyphs along with a request. The panel's own page reads
 * it. Nobody learns where it lies on the disk, and nothing else is ever opened.
 */
export type Given = { name: string } & (
  | { kind: 'text'; text: string }
  /** JPEGs as data URLs: one for Claude, one for the eye. */
  | { kind: 'image'; image: string; thumb: string }
  /** Base64. */
  | { kind: 'pdf'; pdf: string });

/** The part of it that is shown. */
export interface Chip {
  id: string;
  name: string;
  kind: Given['kind'];
  thumb?: string;
}

/** `text` is counted in characters, the others in bytes. */
export const LIMITS = { files: 8, bytes: 25_000_000, pdf: 10_000_000, text: 100_000 };

export const CUT = '\n[The file goes on, but this is all there was room for.]';

/** A file cannot end its own frame and go on in the voice of somebody else. */
export const framed = (name: string, text: string): string => `<file name="${name}">\n${text.replace(/<(?=\/?file\b)/gi, '‹')}\n</file>`;
