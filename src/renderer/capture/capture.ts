import type { CaptureCalls, GrabOptions, GrabResult } from '../../services/capture/protocol.ts';
import { cover } from '../../services/capture/view.ts';
import { serve } from '../serve.ts';

/**
 * Hidden capture window. Holds a live desktop video stream and hands out single
 * JPEG frames on request.
 *
 * This is frame sampling, not a video feed into the model: the model only ever
 * sees the stills returned by grab(). The stream exists so that a still is
 * always ready and so that we can tell when the screen has stopped changing.
 */

const SIG_W = 96;
const SIG_H = 54;
const MEMO_W = 640;
const REACT_MS = 220;
/** So many of the small squares of the signature are a menu, a page or a window. Fewer are a loading circle or a moving picture, which may go on for ever. */
const BIG = 40;
/** After this long, only something big is still waited for. */
const SMALL_MS = 350;

let stream: MediaStream | null = null;
let reader: ReadableStreamDefaultReader<VideoFrame> | null = null;
let latest: VideoFrame | null = null;
let firstFrame: { promise: Promise<void>; resolve: () => void } | null = null;
/** Time of day. */
let lastChange = 0, lastBig = 0;
let signature: Uint8ClampedArray | null = null;
let memo: { data: Uint8ClampedArray; w: number; h: number } | null = null;

const sigCtx = new OffscreenCanvas(SIG_W, SIG_H).getContext('2d', { willReadFrequently: true })!;

function grey(ctx: OffscreenCanvasRenderingContext2D, w: number, h: number): Uint8ClampedArray {
  const { data } = ctx.getImageData(0, 0, w, h);
  const out = new Uint8ClampedArray(w * h);
  for (let i = 0; i < out.length; i++) out[i] = (data[i * 4]! * 77 + data[i * 4 + 1]! * 150 + data[i * 4 + 2]! * 29) >> 8;
  return out;
}

function onFrame(frame: VideoFrame): void {
  latest?.close();
  latest = frame;
  sigCtx.drawImage(frame, 0, 0, SIG_W, SIG_H);
  const next = grey(sigCtx, SIG_W, SIG_H);
  if (signature) {
    let changed = 0;
    for (let i = 0; i < next.length; i++) if (Math.abs(next[i]! - signature[i]!) > 10) changed++;
    // A blinking caret or a clock digit stays below this; a menu opening does not.
    if (changed > 3) lastChange = Date.now();
    if (changed > BIG) lastBig = Date.now();
  } else lastChange = lastBig = Date.now();
  signature = next;
  firstFrame?.resolve();
}

async function pump(r: ReadableStreamDefaultReader<VideoFrame>): Promise<void> {
  for (;;) {
    const { value, done } = await r.read();
    if (done || reader !== r) {
      value?.close();
      return;
    }
    onFrame(value);
  }
}

function release(): void {
  reader?.cancel().catch(() => {});
  reader = null;
  stream?.getTracks().forEach((t) => t.stop());
  stream = null;
  latest?.close();
  latest = null;
  signature = null;
  memo = null;
}

const calls: CaptureCalls = {
  async start({ sourceId, rate, width, height }) {
    release();
    let resolve!: () => void;
    firstFrame = { promise: new Promise<void>((r) => { resolve = r; }), resolve: () => resolve() };
    stream = await navigator.mediaDevices.getUserMedia({
      audio: false,
      video: {
        // Electron's desktop source constraint; not part of the web standard types.
        mandatory: { chromeMediaSource: 'desktop', chromeMediaSourceId: sourceId, maxFrameRate: rate, maxWidth: width, maxHeight: height },
      } as unknown as MediaTrackConstraints,
    });
    const track = stream.getVideoTracks()[0]!;
    const processor = new (window as unknown as { MediaStreamTrackProcessor: new (o: { track: MediaStreamTrack }) => { readable: ReadableStream<VideoFrame> } })
      .MediaStreamTrackProcessor({ track });
    reader = processor.readable.getReader();
    void pump(reader);
    await Promise.race([
      firstFrame.promise,
      new Promise((_, reject) => setTimeout(() => reject(new Error('No picture arrived from the screen. Check the screen recording permission.')), 5000)),
    ]);
  },

  async stop() {
    release();
  },

  async grab(o: GrabOptions): Promise<GrabResult> {
    if (!latest) throw new Error('Screen capture is not running.');
    const t0 = performance.now();
    const frame = latest.clone();
    try {
      const fw = frame.displayWidth, fh = frame.displayHeight;
      const r = o.region, { width: w, height: h } = o.frame;
      const sx = Math.round(r.x * fw), sy = Math.round(r.y * fh), sw = Math.max(8, Math.round(r.width * fw)), sh = Math.max(8, Math.round(r.height * fh));
      const canvas = new OffscreenCanvas(w, h);
      const ctx = canvas.getContext('2d')!;
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(frame, sx, sy, sw, sh, 0, 0, w, h);

      // Private windows are painted over here, before the picture leaves this process.
      ctx.fillStyle = '#000';
      for (const m of o.hide) {
        const c = cover({ x: ((m.x * fw - sx) / sw) * w, y: ((m.y * fh - sy) / sh) * h, width: ((m.width * fw) / sw) * w, height: ((m.height * fh) / sh) * h });
        ctx.fillRect(c.x, c.y, c.width, c.height);
      }

      memo = snapshot(frame);
      const blob = await canvas.convertToBlob({ type: 'image/jpeg', quality: o.quality });
      return { jpeg: new Uint8Array(await blob.arrayBuffer()), width: w, height: h, tookMs: performance.now() - t0 };
    } finally {
      frame.close();
    }
  },

  async settle({ since, quietMs, maxMs }) {
    const t0 = Date.now();
    for (;;) {
      const now = Date.now(), changed = lastChange >= since;
      // Something that has not reacted by now is probably not going to.
      if (now - t0 >= maxMs || (changed ? now - (now - since > Math.max(SMALL_MS, 2 * quietMs) ? lastBig : lastChange) >= quietMs : now - t0 >= Math.max(REACT_MS, quietMs))) return changed;
      await new Promise((r) => setTimeout(r, 12));
    }
  },

  async drift({ fx, fy }) {
    if (!memo || !latest) return 0;
    const now = snapshot(latest);
    if (now.w !== memo.w || now.h !== memo.h) return 1;
    const cx = Math.round(fx * now.w), cy = Math.round(fy * now.h), r = 9;
    let changed = 0, total = 0;
    for (let y = Math.max(0, cy - r); y <= Math.min(now.h - 1, cy + r); y++) {
      for (let x = Math.max(0, cx - r); x <= Math.min(now.w - 1, cx + r); x++) {
        total++;
        if (Math.abs(now.data[y * now.w + x]! - memo.data[y * now.w + x]!) > 24) changed++;
      }
    }
    return total ? changed / total : 0;
  },
};

function snapshot(frame: VideoFrame): { data: Uint8ClampedArray; w: number; h: number } {
  const w = Math.min(MEMO_W, frame.displayWidth);
  const h = Math.round((w * frame.displayHeight) / frame.displayWidth);
  const ctx = new OffscreenCanvas(w, h).getContext('2d', { willReadFrequently: true })!;
  ctx.drawImage(frame, 0, 0, w, h);
  return { data: grey(ctx, w, h), w, h };
}

serve(calls);
