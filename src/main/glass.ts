import { screen, type BrowserWindow } from 'electron';
import koffi from 'koffi';
import type { Rect } from '../services/input/protocol.ts';
import { macGlass } from './glass-mac.ts';

/**
 * Real glass behind the panel: Windows blurs whatever is behind the window and
 * we choose the shape. CSS cannot do this, because a page only ever sees itself.
 *
 * The blur is a "host backdrop" of the system compositor (Windows 11), drawn
 * between the desktop and our page inside the same window, so the two can never
 * drift apart. Nothing is captured: the blurred pixels stay inside Windows and
 * no process, including this one, can read them.
 *
 * Slot numbers and ids come from Windows.UI.winmd. Published interfaces never change.
 */
export interface Glass {
  /** In the window's own coordinates. */
  shape(rect: Rect, radius: number, opacity: number): void;
}

type Ptr = bigint;

const IID = {
  compositor: 'b403ca50-7f8c-4e83-985f-cc45060036d8',
  compositor3: 'c9dd8ef0-6eb1-4e3c-a658-675d9c64d4ab',
  compositor7: 'd3483fad-9a12-53ba-bfc8-88b7ff7977c6',
  desktopInterop: '29e691fa-4567-4dca-b319-d0f207eb6807',
  target: 'a1bea8ba-d726-4663-8129-6b5e7927ffa6',
  visual: '117e202d-a859-4c89-873b-c2aa566788e3',
  sprite: '08e05581-1ad1-4f97-9757-402d76e4233b',
  brush: 'ab0d7608-30c0-40e9-b568-b60a6bd1fb46',
  clip: '1ccd2a52-cfc7-4ace-9983-146bb8eb6a3c',
  rectangleClip: 'b3e7549e-00b4-5b53-8be8-353f6c433101',
};
const COMPOSITOR = 'Windows.UI.Composition.Compositor';
const DWMWA_USE_HOSTBACKDROPBRUSH = 17;
const WM_NCACTIVATE = 0x0086;

function guid(text: string): Buffer {
  const b = Buffer.from(text.replace(/-/g, ''), 'hex');
  b.subarray(0, 4).reverse();
  b.subarray(4, 6).reverse();
  b.subarray(6, 8).reverse();
  return b;
}

function windowsGlass(win: BrowserWindow): Glass {
  const combase = koffi.load('combase.dll');
  const messaging = koffi.load('CoreMessaging.dll');
  const dwmapi = koffi.load('dwmapi.dll');
  const user32 = koffi.load('user32.dll');

  koffi.struct('GlassVec2', { x: 'float', y: 'float' });
  koffi.struct('GlassVec3', { x: 'float', y: 'float', z: 'float' });
  koffi.struct('GlassQueueOptions', { size: 'uint32', thread: 'int32', apartment: 'int32' });
  const WindowsCreateString = combase.func('int32 __stdcall WindowsCreateString(str16 s, uint32 n, _Out_ void **out)');
  const RoActivateInstance = combase.func('int32 __stdcall RoActivateInstance(void *id, _Out_ void **out)');
  const CreateDispatcherQueueController = messaging.func('int32 __stdcall CreateDispatcherQueueController(GlassQueueOptions o, _Out_ void **out)');
  const DwmSetWindowAttribute = dwmapi.func('int32 __stdcall DwmSetWindowAttribute(void *h, uint32 a, int32 *v, uint32 n)');
  const DefWindowProcW = user32.func('intptr __stdcall DefWindowProcW(void *h, uint32 msg, uintptr w, intptr l)');
  const P = {
    query: koffi.proto('int32 __stdcall GlassQuery(void *self, const uint8 *iid, _Out_ void **out)'),
    out: koffi.proto('int32 __stdcall GlassOut(void *self, _Out_ void **out)'),
    target: koffi.proto('int32 __stdcall GlassTarget(void *self, void *hwnd, int32 topmost, _Out_ void **out)'),
    pointer: koffi.proto('int32 __stdcall GlassPointer(void *self, void *p)'),
    vec2: koffi.proto('int32 __stdcall GlassSetVec2(void *self, GlassVec2 v)'),
    vec3: koffi.proto('int32 __stdcall GlassSetVec3(void *self, GlassVec3 v)'),
    float: koffi.proto('int32 __stdcall GlassSetFloat(void *self, float v)'),
  };

  const ok = (hr: number, what: string): void => {
    if (hr < 0) throw new Error(`${what} failed (0x${(hr >>> 0).toString(16)})`);
  };
  const call = (o: Ptr, slot: number, proto: ReturnType<typeof koffi.proto>, ...args: unknown[]): void => {
    const method = koffi.decode(koffi.decode(o, 'void *') as Ptr, slot * 8, 'void *') as Ptr;
    ok(koffi.call(method, proto, o, ...args) as number, `Compositor slot ${slot}`);
  };
  const get = (o: Ptr, slot: number, proto: ReturnType<typeof koffi.proto>, ...args: unknown[]): Ptr => {
    const out: [Ptr | null] = [null];
    call(o, slot, proto, ...args, out);
    return out[0]!;
  };
  const as = (o: Ptr, iid: string): Ptr => get(o, 0, P.query, guid(iid));

  // The compositor needs a queue on this thread. An error only means there already is one.
  CreateDispatcherQueueController({ size: 12, thread: 2 /* this thread */, apartment: 0 }, [null]);
  const name: [Ptr | null] = [null];
  ok(WindowsCreateString(COMPOSITOR, COMPOSITOR.length, name) as number, 'WindowsCreateString');
  const instance: [Ptr | null] = [null];
  ok(RoActivateInstance(name[0], instance) as number, 'Starting the compositor');
  const compositor = as(instance[0]!, IID.compositor);

  const hwnd = koffi.decode(win.getNativeWindowHandle(), 'void *') as Ptr;
  ok(DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, [1], 4) as number, 'Host backdrop');
  const target = get(as(compositor, IID.desktopInterop), 3, P.target, hwnd, 0 /* behind the page */);
  const sprite = get(compositor, 22, P.out);
  const visual = as(sprite, IID.visual);
  call(as(sprite, IID.sprite), 7, P.pointer, as(get(as(compositor, IID.compositor3), 6, P.out), IID.brush));
  const clip = as(get(as(compositor, IID.compositor7), 8, P.out), IID.rectangleClip);
  call(visual, 15, P.pointer, as(clip, IID.clip));
  call(visual, 23, P.float, 0);
  call(as(target, IID.target), 7, P.pointer, visual);

  /**
   * Windows swaps the blur for a flat colour when a window loses focus, and this
   * panel is meant to float beside the app in use. Telling only the frame that it
   * is active keeps the blur; real focus is not touched.
   */
  const keep = (): void => {
    if (!win.isDestroyed()) DefWindowProcW(hwnd, WM_NCACTIVATE, 1, -1);
  };
  for (const e of ['show', 'focus', 'blur'] as const) win.on(e as 'show', () => { keep(); setImmediate(keep); });

  const scale = (): number => screen.getDisplayMatching(win.getBounds()).scaleFactor;
  let last: Parameters<Glass['shape']> | null = null;
  let k = scale();
  const shape: Glass['shape'] = (rect, radius, opacity) => {
    last = [rect, radius, opacity];
    const w = rect.width * k, h = rect.height * k, r = { x: radius * k, y: radius * k };
    call(visual, 21, P.vec3, { x: rect.x * k, y: rect.y * k, z: 0 });
    call(visual, 36, P.vec2, { x: w, y: h });
    call(clip, 15, P.float, w); // right
    call(clip, 7, P.float, h); // bottom
    for (const corner of [9, 11, 19, 21]) call(clip, corner, P.vec2, r);
    call(visual, 23, P.float, Math.max(0, Math.min(1, opacity)));
  };
  // The compositor counts physical pixels, and another screen may have another scale.
  const rescale = (): void => {
    if (win.isDestroyed() || scale() === k) return;
    k = scale();
    if (last) shape(...last);
  };
  win.on('move', rescale);
  screen.on('display-metrics-changed', rescale);
  return { shape };
}

/** Null where the system cannot do it; the panel is then drawn solid. */
export function createGlass(win: BrowserWindow): Glass | null {
  if (process.platform === 'linux') return null;
  try {
    return process.platform === 'darwin' ? macGlass(win) : windowsGlass(win);
  } catch (err) {
    console.error('glass:', (err as Error).message);
    return null;
  }
}
