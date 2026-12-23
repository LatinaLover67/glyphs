import koffi from 'koffi';
import type { UiElement, UiSnapshot, UiTreeReader } from './types.ts';

/**
 * Microsoft UI Automation through its COM interface.
 *
 * COM objects are a pointer to a vtable, so a method call is "read slot N and
 * call it". Slot numbers below come from UIAutomationClient.h and are stable:
 * COM interfaces never change once published.
 */

const PROP = {
  BoundingRectangle: 30001, ControlType: 30003, Name: 30005, HasKeyboardFocus: 30008, IsEnabled: 30010,
  AutomationId: 30011, IsPassword: 30019, IsOffscreen: 30022, ValueValue: 30045,
};

/** Interactive control types only; static text and containers add noise and tokens. */
const ROLES: Record<number, string> = {
  50000: 'button', 50002: 'checkbox', 50003: 'combobox', 50004: 'textbox', 50005: 'link', 50007: 'listitem',
  50011: 'menuitem', 50013: 'radio', 50015: 'slider', 50016: 'spinner', 50019: 'tab', 50024: 'treeitem',
  50029: 'dataitem', 50030: 'document', 50031: 'splitbutton', 50035: 'headeritem',
};

export function createUiaReader(): UiTreeReader {
  const ole32 = koffi.load('ole32.dll');
  const oleaut32 = koffi.load('oleaut32.dll');
  const CoInitializeEx = ole32.func('int32 __stdcall CoInitializeEx(void *r, uint32 flags)');
  const CoCreateInstance = ole32.func('int32 __stdcall CoCreateInstance(const uint8 *clsid, void *outer, uint32 ctx, const uint8 *iid, _Out_ void **out)');
  const SysFreeString = oleaut32.func('void __stdcall SysFreeString(void *s)');
  const SysStringLen = oleaut32.func('uint32 __stdcall SysStringLen(void *s)');
  const VariantClear = oleaut32.func('int32 __stdcall VariantClear(uint8 *v)');

  const P = {
    release: koffi.proto('uint32 __stdcall UiaRelease(void *self)'),
    outPtr: koffi.proto('int32 __stdcall UiaOutPtr(void *self, _Out_ void **out)'),
    outInt: koffi.proto('int32 __stdcall UiaOutInt(void *self, _Out_ int32 *out)'),
    outRect: koffi.proto('int32 __stdcall UiaOutRect(void *self, _Out_ int32 *out)'),
    setInt: koffi.proto('int32 __stdcall UiaSetInt(void *self, int32 v)'),
    fromHandle: koffi.proto('int32 __stdcall UiaFromHandle(void *self, void *hwnd, void *cache, _Out_ void **out)'),
    fromPoint: koffi.proto('int32 __stdcall UiaFromPoint(void *self, int64 pt, void *cache, _Out_ void **out)'),
    focusedCached: koffi.proto('int32 __stdcall UiaFocused(void *self, void *cache, _Out_ void **out)'),
    findAll: koffi.proto('int32 __stdcall UiaFindAll(void *self, int32 scope, void *cond, void *cache, _Out_ void **out)'),
    getAt: koffi.proto('int32 __stdcall UiaGetAt(void *self, int32 i, _Out_ void **out)'),
    cachedProp: koffi.proto('int32 __stdcall UiaCachedProp(void *self, int32 prop, _Out_ uint8 *variant)'),
    propCond: koffi.proto('int32 __stdcall UiaPropCond(void *self, int32 prop, uint8 *variant, _Out_ void **out)'),
    andCond: koffi.proto('int32 __stdcall UiaAndCond(void *self, void *a, void *b, _Out_ void **out)'),
  };

  type Ptr = bigint;

  function slot(obj: Ptr, index: number): Ptr {
    const vtable = koffi.decode(obj, 'void *') as Ptr;
    return koffi.decode(vtable, index * 8, 'void *') as Ptr;
  }
  const call = (obj: Ptr, index: number, proto: ReturnType<typeof koffi.proto>, ...args: unknown[]): number =>
    koffi.call(slot(obj, index), proto, obj, ...args) as number;
  const release = (obj: Ptr | null): void => {
    if (obj) koffi.call(slot(obj, 2), P.release, obj);
  };
  function getPtr(obj: Ptr, index: number, proto: ReturnType<typeof koffi.proto>, ...args: unknown[]): Ptr | null {
    const out: [Ptr | null] = [null];
    const hr = call(obj, index, proto, ...args, out);
    return hr >= 0 ? out[0] : null;
  }

  function guid(text: string): Buffer {
    const h = text.replace(/-/g, '');
    const b = Buffer.from(h, 'hex');
    b.subarray(0, 4).reverse();
    b.subarray(4, 6).reverse();
    b.subarray(6, 8).reverse();
    return b;
  }

  CoInitializeEx(null, 0 /* multithreaded: no message pump needed in this process */);
  const automationOut: [Ptr | null] = [null];
  const hr = CoCreateInstance(
    guid('ff48dba4-60ef-4201-aa87-54103eef594e'), null, 1,
    guid('30cbe57d-d9d0-452a-ab13-7ac5ac4825ee'), automationOut,
  ) as number;
  if (hr < 0 || !automationOut[0]) throw new Error('UI Automation is not available.');
  const automation = automationOut[0];

  const cache = getPtr(automation, 20, P.outPtr)!;
  for (const id of Object.values(PROP)) call(cache, 3, P.setInt, id);

  const boolVariant = (v: boolean): Buffer => {
    const b = Buffer.alloc(24);
    b.writeUInt16LE(11 /* VT_BOOL */, 0);
    b.writeInt16LE(v ? -1 : 0, 8);
    return b;
  };
  // VARIANTs larger than 8 bytes are passed by hidden pointer on x64, so a buffer works.
  const onscreen = getPtr(automation, 23, P.propCond, PROP.IsOffscreen, boolVariant(false));
  const control = getPtr(automation, 18, P.outPtr)!;
  const condition = onscreen ? (getPtr(automation, 25, P.andCond, control, onscreen) ?? control) : control;

  function bstr(obj: Ptr, index: number): string {
    const s = getPtr(obj, index, P.outPtr);
    if (!s) return '';
    const len = SysStringLen(s) as number;
    const text = len ? Buffer.from(koffi.decode(s, 'uint8', len * 2) as Uint8Array).toString('utf16le') : '';
    SysFreeString(s);
    return text;
  }
  function int(obj: Ptr, index: number): number {
    const out = new Int32Array(1);
    return call(obj, index, P.outInt, out) >= 0 ? out[0]! : 0;
  }
  function value(obj: Ptr): string | undefined {
    const v = Buffer.alloc(24);
    if (call(obj, 12, P.cachedProp, PROP.ValueValue, v) < 0) return undefined;
    let text: string | undefined;
    if (v.readUInt16LE(0) === 8 /* VT_BSTR */) {
      const s = v.readBigUInt64LE(8);
      const len = s ? (SysStringLen(s) as number) : 0;
      if (len) text = Buffer.from(koffi.decode(s, 'uint8', Math.min(len, 200) * 2) as Uint8Array).toString('utf16le');
    }
    VariantClear(v);
    return text;
  }

  function toElement(el: Ptr): UiElement {
    const rect = new Int32Array(4);
    call(el, 75, P.outRect, rect);
    const secret = int(el, 67) !== 0;
    const type = int(el, 53);
    return {
      role: ROLES[type] ?? 'other',
      name: bstr(el, 55).replace(/\s+/g, ' ').trim().slice(0, 120),
      // A password field's value is never read out, not even masked.
      value: secret ? undefined : value(el)?.replace(/\s+/g, ' ').trim().slice(0, 120) || undefined,
      bounds: { x: rect[0]!, y: rect[1]!, width: rect[2]! - rect[0]!, height: rect[3]! - rect[1]! },
      enabled: int(el, 60) !== 0,
      focused: int(el, 58) !== 0,
      secret,
    };
  }

  return {
    read(window, limit): UiSnapshot {
      const root = getPtr(automation, 10, P.fromHandle, BigInt(window.id), cache);
      if (!root) return { elements: [], truncated: false };
      const list = getPtr(root, 8, P.findAll, 4 /* descendants */, condition, cache);
      release(root);
      if (!list) return { elements: [], truncated: false };

      const count = int(list, 3);
      const elements: UiElement[] = [];
      const deadline = Date.now() + 700;
      let i = 0;
      for (; i < count && elements.length < limit && Date.now() < deadline; i++) {
        const el = getPtr(list, 4, P.getAt, i);
        if (!el) continue;
        if (ROLES[int(el, 53)]) {
          const e = toElement(el);
          const labelled = e.name || e.value || e.role === 'textbox' || e.role === 'document';
          if (labelled && e.bounds.width > 2 && e.bounds.height > 2) elements.push(e);
        }
        release(el);
      }
      release(list);
      return { elements, truncated: i < count };
    },

    focused(): UiElement | null {
      const el = getPtr(automation, 12, P.focusedCached, cache);
      if (!el) return null;
      const e = toElement(el);
      release(el);
      return e;
    },

    at(x, y): UiElement | null {
      // POINT is two 32-bit integers, which x64 passes packed in one register.
      const packed = BigInt.asIntN(64, (BigInt.asUintN(32, BigInt(Math.round(y))) << 32n) | BigInt.asUintN(32, BigInt(Math.round(x))));
      const el = getPtr(automation, 11, P.fromPoint, packed, cache);
      if (!el) return null;
      const e = toElement(el);
      release(el);
      return e;
    },
  };
}
