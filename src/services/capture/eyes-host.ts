/**
 * Looks at the screen on Linux. A process of its own, because fetching millions
 * of pixels would hold up whoever does it.
 *
 * It does the work of the hidden capture window (src/renderer/capture), which
 * other systems use, and follows the same rules: single pictures on request,
 * and private windows are painted over before a picture leaves this process.
 */
import type { MessageEvent } from 'electron';
import koffi from 'koffi';
import { isWayland, openX11, type Box } from '../native/x11.ts';
import { createEyes, type Layer } from './eyes.ts';
import type { EyesRequest } from './protocol.ts';
import { createWaylandEyes } from './eyes-wayland.ts';
import { COLS, grey, ROWS, settle, squaresOf } from './watch.ts';
import { cover } from './view.ts';

const x = openX11();
const eyes = x && createEyes(x);
// Where nothing else keeps the contents of covered windows, the X server does it as long as this process runs.
if (x && !isWayland() && !x.composited()) try { koffi.load('libXcomposite.so.1').func('void XCompositeRedirectSubwindows(void *d, ulong w, int how)')(x.display, x.root, 0 /* automatic */); } catch { /* then what our panel covers stays black */ }

let area: Box = { x: 0, y: 0, width: 0, height: 0 }, own: number[] = [];
const last: { squares: Float32Array | null } = { squares: null };
let memo: Layer | null = null;

/** The whole screen as a few small squares, enough to tell whether anything has changed. Those under our own panel count as black. */
function squares(): Float32Array {
  const got = x!.pixels(x!.root, area);
  if (!got) return new Float32Array(COLS * ROWS);
  const w = area.width / COLS, h = area.height / ROWS, out = squaresOf(got.data, got.stride, area.width, area.height);
  for (const id of own) {
    const at = x!.look(id);
    // The one for the cursor and the drawings covers everything, and is almost empty.
    if (!at || at.state !== 2 || at.width >= area.width) continue;
    for (let r = Math.max(0, Math.floor((at.y - area.y) / h)); r < Math.min(ROWS, Math.ceil((at.y + at.height - area.y) / h)); r++) {
      for (let c = Math.max(0, Math.floor((at.x - area.x) / w)); c < Math.min(COLS, Math.ceil((at.x + at.width - area.x) / w)); c++) out[r * COLS + c] = 0;
    }
  }
  return out;
}

const wayland = isWayland() ? createWaylandEyes(x) : null;

function run(req: EyesRequest): unknown {
  if (wayland) return wayland(req);
  if (!x || !eyes) throw new Error('Glyphs cannot see the screen. It needs a desktop session with X11 (Xorg).');
  switch (req.t) {
    case 'start':
      area = eyes.screen();
      if (req.area) area = { x: Math.max(0, req.area.x), y: Math.max(0, req.area.y), width: Math.min(req.area.width, area.width - Math.max(0, req.area.x)), height: Math.min(req.area.height, area.height - Math.max(0, req.area.y)) };
      last.squares = memo = null;
      return null;
    case 'stop':
      last.squares = memo = null;
      return null;
    case 'grab': {
      own = req.own;
      const { region: r, hide } = req, box = {
        x: area.x + Math.round(r.x * area.width), y: area.y + Math.round(r.y * area.height),
        width: Math.max(8, Math.round(r.width * area.width)), height: Math.max(8, Math.round(r.height * area.height)),
      };
      const p = eyes.picture(box, own);
      last.squares = squares();
      if (!req.passing) memo = { ...p, data: Buffer.from(p.data) };
      for (const m of hide) {
        const c = cover({ x: area.x + m.x * area.width - box.x, y: area.y + m.y * area.height - box.y, width: m.width * area.width, height: m.height * area.height });
        const left = Math.max(0, c.x), right = Math.min(box.width, c.x + c.width);
        if (right > left) for (let y = Math.max(0, c.y); y < Math.min(box.height, c.y + c.height); y++) p.data.fill(0, y * p.stride + left * 4, y * p.stride + right * 4);
      }
      return { data: p.data, width: box.width, height: box.height };
    }
    case 'settle':
      return settle(squares, last, req);
    case 'drift': {
      if (!memo) return 0;
      const r = Math.max(6, Math.round((9 * area.width) / 640));
      const cx = Math.round(area.x + req.fx * area.width), cy = Math.round(area.y + req.fy * area.height), { box, data, stride } = memo;
      const now = eyes.picture({ x: cx - r, y: cy - r, width: 2 * r + 1, height: 2 * r + 1 }, own);
      let n = 0, total = 0;
      for (let y = 0; y < now.box.height; y++) for (let c = 0; c < now.box.width; c++) {
        const ox = now.box.x + c - box.x, oy = now.box.y + y - box.y;
        if (ox < 0 || oy < 0 || ox >= box.width || oy >= box.height) continue;
        total++;
        if (Math.abs(grey(now.data, y * now.stride + c * 4) - grey(data, oy * stride + ox * 4)) > 24) n++;
      }
      return total ? n / total : 0;
    }
  }
}

process.parentPort.on('message', (e: MessageEvent) => {
  const req = e.data as EyesRequest;
  void (async () => {
    try {
      process.parentPort.postMessage({ id: req.id, value: await run(req) });
    } catch (err) {
      process.parentPort.postMessage({ id: req.id, error: (err as Error).message });
    }
  })();
});
