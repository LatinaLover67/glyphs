import { nativeImage, type BrowserWindow } from 'electron';
import koffi, { type TypeObject } from 'koffi';
import type { Glass } from './glass.ts';

/**
 * Real glass behind the panel on macOS: the system's own blur (NSVisualEffectView)
 * under our page, in the shape of the panel. Electron can only fill a whole window
 * with it. The blurred pixels stay inside the system here as well.
 */
type Ref = bigint;

export function macGlass(win: BrowserWindow): Glass {
  const objc = koffi.load('/usr/lib/libobjc.A.dylib');
  koffi.load('/System/Library/Frameworks/AppKit.framework/AppKit');
  const Rect = koffi.struct('GlassRect', { x: 'double', y: 'double', width: 'double', height: 'double' });
  const Size = koffi.struct('GlassSize', { width: 'double', height: 'double' });
  const getClass = objc.func('void *objc_getClass(const char *name)'), selector = objc.func('void *sel_registerName(const char *name)');
  const how = (result: string, ...args: (string | TypeObject)[]) => objc.func('objc_msgSend', result, ['void *', 'void *', ...args]);
  const send = {
    get: how('void *'), rect: how('void *', Rect), setRect: how('void', Rect), setSize: how('void', Size), number: how('void', 'long'),
    bool: how('void', 'bool'), double: how('void', 'double'), object: how('void', 'void *'), withObject: how('void *', 'void *'),
    data: how('void *', 'void *', 'ulong'), place: how('void', 'void *', 'long', 'void *'),
  };
  const cls = (name: string): Ref => getClass(name) as Ref, sel = (name: string): Ref => selector(name) as Ref;
  const make = (name: string): Ref => send.get(cls(name), sel('alloc')) as Ref;

  const page = win.getNativeWindowHandle().readBigUInt64LE(0);
  const view = send.rect(make('NSVisualEffectView'), sel('initWithFrame:'), { x: 0, y: 0, width: 1, height: 1 }) as Ref;
  send.number(view, sel('setMaterial:'), 13 /* the one of floating panels */);
  send.number(view, sel('setBlendingMode:'), 0 /* what is behind the window */);
  send.number(view, sel('setState:'), 1 /* also while another app is in front */);
  send.place(page, sel('addSubview:positioned:relativeTo:'), view, -1 /* under the page */, null);

  /** Round corners, stretched in the middle to whatever size it has. */
  const masks = new Map<number, Ref>();
  function mask(radius: number): Ref {
    let image = masks.get(radius);
    if (image) return image;
    const S = 2, n = (radius * 2 + 1) * S, r = radius * S, px = Buffer.alloc(n * n * 4);
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
      const dx = Math.max(0, r - x - 0.5, x + 0.5 - (n - r)), dy = Math.max(0, r - y - 0.5, y + 0.5 - (n - r));
      px[(y * n + x) * 4 + 3] = Math.round(255 * Math.min(1, Math.max(0, r - Math.hypot(dx, dy) + 0.5)));
    }
    const png = nativeImage.createFromBitmap(px, { width: n, height: n }).toPNG();
    image = send.withObject(make('NSImage'), sel('initWithData:'), send.data(cls('NSData'), sel('dataWithBytes:length:'), png, png.length)) as Ref;
    send.setSize(image, sel('setSize:'), { width: n / S, height: n / S });
    send.setRect(image, sel('setCapInsets:'), { x: radius, y: radius, width: radius, height: radius });
    send.number(image, sel('setResizingMode:'), 1 /* stretch */);
    masks.set(radius, image);
    return image;
  }

  let now = -1;
  return {
    shape(rect, radius, opacity) {
      if (win.isDestroyed()) return;
      const round = Math.max(1, Math.round(Math.min(radius, rect.width / 2, rect.height / 2)));
      // macOS counts from the bottom.
      send.setRect(view, sel('setFrame:'), { x: rect.x, y: win.getContentBounds().height - rect.y - rect.height, width: Math.max(1, rect.width), height: Math.max(1, rect.height) });
      send.double(view, sel('setAlphaValue:'), opacity);
      if (round !== now) send.object(view, sel('setMaskImage:'), mask(round));
      now = round;
    },
  };
}
