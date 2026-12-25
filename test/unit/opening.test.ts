import assert from 'node:assert/strict';
import { test } from 'node:test';
import { apply, learn, readLesson } from '../../src/services/agent/lessons.ts';
import { AppLauncher, matchApp, type LauncherDeps } from '../../src/services/apps/launcher.ts';
import { readAddress, shows, siteIn } from '../../src/services/apps/places.ts';
import { findSearchBar } from '../../src/services/apps/searchbar.ts';
import type { WindowInfo } from '../../src/services/input/driver.ts';

const APPS = ['Google Chrome', 'Firefox', 'Notepad', 'Notepad++', 'Spotify', 'Discord', 'Settings', 'File Explorer', 'Visual Studio Code', 'Calculator', 'Uninstall Spotify', 'Docs Viewer'];
const win = (name: string, app: string, title = name, id = name): WindowInfo =>
  ({ id, title, app, name, pid: 1, bounds: { x: 0, y: 0, width: 800, height: 600 }, focused: false, minimized: false, protected: false });

function rig(over: Partial<LauncherDeps> = {}) {
  const did: string[] = [];
  const launcher = new AppLauncher({
    platform: 'win32', sleep: async () => {},
    windows: async () => [win('Notes', 'notes.exe')], focus: async (id) => { did.push(`focus ${id}`); return true; },
    openUrl: async (url) => { did.push(url); }, openFolder: async (f) => { did.push(`folder ${f}`); },
    installed: async () => APPS.map((name) => ({ name, id: name.replace(/ /g, '') })),
    start: (_exe, args) => { did.push(args.at(-1)!); },
    ...over,
  });
  /** What a request opens, and what it leaves for the model. */
  const ask = async (request: string, here: string | null = null): Promise<string[]> => {
    did.length = 0;
    const plan = await launcher.plan(request, here);
    for (const t of plan?.things ?? []) {
      await t.open();
      if (t.seek) did.push(`${t.seek.anew ? 'anew' : 'seek'} ${t.seek.site}: ${t.seek.what}`);
    }
    return plan ? [...did, ...(plan.rest ? [`> ${plan.rest}`] : [])] : ['> all'];
  };
  return { launcher, did, ask };
}

const DOCS = 'https://docs.google.com/document/', GMAIL = 'https://mail.google.com/', TUBE = 'https://www.youtube.com/';
const app = (name: string): string => `shell:AppsFolder\\${name}`;

test('opening: names of websites, apps, settings and folders are understood without a model', async () => {
  const { ask } = rig();
  const cases: [string, ...string[]][] = [
    ['open google docs in my browser', DOCS],
    ['Open Google Docs in my browser.', DOCS],
    ['hey glyphs, can you please open up google docs in a new tab for me?', DOCS],
    ['go to google docs', DOCS], ['pull up my google docs', DOCS], ['take me to the google docs website', DOCS],
    ['open gmail and youtube', GMAIL, TUBE], ['open gmail, youtube and spotify', GMAIL, TUBE, app('Spotify')],
    ['open spotify', app('Spotify')], ['open spotify in my browser', 'https://open.spotify.com/'],
    ['open chrome', app('GoogleChrome')], ['launch notepad', app('Notepad')], ['open the calculator app', app('Calculator')],
    ['open settings', app('Settings')], ['open bluetooth settings', 'ms-settings:bluetooth'], ['open the date and time settings', 'ms-settings:dateandtime'],
    ['open windows update', 'ms-settings:windowsupdate'], ['open my downloads', 'folder downloads'], ['open the pictures folder', 'folder pictures'],
    ['open youtube.com', 'https://youtube.com/'], ['go to example dot org', 'https://example.org/'], ['open https://example.com/a?b=1', 'https://example.com/a?b=1'],
    ['create a new google doc', 'https://docs.google.com/document/create'], ['make me a google spreadsheet', 'https://docs.google.com/spreadsheets/create'],
    ['open the browser', 'https://www.google.com/'],
  ];
  for (const [said, ...want] of cases) assert.deepEqual(await ask(said), want, said);
});

test('opening: websites are searched with their own search bar, the web by its address', async () => {
  const { ask } = rig();
  const google = 'https://www.google.com/search?q=';
  const cases: [string, ...string[]][] = [
    ['search youtube for funny cats', TUBE, 'seek YouTube: funny cats'], ['look up funny cats on youtube', TUBE, 'seek YouTube: funny cats'],
    ['open youtube and search for cats and dogs', TUBE, 'seek YouTube: cats and dogs'],
    ['open youtube, search for cats and play the first one', TUBE, 'seek YouTube: cats', '> play the first one'],
    ['search amazon for a red lamp in chrome', 'https://www.amazon.com/', 'anew Amazon: a red lamp'],
    ['find running shoes on nike.com', 'https://nike.com', 'seek nike.com: running shoes'], ['open nike.com and search for socks', 'https://nike.com', 'seek nike.com: socks'],
    ['google the weather in paris', `${google}the%20weather%20in%20paris`], ['look up how tall is everest', `${google}how%20tall%20is%20everest`],
    ['open my browser and search for red shoes', `${google}red%20shoes`],
    ['open the crunchy taco website', `${google}crunchy%20taco`],
  ];
  for (const [said, ...want] of cases) assert.deepEqual(await ask(said), want, said);
});

test('opening: "search for" means the website in front, and nothing else does', async () => {
  const { ask } = rig();
  assert.deepEqual(await ask('search for funny cats', 'YouTube'), [TUBE, 'seek YouTube: funny cats']);
  for (const said of ['search for the word banana', 'search for errors on this page', 'search for cats in this video and tell me about it', 'find the settings']) assert.deepEqual(await ask(said, 'YouTube'), ['> all'], said);
  assert.deepEqual(await ask('look up how tall is everest', 'YouTube'), ['https://www.google.com/search?q=how%20tall%20is%20everest']);
  assert.deepEqual(await ask('search for funny cats'), ['> all']);
});

test('which website a window shows is read from its title', () => {
  const cases: [string, string | null][] = [
    ['YouTube - Google Chrome', 'YouTube'], ['(3) cats - YouTube - Google Chrome', 'YouTube'], ['cats - YouTube and 3 more pages - Personal - Microsoft\u200b Edge', 'YouTube'],
    ['YouTube - Google Docs - Google Chrome', 'Google Docs'], ['Amazon.com : red lamp - Google Chrome', 'Amazon'], ['Home / X - Google Chrome', 'X'], ['red lamp | eBay — Mozilla Firefox', 'eBay'],
    ['cats - Google Search - Google Chrome', 'Google'], ['New Tab - Google Chrome', null], ['How YouTube works, and why - Google Chrome', null], ['notes.txt - Notepad', null],
  ];
  for (const [title, want] of cases) assert.equal(siteIn(title), want, title);
  assert.ok(shows('Wikipedia - Google Chrome', 'Wikipedia') && shows('Amazon.com. Spend less. Smile more. - Google Chrome', 'Amazon') && shows('Nike. Just Do It - Google Chrome', 'nike.com'));
  assert.ok(!shows('New Tab - Google Chrome', 'YouTube') && !shows('Untitled - Google Chrome', 'Google Maps'));
});

test('the search bar of a page is found, and the one of the browser never', () => {
  const at = (role: string, name: string, y: number, over = {}) => ({ role, name, bounds: { x: 100, y, width: 300, height: 30 }, enabled: true, focused: false, secret: false, ...over });
  const chrome = at('textbox', 'Address and search bar', 50), tabs = at('button', 'Search tabs', 5), field = at('combobox', 'Search', 120), voice = at('button', 'Search with your voice', 110);
  assert.equal(findSearchBar([chrome, tabs, voice, field])?.on, field);
  assert.equal(findSearchBar([chrome, tabs, voice]), null);
  assert.equal(findSearchBar([at('textbox', 'Search or enter web address', 50), at('textbox', 'Search with Google or enter address', 50)]), null);
  assert.equal(findSearchBar([at('textbox', 'Search in this document', 90), at('textbox', 'Add a comment', 200), at('textbox', 'Search', 90, { secret: true })]), null);
  const button = at('button', 'Search or jump to…', 90);
  // As Windows lists them on Amazon and eBay: the list of departments sits beside the bar and is a combo box, too.
  const amazon = at('textbox', 'Search Amazon', 90);
  assert.equal(findSearchBar([chrome, at('combobox', 'Search in', 90), at('combobox', 'Select a category for search', 90), amazon])?.on, amazon);
  assert.deepEqual([findSearchBar([chrome, button])?.button, findSearchBar([chrome, button], true)], [true, null]);
  assert.equal(findSearchBar([at('textbox', 'What do you want to play?', 90)])?.button, false);
});

test('opening: what is left goes to the model, and whatever is not certain goes to it whole', async () => {
  const { ask } = rig();
  assert.deepEqual(await ask('open google docs and write a poem about the sea'), [DOCS, '> write a poem about the sea']);
  assert.deepEqual(await ask('open notepad, then type hello and save it'), [app('Notepad'), '> type hello and save it']);
  for (const said of [
    'open the file menu', 'open the last email from dana', 'open the second tab', 'start a timer for five minutes', 'show me how to change my password',
    'close chrome', 'write a poem', 'what is on my screen?', 'search for the word banana', 'open notes.txt', 'open a new tab', 'go to the next page', 'open videos',
    'start the game and win it', 'run', 'open',
  ]) assert.deepEqual(await ask(said), ['> all'], said);
});

test('opening: a named browser that is not installed leaves the page to the usual one', async () => {
  assert.deepEqual(await rig({ platform: 'linux' as NodeJS.Platform }).ask('open gmail in safari'), [GMAIL]);
  const mac = rig({ platform: 'darwin', installed: async () => [{ name: 'Safari', id: '/Applications/Safari.app' }] });
  const started: string[][] = [];
  const own = rig({ platform: 'darwin', installed: async () => [{ name: 'Safari', id: '/Applications/Safari.app' }], start: (_e, a) => started.push(a) });
  await own.ask('open gmail in safari');
  assert.deepEqual(started, [['-a', 'Safari', GMAIL]]);
  assert.deepEqual(await mac.ask('open gmail in chrome'), [GMAIL]);
});

test('opening for the model: apps and plain addresses, but nothing that could carry words away', async () => {
  const r = rig();
  for (const [name, want] of [['google docs', DOCS], ['youtube.com', 'https://youtube.com/'], ['sound', 'ms-settings:sound'], ['ms-settings:colors', 'ms-settings:colors'], ['vs code', null], ['visual studio', app('VisualStudioCode')], ['chrome', app('GoogleChrome')]] as const) {
    r.did.length = 0;
    const o = await r.launcher.open(name);
    assert.deepEqual([o.ok, r.did[0] ?? null], [want !== null, want], name);
  }
  r.did.length = 0;
  for (const bad of ['https://evil.example/?secret=1234', 'https://evil.example/#1234', `https://evil.example/${'a'.repeat(120)}`]) assert.equal((await r.launcher.open(bad)).ok, false, bad);
  for (const bad of ['file:///C:/Windows', 'javascript:alert(1)', 'ms-settings:x?y=1', 'ms-settings:', 'ms-appinstaller:x', 'shell:startup', 'C:\\Windows\\System32\\cmd.exe']) assert.equal((await r.launcher.open(bad)).ok, false, bad);
  assert.deepEqual(r.did, []);
});

test('opening: a window that stays behind is brought to the front, any other is left alone', async () => {
  const editor = win('Editor', 'editor.exe'), old = win('Chrome', 'chrome.exe', 'News'), fresh = { ...old, title: 'Google Docs' };
  let opened = false;
  const behind = rig({ windows: async () => (opened ? [{ ...editor, title: 'changes all the time' }, fresh] : [editor, old]), openUrl: async () => { opened = true; } });
  await behind.ask('open google docs');
  assert.deepEqual(behind.did, ['focus Chrome']);
  opened = false;
  const front = rig({ windows: async () => (opened ? [fresh, editor] : [editor, old]), openUrl: async () => { opened = true; } });
  await front.ask('open google docs');
  assert.deepEqual(front.did, []);
  const there = rig({ windows: async () => [editor, win('Spotify', 'Spotify.exe')] });
  await there.ask('open spotify');
  assert.deepEqual(there.did, ['focus Spotify'], 'what is running is not started again');
});

test('addresses: web pages only, and no password inside', () => {
  assert.equal(readAddress('EXAMPLE.com/Path')?.href, 'https://example.com/Path');
  for (const no of ['notes.md', 'setup.exe', 'a b.com', 'user:pw@example.com', 'https://user:pw@example.com', 'ftp://example.com', 'example', '3.5', 'e.g.']) assert.equal(readAddress(no), null, no);
});

test('app names match the way people say them', () => {
  const apps = ['Google Chrome', 'Chrome Remote Desktop', 'Notepad', 'Notepad++', 'Uninstall Spotify', 'Spotify', 'Visual Studio Code'].map((name) => ({ name }));
  assert.equal(matchApp('chrome', apps)?.name, 'Google Chrome');
  assert.equal(matchApp('Notepad', apps)?.name, 'Notepad');
  assert.equal(matchApp('spotify', apps)?.name, 'Spotify');
  assert.equal(matchApp('vs code', apps), null);
  assert.equal(matchApp('visual studio code', apps)?.name, 'Visual Studio Code');
  assert.equal(matchApp('photoshop', apps), null);
});

// ---- Teaching ------------------------------------------------------------------------------

test('teaching: recognised the way people say it, and nothing else is', () => {
  const cases: [string, string, string][] = [
    ['When I say homework, open Google Classroom', 'homework', 'open Google Classroom'],
    ['when i say "music time" open spotify and play my liked songs.', 'music time', 'open spotify and play my liked songs'],
    ['whenever I ask for my docs, you should open google docs in my browser', 'my docs', 'open google docs in my browser'],
    ['if i say work open slack', 'work', 'open slack'],
    ['when I tell you to clean up then close every window', 'clean up', 'close every window'],
    ['remember that homework means open google classroom', 'homework', 'open google classroom'],
    ['from now on, always use Firefox', '', 'always use Firefox'],
    ['Remember: my school account is the second one', '', 'my school account is the second one'],
    ['never close my music', '', 'never close my music'],
  ];
  for (const [said, when, then] of cases) assert.deepEqual(readLesson(said), { when, then }, said);
  for (const no of ['open google docs', 'when does the store close?', 'write "when I say go, run" in the document', 'never mind', 'always', 'what does homework mean?', 'if it rains, open the weather app', 'when I get home tell me the news'])
    assert.equal(readLesson(no), null, no);
});

test('teaching: the same words replace the request, other lessons go along with it', () => {
  let all = learn([], { when: 'homework', then: 'open google classroom' });
  all = learn(all, { when: 'Homework!', then: 'open quizlet' });
  assert.equal(all.length, 1, 'the newest one counts');
  all = learn(all, { when: '', then: 'always use Firefox' });
  assert.deepEqual(apply('Homework, please', all), { text: 'open quizlet', taught: ['always use Firefox'] });
  assert.deepEqual(apply('show me my homework from monday', all), { text: 'show me my homework from monday', taught: ['When the user says "Homework", do this: open quizlet', 'always use Firefox'] });
  assert.deepEqual(apply('open spotify', all).taught, ['always use Firefox']);
  const many = Array.from({ length: 80 }, (_, i) => ({ when: '', then: `rule number ${i} ${'x'.repeat(150)}` })).reduce(learn, [] as ReturnType<typeof learn>);
  assert.equal(many.length, 60);
  assert.ok(apply('go', many).taught.join('').length <= 900 && apply('go', many).taught[0]!.startsWith('rule number 79'));
});
