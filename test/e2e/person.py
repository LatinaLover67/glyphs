"""The hands of the person at a Linux desk, for test/e2e/desk.mjs: one request a line, one answer a line.
Nothing in here comes from Glyphs, so what it does has to look like somebody else to it."""
import os
import socket
import struct
import subprocess
import sys
import time

CODES = {'escape': 1, 'shift': 42, 'tab': 15, 'space': 57, 'enter': 28}
# What says yes to the question of each desktop. Here only computers without anybody at them are asked.
ALLOW = {'gnome': ['tab', 'tab', 'space', 'tab', 'tab', 'tab', 'enter'], 'kde': ['enter']}
desk = os.environ.get('DESK')


class X:
    def move(self, dx, dy):
        subprocess.run(['xdotool', 'mousemove_relative', str(dx), str(dy)], check=True)

    def tap(self, key):
        subprocess.run(['xdotool', 'key', {'escape': 'Escape', 'shift': 'Scroll_Lock'}[key]], check=True)


class Gnome:
    """Its own remote control, which it only offers inside of the session."""

    def __init__(self):
        from gi.repository import Gio, GLib
        self.kind, self.bus = GLib.Variant, Gio.bus_get_sync(Gio.BusType.SESSION)
        self.at = self.say('/org/gnome/Mutter/RemoteDesktop', 'org.gnome.Mutter.RemoteDesktop', 'CreateSession')[0]
        self.do('Start')

    def say(self, at, of, what, args=None):
        return self.bus.call_sync('org.gnome.Mutter.RemoteDesktop', at, of, what, args, None, 0, 4000, None).unpack()

    def do(self, what, args=None):
        self.say(self.at, 'org.gnome.Mutter.RemoteDesktop.Session', what, args)

    def move(self, dx, dy):
        self.do('NotifyPointerMotionRelative', self.kind('(dd)', (dx, dy)))

    def tap(self, key):
        for down in (True, False):
            self.do('NotifyKeyboardKeycode', self.kind('(ub)', (CODES[key], down)))
            time.sleep(.015)


class Wayland:
    """Just as much of the language as a keyboard and a mouse need."""

    def __init__(self):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ['WAYLAND_DISPLAY']))
        self.last, self.rest, self.there = 1, b'', {}
        self.registry = self.new()
        self.ask(1, 1, struct.pack('=I', self.registry))
        self.wait()

    def new(self):
        self.last += 1
        return self.last

    def ask(self, of, what, body=b'', fds=()):
        socket.send_fds(self.sock, [struct.pack('=II', of, (len(body) + 8) << 16 | what) + body], fds)

    def wait(self):
        """Until everything that was asked is done."""
        done = self.new()
        self.ask(1, 0, struct.pack('=I', done))
        while True:
            while len(self.rest) >= 8 and len(self.rest) >= (size := struct.unpack_from('=I', self.rest, 4)[0] >> 16):
                of, what = struct.unpack_from('=II', self.rest)
                body, self.rest, what = self.rest[8:size], self.rest[size:], what & 0xffff
                if of == done:
                    return
                if of == 1 and what == 0:
                    raise RuntimeError(f'the desktop refuses: {body!r}')
                if of == self.registry and what == 0:
                    name, n = struct.unpack_from('=II', body)
                    self.there[body[8:7 + n].decode()] = (name, struct.unpack_from('=I', body, 8 + (n + 3) // 4 * 4)[0])
            self.rest += self.sock.recv(65536)

    @staticmethod
    def text(t):
        b = t.encode() + b'\0'
        return struct.pack('=I', len(b)) + b + bytes(-len(b) % 4)

    def bind(self, what, most):
        name, version = self.there[what]
        at, version = self.new(), min(version, most)
        self.ask(self.registry, 0, struct.pack('=I', name) + self.text(what) + struct.pack('=II', version, at))
        return at


def fixed(v):
    return int(v * 256)


class Kde(Wayland):
    """The one it has for tests."""

    def __init__(self):
        super().__init__()
        self.fake = self.bind('org_kde_kwin_fake_input', 4)
        self.ask(self.fake, 0, self.text('Test') + self.text('Test'))
        self.wait()

    def move(self, dx, dy):
        self.ask(self.fake, 1, struct.pack('=ii', fixed(dx), fixed(dy)))
        self.wait()

    def tap(self, key):
        for down in (1, 0):
            self.ask(self.fake, 10, struct.pack('=II', CODES[key], down))
            self.wait()
            time.sleep(.015)


class Wlr(Wayland):
    def __init__(self):
        super().__init__()
        seat = self.bind('wl_seat', 1)
        mice, boards = self.bind('zwlr_virtual_pointer_manager_v1', 1), self.bind('zwp_virtual_keyboard_manager_v1', 1)
        self.mouse, self.board = self.new(), self.new()
        self.ask(mice, 0, struct.pack('=II', seat, self.mouse))
        self.ask(boards, 0, struct.pack('=II', seat, self.board))
        keys = b'xkb_keymap { xkb_keycodes { include "evdev+aliases(qwerty)" }; xkb_types { include "complete" }; xkb_compat { include "complete" }; xkb_symbols { include "pc+us+inet(evdev)" }; };\0'
        fd = os.memfd_create('keys')
        os.write(fd, keys)
        self.ask(self.board, 0, struct.pack('=II', 1, len(keys)), [fd])
        self.wait()

    @staticmethod
    def now():
        return int(time.monotonic() * 1000) & 0xffffffff

    def move(self, dx, dy):
        self.ask(self.mouse, 0, struct.pack('=Iii', self.now(), fixed(dx), fixed(dy)))
        self.ask(self.mouse, 4)
        self.wait()

    def tap(self, key):
        for down in (1, 0):
            self.ask(self.board, 1, struct.pack('=III', self.now(), CODES[key], down))
            if key == 'shift':
                self.ask(self.board, 2, struct.pack('=IIII', down, 0, 0, 0))
            self.wait()
            time.sleep(.015)


person = {None: X, 'gnome': Gnome, 'kde': Kde}.get(desk, Wlr)()
print('true', flush=True)
for line in sys.stdin:
    what, _, more = line.strip().partition(' ')
    if what == 'nudge':
        for _ in range(4):
            person.move(14, 6)
    elif what == 'key':
        person.tap(more)
    elif what == 'allow':
        for k in ALLOW.get(desk, []):
            person.tap(k)
            time.sleep(.25)
    print('true', flush=True)
