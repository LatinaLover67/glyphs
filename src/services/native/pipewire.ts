import koffi from 'koffi';
import { bytesAt, libc } from './socket.ts';

/**
 * Pictures from PipeWire, which is how a Wayland desktop hands out its screen.
 * The desktop calls nobody back here: whoever wants a picture looks whether a
 * new one has come.
 */
type Ptr = bigint;

export interface Frame { data: Buffer; width: number; height: number; stride: number; /** When it came. */ at?: number }
export interface Stream {
  /** Takes over what has come in. True when the picture is a new one. */
  pump(): boolean;
  frame: Frame | null;
  /** In parts of the picture, 0 to 1. */
  cursor: { x: number; y: number } | null;
  close(): void;
}

// ---- The notation that PipeWire uses for what somebody wants ----------------------------------
const pod = (type: number, body: Buffer): Buffer => {
  const head = Buffer.alloc(8);
  head.writeUInt32LE(body.length, 0);
  head.writeUInt32LE(type, 4);
  return Buffer.concat([head, body, Buffer.alloc((8 - (body.length % 8)) % 8)]);
};
const words = (...n: number[]): Buffer => { const b = Buffer.alloc(n.length * 4); n.forEach((v, i) => b.writeUInt32LE(v >>> 0, i * 4)); return b; };
const id = (n: number): Buffer => pod(3, words(n)), int = (n: number): Buffer => pod(4, words(n));
/** Several to choose from, the first one being the favourite. `kind`: 1 a range, 3 a list, 4 flags. */
const choice = (kind: number, type: number, size: number, ...values: number[]): Buffer => pod(19, Buffer.concat([words(kind, 0, size, type), words(...values)]));
const object = (type: number, name: number, props: [number, Buffer][]): Buffer => pod(15, Buffer.concat([words(type, name), ...props.flatMap(([key, value]) => [words(key, 0), value])]));

const RECTANGLE = 10, FRACTION = 11, ID = 3, INT = 4;
const BGRX = 8, BGRA = 12, CURSOR = 5, CURSOR_BYTES = 28;

/** Which pictures: raw ones, in the order of colours that everything here uses, in ordinary memory. */
export const wishes = (): Buffer[] => [
  object(0x40003, 3, [
    [1, id(2 /* video */)], [2, id(1 /* raw */)],
    [0x20001, choice(3, ID, 4, BGRX, BGRX, BGRA)],
    [0x20003, choice(1, RECTANGLE, 8, 1920, 1080, 1, 1, 16384, 16384)],
    [0x20004, choice(1, FRACTION, 8, 0, 1, 0, 1, 1000, 1)],
    [0x20005, choice(1, FRACTION, 8, 30, 1, 0, 1, 1000, 1)],
  ]),
  object(0x40004, 5, [[1, choice(1, INT, 4, 4, 2, 8)], [6, choice(4, INT, 4, (1 << 1) | (1 << 2))]]),
  // And where the pointer is. The picture of it is not needed, but some desktops insist on the room for it.
  object(0x40005, 6, [[1, id(CURSOR)], [2, choice(1, INT, 4, CURSOR_BYTES + 20 + 64 * 64 * 4, CURSOR_BYTES, CURSOR_BYTES + 20 + 256 * 256 * 4)]]),
];

let lib: ReturnType<typeof load> | undefined;
function load() {
  const pw = koffi.load('libpipewire-0.3.so.0');
  pw.func('void pw_init(void *argc, void *argv)')(null, null);
  return {
    loopNew: pw.func('void *pw_main_loop_new(void *props)'),
    loopOf: pw.func('void *pw_main_loop_get_loop(void *loop)'),
    loopFree: pw.func('void pw_main_loop_destroy(void *loop)'),
    contextNew: pw.func('void *pw_context_new(void *loop, void *props, size_t more)'),
    contextFree: pw.func('void pw_context_destroy(void *context)'),
    connectFd: pw.func('void *pw_context_connect_fd(void *context, int fd, void *props, size_t more)'),
    disconnect: pw.func('int pw_core_disconnect(void *core)'),
    propsOf: pw.func('void *pw_properties_new_string(const char *text)'),
    streamNew: pw.func('void *pw_stream_new(void *core, const char *name, void *props)'),
    streamConnect: pw.func('int pw_stream_connect(void *stream, int direction, uint target, int flags, void **params, uint n)'),
    streamState: pw.func('int pw_stream_get_state(void *stream, _Out_ void **error)'),
    streamFree: pw.func('void pw_stream_destroy(void *stream)'),
    take: pw.func('void *pw_stream_dequeue_buffer(void *stream)'),
    give: pw.func('int pw_stream_queue_buffer(void *stream, void *buffer)'),
    enter: koffi.proto('void SpaEnter(void *object)'),
    iterate: koffi.proto('int SpaIterate(void *object, int ms)'),
  };
}

const pointerAt = (at: Ptr, offset = 0): Ptr => bytesAt(at + BigInt(offset), 8).readBigUInt64LE(0);

/** One picture after the other from this place, over a line that the desktop opened for us. */
export function openStream(fd: number, node: number): Stream {
  const pw = (lib ??= load()), c = libc();
  const loop = pw.loopNew(null) as Ptr, inner = pw.loopOf(loop) as Ptr;
  // The loop is worked off by hand. What does that stands in a table of functions: { version, get_fd, add_hook, enter, leave, iterate }.
  const control = pointerAt(inner, 16), table = pointerAt(control, 16), self = pointerAt(control, 24);
  const enter = pointerAt(table, 24), leave = pointerAt(table, 32), iterate = pointerAt(table, 40);
  const context = pw.contextNew(inner, null, 0) as Ptr;
  const core = pw.connectFd(context, fd, null, 0) as Ptr | null;
  if (!core) throw new Error('The picture of the screen did not open.');
  const stream = pw.streamNew(core, 'Glyphs', pw.propsOf('media.type=Video media.category=Capture media.role=Screen')) as Ptr;
  koffi.call(enter, pw.enter, self);

  const params = wishes(), held = params.map((p) => { const at = c.calloc(1, p.length) as Ptr; c.into(at, p, p.length); return at; });
  if ((pw.streamConnect(stream, 0 /* in */, node, 1 | 4 /* by itself, and into memory */, held, held.length) as number) < 0) throw new Error('The picture of the screen did not open.');

  const out: Stream = {
    frame: null, cursor: null,
    pump() {
      for (let i = 0; i < 64 && (koffi.call(iterate, pw.iterate, self, 0) as number) > 0; i++) { /* one more */ }
      const error: [Ptr | null] = [null];
      if ((pw.streamState(stream, error) as number) === -1) throw new Error(`The picture of the screen has ended${error[0] ? `: ${koffi.decode(error[0], 'char', -1) as string}` : ''}.`);
      let fresh = false;
      for (let b = pw.take(stream) as Ptr | null; b; b = pw.take(stream) as Ptr | null) {
        const spa = bytesAt(pointerAt(b), 24), metas = spa.readUInt32LE(0), datas = spa.readUInt32LE(4);
        const list = metas ? bytesAt(spa.readBigUInt64LE(8), metas * 16) : Buffer.alloc(0);
        let spot: { x: number; y: number } | null = null;
        for (let m = 0; m < metas; m++) {
          if (list.readUInt32LE(m * 16) !== CURSOR || list.readUInt32LE(m * 16 + 4) < CURSOR_BYTES) continue;
          const at = bytesAt(list.readBigUInt64LE(m * 16 + 8), 16);
          // Without a number it is somewhere else.
          if (at.readUInt32LE(0)) spot = { x: at.readInt32LE(8), y: at.readInt32LE(12) };
        }
        if (datas) {
          const d = bytesAt(spa.readBigUInt64LE(16), 40), from = d.readBigUInt64LE(24), chunk = bytesAt(d.readBigUInt64LE(32), 16);
          const offset = chunk.readUInt32LE(0), size = chunk.readUInt32LE(4), stride = chunk.readInt32LE(8), flags = chunk.readInt32LE(12);
          // Only the pointer moved, when there is nothing in it.
          if (from && size && stride > 0 && !(flags & 1)) {
            out.frame = { data: bytesAt(from + BigInt(offset), size), width: stride >> 2, height: Math.floor(size / stride), stride, at: Date.now() };
            fresh = true;
          }
        }
        if (spot && out.frame) out.cursor = { x: spot.x / out.frame.width, y: spot.y / out.frame.height };
        pw.give(stream, b);
      }
      return fresh;
    },
    close() {
      pw.streamFree(stream);
      pw.disconnect(core);
      pw.contextFree(context);
      koffi.call(leave, pw.enter, self);
      pw.loopFree(loop);
      for (const p of held) c.free(p);
    },
  };
  return out;
}
