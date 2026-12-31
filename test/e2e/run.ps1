# Builds the app and runs the end-to-end test. Usage: test\e2e\run.ps1 [-Only "part of a test name"]
# It covers the primary screen for about a minute. Leave the mouse and keyboard alone.
param([string]$Only = '', [switch]$NoVoice)
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
Set-Location $root
if (Test-Path "$root\.tools\node\node.exe") { $env:Path = "$root\.tools\node;$env:Path" }
node scripts\build.mjs --e2e | Out-Null
if ($LASTEXITCODE) { exit 1 }

$out = Join-Path $root 'test\e2e\output'
New-Item -ItemType Directory -Force $out | Out-Null
$env:E2E_ONLY = $Only
$env:E2E_VOICE_FILE = ''
if (-not $NoVoice) {
  # Speech for the pretend microphone, made with the Windows voice.
  $env:E2E_VOICE_FILE = Join-Path $out 'voice.wav'
  powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\voice.ps1" test\e2e\output\voice.wav
}
$p = Start-Process "$root\node_modules\electron\dist\electron.exe" -ArgumentList 'dist\e2e.cjs' -NoNewWindow -PassThru -RedirectStandardOutput "$out\run.log" -RedirectStandardError "$out\run.err.log"
$handle = $p.Handle # keeps the exit code readable
if (-not $p.WaitForExit(150000)) { $p.Kill() }
Get-Content "$out\run.log" -Encoding utf8
exit $p.ExitCode
