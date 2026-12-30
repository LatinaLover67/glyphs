# How much memory the finished app takes at rest, without Claude and without the speech model:
# once with its panel on the screen, once in the tray. $env:GLYPHS_PANEL chooses the panel.
$exe = (Resolve-Path 'release\Glyphs-win32-x64\Glyphs.exe').Path
$panel = 'release\Glyphs-win32-x64\resources\app.asar.unpacked\dist\glyphs-panel.exe'
if (Test-Path $panel) { $v = (Get-Item $panel).VersionInfo; "$($v.FileDescription) $($v.FileVersion), $([int]((Get-Item $panel).Length / 1KB)) KB" }
Select-String 'release\Glyphs-win32-x64\resources\THIRD-PARTY-LICENSES.txt' -Pattern '^(cosmic-text|tiny-skia|Instrument Sans in|The standard library of Rust)' | ForEach-Object { "licence: $($_.Line)" }
$runs = foreach ($how in 'on the screen', 'in the tray') {
  $dir = Join-Path $env:TEMP "glyphs-memory-$([guid]::NewGuid())"
  $more = if ($how -eq 'in the tray') { '--hidden' }
  $p = Start-Process $exe -ArgumentList (@("--user-data-dir=$dir") + $more | Where-Object { $_ }) -PassThru
  @{ how = $how; id = $p.Id }
}
Start-Sleep 45
$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine, CreationDate
$size = @{}; Get-CimInstance Win32_PerfRawData_PerfProc_Process | ForEach-Object { $size[[int]$_.IDProcess] = $_.WorkingSetPrivate / 1MB }
foreach ($r in $runs) {
  # Numbers of programs are used again, so a child also has to be younger than the app.
  $since = ($all | Where-Object ProcessId -eq $r.id).CreationDate
  $ids = @($r.id); do { $before = $ids.Count; $ids += @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids -and $_.CreationDate -ge $since } | ForEach-Object { $_.ProcessId }) } while ($ids.Count -gt $before)
  $list = $all | Where-Object { $_.ProcessId -in $ids } | ForEach-Object {
    $kind = if ($_.CommandLine -match '--type=([\w-]+)') { $matches[1] } else { $_.Name }
    if ($_.CommandLine -match '--utility-sub-type=[\w.]*?(\w+Service)') { $kind = $matches[1] }
    [pscustomobject]@{ kind = $kind; mb = $size[[int]$_.ProcessId] }
  }
  '{0}: {1:N0} MB in {2} processes' -f $r.how, ($list | Measure-Object mb -Sum).Sum, @($list).Count
  ($list | Sort-Object mb -Descending | ForEach-Object { '{0} {1:N0}' -f $_.kind, $_.mb }) -join ', '
  $ids | ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction Ignore }
}
