import koffi from 'koffi';

/** Small CoreFoundation helpers shared by the macOS input and accessibility code. */
export type Ref = bigint;

export function loadCoreFoundation() {
  const lib = koffi.load('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation');
  const UTF8 = 0x08000100;

  const CFStringCreateWithCString = lib.func('void *CFStringCreateWithCString(void *alloc, const char *s, uint32 enc)');
  const CFStringGetLength = lib.func('int64 CFStringGetLength(void *s)');
  const CFStringGetCString = lib.func('bool CFStringGetCString(void *s, _Out_ uint8 *buf, int64 size, uint32 enc)');
  const CFGetTypeID = lib.func('uint64 CFGetTypeID(void *r)');
  const CFStringGetTypeID = lib.func('uint64 CFStringGetTypeID()');
  const CFBooleanGetTypeID = lib.func('uint64 CFBooleanGetTypeID()');
  const CFArrayGetTypeID = lib.func('uint64 CFArrayGetTypeID()');
  const CFBooleanGetValue = lib.func('bool CFBooleanGetValue(void *b)');
  const CFNumberGetTypeID = lib.func('uint64 CFNumberGetTypeID()');
  const CFNumberGetValue = lib.func('bool CFNumberGetValue(void *n, int64 type, _Out_ double *out)');
  const CFArrayGetCount = lib.func('int64 CFArrayGetCount(void *a)');
  const CFArrayGetValueAtIndex = lib.func('void *CFArrayGetValueAtIndex(void *a, int64 i)');
  const CFDictionaryGetValue = lib.func('void *CFDictionaryGetValue(void *d, void *k)');
  const CFRelease = lib.func('void CFRelease(void *r)');

  const interned = new Map<string, Ref>();

  return {
    lib,
    /** Returns a CFString that lives for the life of the process. */
    str(text: string): Ref {
      let ref = interned.get(text);
      if (!ref) {
        ref = CFStringCreateWithCString(null, text, UTF8) as Ref;
        interned.set(text, ref);
      }
      return ref;
    },
    text(ref: Ref | null): string {
      if (!ref || CFGetTypeID(ref) !== CFStringGetTypeID()) return '';
      const size = Number(CFStringGetLength(ref)) * 4 + 1;
      const buf = Buffer.alloc(size);
      if (!CFStringGetCString(ref, buf, size, UTF8)) return '';
      return buf.toString('utf8', 0, buf.indexOf(0));
    },
    bool(ref: Ref | null): boolean {
      return Boolean(ref) && CFGetTypeID(ref) === CFBooleanGetTypeID() && Boolean(CFBooleanGetValue(ref));
    },
    isBool: (ref: Ref | null): boolean => Boolean(ref) && CFGetTypeID(ref) === CFBooleanGetTypeID(),
    isNumber: (ref: Ref | null): boolean => Boolean(ref) && CFGetTypeID(ref) === CFNumberGetTypeID(),
    number(ref: Ref | null): number {
      if (!ref) return 0;
      const out = [0];
      CFNumberGetValue(ref, 13 /* kCFNumberDoubleType */, out);
      return out[0]!;
    },
    array(ref: Ref | null): Ref[] {
      if (!ref || CFGetTypeID(ref) !== CFArrayGetTypeID()) return [];
      const n = Number(CFArrayGetCount(ref));
      return Array.from({ length: n }, (_, i) => CFArrayGetValueAtIndex(ref, i) as Ref);
    },
    get(dict: Ref, key: Ref): Ref | null {
      return CFDictionaryGetValue(dict, key) as Ref | null;
    },
    /** kCFBooleanTrue is an exported variable holding the pointer. */
    get true(): Ref {
      return koffi.decode(lib.symbol('kCFBooleanTrue') as unknown as Ref, 'void *') as Ref;
    },
    release(ref: Ref | null): void {
      if (ref) CFRelease(ref);
    },
  };
}
