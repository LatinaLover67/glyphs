import { createHash, type Hash } from 'node:crypto';
import { createReadStream, existsSync, renameSync, rmSync, statSync } from 'node:fs';
import { open } from 'node:fs/promises';
import type { RemoteFile } from './spec.ts';

const STALL_MS = 45_000;
const TRIES = 6;

export class DownloadError extends Error {}

/** What is already here of a file, whole or in part. */
export function present(file: RemoteFile, to: string): number {
  if (existsSync(to)) return file.size;
  return existsSync(`${to}.part`) ? Math.min(file.size, statSync(`${to}.part`).size) : 0;
}

/**
 * Fetches one file and carries on where an earlier attempt stopped. The file
 * gets its real name only after its fingerprint matched, so one that is there
 * under that name is whole and is the right one.
 */
export async function download(file: RemoteFile, to: string, o: {
  fetch: typeof fetch; signal: AbortSignal; onBytes: (have: number) => void; sleep?: (ms: number) => Promise<unknown>;
}): Promise<void> {
  if (existsSync(to)) return o.onBytes(file.size);
  const part = `${to}.part`;
  const sleep = o.sleep ?? ((ms: number) => new Promise((r) => setTimeout(r, ms)));
  let failures = 0;
  for (;;) {
    o.signal.throwIfAborted();
    const before = present(file, to);
    try {
      await attempt(file, part, o);
      break;
    } catch (err) {
      o.signal.throwIfAborted();
      if (err instanceof DownloadError) throw err;
      // A shaky line is no reason to give up as long as it still brings something.
      failures = present(file, to) > before ? 1 : failures + 1;
      if (failures >= TRIES) throw new DownloadError('The download keeps breaking off. Check your connection, then continue.');
      await sleep(Math.min(1000 * 2 ** failures, 15_000));
    }
  }
  renameSync(part, to);
}

async function attempt(file: RemoteFile, part: string, o: { fetch: typeof fetch; signal: AbortSignal; onBytes: (have: number) => void }): Promise<void> {
  const strong = file.sha256.startsWith('sha512-');
  const wanted = strong ? Buffer.from(file.sha256.slice(7), 'base64').toString('hex') : file.sha256;
  const start = (): Hash => createHash(strong ? 'sha512' : 'sha256');
  let hash = start();
  let have = existsSync(part) ? statSync(part).size : 0;
  if (have > file.size) {
    rmSync(part);
    have = 0;
  }
  if (have) for await (const chunk of createReadStream(part, { highWaterMark: 1 << 20 })) hash.update(chunk as Buffer);
  o.onBytes(have);

  if (have < file.size) {
    const stall = new AbortController();
    let timer = setTimeout(() => stall.abort(), STALL_MS);
    const signal = AbortSignal.any([o.signal, stall.signal]);
    try {
      const res = await o.fetch(file.url, { headers: have ? { Range: `bytes=${have}-` } : {}, signal });
      if (res.status === 404 || res.status === 403 || res.status === 401) throw new DownloadError(`${file.name} is no longer offered for download.`);
      if (!res.ok || !res.body) throw new Error(`HTTP ${res.status}`);
      if (have && res.status !== 206) {
        // The server sent it from the start again.
        hash = start();
        have = 0;
      }
      const out = await open(part, have ? 'a' : 'w');
      try {
        const reader = res.body.getReader();
        for (;;) {
          const { value, done } = await reader.read();
          if (done) break;
          clearTimeout(timer);
          timer = setTimeout(() => stall.abort(), STALL_MS);
          have += value.length;
          if (have > file.size) break;
          hash.update(value);
          await out.write(value);
          o.onBytes(have);
          signal.throwIfAborted();
        }
      } finally {
        await out.close();
      }
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code === 'ENOSPC') throw new DownloadError('The disk is full.');
      throw err;
    } finally {
      clearTimeout(timer);
    }
    if (have < file.size) throw new Error('The connection closed early');
  }
  if (have !== file.size || hash.digest('hex') !== wanted) {
    rmSync(part, { force: true });
    throw new DownloadError(`${file.name} is not the file it should be, so it was thrown away. Try again.`);
  }
}
