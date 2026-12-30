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
  const click = (x, y) => ps(`${hand} [U.M]::SetCursorPos(${x},${y}); Start-Sleep -m 200; [U.M]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; [U.M]::mouse_event(4,0,0,0,0); Start-Sleep -m 300`);
  const area = ps('Add-Type -A System.Windows.Forms; $a=[Windows.Forms.Screen]::PrimaryScreen.WorkingArea; "$($a.Width) $($a.Bottom)"').split(' ').map(Number);
  const mid = area[0] / 2, low = area[1] - 14 - 32 - 27; // the middle of the bar
  console.log('screen', area);

  tell({ look: { dark: false, ink: '#8b3dff' }, state: states.rest, shown: true });
  await wait(1500);
  shot('real-rest');
  console.log('at rest:', use());
  await wait(3000);
  console.log('three seconds later:', use());
  await click(mid + 222 - 67, low);
  await click(mid, low);
  ps(`${hand} [Windows.Forms.SendKeys]::SendWait('Open YouTube'); Start-Sleep -m 300`);
  shot('real-typed');
  ps(`${hand} [Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep -m 300`);
  tell({ state: states.works });
  await wait(1500);
  shot('real-works');
  console.log('working:', use());
  await wait(3000);
  console.log('three seconds later:', use());
  tell({ look: { dark: true }, state: states.asks });
  await wait(1200);
  shot('real-asks');
  tell({ shown: false });
  await wait(600);
  shot('real-gone');
  console.log('out of sight:', use());
  ps(`Add-Type -A System.Drawing; $n='rest','typed','works','asks','gone'; $all=New-Object Drawing.Bitmap 1500,360; $g=[Drawing.Graphics]::FromImage($all); $g.InterpolationMode='HighQualityBicubic'; for($i=0;$i -lt 5;$i++){ $b=[Drawing.Image]::FromFile("$PWD\\shots\\real-$($n[$i]).png"); $g.DrawImage($b,$i*300,0,300,360) }; $c=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|?{$_.MimeType -eq 'image/jpeg'}; $e=New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0]=New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality),([long]62); $all.Save("$PWD\\shots\\real.jpg",$c,$e); $b=[Drawing.Image]::FromFile("$PWD\\shots\\real-works.png"); $b.Save("$PWD\\shots\\works.jpg",$c,$e)`);
  p.stdin.end();
  await wait(700);
  console.log('said', JSON.stringify(said));
  const has = (d, w) => said.some((s) => s.do === d && JSON.stringify(s.with) === JSON.stringify(w));
  const good = has('settings:open', []) && has('agent:send', ['Open YouTube']) && p.exitCode === 0;
  console.log(good ? 'ALL GOOD' : 'NOT GOOD');
  process.exit(good ? 0 : 1);
}
