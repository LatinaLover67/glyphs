# Builds native/helper.exe, the part of Glyphs that is written in Blood (https://github.com/anomalyco/blood).
# It needs Clang and the C++ build tools of Visual Studio, as GitHub's Windows machines have them.
# Blood itself is fetched into a folder for temporary files, and only taken if it is exactly this one.
$ErrorActionPreference = 'Stop'
$version = '0.0.27'
$hash = '38552892462cdf22eb3e1cf50a91ad9946105e298c2b87b2864ae0acc6eb0051'
# Runs on every PC with 64 bits, not only on those of the last ten years.
$env:BLOOD_CPU = 'x86-64'

$temp = Join-Path ([IO.Path]::GetTempPath()) "glyphs-blood-$version"
if (!(Test-Path "$temp\ready")) {
  Remove-Item $temp -Recurse -Force -ErrorAction Ignore
  New-Item -ItemType Directory $temp | Out-Null
  curl.exe -fsSL --retry 3 -o "$temp\blood.zip" "https://github.com/anomalyco/blood/releases/download/v$version/blood-$version-windows-x86_64.zip"
  if ($LASTEXITCODE) { throw 'Blood could not be downloaded.' }
  if ((Get-FileHash "$temp\blood.zip" -Algorithm SHA256).Hash -ne $hash) { throw 'This is not the Blood that was expected.' }
  Expand-Archive "$temp\blood.zip" "$temp\blood"
  New-Item "$temp\ready" | Out-Null
}
$blood = (Get-ChildItem "$temp\blood" -Recurse -Filter blood.exe | Select-Object -First 1).FullName

$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $vs -Arch amd64 -HostArch amd64 -SkipAutomaticLocation | Out-Null
$env:PATH = "$env:ProgramFiles\LLVM\bin;$env:PATH"

# Blood wants the C library as a file next to Windows, which not every PC has. The same library also
# comes in a form that goes into the program, so that one is put under the other's name.
$own = New-Item -ItemType Directory -Force "$temp\own"
foreach ($pair in @('libcmt', 'msvcrt'), @('libvcruntime', 'vcruntime'), @('libucrt', 'ucrt')) {
  $from = $env:LIB -split ';' | Where-Object { $_ } | ForEach-Object { Join-Path $_ "$($pair[0]).lib" } | Where-Object { Test-Path $_ } | Select-Object -First 1
  Copy-Item $from "$own\$($pair[1]).lib" -Force
}

# The version is also in the properties of the file.
$app = (Get-Content "$PSScriptRoot\..\package.json" -Raw | ConvertFrom-Json).version
if (!(Select-String -Path "$PSScriptRoot\package.blood" -Pattern "version: `"$app`"" -SimpleMatch -Quiet)) { throw "native/package.blood has to say version $app, as package.json does." }

Push-Location $PSScriptRoot
try {
  Remove-Item helper.exe -ErrorAction Ignore
  $ErrorActionPreference = 'Continue'
  & $blood --version
  foreach ($step in 'check', 'lint', 'test') {
    & $blood $step
    "${step}: $LASTEXITCODE"
    if ($LASTEXITCODE -and $step -ne 'lint') { exit 1 }
  }
  $env:LIB = "$own;$env:LIB"
  & $blood build helper.main -o helper.exe
  if ($LASTEXITCODE -or !(Test-Path helper.exe)) { "build: $LASTEXITCODE"; exit 1 }
  $needs = (llvm-objdump -p helper.exe | Select-String 'DLL Name: (.*)').Matches | ForEach-Object { $_.Groups[1].Value }
  "helper.exe: $((Get-Item helper.exe).Length) bytes, needs $($needs -join ' ')"
  if ($needs -match 'VCRUNTIME|MSVCP') { 'It needs a file that Windows does not have.'; exit 1 }
} finally { Pop-Location }
