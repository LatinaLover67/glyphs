"""The window of target.ps1 for Linux: a separate GTK app that writes what happens to it to stdout, one JSON object per line."""
import json
import os
import gi

gi.require_version('Gtk', '3.0')
gi.require_version('Gdk', '3.0')
from gi.repository import Gdk, GLib, Gtk  # noqa: E402


def say(event, data):
    print(json.dumps({'event': event, 'data': data}), flush=True)


css = Gtk.CssProvider()
css.load_from_data(b'''
window { background: #dee5eb; } #card { background: #fff; } #dot { background: #d60093; } * { font-family: sans-serif; font-size: 16px; color: #222; }
''')
Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), css, 800)

win = Gtk.Window(title='Glyphs test bench')
win.set_decorated(False)
area = Gdk.Display.get_default().get_monitor(0).get_geometry()
win.set_default_size(area.width, area.height)
stage = Gtk.Fixed()
win.add(stage)
left = area.width // 2 - 460

card = Gtk.EventBox(name='card')
card.set_size_request(920, 560)
stage.put(card, left, 170)
inner = Gtk.Fixed()
card.add(inner)


def put(w, x, y, width, height):
    w.set_size_request(width, height)
    inner.put(w, x, y)
    return w


for text, x, y in (('New message', 40, 28), ('To', 40, 96), ('Message', 40, 150), ('PIN', 40, 344)):
    inner.put(Gtk.Label(label=text), x, y)

to = put(Gtk.Entry(), 130, 92, 740, 34)
to.get_accessible().set_name('To')
to.connect('changed', lambda e: say('to', e.get_text()))

frame = put(Gtk.ScrolledWindow(shadow_type=Gtk.ShadowType.IN), 130, 148, 740, 170)
body = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD_CHAR)
body.get_accessible().set_name('Message body')
frame.add(body)
body.get_buffer().connect('changed', lambda b: say('body', b.get_text(b.get_start_iter(), b.get_end_iter(), True)))

pin = put(Gtk.Entry(visibility=False), 130, 340, 220, 34)
pin.get_accessible().set_name('PIN')
pin.connect('changed', lambda e: say('pin', len(e.get_text())))

for text, x, width in (('Send message', 130, 190), ('Save draft', 340, 160), ('Delete', 520, 130)):
    b = put(Gtk.Button(label=text), x, 420, width, 42)
    b.connect('clicked', lambda w: say('button', w.get_label()))

# No accessible name and nothing written on it: it can only be found by looking.
dot = put(Gtk.EventBox(name='dot'), 790, 470, 40, 40)
dot.connect('button-press-event', lambda w, e: say('dot', {'x': e.x, 'y': e.y, 'button': e.button}) if e.type == Gdk.EventType.BUTTON_PRESS else None)

shelf = Gtk.ScrolledWindow(shadow_type=Gtk.ShadowType.IN)
shelf.set_size_request(920, 200)
stage.put(shelf, left, 760)
rows = Gtk.ListBox()
rows.get_accessible().set_name('Recent')
for i in range(80):
    rows.add(Gtk.Label(label=f'Conversation {i + 1}', xalign=0))
shelf.add(rows)
shelf.get_vadjustment().connect('value-changed', lambda a: say('scrolled', int(a.get_value() / 20)))


def ready():
    scale = win.get_scale_factor()
    if wayland:
        # It fills the screen, so its own corner is that of the screen.
        x, y = dot.translate_coordinates(win, 20, 20)
        say('ready', {'pid': os.getpid(), 'dotX': x, 'dotY': y})
        return False
    origin = dot.get_window().get_origin()
    say('ready', {'pid': os.getpid(), 'dotX': (origin.x + 20) * scale, 'dotY': (origin.y + 20) * scale})
    return False


win.connect('destroy', Gtk.main_quit)
wayland = 'Wayland' in type(Gdk.Display.get_default()).__name__
if wayland:
    win.fullscreen()
win.show_all()
win.move(0, 0)
win.present()
GLib.timeout_add(900, ready)
# Leaves by itself if the test runner disappears.
GLib.timeout_add_seconds(280, Gtk.main_quit)
Gtk.main()
