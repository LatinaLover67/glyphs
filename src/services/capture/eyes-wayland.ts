import type { ScreenSource } from '../input/driver.ts';
import { openStream, type Frame, type Stream } from '../native/pipewire.ts';
import { bytesAt, Line, shared } from '../native/socket.ts';
import { around, Wayland, type Screen } from '../native/wayland.ts';
import type { Box, X11 } from '../native/x11.ts';
import type { EyesRequest } from './protocol.ts';
import { cover } from './view.ts';
import { COLS, grey, ROWS, settle, squaresOf } from './watch.ts';

/** One screen of a Wayland session, from whichever way the desktop hands it out. */
interface Look {
  /** The picture as it is now. If it should not be older than something, it is waited for, but not for long: when nothing changes, none comes. */
  now(since?: number): Promise<Frame> | Frame;
  stop(): void;
}
const PATIENCE_MS = 4000, FRESH_MS = 250;
/** So long it takes at least until the desktop shows that Glyphs has made itself invisible (see `lift` in main/windows.ts). */
const LIFTED_MS = 60;
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/** From the desktop itself, a picture at a time. Sway and its relatives do that. */
function copies(wl: Wayland, screen: Screen): Look {
  const manager = wl.bind('zwlr_screencopy_manager_v1', 3), shm = wl.bind('wl_shm', 1);
  if (!manager || !shm) throw new Error('This desktop does not hand out pictures of the screen.');
  let memory: ReturnType<typeof shared> | null = null, buffer: ReturnType<Wayland['make']> | null = null, shape = '';
  const drop = (): void => {
    if (buffer) wl.ask(buffer, 'destroy');
    memory?.free();
    memory = buffer = null;
  };
  return {
    now() {
      let state = 'asked' as 'asked' | 'ready' | 'failed', size = { width: 0, height: 0, stride: 0, format: -1 }, upside = false, sent = false;
      const copy = (): void => {
        if (sent) return;
        if (size.format !== 0 && size.format !== 1) { state = 'failed'; return; }
        sent = true;
        const now = Object.values(size).join();
        if (shape !== now || !memory) {
          drop();
          shape = now;
          memory = shared(size.stride * size.height);
          const pool = wl.make('wl_shm_pool');
          wl.ask(shm, 'create_pool', pool, memory.fd, memory.length);
          buffer = wl.make('wl_buffer');
          wl.ask(pool, 'create_buffer', buffer, 0, size.width, size.height, size.stride, size.format);
          wl.ask(pool, 'destroy');
        }
        wl.ask(frame, 'copy', buffer!);
      };
      const frame = wl.make('zwlr_screencopy_frame_v1', {
        buffer: (format: number, width: number, height: number, stride: number) => {
          // Blue, green, red and a fourth byte is what everything here expects.
          if (size.format < 0 || format < 2) size = { format, width, height, stride };
          if (wl.version('zwlr_screencopy_manager_v1') < 3) copy();
        },
        buffer_done: copy,
        flags: (f: number) => { upside = (f & 1) !== 0; },
        ready: () => { state = 'ready'; }, failed: () => { state = 'failed'; },
      });
      wl.ask(manager, 'capture_output', frame, 0, screen.output);
      for (const end = Date.now() + PATIENCE_MS; state === 'asked' && !wl.gone && Date.now() < end;) wl.pump(50);
      wl.ask(frame, 'destroy');
      if (state !== 'ready' || !memory) { drop(); throw new Error('The desktop did not hand out a picture of the screen.'); }
      const { width, height, stride } = size, data = bytesAt(memory.at, stride * height);
      if (!upside) return { data, width, height, stride };
      const turned = Buffer.allocUnsafeSlow(data.length);
      for (let y = 0; y < height; y++) data.copy(turned, y * stride, (height - 1 - y) * stride, (height - y) * stride);
      return { data: turned, width, height, stride };
    },
    stop: drop,
  };
}

/** Through the consent of the user: pictures come whenever something changes. Also tells back where the pointer is. */
async function stream(source: ScreenSource, node: number): Promise<Look> {
  const line = Line.to(source.pipe!);
  if (!line) throw new Error('The line to the picture of the screen is gone.');
  let fd = -1;
  for (const end = Date.now() + PATIENCE_MS; fd < 0 && Date.now() < end; await sleep(5)) {
    const got = line.receive();
    if (got && !got.bytes.length) break;
    fd = got?.files[0] ?? -1;
  }
  if (fd < 0) { line.close(); throw new Error('The system did not hand out a picture of the screen.'); }
  const s: Stream = openStream(fd, node);
  let told = '', broken: Error | null = null;
  const pump = (): void => {
    if (broken) return;
    try {
      s.pump();
      const now = s.cursor ? `${node} ${s.cursor.x.toFixed(6)} ${s.cursor.y.toFixed(6)}\n` : '';
      if (now && now !== told) line.send(Buffer.from(told = now));
    } catch (err) {
      broken = err as Error;
    }
  };
  const timer = setInterval(pump, 12);
  return {
    async now(since = 0) {
      pump();
      for (const end = Date.now() + PATIENCE_MS; !s.frame && !broken && Date.now() < end; pump()) await sleep(8);
      if (broken) throw broken;
      if (!s.frame) throw new Error('No picture of the screen has come.');
      for (const end = Date.now() + FRESH_MS; (s.frame.at ?? 0) < since && !broken && Date.now() < end; pump()) await sleep(6);
      return s.frame;
    },
    stop() {
      clearInterval(timer);
      s.close();
      line.close();
    },
  };
}

/** Does what eyes-host.ts does with X11. Places come in the numbers of X11, the pictures have their own. */
export function createWaylandEyes(x: X11 | null) {
  const wl = Wayland.open();
  let look: Look | null = null, area: Box = { x: 0, y: 0, width: 0, height: 0 }, covers: Box[] = [], bared = false, recent: Frame | null = null;
  let memo: { frame: Frame; left: number; top: number; width: number; height: number } | null = null;
  const last: { squares: Float32Array | null } = { squares: null };

  /** What we have drawn on the screen ourselves, in the numbers of the picture. */
  const ours = (f: Frame): Box[] => {
    const kx = f.width / area.width, ky = f.height / area.height;
    return covers.map((b) => ({ x: (b.x - area.x) * kx, y: (b.y - area.y) * ky, width: b.width * kx, height: b.height * ky }));
  };

  const squares = (): Float32Array => {
    const f = recent!, out = squaresOf(f.data, f.stride, f.width, f.height), w = f.width / COLS, h = f.height / ROWS;
    for (const b of ours(f)) for (let r = Math.max(0, Math.floor(b.y / h)); r < Math.min(ROWS, Math.ceil((b.y + b.height) / h)); r++) {
      for (let c = Math.max(0, Math.floor(b.x / w)); c < Math.min(COLS, Math.ceil((b.x + b.width) / w)); c++) out[r * COLS + c] = 0;
    }
    return out;
  };

  function stop(): void {
    try { look?.stop(); } catch { /* the desktop has ended it already */ }
    look = recent = memo = null;
    last.squares = null;
  }

  async function start(where: Box | undefined, source: ScreenSource | undefined): Promise<void> {
    stop();
    if (!wl) throw new Error('The desktop does not answer.');
    wl.roundtrip();
    const screens = wl.screens(), all = around(screens.map((s) => s.box)), wide = x?.look(x.root)?.width ?? all.width, k = wide / all.width || 1;
    area = where ?? { x: 0, y: 0, width: all.width * k, height: all.height * k };
    // The screen that lies in the middle of the area.
    const px = (area.x + area.width / 2) / k + all.x, py = (area.y + area.height / 2) / k + all.y;
    const holds = ({ box }: { box: Box }): boolean => px >= box.x && py >= box.y && px < box.x + box.width && py < box.y + box.height;
    if (source?.pipe) {
      const s = source.streams.find(holds);
      if (!s) throw new Error('This screen was not shared with Glyphs. Allow it again in Settings, under Permissions, and choose all screens.');
      look = await stream(source, s.node);
    } else {
      const s = screens.find(holds) ?? screens[0];
      if (!s) throw new Error('There is no screen.');
      look = copies(wl, s);
    }
  }

  async function grab({ region: r, hide, passing }: Extract<EyesRequest, { t: 'grab' }>): Promise<{ data: Buffer; width: number; height: number }> {
    if (!look) throw new Error('The screen is not being looked at.');
    const f = recent = await look.now(bared ? Date.now() + LIFTED_MS : 0);
    const left = Math.round(r.x * f.width), top = Math.round(r.y * f.height), width = Math.max(8, Math.round(r.width * f.width)), height = Math.max(8, Math.round(r.height * f.height));
    const data = Buffer.alloc(width * height * 4);
    for (let y = Math.max(0, -top); y < Math.min(height, f.height - top); y++) {
      const from = Math.max(0, left), to = Math.min(f.width, left + width);
      if (to > from) f.data.copy(data, (y * width + from - left) * 4, (y + top) * f.stride + from * 4, (y + top) * f.stride + to * 4);
    }
    last.squares = squares();
    if (!passing) memo = { frame: { data: Buffer.from(data), width, height, stride: width * 4 }, left, top, width, height };
    const paint = (box: Box): void => {
      const c = cover({ x: box.x - left, y: box.y - top, width: box.width, height: box.height });
      const a = Math.max(0, c.x), b = Math.min(width, c.x + c.width);
      if (b > a) for (let y = Math.max(0, c.y); y < Math.min(height, c.y + c.height); y++) data.fill(0, (y * width + a) * 4, (y * width + b) * 4);
    };
    for (const m of hide) paint({ x: m.x * f.width, y: m.y * f.height, width: m.width * f.width, height: m.height * f.height });
    // What lies behind our own panel is not known here.
    for (const b of ours(f)) paint(b);
    return { data, width, height };
  }

  return async (req: EyesRequest): Promise<unknown> => {
    if ('covers' in req) {
      // Where Glyphs was a moment ago, an older picture would still show it.
      bared = covers.length > 0 && !req.covers?.length;
      covers = req.covers ?? [];
    }
    switch (req.t) {
      case 'start': await start(req.area, req.source); return null;
      case 'stop': stop(); return null;
      case 'grab': return grab(req);
      case 'settle': {
        if (!look) return false;
        const eyes = look;
        recent = await eyes.now();
        // The squares are taken from the newest picture, which comes a moment later than it is asked for.
        const timer = setInterval(() => void Promise.resolve().then(() => eyes.now()).then((f) => { if (look === eyes) recent = f; }).catch(() => {}), 40);
        try { return await settle(squares, last, req); } finally { clearInterval(timer); }
      }
      case 'drift': {
        if (!look || !memo) return 0;
        const f = recent = await look.now(), radius = Math.max(6, Math.round((9 * f.width) / 640));
        const cx = Math.round(req.fx * f.width), cy = Math.round(req.fy * f.height), hidden = ours(f);
        let n = 0, total = 0;
        for (let y = Math.max(0, cy - radius); y <= Math.min(f.height - 1, cy + radius); y++) for (let c = Math.max(0, cx - radius); c <= Math.min(f.width - 1, cx + radius); c++) {
          const ox = c - memo.left, oy = y - memo.top;
          if (ox < 0 || oy < 0 || ox >= memo.width || oy >= memo.height || hidden.some((b) => c >= b.x && y >= b.y && c < b.x + b.width && y < b.y + b.height)) continue;
          total++;
          if (Math.abs(grey(f.data, y * f.stride + c * 4) - grey(memo.frame.data, oy * memo.frame.stride + ox * 4)) > 24) n++;
        }
        return total ? n / total : 0;
      }
    }
  };
}
