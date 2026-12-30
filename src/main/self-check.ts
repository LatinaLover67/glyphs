import { app } from 'electron';
import type { CaptureCalls } from '../services/capture/protocol.ts';
import { FRAME } from '../services/claude/talk.ts';
import { startApp } from './app.ts';

/**
 * `Glyphs --self-check` starts every part once, prints what works and quits.
 * It moves nothing, sends nothing and saves no picture. Used after packaging,
 * and handy when something is off on a particular computer.
 */
export async function selfCheck(dist: string): Promise<boolean> {
  const results: Record<string, string> = {};
  let ok = true;
  const step = async (name: string, run: () => Promise<string>): Promise<void> => {
    try {
      results[name] = await run();
    } catch (err) {
      ok = false;
      results[name] = `FAILED: ${(err as Error).message}`;
    }
  };

  const f = await startApp({ dist, dataDir: app.getPath('userData'), registerShortcut: false, hidden: true });
  await step('interface', async () => {
    for (let i = 0; i < 100; i++) {
      const { page, program } = f.panel;
      if (program) {
        await Promise.race([f.panel.ready, new Promise((r) => setTimeout(r, 10_000))]);
        if (f.panel.program && (await f.panel.program.ask<{ buttons: string[] } | undefined>('seen'))?.buttons) return 'ready, in Rust';
      } else if (await page!.webContents.executeJavaScript(`!!document.querySelector('textarea')`).catch(() => false)) return 'ready';
      await new Promise((r) => setTimeout(r, 50));
    }
    throw new Error('the panel did not appear');
  });
  await step('glass', async () => (f.store.get().glass ? 'real blur behind the panel' : 'not available on this system, the panel is solid instead'));
  // A desktop that asks first is not asked here, because there may be nobody who could answer.
  const waits = f.wayland ? (await f.wayland.list()).find((p) => p.id === 'control') : undefined;
  await step('input control', async () => {
    if (waits?.status === 'denied') throw new Error(waits.why);
    if (waits?.ask) return 'waits until you allow it';
    const windows = await f.input.windows();
    // A Mac or a Linux desktop may really have none open.
    if (!windows.length && process.platform === 'win32') throw new Error('no windows were listed');
    return `ready, ${windows.length} windows`;
  });
  await step('screen capture', async () => {
    if (waits?.ask) return 'waits until you allow it';
    const signal = new AbortController().signal, took = (t: number): string => `${Math.round(performance.now() - t)} ms`;
    await f.perception.observe({ frame: FRAME }, signal).then((first) => first.ready);
    const t = performance.now(), o = await f.perception.observe({ frame: FRAME }, signal), picture = took(t);
    await o.ready;
    const controls = took(t), t2 = performance.now(), { images } = await f.perception.observe({ frame: FRAME, passing: true }, signal), passing = took(t2);
    if (!images[0]) throw new Error('no picture on the way');
    const t3 = performance.now();
    await f.perception.settle({ since: Date.now(), quietMs: 100, maxMs: 900 }, signal);
    const rest = took(t3);
    if (process.platform !== 'linux') await (await f.worker<CaptureCalls>('capture')).stop();
    return `ready, ${o.image.width}x${o.image.height}, ${o.elements.size} controls in front, picture after ${picture}, controls after ${controls}, one on the way ${passing}, at rest after ${rest}`;
  });
  await step('voice window', async () => {
    await f.worker('voice');
    return 'ready';
  });
  await step('speech', async () => {
    const { local } = f.store.get();
    if (local.status === 'unsupported') throw new Error('there is no version of it for this computer');
    return `available, ${Math.round(local.total / 1e6)} MB to download`;
  });
  f.perception.stop();
  console.log(JSON.stringify({ ok, ...results }, null, 2));
  return ok;
}
