# Puts what the end-to-end test saw of the panel next to each other, to compare the panel in Rust with the page.
Add-Type -A System.Drawing
$dir = 'test\e2e\output'
$names = 'panel-first-run', 'panel-approval', 'panel-listening', 'panel-working', 'light-panel-empty', 'light-panel-approval'
$all = New-Object Drawing.Bitmap 1260, 1160; $g = [Drawing.Graphics]::FromImage($all)
$g.Clear([Drawing.Color]::FromArgb(125, 147, 173)); $g.InterpolationMode = 'HighQualityBicubic'
for ($i = 0; $i -lt 6; $i++) {
  $file = "$PWD\$dir\$($names[$i]).png"
  if (!(Test-Path $file)) { "no $($names[$i])"; continue }
  $b = [Drawing.Image]::FromFile($file)
  # Both stand on the lower edge of their windows.
  $k = [Math]::Min(1, 420 / $b.Width); $h = [int]($b.Height * $k)
  $g.SetClip((New-Object Drawing.Rectangle (($i % 3) * 420), ([Math]::Floor($i / 3) * 580), 420, 580))
  $g.DrawImage($b, ($i % 3) * 420, ([Math]::Floor($i / 3) + 1) * 580 - $h, [int]($b.Width * $k), $h)
  "$($names[$i]) $($b.Width) x $($b.Height)"
}
$c = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq 'image/jpeg' }
# The notes of a run have room for 60 KB.
foreach ($q in 70, 55, 42, 32, 24) {
  $e = New-Object Drawing.Imaging.EncoderParameters 1; $e.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]$q)
  $all.Save("$PWD\looks.jpg", $c, $e)
  if ((Get-Item looks.jpg).Length -lt 59000) { break }
}
