/**
 * The agent's cursor and its drawings in Rust: node test/ci/over.mjs <program> <pictures|real>
 * "pictures" draws moments of them into files, on any system. "real" shows them on Windows and looks at the screen.
 */
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';

const [program, what] = process.argv.slice(2), wait = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync('shots', { recursive: true });
const on = { id: 1, x: 0, y: 0, width: 1280, height: 720, scale: 1 }, ink = '#8b3dff';
const style = { t: 'style', ink, still: false }, working = { t: 'mode', mode: 'working' };
const fly = (x, y, ms, label) => ({ t: 'cursor', x, y, ms, label, on });
const lesson = { t: 'draw', replace: true, on, shapes: [
  { kind: 'box', x: 200, y: 120, width: 360, height: 40, label: 'Who it goes to' },
  { kind: 'circle', x: 860, y: 420, rx: 90, ry: 36, label: 'Press this when you are ready, but only after you have read it all again' },
  { kind: 'arrow', x1: 300, y1: 560, x2: 560, y2: 420, label: 'From here' },
  { kind: 'text', x: 60, y: 640, text: 'Just a note' },
] };

if (what === 'pictures') {
  const start = [[0, style], [0, working], [0, fly(300, 560, 0, 'Looking')]];
  for (const [name, events, at] of [
    ['over-flies', [...start, [0.5, fly(900, 200, 500, 'Press Send message')]], 0.8],
    ['over-draws', [...start, [0.3, lesson]], 0.62],
    ['over-drawn', [...start, [0.3, lesson], [1.6, { t: 'press', x: 300, y: 560, count: 2, on }]], 1.75],
    ['over-asks', [...start, [0.2, fly(1240, 690, 300, 'Send the message to Pat')], [0.6, { t: 'typing', text: 'Dear Pat' }], [0.6, { t: 'mode', mode: 'asking' }], [0.6, { t: 'target', rect: { x: 700, y: 300, width: 160, height: 40 }, on }]], 1.22],
  ]) {
    writeFileSync(`shots/${name}.json`, JSON.stringify(events));
    console.log(name, execFileSync(program, ['drawn', `shots/${name}.json`, `shots/${name}.png`, '1280', '720', String(at)], { encoding: 'utf8' }).trim());
  }
} else {
  const ps = (script) => execFileSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim();
  const p = spawn(program, ['draw'], { stdio: ['pipe', 'pipe', 'inherit'] }), waiting = new Map(), results = [];
  let id = 0, ready;
  const isReady = new Promise((r) => { ready = r; });
  createInterface({ input: p.stdout }).on('line', (l) => { const m = JSON.parse(l); if (m.id) waiting.get(m.id)?.(m); else ready(); });
  const ask = (t, o) => new Promise((r) => { waiting.set(++id, (m) => { if (m.error) console.log('BAD  it said', m.error); r(m.value); }); p.stdin.write(`${JSON.stringify({ ...o, id, t })}\n`); });
  const tell = (event) => ask('over', { event });
  const check = (name, ok, more = '') => { results.push(ok); console.log(ok ? 'ok  ' : 'BAD ', name, JSON.stringify(more)); };
  /** Colours of places on the screen, and whose window a click there would reach. */
  const look = (places, name) => JSON.parse(ps(`Add-Type -A System.Drawing; Add-Type -Name M -Namespace U -MemberDefinition '[StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; } [DllImport("user32.dll")] public static extern System.IntPtr WindowFromPoint(P p); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr w, out uint p);';
    $b=New-Object Drawing.Bitmap 1280,720; [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size); ${name ? `$s=New-Object Drawing.Bitmap $b,1000,562; $k=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|?{$_.MimeType -eq 'image/jpeg'}; $e=New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0]=New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality),([long]45); $s.Save("$PWD\\shots\\${name}.jpg",$k,$e);` : ''}
    $r=foreach($at in ${places.map((a) => `@(${a})`).join(',')},$null){ if($at){ $c=$b.GetPixel($at[0],$at[1]); $q=New-Object U.M+P; $q.x=$at[0]; $q.y=$at[1]; $o=[uint32]0; [void][U.M]::GetWindowThreadProcessId([U.M]::WindowFromPoint($q),[ref]$o); ,@([int]$c.R,[int]$c.G,[int]$c.B,[int]($o -eq ${p.pid})) } }; ConvertTo-Json -Compress -InputObject @($r)`));
  /** The cursor gets lighter towards one side. */
  const purple = ([r, g, b]) => r > 0x73 && r < 0xb8 && g > 0x25 && g < 0x80 && b > 220;
  const use = () => ps(`$c=(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter 'IDProcess=${p.pid}'); $q=Get-Process -Id ${p.pid}; '{0:N1} MB in memory, {1:N2} s of processor' -f ($c.WorkingSetPrivate/1MB),$q.CPU`);
  await isReady;
  console.log('just started:', use());
  check('it can be kept out of pictures', await ask('protect', { on: true }) === true);
  for (const e of [style, working, fly(300, 300, 0, 'Looking'), lesson]) await tell(e);
  await wait(2000);
  // The upper edge of the box, a corner mark, and the middle of the cursor.
  const places = [[380, 115], [10, 40], [309, 309]];
  const hidden = look(places, 'over-hidden');
  check('and then it is in none', !hidden.some(purple), hidden);
  check('it can be let into pictures again', await ask('protect', { on: false }) === true);
  await wait(300);
  const seen = look(places, 'over-real');
  check('the box, the marks and the cursor are there', seen.every(purple), seen);
  check('clicks go through all of it', seen.every((s) => s[3] === 0), seen);
  console.log('with drawings:', use());
  const cpu = () => Number(ps(`(Get-Process -Id ${p.pid}).CPU`));
  const before = cpu();
  await wait(5000);
  check('at rest it does nothing', cpu() - before < 0.05, cpu() - before);
  await tell({ t: 'clear' });
  const moving = cpu();
  for (let i = 0; i < 10; i++) { await tell(fly(i % 2 ? 200 : 1100, 200 + i * 40, 450, `Step ${i}`)); await tell({ t: 'press', x: 640, y: 360, count: 1, on }); await wait(500); }
  console.log('five seconds of flying:', (cpu() - moving).toFixed(2), 's of processor,', use());
  await wait(700);
  const [end, box] = look([[209, 569], [380, 115]]);
  check('it has arrived', purple(end), end);
  check('the drawings are gone', !purple(box), box);
  await tell({ t: 'mode', mode: 'off' });
  await wait(900);
  const off = look([[209, 569], [10, 40]]);
  check('at the end nothing is left', !off.some(purple), off);
  const ended = new Promise((r) => p.once('exit', r));
  p.stdin.end();
  check('it ends with the app', await Promise.race([ended, wait(3000).then(() => 'still there')]) === 0);
  p.kill();
  if (results.includes(false)) process.exit(1);
  console.log('ALL GOOD');
}
