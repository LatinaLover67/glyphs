import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { openRemover } from '../../src/main/remove.ts';
import { newer, Updater, type UpdaterOptions } from '../../src/services/update/updater.ts';
import type { UpdateState } from '../../src/shared/state.ts';

const temp = mkdtempSync(join(tmpdir(), 'glyphs-update-'));
after(() => rmSync(temp, { recursive: true, force: true }));
const until = async (ok: () => boolean): Promise<void> => {
  for (let i = 0; i < 300 && !ok(); i++) await new Promise((r) => setTimeout(r, 10));
  assert.ok(ok(), ok.toString());
};

const setup = Buffer.alloc(5000, 7), sha256 = createHash('sha256').update(setup).digest('hex');
/** An updater, GitHub as it finds it, and what it did. */
function make(o: Partial<UpdaterOptions> = {}, published: unknown = { version: '1.3.0', size: setup.length, sha256 }, file = setup) {
  const dir = o.dir ?? mkdtempSync(join(temp, 'u-')), seen: UpdateState[] = [], ran: { file: string; shown: boolean }[] = [], urls: string[] = [];
  const world = { published, file, online: true, auto: true, free: true, calm: true };
  const u = new Updater({
    repo: 'someone/glyphs', version: '1.2.9', dir, first: 1e6, every: 1e6, watch: 10,
    fetch: (async (url: string) => {
      urls.push(url);
      if (!world.online) throw new TypeError('offline');
      if (url.endsWith('latest.json')) return world.published ? new Response(typeof world.published === 'string' ? world.published : JSON.stringify(world.published)) : new Response('', { status: 404 });
      return new Response(new Uint8Array(world.file));
    }) as typeof fetch,
    onState: (s) => seen.push(s), auto: () => world.auto, free: () => world.free, calm: () => world.calm,
    run: async (f, { shown }) => { ran.push({ file: f, shown }); await new Promise(() => {}); },
    ...o,
  });
  after(() => u.stop());
  return { u, dir, seen, ran, urls, world };
}

test('which version is the newer one', () => {
  for (const [a, b] of [['0.14.0', '0.13.9'], ['0.10.0', '0.9.0'], ['1.0.0', '0.99.99'], ['1.2.10', '1.2.9']] as const) assert.ok(newer(a, b) && !newer(b, a), `${a} ${b}`);
  assert.ok(!newer('1.2.3', '1.2.3'));
});

test('a new version is fetched, waits for a calm moment, and is installed by itself', async () => {
  const { u, dir, ran, urls, world } = make();
  world.calm = false;
  u.start();
  await u.check();
  assert.deepEqual(urls, ['https://github.com/someone/glyphs/releases/latest/download/latest.json', 'https://github.com/someone/glyphs/releases/latest/download/Glyphs.exe']);
  assert.equal(u.state.status, 'ready');
  await new Promise((r) => setTimeout(r, 60));
  assert.equal(ran.length, 0, 'not while Glyphs is in use');
  world.calm = true;
  await until(() => ran.length === 1);
  assert.deepEqual(ran, [{ file: join(dir, 'Glyphs-Setup-1.3.0.exe'), shown: false }]);
  assert.ok(readFileSync(ran[0]!.file).equals(setup));
  assert.equal(u.state.status, 'installing');

  // The next start is the new version, and clears up.
  make({ dir, version: '1.3.0' });
  assert.deepEqual(readdirSync(dir), []);
});

test('it looks every few minutes, and when the user comes back to it', async () => {
  const idle = { version: '1.2.9', size: 5000, sha256 };
  const often = make({ first: 5, every: 20 }, idle);
  often.u.start();
  await until(() => often.urls.length > 2);
  often.u.stop();
  const { u, urls } = make({}, idle);
  u.look();
  assert.equal(urls.length, 0, 'not before it has started');
  u.start();
  u.look();
  await until(() => u.state.checked > 0);
  u.look();
  assert.equal(urls.length, 1, 'but not each time the panel comes');
});

test('a panel that was on the screen is there again afterwards', async () => {
  const { u, ran } = make({ visible: () => true });
  u.start();
  await u.check();
  await until(() => ran.length === 1);
  assert.equal(ran[0]!.shown, true);
});

test('a download that fails is not begun anew every few minutes, unless the user asks', async () => {
  const { u, urls } = make({}, undefined, Buffer.alloc(5000, 8));
  await u.check();
  await u.check();
  assert.equal(urls.filter((x) => x.endsWith('.exe')).length, 1);
  assert.match(u.state.error, /not the file it should be/, 'and what went wrong can still be read');
  await u.install();
  assert.equal(urls.filter((x) => x.endsWith('.exe')).length, 2);
});

test('a press while it is looking is not lost, and is not done twice', async () => {
  const manual = make();
  manual.world.auto = false;
  manual.u.start();
  await manual.u.check();
  const looking = manual.u.check();
  void manual.u.install();
  await looking;
  await until(() => manual.ran.length === 1);

  const { u, ran, world } = make();
  world.calm = false;
  u.start();
  await u.check();
  assert.equal(u.state.status, 'ready');
  const again = u.check();
  void u.install();
  await again;
  await new Promise((r) => setTimeout(r, 60));
  assert.deepEqual([u.state.status, ran.length], ['installing', 1]);
});

test('the uninstaller is opened, and without it the list of apps in Windows', async () => {
  let instead = 0, forward = 0;
  const f = (): void => { forward++; };
  openRemover(process.execPath, () => { instead++; }, f)();
  await new Promise((r) => setTimeout(r, 100));
  assert.deepEqual([instead, forward], [0, 1]);
  openRemover(join(temp, 'gone.exe'), () => { instead++; }, f)();
  await until(() => instead === 1);
});

test('nothing newer, nothing published, nonsense, no connection', async () => {
  const { u, world, ran } = make({}, { version: '1.2.9', size: 5000, sha256 });
  await u.check();
  assert.equal(u.state.status, 'idle');
  assert.ok(u.state.checked > 0);
  for (const [published, says] of [[null, /published yet/], ['<html>', /not a version/], [{ version: '9.9.9', size: 5000, sha256: 'x' }, /not a version/], [{ version: '9.9.9/../..', size: 5000, sha256 }, /not a version/]] as const) {
    world.published = published;
    await u.check();
    assert.equal(u.state.error, '', 'unasked, it does not bother anybody');
    await u.check(true);
    assert.match(u.state.error, says);
    assert.equal(u.state.status, 'idle');
    world.published = { version: '1.2.0', size: 5000, sha256 };
    await u.check();
    assert.equal(u.state.error, '');
  }
  world.online = false;
  await u.check(true);
  assert.match(u.state.error, /connection/);
  assert.equal(ran.length, 0);
});

test('an installer that is not the published one is never run', async () => {
  const { u, dir, ran } = make({}, undefined, Buffer.alloc(5000, 8));
  u.start();
  await u.check();
  assert.equal(u.state.status, 'found');
  assert.match(u.state.error, /not the file it should be/);
  await new Promise((r) => setTimeout(r, 40));
  assert.equal(ran.length, 0);
  assert.deepEqual(readdirSync(dir), []);
});

test('switched off, it only says so, and the button does the rest once no task is running', async () => {
  const { u, ran, urls, world } = make();
  world.auto = false;
  world.calm = false;
  world.free = false;
  u.start();
  await u.check();
  assert.deepEqual([u.state.status, u.state.next, urls.length], ['found', '1.3.0', 1]);
  await u.install();
  assert.equal(u.state.status, 'ready');
  assert.equal(ran.length, 0, 'a task goes first');
  world.free = true;
  await until(() => ran.length === 1);
  assert.equal(ran[0]!.shown, true);
});

test('switched on later, it goes on with what it had found', async () => {
  const { u, world } = make();
  world.auto = false;
  await u.check();
  world.auto = true;
  await u.changed();
  assert.equal(u.state.status, 'ready');
});

test('what does not work by itself is left to the button', async () => {
  const dir = join(temp, 'twice');
  mkdirSync(dir);
  let runs = 0;
  const run: UpdaterOptions['run'] = async (_f, { log }) => { runs++; writeFileSync(log, '\uFEFFThere is not enough room.\r\n\r\nstack'); throw new Error('1'); };
  const a = make({ dir, run });
  a.u.start();
  await a.u.check();
  await until(() => a.u.state.error !== '');
  assert.deepEqual([a.u.state.status, a.u.state.error, runs], ['ready', 'There is not enough room.', 1]);
  await a.u.check();
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(runs, 1, 'not over and over');
  await a.u.install();
  assert.equal(runs, 2);
  a.u.stop();

  // Closed by the installer, but the old version came back
  const b = make({ dir });
  assert.equal(b.u.state.error, 'There is not enough room.');
  b.u.start();
  await b.u.check();
  assert.deepEqual([b.u.state.status, b.u.state.error, b.urls.length], ['found', 'There is not enough room.', 1]);
  void b.u.install(); // from here on the installer has it
  await until(() => b.ran.length === 1);
  assert.ok(existsSync(join(dir, 'pending.json')));

  // A version after that one is tried again.
  const c = make({ dir }, { version: '1.4.0', size: setup.length, sha256 });
  c.u.start();
  await c.u.check();
  await until(() => c.ran.length === 1);
});

test('without a place to look it does nothing at all', async () => {
  const { u, urls } = make({ repo: '' });
  u.start();
  await u.check(true);
  await u.install();
  assert.deepEqual([u.state.status, urls.length], ['off', 0]);
});

test('on a Mac or Linux it takes the file for that computer, and by hand where a password is needed', async () => {
  const files = { 'mac-arm64': { name: 'Glyphs-mac-arm64.zip', size: setup.length, sha256 }, 'linux-x64-deb': { name: 'Glyphs-linux-x64.deb', size: setup.length, sha256 } };
  const release = { version: '1.3.0', size: 9, sha256: 'f'.repeat(64), files };
  const mac = make({ file: 'mac-arm64' }, release);
  mac.u.start();
  await mac.u.check();
  assert.equal(mac.urls[1], 'https://github.com/someone/glyphs/releases/latest/download/Glyphs-mac-arm64.zip');
  await until(() => mac.ran.length === 1);
  const deb = make({ file: 'linux-x64-deb', byHand: true }, release);
  deb.u.start();
  await deb.u.check();
  assert.deepEqual([deb.u.state.status, deb.u.state.byHand, deb.urls.length], ['found', true, 1]);
  void deb.u.install();
  await until(() => deb.ran.length === 1);
  // It came out for the others only.
  const none = make({ file: 'linux-x64-appimage' }, release);
  await none.u.check();
  assert.equal(none.u.state.status, 'idle');
  // Nobody gets it to fetch something else.
  const odd = make({ file: 'mac-arm64' }, { ...release, files: { 'mac-arm64': { ...files['mac-arm64'], name: '../../other/x.zip' } } });
  await odd.u.check(true);
  assert.match(odd.u.state.error, /not a version of Glyphs/);
});
