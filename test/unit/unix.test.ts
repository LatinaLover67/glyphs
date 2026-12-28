import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { linuxLogin } from '../../src/main/linux.ts';
import { startWithSystem } from '../../src/main/startup.ts';
import { fileKey, homeOf, own, SWAP } from '../../src/services/update/unix.ts';

test('it knows how it got onto this computer', () => {
  assert.deepEqual(homeOf('darwin', '/Applications/Glyphs.app/Contents/MacOS/Glyphs'), { kind: 'mac', path: '/Applications/Glyphs.app' });
  for (const p of ['/Volumes/Glyphs/Glyphs.app/Contents/MacOS/Glyphs', '/private/var/folders/x/AppTranslocation/1-2/d/Glyphs.app/Contents/MacOS/Glyphs', '/usr/local/bin/electron']) assert.equal(homeOf('darwin', p), null);
  assert.deepEqual(homeOf('linux', '/tmp/.mount_x/Glyphs', { APPIMAGE: '/home/a/Glyphs.AppImage' }), { kind: 'appimage', path: '/home/a/Glyphs.AppImage' });
  const says = (kind: string) => (file: string): string => { assert.match(file.replaceAll('\\', '/'), /\/package\.txt$/); return `${kind}\n`; };
  // The first one did not say how it came.
  assert.deepEqual(homeOf('linux', '/opt/Glyphs/Glyphs', {}, () => { throw new Error('there is none'); }), { kind: 'deb', path: '/usr/bin/glyphs' });
  for (const kind of ['deb', 'rpm', 'pacman'] as const) assert.deepEqual(homeOf('linux', '/opt/Glyphs/Glyphs', {}, says(kind)), { kind, path: '/usr/bin/glyphs' });
  const folder = homeOf('linux', '/home/a/Glyphs/Glyphs', {}, says('folder'))!;
  assert.deepEqual({ ...folder, path: folder.path.replaceAll('\\', '/') }, { kind: 'folder', path: '/home/a/Glyphs/glyphs' });
  assert.equal(homeOf('linux', '/home/a/other/Glyphs', {}, says('rpm')), null);
  assert.equal(homeOf('linux', '/home/a/unpacked/Glyphs'), null);
  assert.equal(homeOf('win32', 'C:\\x\\Glyphs.exe'), null);
  assert.deepEqual([fileKey({ kind: 'mac', path: '' }, 'arm64'), fileKey({ kind: 'deb', path: '' }, 'x64')], ['mac-arm64', 'linux-x64-deb']);
});

test('removing never reaches further than its own folders', () => {
  for (const yes of ['/home/a/.config/Glyphs', '/Users/a/Library/Application Support/Glyphs', '/home/a/.config/Glyphs/models']) assert.equal(own(yes), true, yes);
  for (const no of ['/', '/home', '/home/a', '/Glyphs', '', 'Glyphs', '/home/a/.config', '/home/a/.config/Glyphs/..', '/home/a/.config/../Glyphs', '/home/a/.config/Glyphs/history']) assert.equal(own(no), false, no);
});

test('it starts with a Linux desktop, and what the user turned off stays off', () => {
  const dir = mkdtempSync(join(tmpdir(), 'glyphs-login-')), items = linuxLogin(join(dir, 'autostart')), file = join(dir, 'autostart', 'glyphs.desktop');
  try {
    const path = '/home/a/My Apps/100%/Glyphs.AppImage';
    startWithSystem(items, path, true, false);
    assert.match(readFileSync(file, 'utf8'), /^Exec="\/home\/a\/My Apps\/100%%\/Glyphs\.AppImage" --hidden$/m);
    assert.equal(items.getLoginItemSettings({ path }).openAtLogin, true);
    writeFileSync(file, readFileSync(file, 'utf8').replace('enabled=true', 'enabled=false'));
    assert.equal(items.getLoginItemSettings({ path }).openAtLogin, false);
    startWithSystem(items, path, false, true);
    startWithSystem(items, path, true, true);
    assert.equal(items.getLoginItemSettings({ path }).openAtLogin, true);
    startWithSystem(items, path, false, true);
    assert.equal(existsSync(file), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the new version takes the place of the old one, or the old one stays', { skip: process.platform === 'win32' }, () => {
  const dir = mkdtempSync(join(tmpdir(), 'glyphs swap-'));
  const at = (name: string): string => join(dir, name);
  const swap = (): string => spawnSync('/bin/sh', ['-c', SWAP, 'glyphs', at('new'), at('app'), at('log'), '/bin/echo', 'started again'], { encoding: 'utf8' }).stdout.trim();
  try {
    for (const [n, text] of [['app', 'old'], ['new', 'new']] as const) { mkdirSync(at(n)); writeFileSync(join(at(n), 'v'), text); }
    assert.equal(swap(), 'started again');
    assert.equal(readFileSync(join(at('app'), 'v'), 'utf8'), 'new');
    assert.ok(!existsSync(at('app.before')) && !existsSync(at('log')));
    // Nothing to put there: the one that works comes back.
    assert.equal(swap(), 'started again');
    assert.equal(readFileSync(join(at('app'), 'v'), 'utf8'), 'new');
    assert.match(readFileSync(at('log'), 'utf8'), /could not be put/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
