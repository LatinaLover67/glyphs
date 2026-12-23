# Takes signed files in place of the unsigned ones, but only if every one of them
# is really signed, by the expected signer, and still the same program:
#   signed.ps1 -From <folder with the signed ones> -To <folder with the unsigned ones> -Version 1.2.3
param([Parameter(Mandatory)][string]$From, [Parameter(Mandatory)][string]$To, [Parameter(Mandatory)][string]$Version, [string]$Signer = 'SignPath Foundation')
$ErrorActionPreference = 'Stop'

# What a signature covers: everything but the checksum, the place where the signature is noted, and the signature.
function Get-Content-Hash([string]$file) {
  $b = [IO.File]::ReadAllBytes($file)
  $pe = [BitConverter]::ToInt32($b, 0x3c); $head = $pe + 24
  $table = $head + $(if ([BitConverter]::ToUInt16($b, $head) -eq 0x20b) { 144 } else { 128 })
  $at = [BitConverter]::ToInt32($b, $table); $end = if ($at) { $at } else { $b.Length }
  [Array]::Clear($b, $head + 64, 4); [Array]::Clear($b, $table, 8)
  # Signing fills the file up to a multiple of eight first.
  $sha = [Security.Cryptography.SHA256]::Create()
  [void]$sha.TransformBlock($b, 0, $end, $null, 0)
  $rest = [byte[]]::new((8 - $end % 8) % 8); [void]$sha.TransformFinalBlock($rest, 0, $rest.Length)
  [BitConverter]::ToString($sha.Hash)
}

$files = @(Get-ChildItem $To -File)
if (!$files) { throw "There is nothing in $To." }
foreach ($f in $files) {
  $new = Join-Path $From $f.Name
  if (!(Test-Path $new)) { throw "$($f.Name) did not come back from signing." }
  $s = Get-AuthenticodeSignature $new
  if ($s.Status -ne 'Valid') { throw "$($f.Name): the signature is $($s.Status). $($s.StatusMessage)" }
  if ($s.SignerCertificate.GetNameInfo('SimpleName', $false) -ne $Signer) { throw "$($f.Name) is signed by $($s.SignerCertificate.Subject) and not by $Signer." }
  if ((Get-Item $new).VersionInfo.ProductVersion -ne $Version) { throw "$($f.Name) is not version $Version." }
  if ((Get-Content-Hash $new) -ne (Get-Content-Hash $f.FullName)) { throw "$($f.Name) is not the program that was sent for signing." }
}
foreach ($f in $files) { Copy-Item (Join-Path $From $f.Name) $f.FullName -Force; "$($f.Name): signed by $Signer" }
