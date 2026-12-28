import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { appOfClass, installedApps, programOf, readDesktopFile, readExec } from '../../src/services/apps/desktop-files.ts';
import { blend, inked, overlap, uncover } from '../../src/services/capture/eyes.ts';
import { Echoes, keysymOf } from '../../src/services/input/drivers/linux.ts';
import { quote } from '../../src/services/native/gdbus.ts';
import { isWayland } from '../../src/services/native/x11.ts';
import { has, shiftOf } from '../../src/services/ui-tree/linux-atspi.ts';
import { unixSystem } from '../../src/main/unix-system.ts';

test('what starts an app is read without a shell', () => {
  assert.deepEqual(readExec('/usr/bin/google-chrome-stable %U'), ['/usr/bin/google-chrome-stable']);
  assert.deepEqual(readExec('"/opt/My App/run" --x "a b" %f'), ['/opt/My App/run', '--x', 'a b']);
  assert.equal(programOf({ command: readExec('env BAMF_DESKTOP_FILE_HINT=/x/firefox.desktop /snap/bin/firefox %u') }), 'firefox');
  assert.equal(programOf({ command: ['/usr/bin/gimp-2.10'] }), 'gimp-2.10');
});

test('the menu of apps: hidden ones are left out, and the user’s own file wins', () => {
  const entry = (more: string): string => `[Desktop Entry]\nType=Application\nExec=thing %u\n${more}\n[Desktop Action new]\nName=New window\nExec=other\n`;
  assert.equal(readDesktopFile(entry('Name=Files'), 'a')?.name, 'Files');
  for (const no of ['Name=X\nNoDisplay=true', 'Name=X\nHidden=true', 'Name=X\nTerminal=true', 'Name=X\nOnlyShowIn=KDE;']) assert.equal(readDesktopFile(entry(no), 'a', ['XFCE']), null);
  const dir = mkdtempSync(join(tmpdir(), 'glyphs-menu-'));
  try {
    for (const [d, name] of [['own', 'Mine'], ['all', 'Theirs']] as const) {
      mkdirSync(join(dir, d, 'applications'), { recursive: true });
      writeFileSync(join(dir, d, 'applications', 'org.x.Tool.desktop'), entry(`Name=${name}`));
    }
    // A colon separates folders there, and is part of every path on Windows.
    const apps = installedApps({ XDG_DATA_HOME: join(dir, 'own'), XDG_DATA_DIRS: '/nowhere' });
    assert.equal(apps.find((a) => a.id.includes('org.x.Tool'))?.name, 'Mine');
    assert.equal(appOfClass('tool', apps)?.name, 'Mine');
    assert.equal(appOfClass('', apps), undefined);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('its own input is told apart from the user’s', () => {
  const e = new Echoes();
  e.sent('move', 0);
  e.sent('move', 1);
  e.sent('key 38', 2);
  assert.ok(e.back('move', 5) && e.back('key 38', 6));
  assert.equal(e.back('key 38', 7), false, 'pressed once by us, and once by the user');
  e.sent('key 9', 10);
  assert.equal(e.back('key 9', 5000), false, 'far too late to be ours');
  assert.deepEqual([keysymOf('a'), keysymOf('é'), keysymOf('漢'), keysymOf('🎉')], [0x61, 0xe9, 0x01006f22, 0x0101f389]);
});

test('its own windows are taken out of the picture', () => {
  assert.deepEqual(overlap({ x: 0, y: 0, width: 10, height: 10 }, { x: 5, y: 6, width: 10, height: 10 }), { x: 5, y: 6, width: 5, height: 4 });
  assert.equal(overlap({ x: 0, y: 0, width: 5, height: 5 }, { x: 5, y: 0, width: 5, height: 5 }), null);
  const box = { x: 0, y: 0, width: 2, height: 1 };
  const layer = (...px: number[][]) => ({ box, stride: 8, data: Buffer.from(px.flat()) });
  const ours = layer([0, 0, 0, 0], [9, 9, 9, 255]);
  assert.deepEqual(inked(ours), { x: 1, y: 0, width: 1, height: 1 });
  const picture = layer([1, 1, 1, 255], [9, 9, 9, 255]), behind = layer([5, 5, 5, 255], [6, 6, 6, 255]);
  uncover(picture, ours, behind);
  assert.deepEqual([...picture.data.subarray(0, 3), ...picture.data.subarray(4, 7)], [1, 1, 1, 6, 6, 6]);
  const under = layer([10, 10, 10, 255], [10, 10, 10, 255]);
  blend(under, layer([0, 0, 0, 0], [200, 200, 200, 255]), false);
  assert.deepEqual([under.data[0], under.data[4]], [10, 200]);
});

test('Wayland is recognised, and places are put where the window is', () => {
  assert.equal(isWayland({ XDG_SESSION_TYPE: 'wayland', WAYLAND_DISPLAY: 'wayland-0', DISPLAY: ':0' }), true);
  assert.equal(isWayland({ XDG_SESSION_TYPE: 'x11', DISPLAY: ':0' }), false);
  const whole = { x: 90, y: 90, width: 220, height: 170 }, seen = { x: 100, y: 100, width: 200, height: 150 };
  assert.deepEqual(shiftOf({ x: 100, y: 100, width: 200, height: 150 }, { whole, seen }), { dx: 0, dy: 0, scale: 1 });
  assert.deepEqual(shiftOf({ x: 0, y: 0, width: 200, height: 150 }, { whole, seen }), { dx: 100, dy: 100, scale: 1 });
  assert.equal(shiftOf({ x: 50, y: 50, width: 100, height: 75 }, { whole, seen }).scale, 2);
  assert.ok(has([0, 1], 32) && has([1 << 12, 0], 12) && !has([], 40));
  assert.equal(quote("it's\n\\"), "'it\\'s \\\\'");
});

test('volume, folders and the lock on macOS and Linux', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'glyphs-system-'));
  const ran: string[] = [];
  const run = async (p: string, args: string[]): Promise<string> => {
    ran.push([p, ...args].join(' '));
    if (args[0] === 'get-sink-volume') return 'Volume: front-left: 26214 /  40% / -23.88 dB';
    if (args[0] === 'get-sink-mute') return 'Mute: yes';
    return /output volume/.test(args[1] ?? '') ? '55' : 'false';
  };
  try {
    const linux = unixSystem(() => dir, 'linux', run), mac = unixSystem(() => dir, 'darwin', run);
    assert.deepEqual(await linux.do({ do: 'volume', to: 70 }), { said: 'The volume is at 70%.', back: { do: 'volume', to: 40 } });
    assert.deepEqual(ran.slice(-3), ['pactl set-sink-volume @DEFAULT_SINK@ 70%', 'pactl get-sink-mute @DEFAULT_SINK@', 'pactl set-sink-mute @DEFAULT_SINK@ 0']);
    assert.deepEqual((await mac.do({ do: 'volume', to: 20 })).back, { do: 'volume', to: 55 });
    assert.match((await mac.do({ do: 'dark', on: true })).said, /dark now/);
    await assert.rejects(linux.do({ do: 'dark', on: true }), /own switch/);
    const made = await linux.do({ do: 'folder', name: 'Trip', in: 'desktop' });
    assert.match(made.said, /“Trip” is on your desktop/);
    assert.match((await linux.do({ do: 'folder', name: 'Trip', in: 'desktop' })).said, /already/);
    await linux.do(made.back!);
    assert.throws(() => readFileSync(join(dir, 'Trip')), /ENOENT/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
