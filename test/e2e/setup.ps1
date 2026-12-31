# The installer on a real Windows, on a computer that may be thrown away: over the version before it, broken and repaired,
# taken off again, and then a copy of its own in its window, with the real Glyphs on the line.
# setup.ps1 <installer> [the published installer of the version before]
param([Parameter(Mandatory)][string]$Installer, [string]$Before)
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, out R r);
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint p);
  struct R { public int L, T, Rt, B; }
  static IntPtr W() { return FindWindowW("GlyphsSetup", null); }
  public static void Begin() { SetProcessDPIAware(); }
  public static string Page() { var s = new StringBuilder(99); GetWindowTextW(W(), s, 99); return s.ToString().Replace("Glyphs: ", ""); }
  public static uint Process() { uint p; GetWindowThreadProcessId(W(), out p); return p; }
  public static void Key(int vk) { PostMessageW(W(), 0x100, (IntPtr)vk, (IntPtr)1); PostMessageW(W(), 0x101, (IntPtr)vk, (IntPtr)1); }
  public static void Shot(string to, int at) {
    R r; GetWindowRect(W(), out r);
    using (var b = new Bitmap(r.Rt - r.L + 60, r.B - r.T + 60)) { using (var g = Graphics.FromImage(b)) g.CopyFromScreen(r.L - 30, r.T - 30, 0, 0, b.Size); b.Save(to); }
  }
}
'@
[Win]::Begin()
$script:bad = 0
$work = Join-Path $env:TEMP "glyphs-setup-$([guid]::NewGuid())"; New-Item -ItemType Directory $work, shots -Force | Out-Null
$home_ = "$env:LOCALAPPDATA\Programs\Glyphs"; $list = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glyphs'
function Check($name, [scriptblock]$do) {
  $t = [Diagnostics.Stopwatch]::StartNew()
  try { $note = & $do; "ok    $name  ($(if ($note) { "$note; " })$($t.ElapsedMilliseconds) ms)" } catch { $script:bad = 1; "FAIL  $name`n      $_`n      page: $([Win]::Page())" }
}
function Until($what, [scriptblock]$ok, $seconds = 20) {
  $end = (Get-Date).AddSeconds($seconds)
  while (!(& $ok)) { if ((Get-Date) -gt $end) { throw "Timed out waiting for: $what" }; Start-Sleep -Milliseconds 60 }
}
function Run($file, $with, $seconds = 60) {
  $p = Start-Process $file -ArgumentList $with -PassThru; $null = $p.Handle
  if (!$p.WaitForExit($seconds * 1000)) { $p.Kill(); throw "$file took too long" }
  if ($p.ExitCode) { throw "$file ended with $($p.ExitCode): $(Get-Content "$work\log.txt" -Raw -ErrorAction Ignore)" }
}
function Is($a, $b, $what) { if ("$a" -ne "$b") { throw "$what is '$a' and not '$b'" } }
function Running($folder) { @(Get-Process Glyphs -ErrorAction Ignore | Where-Object { $_.Path -like "$folder\*" }) }
$version = (Get-Item $Installer).VersionInfo.ProductVersion
"$Installer, version $version, $([math]::Round((Get-Item $Installer).Length / 1MB, 1)) MB"

if ($Before) {
  Check 'the version before it is there and runs' {
    Run $Before '--quiet', '--again=hidden', "--log=$work\log.txt" 120
    Until 'the old Glyphs' { (Running $home_).Count -ge 3 } 40
    "$((Get-ChildItem $home_ -Recurse -File).Count) files, $([math]::Round((Get-ChildItem $home_ -Recurse -File | Measure-Object Length -Sum).Sum / 1MB)) MB"
  }
}
Check 'it is installed over that, the way Glyphs updates itself' {
  $p = "$env:APPDATA\Glyphs"; New-Item -ItemType Directory $p -Force | Out-Null; 'mine' | Set-Content "$p\kept.txt"
  Run $Installer '--quiet', '--again=hidden', "--log=$work\log.txt" 60
  Is ((Get-ChildItem $home_ -Recurse -File).Name -join ' ') 'Glyphs.exe helper.exe installed.txt THIRD-PARTY-LICENSES.txt' 'what is there'
  Is (Get-Item "$home_\Glyphs.exe").VersionInfo.ProductVersion $version 'the version'
  $e = Get-ItemProperty $list
  Is $e.DisplayVersion $version 'the version in the list of apps'; Is $e.UninstallString "`"$home_\Glyphs.exe`" --uninstall" 'what uninstalls it'
  Until 'Glyphs to run again' { (Running $home_).Count -ge 1 }
  Start-Sleep 3
  if (!(Running $home_)) { throw 'it did not stay' }
  Is (Get-Content "$p\kept.txt") 'mine' 'the settings'
  "$([math]::Round((Get-ChildItem $home_ -Recurse -File | Measure-Object Length -Sum).Sum / 1MB, 1)) MB, $((Running $home_).Count) processes"
}
Check 'it has its shortcut in the start menu' {
  $l = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter Glyphs.lnk
  Is @($l).Count 1 'the number of them'; Is (New-Object -ComObject WScript.Shell).CreateShortcut($l.FullName).TargetPath "$home_\Glyphs.exe" 'where it leads'
}
Check 'once more, while it runs' {
  Run $Installer '--quiet', "--log=$work\log.txt" 40
  if (Running $home_) { throw 'it still runs' }
}
Check 'a second one keeps out of the way' {
  $m = New-Object Threading.Mutex $true, 'Glyphs.Setup'
  try { $p = Start-Process $Installer '--quiet', "--log=$work\second.txt" -PassThru; $null = $p.Handle; $p.WaitForExit(20000) | Out-Null; Is $p.ExitCode 1 'how it ended' } finally { $m.Dispose() }
  Get-Content "$work\second.txt"
}
Check 'it takes itself off, and leaves the settings' {
  Run "$home_\Glyphs.exe" '--uninstall', '--quiet' 40
  if (Test-Path $home_) { throw "left: $((Get-ChildItem $home_ -Recurse).Name)" }
  if (Test-Path $list) { throw 'it is still in the list of apps' }
  if (Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter Glyphs.lnk) { throw 'its shortcut is still there' }
  Is (Get-Content "$env:APPDATA\Glyphs\kept.txt") 'mine' 'the settings'
  Until 'the copy that did it to go, too' { !(Get-ChildItem $env:TEMP -Directory -Filter 'Glyphs-*' | Where-Object { Test-Path "$($_.FullName)\Glyphs.exe" }) } 15
}

# ---- In its window -------------------------------------------------------------------------------------------------------
$apart = "$work\apart"; $its = "$apart\app"; $with = "--apart=$apart", '--key=GlyphsTest', "--folder=$its", "--start=$its\Glyphs.exe"
$n = 0
function Page($name, $seconds = 20) { Until "the page $name" { [Win]::Page() -eq $name } $seconds; Start-Sleep -Milliseconds 700; $script:n++; [Win]::Shot("$PWD\shots\$($script:n)-$name.png", 0) }
function Enter { [Win]::Key(0x0d) }
Check 'its window installs and sets everything up' {
  Start-Process $Installer $with
  Page welcome; Enter
  Page colour 40; Enter
  Page key; [Win]::Key(0x71); Start-Sleep -Milliseconds 400; [Win]::Key(0x41); Start-Sleep -Milliseconds 700; [Win]::Shot("$PWD\shots\key-other.png", 0)
  Enter
  Page claude 30
  # The button on the left: Later
  [Win]::Key(0x25); Enter
  Page done; 'all pages'
}
Check 'what was chosen reached Glyphs' {
  $s = Get-ChildItem $env:APPDATA\Glyphs, $apart -Recurse -Filter settings.json -ErrorAction Ignore | Select-Object -First 1
  $j = Get-Content $s.FullName -Raw | ConvertFrom-Json
  Is $j.voice.key 'F2' 'the key'; $j.ink
}
Check 'it closes' { [Win]::Key(0x1b); Until 'it to close' { ![Win]::Process() } 6 }
Check 'it finds what is broken and repairs it' {
  Get-Process Glyphs -ErrorAction Ignore | Where-Object { $_.Path -like "$its\*" } | Stop-Process -Force; Start-Sleep 1
  $sum = (Get-FileHash "$its\helper.exe").Hash; 'broken' | Set-Content "$its\helper.exe"
  Start-Process $Installer $with
  Page welcome; Enter
  Page done 40
  Is (Get-FileHash "$its\helper.exe").Hash $sum 'the helper'
  [Win]::Key(0x1b); Until 'it to close' { ![Win]::Process() } 6
}
Check 'its window removes it' {
  Start-Process "$its\Glyphs.exe" (@('--uninstall') + $with[0..1])
  Page removal; Enter
  Page gone 30; Enter
  Until 'it to close' { ![Win]::Process() } 6
  if (Test-Path $its) { throw "left: $((Get-ChildItem $its -Recurse).Name)" }
}
exit $script:bad
