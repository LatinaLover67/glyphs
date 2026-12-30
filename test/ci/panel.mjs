/**
 * The panel in Rust. Draws every moment of it (any system), or runs it for real (Windows): node test/ci/panel.mjs <program> <pictures|real>
 */
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { states } from '../../rust/panel/tests/states.mjs';

const [program, what] = process.argv.slice(2), wait = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync('shots', { recursive: true });

if (what === 'pictures') {
  for (const [name, s] of Object.entries(states)) {
    writeFileSync(`shots/${name}.json`, JSON.stringify(s));
    for (const look of ['light', 'dark']) {
      console.log(name, look, execFileSync(program, ['picture', `shots/${name}.json`, `shots/${name}-${look}.png`, '1.25', look, '#8b3dff', '1.6'], { encoding: 'utf8' }).trim());
    }
  }
} else {
  const ps = (script) => execFileSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim();
  const p = spawn(program, [], { stdio: ['pipe', 'pipe', 'inherit'] });
  const said = [];
  createInterface({ input: p.stdout }).on('line', (l) => said.push(JSON.parse(l)));
  p.on('exit', (code) => { console.log('ended with', code); });
  const tell = (o) => p.stdin.write(`${JSON.stringify(o)}\n`);
  const use = () => ps(`$c=(Get-Counter '\\Process(glyphs-panel)\\Working Set - Private').CounterSamples[0].CookedValue/1MB; $q=Get-Process glyphs-panel; '{0:N1} MB of its own, {1:N1} MB private, {2:N2} s of processor' -f $c,($q.PrivateMemorySize64/1MB),$q.CPU`);
  const shot = (name) => ps(`Add-Type -A System.Windows.Forms,System.Drawing; $b=New-Object Drawing.Bitmap 1920,1080; [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size); $c=$b.Clone((New-Object Drawing.Rectangle 660,330,600,720),$b.PixelFormat); $c.Save("$PWD\\shots\\${name}.png")`);
  const hand = 'Add-Type -Name M -Namespace U -MemberDefinition \'[DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,uint d,System.IntPtr e);\'; Add-Type -A System.Windows.Forms;';
  const click = async (x, y) => { ps(`${hand} [U.M]::SetCursorPos(${x},${y}); Start-Sleep -m 200; [U.M]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; [U.M]::mouse_event(4,0,0,0,0); Start-Sleep -m 300`); await wait(120); };
  const heard = async (what, ms = 4000) => {
    for (const end = Date.now() + ms; Date.now() < end; await wait(30)) {
      const i = said.findIndex((s) => s.do === what && !s.seen);
      if (i >= 0) return said[i].seen = true, said[i].with;
    }
    return null;
  };
  /** Asks the panel itself: where something is, what it says, or to press something. */
  const ask = async (...test) => { tell({ test }); return (await heard('test'))?.[0]; };
  const middle = async (label) => { const [x, y, w, h] = await ask('where', label); return [Math.round(x + w / 2), Math.round(y + h / 2)]; };
  const keys = async (k) => { ps(`${hand} [Windows.Forms.SendKeys]::SendWait('${k}'); Start-Sleep -m 300`); await wait(120); };
  const results = [];
  const check = (name, ok, more = '') => { results.push(ok); console.log(ok ? 'ok  ' : 'BAD ', name, ok ? '' : JSON.stringify(more)); };
  const got = (d, w) => said.some((s) => s.do === d && JSON.stringify(s.with) === JSON.stringify(w));
  const at = () => said.findLast((s) => s.do === 'at')?.with;

  console.log('ready', await heard('ready'));
  tell({ look: { dark: false, ink: '#8b3dff', key: 'F2' }, state: states.rest, shown: true });
  await wait(1500);
  shot('real-rest');
  console.log('at rest:', use(), at());
  await wait(3000);
  console.log('three seconds later:', use());
  await click(...await middle('Settings'));
  check('a click on the gear', got('settings:open', []));
  const [ex, ey, ew, eh] = await ask('field');
  await click(ex + ew / 2, ey + eh / 2);
  check('a click gives the field the keyboard', got('panel:typing', [true]) && at()[1] === true, at());
  await keys('Open YouTubr{BACKSPACE}e');
  shot('real-typed');
  check('writing is told', got('panel:writing', []));
  await keys('{ENTER}');
  check('Enter sends it', got('agent:send', ['Open YouTube']), said.slice(-4));
  tell({ state: states.works });
  await wait(1500);
  shot('real-works');
  console.log('working:', use());
  await wait(3000);
  console.log('three seconds later:', use());

  tell({ state: states.list, focus: true });
  await wait(600);
  await click(...await middle('Model'));
  await wait(400);
  shot('real-list');
  check('the list is told as a place of its own', at()[0].length === 2, at());
  await keys('{DOWN}{ENTER}');
  check('the arrow keys choose a model', got('settings:set', [{ claude: { model: 'haiku' } }]));
  await wait(300);
  await click(...await middle('Model'));
  await wait(400);
  await click(...await middle('Sonnet 5.6'));
  check('a click chooses a model', got('settings:set', [{ claude: { model: 'sonnet' } }]));

  writeFileSync('shots/A note.txt', 'Milk and bread');
  ps("Set-Clipboard -Path 'shots/A note.txt'");
  tell({ focus: true });
  await wait(200);
  await keys('^v');
  check('a file is pasted', JSON.stringify(await heard('files:raw')) === JSON.stringify(['A note.txt', 'here', Buffer.from('Milk and bread').toString('base64')]) && (await heard('files:end'))?.[0] === 1, said.slice(-3));
  ps(`Add-Type -A System.Windows.Forms,System.Drawing; $b=New-Object Drawing.Bitmap 40,30; [Windows.Forms.Clipboard]::SetImage($b)`);
  await keys('^v');
  const image = await heard('files:raw');
  check('a picture is pasted', /^Picture\.(png|bmp)$/.test(image?.[0]) && image[2].length > 100, image?.slice(0, 2));
  ps("Set-Clipboard 'two words'");
  await keys('^v');
  check('text is pasted', (await ask('seen')).typed === 'two words', await ask('seen'));
  await keys('^z');
  check('and taken back', (await ask('seen')).typed === '');

  const [[x, y]] = at()[0];
  ps(`${hand} [U.M]::SetCursorPos(${ex + 60},${ey + 20}); Start-Sleep -m 150; [U.M]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; for($i=1;$i -le 10;$i++){ [U.M]::SetCursorPos(${ex + 60}-30*$i,${ey + 20}-20*$i); Start-Sleep -m 20 }; [U.M]::mouse_event(4,0,0,0,0); Start-Sleep -m 200`);
  await wait(120);
  const [[x2, y2]] = at()[0];
  check('it can be dragged', x - x2 === 300 && y - y2 === 200, [x, y, x2, y2]);
  ps(`${hand} [U.M]::SetCursorPos(${ex - 240},${ey - 180}); Start-Sleep -m 150; [U.M]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; for($i=1;$i -le 12;$i++){ [U.M]::SetCursorPos([Math]::Max(1,${ex - 240}-60*$i),[Math]::Max(1,${ey - 180}-70*$i)); Start-Sleep -m 20 }; [U.M]::mouse_event(4,0,0,0,0); Start-Sleep -m 200`);
  await wait(120);
  check('it stays on the screen', at()[0][0][0] >= 12 && at()[0][0][1] >= 8, at());
  tell({ state: states.asks });
  await wait(1200);
  check('it comes down when it grows', at()[0][0][1] >= 8, at());

  tell({ aside: true });
  check('it steps aside', await heard('aside') !== null);
  shot('real-aside');
  const before = said.length;
  await click(at()[0][0][0] + 60, at()[0][0][1] + at()[0][0][3] - 80);
  check('and then takes no click', !said.slice(before).some((s) => /^agent:/.test(s.do)), said.slice(before));
  tell({ aside: false });
  tell({ protect: true });
  check('it is kept out of pictures', (await heard('protect'))?.[1] === true);
  await wait(300);
  ps(`Add-Type -A System.Drawing; $b=New-Object Drawing.Bitmap 700,700; [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size); $b.Save("$PWD\\shots\\real-kept.png")`);
  tell({ protect: false });
  await heard('protect');
  tell({ look: { dark: true } });
  await wait(300);
  ps(`Add-Type -A System.Drawing; $b=New-Object Drawing.Bitmap 700,700; [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size); $b.Save("$PWD\\shots\\real-asks.png")`);
  await click(...await middle('Allow'));
  check('Allow is pressed', got('agent:approve', ['a', true]));
  tell({ ping: 1 });
  check('it answers', await heard('pong') !== null);
  tell({ focus: true });
  await wait(200);
  await keys('{ESC}');
  check('Escape stops the task', got('agent:stop', []));
  tell({ shown: false });
  await wait(600);
  check('it is gone', at()[0].length === 0, at());
  console.log('out of sight:', use());
  ps(`Add-Type -A System.Drawing; $n='typed','works','list','aside','kept','asks'; $all=New-Object Drawing.Bitmap 1200,900; $g=[Drawing.Graphics]::FromImage($all); $g.InterpolationMode='HighQualityBicubic'; for($i=0;$i -lt 6;$i++){ $b=[Drawing.Image]::FromFile("$PWD\\shots\\real-$($n[$i]).png"); $g.DrawImage($b,($i%3)*400,[Math]::Floor($i/3)*450,400,450) }; $c=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|?{$_.MimeType -eq 'image/jpeg'}; $e=New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0]=New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality),([long]60); $all.Save("$PWD\\shots\\real.jpg",$c,$e)`);
  p.stdin.end();
  await wait(700);
  check('it ends with the app', p.exitCode === 0, p.exitCode);
  const good = results.every(Boolean);
  console.log(good ? 'ALL GOOD' : 'NOT GOOD');
  process.exit(good ? 0 : 1);
}
