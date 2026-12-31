/**
 * The settings in Rust: node test/ci/set.mjs <program> <pictures|real>
 * "pictures" draws them into files, on any system. "real" opens the window on Windows, and clicks and types there.
 */
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';

const [program, what] = process.argv.slice(2), wait = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync('shots', { recursive: true });
const settings = {
  ink: '#8b3dff', cursorInk: '', theme: 'system', motion: 'on', shortcut: 'CommandOrControl+Shift+Space', startup: true, autoUpdate: true, remember: true, maxSteps: 80,
  claude: { model: 'opus', effort: 'low' }, lessons: [{ when: 'homework', then: 'open Google Classroom' }, { when: '', then: 'use Firefox and never Edge' }],
  voice: { key: 'F2', wake: true, speak: 'answers', who: 'af_heart', microphone: '', language: 'en', noise: true, liveCaptions: false, rate: 1.05 },
  control: { cursorSpeed: 'natural', afterTakeover: 'wait', typingDelayMs: 6 }, capture: { display: 'auto', rate: 30, readControls: true },
  approvals: { send: 'ask', share: 'ask', delete: 'ask', system: 'allow' }, privacy: { hiddenApps: ['KeePass', 'Signal'], history: '7d', keepScreenshots: false, visibleInRecordings: false },
};
const efforts = ['low', 'medium', 'high', 'max'];
const state = {
  claude: { status: 'ready', plan: 'pro', model: 'opus', limited: '', models: [{ id: 'opus', name: 'Opus 5.6', efforts }, { id: 'sonnet', name: 'Sonnet 5.6', efforts }, { id: 'haiku', name: 'Haiku 5.5', efforts }, { id: 'opus-4-8', name: 'Opus 4.8', efforts, older: true }] },
  local: { status: 'ready', hears: true, done: 5e8, total: 5.04e8, error: '' }, speaker: { status: 'ready', done: 2.7e8, total: 2.7e8, error: '' },
  update: { status: 'ready', version: '0.24.0', next: '0.25.0', done: 0, total: 1, error: '', when: '3:40 PM', byHand: false }, installed: true,
};
const lists = {
  mics: [{ id: 'a', name: 'Microphone (USB Audio)' }], displays: [{ id: '1', label: 'Screen 1, 1920 × 1080', primary: true }, { id: '2', label: 'Screen 2, 2560 × 1440', primary: false }],
  timers: [{ id: '1', what: 'call Mom', when: 'today at 5:00 PM', task: false }], memory: [{ ask: 'play lofi on youtube', steps: ['open YouTube', 'search for lofi'], used: 1 }, { ask: 'open my homework', steps: ['open Google Classroom'], used: 2 }],
  permissions: [{ id: 'screen', title: 'See your screen', why: 'To know what is on it.', status: 'granted' }, { id: 'microphone', title: 'Use the microphone', why: 'Only while you talk to it.', status: 'denied' }],
};
const absent = { ...state, claude: { status: 'installing', done: 4.1e7, total: 2.3e8, models: [], error: '' }, local: { status: 'absent', done: 0, total: 5.04e8, error: 'The connection broke off.' }, update: { ...state.update, status: 'loading', done: 4e7, total: 1.2e8 } };

if (what === 'pictures') {
  writeFileSync('shots/set.json', JSON.stringify({ settings, state, lists }));
  writeFileSync('shots/set-absent.json', JSON.stringify({ settings, state: absent, lists }));
  for (const [name, facts, look, ...use] of [
    ['set-model', 'set', 'light', 'model', 'Account', 'Model'],
    ['set-memory', 'set', 'dark', 'memory'],
    ['set-timers', 'set', 'light', 'timers'],
    ['set-voice', 'set', 'light', 'voice', 'More', 'Hold to talk'],
    ['set-control', 'set', 'dark', 'control', 'Ask me before', 'Cursor speed'],
    ['set-privacy', 'set', 'light', 'permissions'],
    ['set-app', 'set', 'dark', 'ink', 'Cursor colour'],
    ['set-new', 'set-absent', 'light', 'model'],
    ['set-voice-new', 'set-absent', 'dark', 'voice'],
  ]) console.log(name, execFileSync(program, ['set', `shots/${facts}.json`, `shots/${name}.png`, '1', look, ...use], { encoding: 'utf8' }).trim());
} else {
  const start = Date.now();
  const ps = (script) => execFileSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim();
  const p = spawn(program, ['settings', process.execPath], { stdio: ['pipe', 'pipe', 'inherit'] }), waiting = new Map(), said = [], results = [];
  let id = 0, ready;
  const isReady = new Promise((r) => { ready = r; });
  createInterface({ input: p.stdout }).on('line', (l) => {
    const m = JSON.parse(l);
    if (m.id) waiting.get(m.id)?.(m);
    else if (m.t === 'ready') ready();
    else said.push(m);
  });
  const ask = (t, o = {}) => new Promise((r) => { waiting.set(++id, (m) => { if (m.error) console.log('BAD  it said', m.error); r(m.value); }); p.stdin.write(`${JSON.stringify({ ...o, id, t })}\n`); });
  const test = (act, about = '') => ask('test', { do: act, what: about });
  const check = (name, ok, more = '') => { results.push(ok); console.log(ok ? 'ok  ' : 'BAD ', name, JSON.stringify(more)); };
  /** A machine without a graphics card may still be drawing. The order of the parts does not matter. */
  const plain = (v) => JSON.stringify(v, (_, x) => (x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort()) : x));
  const has = async (what, ...args) => {
    for (let i = 0; i < 40; i++, await wait(50)) if (said.some((m) => m.what === what && plain(m.with) === plain(args))) return true;
    return false;
  };
  const photo = (name, x, y, w, h) => ps(`Add-Type -A System.Drawing; $b=New-Object Drawing.Bitmap ${w},${h}; [Drawing.Graphics]::FromImage($b).CopyFromScreen(${x},${y},0,0,$b.Size); $k=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|?{$_.MimeType -eq 'image/jpeg'}; $e=New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0]=New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality),([long]55); $b.Save("$PWD\\shots\\${name}.jpg",$k,$e)`);
  /** Real clicks and keys, all in one go: x,y clicks there, "wheel" turns, everything else is typed. */
  const hands = (...acts) => ps(`Add-Type -A System.Windows.Forms; Add-Type -Name M -Namespace U -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,int d,int e); [DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr w, out uint p);'; [void][U.M]::SetProcessDPIAware();
    ${acts.map((a) => (Array.isArray(a) ? `[void][U.M]::SetCursorPos(${a}); Start-Sleep -m 120; [U.M]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; [U.M]::mouse_event(4,0,0,0,0);` : a === 'wheel' ? '[U.M]::mouse_event(0x800,0,0,-360,0);' : `[Windows.Forms.SendKeys]::SendWait('${a}');`)).join(' Start-Sleep -m 250; ')} Start-Sleep -m 400;
    $o=[uint32]0; [void][U.M]::GetWindowThreadProcessId([U.M]::GetForegroundWindow(),[ref]$o); $o`);
  const middle = async (name) => { const [x, y, w, h] = await test('at', name); return [x + (w >> 1), y + (h >> 1)]; };
  const use = () => ps(`$c=(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter 'IDProcess=${p.pid}'); '{0:N1} MB in memory, {1:N2} s of processor' -f ($c.WorkingSetPrivate/1MB),(Get-Process -Id ${p.pid}).CPU`);
  const cpu = () => Number(ps(`(Get-Process -Id ${p.pid}).CPU`));

  await isReady;
  await ask('look', { dark: false, solid: false, still: false });
  await ask('set', { settings, state, lists });
  await ask('go', { section: 'memory' });
  await ask('front');
  console.log('open after', Date.now() - start, 'ms');
  await wait(1200);
  check('it goes where it was told to', await test('section') === 'privacy');
  const [x, y] = await test('at', 'Claude');
  photo('set-real', x - 40, y - 60, 680, 780);
  console.log(use());
  await ask('go', { section: 'privacy' });
  await wait(700);
  const front = Number(hands(await middle('Black out these apps'), '{END}', '{,} Notes', '{ENTER}'));
  check('it has the keyboard', front === p.pid, front);
  check('a name is written with mouse and keyboard', await has('settings:set', { privacy: { hiddenApps: ['KeePass', 'Signal', 'Notes'] } }), said);
  await ask('go', { section: 'voice' });
  await wait(700);
  hands(await middle('Hold to talk'), '{F8}');
  check('a key is taken', await has('settings:set', { voice: { key: 'F8' } }), said.slice(-2));
  hands(await middle('Speak aloud'), '{DOWN}', '{ENTER}');
  check('something is chosen from a list', await has('settings:set', { voice: { speak: 'everything' } }), said.slice(-2));
  await wait(400);
  hands(await middle('Reduce background noise').catch(() => [x + 300, y + 300]), 'wheel');
  await wait(600);
  check('the wheel moves it on', ['voice', 'control'].includes(await test('section')), await test('section'));
  await wait(1500);
  const before = cpu();
  await wait(5000);
  check('at rest it does nothing', cpu() - before < 0.05, cpu() - before);
  // The second of the three buttons in the corner.
  const corner = async () => { const [cx, cy] = await test('at', 'Claude'); return [cx - 26, cy - 46]; };
  const [left, top] = await corner();
  hands([left + 640 - 69, top + 16]);
  await wait(900);
  const [large] = await corner();
  check('it fills the screen', large <= 0 && left > 0, [left, large]);
  photo('set-large', 0, 0, 1280, 720);
  await test('close');
  await wait(500);
  check('it says that it was closed', said.at(-1)?.t === 'closed', said.at(-1));
  const ended = new Promise((r) => p.once('exit', r));
  p.stdin.end();
  check('it ends with the app', await Promise.race([ended, wait(3000).then(() => 'still there')]) === 0);
  p.kill();
  if (results.includes(false)) process.exit(1);
  console.log('ALL GOOD');
}
