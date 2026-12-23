# A separate native app for the end-to-end test to operate. It covers the whole
# screen, so test clicks cannot land anywhere else, and writes what happens to
# stdout, one JSON object per line.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[void][Dpi]::SetProcessDPIAware()
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
[System.Windows.Forms.Application]::EnableVisualStyles()

function Say($event, $data) {
  [Console]::Out.WriteLine((@{ event = $event; data = $data } | ConvertTo-Json -Compress))
  [Console]::Out.Flush()
}

$form = New-Object System.Windows.Forms.Form
$form.Text = 'Glyphs test bench'
$form.FormBorderStyle = 'None'
$form.StartPosition = 'Manual'
$form.Bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$form.TopMost = $true
$form.BackColor = [System.Drawing.Color]::FromArgb(222, 229, 235)
$form.Font = New-Object System.Drawing.Font('Segoe UI', 12)

$card = New-Object System.Windows.Forms.Panel
$card.Bounds = New-Object System.Drawing.Rectangle(([int]($form.Width / 2) - 460), 170, 920, 560)
$card.BackColor = [System.Drawing.Color]::White
$form.Controls.Add($card)

function Add-Label($text, $x, $y, $size = 12) {
  $l = New-Object System.Windows.Forms.Label
  $l.Text = $text; $l.AutoSize = $true
  $l.Font = New-Object System.Drawing.Font('Segoe UI', $size)
  $l.Location = New-Object System.Drawing.Point($x, $y)
  $card.Controls.Add($l)
}
function Add-Text($name, $x, $y, $w, $h) {
  $t = New-Object System.Windows.Forms.TextBox
  $t.AccessibleName = $name; $t.Multiline = $h -gt 40
  $t.Bounds = New-Object System.Drawing.Rectangle($x, $y, $w, $h)
  $card.Controls.Add($t)
  $t
}
function Add-Button($text, $x, $y, $w) {
  $b = New-Object System.Windows.Forms.Button
  $b.Text = $text; $b.Bounds = New-Object System.Drawing.Rectangle($x, $y, $w, 42)
  $b.Add_Click({ Say 'button' $this.Text })
  $card.Controls.Add($b)
  $b
}

Add-Label 'New message' 40 28 20
Add-Label 'To' 40 96
$to = Add-Text 'To' 130 92 740 34
Add-Label 'Message' 40 150
$body = Add-Text 'Message body' 130 148 740 170
Add-Label 'PIN' 40 344
$pin = Add-Text 'PIN' 130 340 220 34
$pin.UseSystemPasswordChar = $true
[void](Add-Button 'Send message' 130 420 190)
[void](Add-Button 'Save draft' 340 420 160)
[void](Add-Button 'Delete' 520 420 130)
$to.Add_TextChanged({ Say 'to' $to.Text })
$body.Add_TextChanged({ Say 'body' $body.Text })
$pin.Add_TextChanged({ Say 'pin' $pin.Text.Length })

# No accessible name and nothing written on it: it can only be found by looking.
$dot = New-Object System.Windows.Forms.Panel
$dot.BackColor = [System.Drawing.Color]::FromArgb(214, 0, 147)
$dot.Bounds = New-Object System.Drawing.Rectangle(790, 470, 40, 40)
$dot.Add_MouseDown({ Say 'dot' @{ x = $_.X; y = $_.Y; button = $_.Button.ToString() } })
$card.Controls.Add($dot)

$list = New-Object System.Windows.Forms.ListBox
$list.AccessibleName = 'Recent'
$list.Bounds = New-Object System.Drawing.Rectangle(([int]($form.Width / 2) - 460), 760, 920, 200)
1..80 | ForEach-Object { [void]$list.Items.Add("Conversation $_") }
$form.Controls.Add($list)
$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 60
$script:top = 0
$timer.Add_Tick({ if ($list.TopIndex -ne $script:top) { $script:top = $list.TopIndex; Say 'scrolled' $script:top } })
$timer.Start()

$form.Add_Shown({
  $form.Activate()
  $p = $dot.PointToScreen((New-Object System.Drawing.Point(20, 20)))
  Say 'ready' @{ pid = $PID; dotX = $p.X; dotY = $p.Y }
})
# Leaves by itself if the test runner disappears.
$life = New-Object System.Windows.Forms.Timer
$life.Interval = 110000
$life.Add_Tick({ $form.Close() })
$life.Start()
[System.Windows.Forms.Application]::Run($form)
