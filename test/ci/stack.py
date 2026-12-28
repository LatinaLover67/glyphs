"""Which windows lie under a point of the screen, topmost first, and where each lets the mouse through."""
import ctypes, sys
from ctypes import POINTER, byref, c_char_p, c_int, c_long, c_uint, c_ulong, c_void_p

X, S = ctypes.CDLL('libX11.so.6'), ctypes.CDLL('libXext.so.6')


class Box(ctypes.Structure):
    _fields_ = [('x', ctypes.c_short), ('y', ctypes.c_short), ('w', ctypes.c_ushort), ('h', ctypes.c_ushort)]


X.XOpenDisplay.restype = c_void_p
X.XDefaultRootWindow.restype = c_ulong
X.XDefaultRootWindow.argtypes = [c_void_p]
X.XQueryTree.argtypes = [c_void_p, c_ulong, POINTER(c_ulong), POINTER(c_ulong), POINTER(POINTER(c_ulong)), POINTER(c_uint)]
X.XGetWindowAttributes.argtypes = [c_void_p, c_ulong, c_void_p]
X.XFetchName.argtypes = [c_void_p, c_ulong, POINTER(c_char_p)]
S.XShapeGetRectangles.restype = POINTER(Box)
S.XShapeGetRectangles.argtypes = [c_void_p, c_ulong, c_int, POINTER(c_int), POINTER(c_int)]
handler = ctypes.CFUNCTYPE(c_int, c_void_p, c_void_p)(lambda d, e: 0)
X.XSetErrorHandler(handler)
d = X.XOpenDisplay(None)


def children(w):
    a, b, list_, n = c_ulong(), c_ulong(), POINTER(c_ulong)(), c_uint()
    X.XQueryTree(d, w, byref(a), byref(b), byref(list_), byref(n))
    return [list_[i] for i in range(n.value)]


def look(w, px, py, deep, out):
    raw = (c_int * 64)()
    if not X.XGetWindowAttributes(d, w, raw):
        return
    x, y, wide, high = raw[0], raw[1], raw[2], raw[3]
    seen = raw[23]  # map_state: 2 is visible
    if seen != 2 or not (x <= px < x + wide and y <= py < y + high):
        return
    name = c_char_p()
    X.XFetchName(d, w, byref(name))
    n, order = c_int(), c_int()
    r = S.XShapeGetRectangles(d, w, 2, byref(n), byref(order))
    boxes = [(r[i].x, r[i].y, r[i].w, r[i].h) for i in range(min(n.value, 3))]
    takes = any(b[0] <= px - x < b[0] + b[2] and b[1] <= py - y < b[1] + b[3] for b in (( r[i].x, r[i].y, r[i].w, r[i].h) for i in range(n.value)))
    out.append(f"{'  ' * deep}{hex(w)} {(name.value or b'-').decode(errors='replace')[:24]!r} {wide}x{high}+{x}+{y} {'TAKES' if takes else 'lets through'} input {n.value} {boxes}")
    if deep < 1:
        for c in reversed(children(w)):
            look(c, px - x, py - y, deep + 1, out)


out = []
for w in reversed(children(X.XDefaultRootWindow(d))):
    look(w, int(sys.argv[1]), int(sys.argv[2]), 0, out)
print('\n'.join('  under the click: ' + o for o in out))
