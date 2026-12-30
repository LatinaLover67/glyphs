import type { Given } from '../../shared/files.ts';
import { readGiven } from '../panel/read.ts';
import { serve } from '../serve.ts';

export interface ReaderCalls {
  read(name: string, data: string): Promise<Given>;
}

/** Browsers go by the ending as well. What is really in a file shows when it is opened. */
const PICTURES: Record<string, string> = { png: 'png', jpg: 'jpeg', jpeg: 'jpeg', jfif: 'jpeg', gif: 'gif', webp: 'webp', bmp: 'bmp', ico: 'x-icon', avif: 'avif', tif: 'tiff', tiff: 'tiff', heic: 'heic', heif: 'heif', svg: 'svg+xml' };

serve<ReaderCalls>({
  read(name, data) {
    const kind = PICTURES[/\.(\w+)$/.exec(name)?.[1]?.toLowerCase() ?? ''];
    return readGiven(new File([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], name, { type: kind ? `image/${kind}` : '' }));
  },
});
