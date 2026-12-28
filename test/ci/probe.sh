#!/usr/bin/env bash
# What a Wayland desktop offers to a program that asks.
prop() { gdbus call --session --timeout 8 --dest org.freedesktop.portal.Desktop --object-path /org/freedesktop/portal/desktop --method org.freedesktop.DBus.Properties.Get "org.freedesktop.portal.$1" "$2" 2>&1 | head -c 200; echo; }
echo "display $DISPLAY wayland $WAYLAND_DISPLAY"; ls -a "$XDG_RUNTIME_DIR"
for i in RemoteDesktop ScreenCast GlobalShortcuts InputCapture Screenshot; do echo "$i $(prop $i version)"; done
echo "devices $(prop RemoteDesktop AvailableDeviceTypes) cursor $(prop ScreenCast AvailableCursorModes) sources $(prop ScreenCast AvailableSourceTypes)"
echo "--- wayland"; wayland-info 2>&1 | grep -oE "interface: '[a-z_0-9]+', +version: +[0-9]+" | sed -E "s/interface: '//; s/', +version: +/ /" | tr '\n' ';' | fold -w 500; echo
echo "--- bus"; gdbus call --session --dest org.freedesktop.DBus --object-path / --method org.freedesktop.DBus.ListNames | tr ',' '\n' | grep -v "':" | tr '\n' ' '; echo
echo "idle $(gdbus call --session --dest org.gnome.Mutter.IdleMonitor --object-path /org/gnome/Mutter/IdleMonitor/Core --method org.gnome.Mutter.IdleMonitor.GetIdletime 2>&1 | head -c 200)"
xdpyinfo 2>&1 | grep -E "dimensions|unable"
echo "--- log"; grep -avE "Gjs|Stack|offending|keysym|^$" /tmp/desk-$DESK.txt | tail -14; echo "--- pipewire"; tail -5 /tmp/pipewire.txt
