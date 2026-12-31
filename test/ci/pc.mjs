/**
 * What the tests do with a computer themselves: click, type, look at the screen. In PowerShell on Windows, with xdotool on Linux.
 */
import { execFileSync, spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';

export const windows = process.platform === 'win32';
const run = (name, ...args) => execFileSync(name, args.map(String), { encoding: 'utf8' }).trim();
export const ps = (script) => run('powershell', '-NoProfile', '-Command', script);
const pause = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
const HAND = 'Add-Type -Name M -Namespace U -MemberDefinition \'[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,int d,int e);\'; Add-Type -A System.Windows.Forms;';
const KEYS = { END: 'End', ENTER: 'Return', DOWN: 'Down', ESC: 'Escape', BACKSPACE: 'BackSpace', F8: 'F8' };

/** Seconds of processor so far. */
export const cpu = (pid) => {
  if (windows) return Number(ps(`(Get-Process -Id ${pid}).CPU`));
  const f = readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ')[1].split(' ');
  return (Number(f[11]) + Number(f[12])) / 100;
};
export const use = (pid) => {
  if (windows) return ps(`$c=(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter 'IDProcess=${pid}'); $q=Get-Process -Id ${pid}; '{0:N1} MB in memory, {1:N1} MB private, {2:N2} s of processor' -f ($c.WorkingSetPrivate/1MB),($q.PrivateMemorySize64/1MB),$q.CPU`);
  const kb = [...readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8').matchAll(/^Private_\w+: +(\d+)/gm)].reduce((n, m) => n + Number(m[1]), 0);
  return `${(kb / 1024).toFixed(1)} MB in memory, ${cpu(pid).toFixed(2)} s of processor`;
};

/** A part of the screen as shots/<name>, .png or .jpg. */
export const photo = (name, x, y, w, h, quality = 55) => {
  if (!windows) return run('import', '-window', 'root', '-crop', `${w}x${h}+${x}+${y}`, '+repage', '-quality', quality, `shots/${name}`);
  const save = name.endsWith('.png') ? `$b.Save("$PWD\\shots\\${name}")` : `$k=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|?{$_.MimeType -eq 'image/jpeg'}; $e=New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0]=New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality),([long]${quality}); $b.Save("$PWD\\shots\\${name}",$k,$e)`;
  return ps(`Add-Type -A System.Drawing; $b=New-Object Drawing.Bitmap ${w},${h}; [Drawing.Graphics]::FromImage($b).CopyFromScreen(${x},${y},0,0,$b.Size); ${save}`);
};
/** Several of them in rows of three, small enough for the notes. */
export const together = (names, out) => {
  if (!windows) return run('montage', ...names.map((n) => `shots/${n}`), '-tile', '3x', '-geometry', '400x450+0+0', '-background', '#7d93ad', `shots/${out}`);
  return ps(`Add-Type -A System.Drawing; $n='${names.join("','")}'; $all=New-Object Drawing.Bitmap 1200,900; $g=[Drawing.Graphics]::FromImage($all); $g.InterpolationMode='HighQualityBicubic'; for($i=0;$i -lt 6;$i++){ $b=[Drawing.Image]::FromFile("$PWD\\shots\\$($n[$i])"); $g.DrawImage($b,($i%3)*400,[Math]::Floor($i/3)*450,400,450) }; $c=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|?{$_.MimeType -eq 'image/jpeg'}; $e=New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0]=New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality),([long]30); $all.Save("$PWD\\shots\\${out}",$c,$e)`);
};

/** What SendKeys understands, for xdotool. */
const type = (text) => {
  for (const [, key, sign, letters] of text.matchAll(/\{(\w+|,)\}|\^(\w)|([^{^]+)/g)) {
    if (sign) run('xdotool', 'key', '--clearmodifiers', `ctrl+${sign}`);
    else if (key && key !== ',') run('xdotool', 'key', KEYS[key]);
    else run('xdotool', 'type', '--delay', 25, key ?? letters);
  }
};
/** All in one go: [x, y] clicks there, "wheel" turns it by three, everything else is typed. Tells whose window is in front then. */
export const hands = (...acts) => {
  if (windows) {
    return Number(ps(`${HAND} Add-Type -Name F -Namespace U -MemberDefinition '[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr w, out uint p);'; [void][U.M]::SetProcessDPIAware();
    ${acts.map((a) => (Array.isArray(a) ? `[void][U.M]::SetCursorPos(${a}); Start-Sleep -m 200; [U.M]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; [U.M]::mouse_event(4,0,0,0,0);` : a === 'wheel' ? '[U.M]::mouse_event(0x800,0,0,-360,0);' : `[Windows.Forms.SendKeys]::SendWait('${a}');`)).join(' Start-Sleep -m 250; ')} Start-Sleep -m 400;
    $o=[uint32]0; [void][U.F]::GetWindowThreadProcessId([U.F]::GetForegroundWindow(),[ref]$o); $o`));
  }
  for (const a of acts) {
    if (Array.isArray(a)) { run('xdotool', 'mousemove', ...a); pause(150); run('xdotool', 'click', 1); }
    else if (a === 'wheel') run('xdotool', 'click', '--repeat', 3, 5);
    else type(a);
    pause(250);
  }
  pause(300);
  try { return Number(run('xdotool', 'getwindowfocus', 'getwindowpid')); } catch { return 0; }
};
/** From one place to the next ones, with the button held. */
export const drag = (from, ...to) => {
  if (windows) return ps(`${HAND} [void][U.M]::SetCursorPos(${from}); Start-Sleep -m 150; [U.M]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; ${to.map((p) => `[void][U.M]::SetCursorPos(${p}); Start-Sleep -m 20;`).join(' ')} [U.M]::mouse_event(4,0,0,0,0); Start-Sleep -m 200`);
  run('xdotool', 'mousemove', ...from); pause(150);
  run('xdotool', 'mousedown', 1); pause(60);
  for (const p of to) { run('xdotool', 'mousemove', ...p); pause(20); }
  run('xdotool', 'mouseup', 1);
  return pause(200);
};

let holds;
/** Into the clipboard: { text }, { file } or { picture: true }. */
export const clip = ({ text, file, picture }) => {
  if (windows) return ps(picture ? 'Add-Type -A System.Windows.Forms,System.Drawing; [Windows.Forms.Clipboard]::SetImage((New-Object Drawing.Bitmap 40,30))' : file ? `Set-Clipboard -Path '${file}'` : `Set-Clipboard '${text}'`);
  if (picture) run('convert', '-size', '40x30', 'plasma:fractal', 'shots/clip.png');
  const kind = picture ? 'image/png' : file ? 'text/uri-list' : 'UTF8_STRING';
  holds?.kill();
  holds = spawn('xclip', ['-quiet', '-selection', 'clipboard', '-t', kind, '-i', ...(picture ? ['shots/clip.png'] : [])], { stdio: ['pipe', 'ignore', 'ignore'] });
  if (picture) holds.stdin.end(); else holds.stdin.end(file ? `file://${encodeURI(`${process.cwd()}/${file}`)}\r\n` : text);
  holds.unref();
  return pause(300);
};

/** Red, green and blue at places of the screen, and whether a click there reaches a window of this program. */
export const look = (places, pid, name) => {
  if (!windows) {
    run('import', '-window', 'root', '-crop', '1280x720+0+0', '+repage', 'shots/look.png');
    if (name) run('convert', 'shots/look.png', '-resize', '1000x', '-quality', 45, `shots/${name}`);
    return places.map(([x, y]) => {
      const c = run('convert', 'shots/look.png', '-format', `%[fx:round(255*p{${x},${y}}.r)] %[fx:round(255*p{${x},${y}}.g)] %[fx:round(255*p{${x},${y}}.b)]`, 'info:').split(' ').map(Number);
      run('xdotool', 'mousemove', x, y);
      const id = /WINDOW=(\d+)/.exec(run('xdotool', 'getmouselocation', '--shell'))?.[1];
      let mine = 0;
      try { mine = Number(Number(run('xdotool', 'getwindowpid', id)) === pid); } catch { /* the desktop itself */ }
      return [...c, mine];
    });
  }
  return JSON.parse(ps(`Add-Type -A System.Drawing; Add-Type -Name M -Namespace U -MemberDefinition '[StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; } [DllImport("user32.dll")] public static extern System.IntPtr WindowFromPoint(P p); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr w, out uint p);';
    $b=New-Object Drawing.Bitmap 1280,720; [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size); ${name ? `$s=New-Object Drawing.Bitmap $b,1000,562; $k=[Drawing.Imaging.ImageCodecInfo]::GetImageEncoders()|?{$_.MimeType -eq 'image/jpeg'}; $e=New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0]=New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality),([long]45); $s.Save("$PWD\\shots\\${name}",$k,$e);` : ''}
    $r=foreach($at in ${places.map((a) => `@(${a})`).join(',')},$null){ if($at){ $c=$b.GetPixel($at[0],$at[1]); $q=New-Object U.M+P; $q.x=$at[0]; $q.y=$at[1]; $o=[uint32]0; [void][U.M]::GetWindowThreadProcessId([U.M]::WindowFromPoint($q),[ref]$o); ,@([int]$c.R,[int]$c.G,[int]$c.B,[int]($o -eq ${pid})) } }; ConvertTo-Json -Compress -InputObject @($r)`));
};
