import { CUT, LIMITS, type Given } from '../../shared/files.ts';

/**
 * Reads what the user hands over. This happens in the panel's page, which is
 * locked away from the rest of the computer, because a file can come from anywhere.
 */

const unreadable = (name: string): Error => new Error(`Glyphs cannot read “${name}”. Text, Word, Excel, PowerPoint, PDF and pictures work.`);

// ---- Plain text ----------------------------------------------------------------

/** Text in whatever encoding it was saved. Null when it is something else. */
export function decode(b: Uint8Array): string | null {
  const as = (encoding: string, fatal = false): string => new TextDecoder(encoding, { fatal }).decode(b);
  let text: string;
  if (b[0] === 0xff && b[1] === 0xfe) text = as('utf-16le');
  else if (b[0] === 0xfe && b[1] === 0xff) text = as('utf-16be');
  else {
    try {
      text = as('utf-8', true);
    } catch {
      text = as('windows-1252');
    }
  }
  // Colour codes in logs begin with 1b, and those are fine.
  const odd = text.match(/[\x00-\x08\x0e-\x1a\x1c-\x1f\ufffd]/g)?.length ?? 0;
  return odd > text.length / 200 ? null : text;
}

// ---- Office files: a zip with XML in it --------------------------------------------

const UNPACKED = 30_000_000;

async function inflate(data: Uint8Array): Promise<Uint8Array> {
  const parts: Uint8Array[] = [];
  let size = 0;
  const body = new Blob([new Uint8Array(data)]).stream().pipeThrough(new DecompressionStream('deflate-raw'));
  for (const reader = body.getReader(); ;) {
    const { value, done } = await reader.read();
    if (done) break;
    // A few kilobytes can unpack to gigabytes.
    if ((size += value.length) > UNPACKED) {
      void reader.cancel();
      throw new Error('too much');
    }
    parts.push(value);
  }
  return new Uint8Array(await new Blob(parts as BlobPart[]).arrayBuffer());
}

/** The names in a zip, and how to get at what they stand for. */
function unzip(b: Uint8Array): Map<string, () => Promise<string>> {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const files = new Map<string, () => Promise<string>>();
  let end = b.length - 22;
  while (end >= 0 && v.getUint32(end, true) !== 0x06054b50) end--;
  if (end < 0) return files;
  let at = v.getUint32(end + 16, true);
  for (let i = v.getUint16(end + 10, true); i > 0 && v.getUint32(at, true) === 0x02014b50; i--) {
    const [method, size, name, extra, comment, start] = [v.getUint16(at + 10, true), v.getUint32(at + 20, true), v.getUint16(at + 28, true), v.getUint16(at + 30, true), v.getUint16(at + 32, true), v.getUint32(at + 42, true)];
    files.set(new TextDecoder().decode(b.subarray(at + 46, at + 46 + name)), async () => {
      const from = start + 30 + v.getUint16(start + 26, true) + v.getUint16(start + 28, true);
      const data = b.subarray(from, from + size);
      return new TextDecoder().decode(method ? await inflate(data) : data);
    });
    at += 46 + name + extra + comment;
  }
  return files;
}

const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" };
const plain = (xml: string): string => xml.replace(/<[^>]*>/g, '')
  .replace(/&(?:#x([\da-f]{1,6})|#(\d{1,7})|(\w+));/gi, (all, hex, dec, name) => {
    if (name) return ENTITIES[name as string] ?? all;
    const code = hex ? parseInt(hex as string, 16) : Number(dec);
    return code <= 0x10ffff ? String.fromCodePoint(code) : '';
  });
/** Without line breaks of its own, XML only has those we put in for the ends of paragraphs. */
const paragraphs = (xml: string): string => plain(xml
  .replace(/[\r\n]+/g, '')
  .replace(/<w:(delText|instrText)\b[^>]*>[^<]*<\/w:\1>/g, '')
  .replace(/<(?:w:tab|text:tab)\/>/g, '\t')
  .replace(/<(?:w:br|a:br|text:line-break)\b[^>]*>|<\/(?:w:p|a:p|text:p|text:h)>/g, '\n')).trim();

const column = (cell: string): number => [...cell.replace(/\d/g, '')].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1;

function sheet(xml: string, shared: string[]): string {
  return [...xml.matchAll(/<row\b[^>]*>(.*?)<\/row>/gs)].map(([, row = '']) => {
    const cells: string[] = [];
    for (const [, about = '', inside = ''] of row.matchAll(/<c\b([^>]*?)(?:\/>|>(.*?)<\/c>)/gs)) {
      const value = plain(/<(?:v|is)\b[^>]*>(.*?)<\/(?:v|is)>/s.exec(inside)?.[1] ?? '');
      const at = column(/\br="([A-Z]{1,3})\d+"/.exec(about)?.[1] ?? '');
      cells[at >= 0 ? at : cells.length] = /\bt="s"/.test(about) ? shared[Number(value)] ?? '' : value;
    }
    return Array.from(cells, (c) => c ?? '').join('\t');
  }).join('\n');
}

async function office(b: Uint8Array): Promise<string | null> {
  const files = unzip(b);
  const read = async (name: string): Promise<string> => (await files.get(name)?.()) ?? '';
  /** slide2 comes before slide10. */
  const numbered = (pattern: RegExp): string[] => [...files.keys()].filter((n) => pattern.test(n)).sort((x, y) => Number(/\d+/.exec(x)) - Number(/\d+/.exec(y)));
  if (files.has('word/document.xml')) return paragraphs(await read('word/document.xml'));
  if (files.has('ppt/presentation.xml')) {
    const slides = await Promise.all(numbered(/^ppt\/slides\/slide\d+\.xml$/).map(read));
    return slides.map((x, i) => `Slide ${i + 1}\n${paragraphs(x)}`).join('\n\n');
  }
  if (files.has('xl/workbook.xml')) {
    const shared = [...(await read('xl/sharedStrings.xml')).matchAll(/<si>(.*?)<\/si>/gs)].map(([, x = '']) => plain(x));
    const sheets = await Promise.all(numbered(/^xl\/worksheets\/sheet\d+\.xml$/).map(read));
    return sheets.map((x, i) => `Sheet ${i + 1}\n${sheet(x, shared)}`).join('\n\n');
  }
  return files.has('mimetype') && files.has('content.xml') ? paragraphs(await read('content.xml')) : null;
}

/** The words in a file, if it has any. */
export async function readWords(name: string, b: Uint8Array): Promise<string> {
  const text = b[0] === 0x50 && b[1] === 0x4b ? await office(b).catch(() => null) : decode(b);
  if (text === null) throw unreadable(name);
  if (!text.trim()) throw new Error(`There is no text in “${name}”.`);
  return text.length > LIMITS.text ? text.slice(0, LIMITS.text) + CUT : text;
}

// ---- Pictures ------------------------------------------------------------------------

async function readPicture(file: File): Promise<Given> {
  const picture = await createImageBitmap(file).catch(() => {
    throw new Error(`Glyphs cannot open the picture “${file.name}”. Save it as JPG or PNG and try again.`);
  });
  const draw = (longest: number, quality: number): string => {
    const scale = Math.min(1, longest / Math.max(picture.width, picture.height));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(picture.width * scale));
    canvas.height = Math.max(1, Math.round(picture.height * scale));
    const g = canvas.getContext('2d')!;
    // JPEG knows no transparency and would make it black.
    g.fillStyle = '#fff';
    g.fillRect(0, 0, canvas.width, canvas.height);
    g.imageSmoothingQuality = 'high';
    g.drawImage(picture, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL('image/jpeg', quality);
  };
  const given: Given = { name: file.name, kind: 'image', image: draw(1920, 0.9), thumb: draw(96, 0.8) };
  picture.close();
  return given;
}

// ---- All of it -------------------------------------------------------------------------

const base64 = (file: File): Promise<string> => new Promise((resolve, reject) => {
  const reader = new FileReader();
  reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
  reader.onerror = () => reject(unreadable(file.name));
  reader.readAsDataURL(file);
});

export async function readGiven(file: File): Promise<Given> {
  const { name } = file;
  if (file.size > LIMITS.bytes) throw new Error(`“${name}” is too big. ${LIMITS.bytes / 1e6} MB is the most.`);
  if (file.type.startsWith('image/') && file.type !== 'image/svg+xml') return readPicture(file);
  const bytes = new Uint8Array(await file.arrayBuffer().catch(() => {
    throw new Error(`“${name}” could not be opened. If it is a folder, give Glyphs the files in it.`);
  }));
  if (!bytes.length) throw new Error(`“${name}” is empty.`);
  if (String.fromCharCode(...bytes.subarray(0, 5)) !== '%PDF-') return { name, kind: 'text', text: await readWords(name, bytes) };
  if (bytes.length > LIMITS.pdf) throw new Error(`“${name}” is too big. ${LIMITS.pdf / 1e6} MB is the most for a PDF.`);
  if (new TextDecoder('latin1').decode(bytes).includes('/Encrypt')) throw new Error(`“${name}” is protected, so Glyphs cannot read it.`);
  return { name, kind: 'pdf', pdf: await base64(file) };
}
