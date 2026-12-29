import koffi, { type LibraryHandle } from 'koffi';

/**
 * The few parts of Xlib that the Linux code shares. Every process opens a
 * connection of its own. A Wayland session lets no program see or move anything
 * outside its own windows, so there is nothing to connect to for this.
 */
export type Ptr = bigint;

export interface Box { x: number; y: number; width: number; height: number }

/** No program may control the screen in this kind of session. */
export const isWayland = (env: NodeJS.ProcessEnv = process.env): boolean =>
  env.XDG_SESSION_TYPE === 'wayland' || (env.XDG_SESSION_TYPE !== 'x11' && Boolean(env.WAYLAND_DISPLAY));

export const VIEWABLE = 2;

/** Where the fields lie in the structures of Xlib, on 64-bit Linux. */
const ATTRIBUTES = 136;
const IMAGE = { data: 16, depth: 40, stride: 44, bits: 48 };

export type X11 = NonNullable<ReturnType<typeof openX11>>;

let onError: unknown;
/** Null when there is no X server. `quiet` keeps an error, such as a window that has just been closed, from ending the process. */
export function openX11(quiet = true) {
  if (process.platform !== 'linux') return null;
  let lib: LibraryHandle;
  try { lib = koffi.load('libX11.so.6'); } catch { return null; }
  const libc = koffi.load('libc.so.6');
  // A name may be given to koffi only once, and this may be opened again.
  onError ??= koffi.register(() => 0, koffi.pointer(koffi.proto('int XOnError(void *display, void *event)')));
  const XSetErrorHandler = lib.func('void *XSetErrorHandler(void *on)');
  if (quiet) XSetErrorHandler(onError);
  const display = lib.func('void *XOpenDisplay(const char *name)')(null) as Ptr | null;
  if (!display) return null;

  const version = Number(lib.func('int XVendorRelease(void *d)')(display));
  const root = Number(lib.func('ulong XDefaultRootWindow(void *d)')(display));
  const XInternAtom = lib.func('ulong XInternAtom(void *d, const char *name, int only)');
  const XGetAtomName = lib.func('void *XGetAtomName(void *d, ulong atom)');
  const XGetWindowProperty = lib.func('int XGetWindowProperty(void *d, ulong w, ulong prop, long offset, long length, int del, ulong want, _Out_ ulong *type, _Out_ int *format, _Out_ ulong *count, _Out_ ulong *after, _Out_ void **data)');
  const XFree = lib.func('int XFree(void *p)');
  const XQueryTree = lib.func('int XQueryTree(void *d, ulong w, _Out_ ulong *root, _Out_ ulong *parent, _Out_ void **children, _Out_ uint *count)');
  const XGetWindowAttributes = lib.func('int XGetWindowAttributes(void *d, ulong w, _Out_ uint8 *out)');
  const XTranslateCoordinates = lib.func('int XTranslateCoordinates(void *d, ulong from, ulong to, int x, int y, _Out_ int *ox, _Out_ int *oy, _Out_ ulong *child)');
  const XQueryPointer = lib.func('int XQueryPointer(void *d, ulong w, _Out_ ulong *root, _Out_ ulong *child, _Out_ int *rx, _Out_ int *ry, _Out_ int *wx, _Out_ int *wy, _Out_ uint *mask)');
  const XGetSelectionOwner = lib.func('ulong XGetSelectionOwner(void *d, ulong atom)');
  const XGetImage = lib.func('void *XGetImage(void *d, ulong w, int x, int y, uint width, uint height, ulong planes, int format)');
  const XDestroyImage = lib.func('int XDestroyImage(void *image)');
  const XFlush = lib.func('int XFlush(void *d)');
  const XSync = lib.func('int XSync(void *d, int discard)');
  const memcpy = libc.func('void *memcpy(_Out_ uint8 *to, void *from, size_t n)');

  const copy = (from: Ptr, bytes: number): Buffer => {
    const b = Buffer.allocUnsafeSlow(bytes);
    if (bytes) memcpy(b, from, bytes);
    return b;
  };
  const atoms = new Map<string, number>();
  const atom = (name: string): number => {
    let a = atoms.get(name);
    if (a === undefined) atoms.set(name, a = Number(XInternAtom(display, name, 0)));
    return a;
  };

  /** What a window says about itself. Numbers come as numbers, text as bytes. */
  function property(window: number, name: string): { numbers: number[]; bytes: Buffer } | null {
    const type = [0], format = [0], count = [0], after = [0], data: [Ptr | null] = [null];
    if (XGetWindowProperty(display, window, atom(name), 0, 65536, 0, 0, type, format, count, after, data) !== 0 || !data[0]) return null;
    const n = Number(count[0]), wide = format[0] === 32;
    // Numbers of 32 bits are handed out as the C type long, which has 64 here.
    const bytes = copy(data[0], n * (wide ? 8 : format[0]! / 8));
    XFree(data[0]);
    return { bytes, numbers: wide ? Array.from({ length: n }, (_, i) => bytes.readUInt32LE(i * 8)) : [] };
  }

  function tree(window: number): { parent: number; children: number[] } {
    const top = [0], parent = [0], list: [Ptr | null] = [null], count = [0];
    if (!XQueryTree(display, window, top, parent, list, count)) return { parent: 0, children: [] };
    const n = count[0]!, bytes = list[0] ? copy(list[0], n * 8) : null;
    if (list[0]) XFree(list[0]);
    return { parent: Number(parent[0]), children: bytes ? Array.from({ length: n }, (_, i) => bytes.readUInt32LE(i * 8)) : [] };
  }

  let shapes: { rectangles: (...a: unknown[]) => void; mask: (...a: unknown[]) => void } | null = null;
  function shaping(): NonNullable<typeof shapes> {
    if (!shapes) {
      const ext = koffi.load('libXext.so.6');
      shapes = {
        rectangles: ext.func('void XShapeCombineRectangles(void *d, ulong w, int kind, int x, int y, const int16 *boxes, int count, int op, int order)'),
        mask: ext.func('void XShapeCombineMask(void *d, ulong w, int kind, int x, int y, ulong mask, int op)'),
      };
    }
    return shapes;
  }

  /**
   * Lets clicks through the frame that the window manager put around a window,
   * or not. The window's own shape is not enough: when a window comes back, the
   * manager of Xfce makes a new frame that takes every click, all over it.
   */
  function frameThrough(window: number, through: boolean): void {
    const shapes = shaping();
    // The frame may go at any moment, and that must not end the app.
    const before = XSetErrorHandler(onError) as Ptr | null;
    try {
      let frame = window;
      for (let i = 0, up = tree(frame).parent; up && up !== root && i < 8; i++) up = tree(frame = up).parent;
      if (frame !== window) {
        if (through) shapes.rectangles(display, frame, 2 /* input */, 0, 0, Int16Array.of(0, 0, 1, 1), 1, 0 /* set */, 0);
        else shapes.mask(display, frame, 2, 0, 0, 0, 0);
      }
      XSync(display, 0);
    } finally {
      XSetErrorHandler(before);
    }
  }

  const buffer = Buffer.alloc(ATTRIBUTES);
  /** Position on the screen, without the border. Null when the window is gone. */
  function look(window: number): (Box & { border: number; depth: number; state: number; input: boolean }) | null {
    if (!XGetWindowAttributes(display, window, buffer)) return null;
    const x = [0], y = [0], child = [0];
    const at = { width: buffer.readInt32LE(8), height: buffer.readInt32LE(12), border: buffer.readInt32LE(16), depth: buffer.readInt32LE(20), input: buffer.readInt32LE(40) === 2, state: buffer.readInt32LE(92) };
    if (!XTranslateCoordinates(display, window, root, 0, 0, x, y, child)) return null;
    return { x: x[0]!, y: y[0]!, ...at };
  }

  /** The windows people know, the lowest first. Not every window manager keeps the sorted list. */
  function clients(): number[] {
    for (const name of ['_NET_CLIENT_LIST_STACKING', '_NET_CLIENT_LIST']) {
      const list = property(root, name)?.numbers;
      if (list?.length) return list;
    }
    return tree(root).children;
  }

  /** Where a window takes clicks. Everywhere else they go to what is behind it. */
  function clickable(window: number, boxes: Box[]): void {
    const before = XSetErrorHandler(onError) as Ptr | null;
    // None at all would mean everywhere to some, so there is always one, outside of the window.
    const all = boxes.length ? boxes : [{ x: -10, y: -10, width: 1, height: 1 }];
    shaping().rectangles(display, window, 2 /* input */, 0, 0, Int16Array.from(all.flatMap((b) => [Math.floor(b.x), Math.floor(b.y), Math.ceil(b.width), Math.ceil(b.height)])), all.length, 0 /* set */, 0);
    XSync(display, 0);
    XSetErrorHandler(before);
  }

  return {
    lib, display, root, atom, property, tree, look, copy, clients, frameThrough, clickable,
    free: (p: Ptr): void => void XFree(p),
    flush: (): void => void XFlush(display),
    sync: (): void => void XSync(display, 0),
    text: (window: number, name: string): string => (property(window, name)?.bytes.toString('utf8') ?? '').replace(/\0+$/, ''),
    atomName(a: number): string {
      const p = XGetAtomName(display, a) as Ptr | null;
      if (!p) return '';
      const s = koffi.decode(p, 'char', -1) as string;
      XFree(p);
      return s;
    },
    pointer(): { x: number; y: number; mask: number; child: number } {
      const r = [0], child = [0], x = [0], y = [0], wx = [0], wy = [0], mask = [0];
      XQueryPointer(display, root, r, child, x, y, wx, wy, mask);
      return { x: x[0]!, y: y[0]!, mask: mask[0]!, child: Number(child[0]) };
    },
    /** Without one, there are no see-through windows. */
    /** Of the X server, such as 12401002 for Xwayland 24.1.2. */
    version,
    composited: (): boolean => Number(XGetSelectionOwner(display, atom('_NET_WM_CM_S0'))) !== 0,
    /** The pixels of a window, or of the whole screen, as blue, green, red and what is left. The box must lie inside of it. */
    pixels(window: number, box: Box): { data: Buffer; stride: number; depth: number } | null {
      const image = XGetImage(display, window, box.x, box.y, box.width, box.height, 0xffffffff, 2 /* ZPixmap */) as Ptr | null;
      if (!image) return null;
      try {
        const head = copy(image, 56), stride = head.readInt32LE(IMAGE.stride);
        if (head.readInt32LE(IMAGE.bits) !== 32) return null;
        return { data: copy(head.readBigUInt64LE(IMAGE.data), stride * box.height), stride, depth: head.readInt32LE(IMAGE.depth) };
      } finally {
        XDestroyImage(image);
      }
    },
  };
}
