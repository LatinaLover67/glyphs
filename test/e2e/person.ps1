# The hands and eyes of the person at the desk, for test/e2e/whole.mjs: one request a line, one answer a line.
Add-Type -ReferencedAssemblies System.Drawing, System.Windows.Forms -TypeDefinition @'
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class Person {
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr x);
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint f, UIntPtr x);
  public static void Begin() { SetProcessDPIAware(); }
  public static void Nudge() { for (int i = 0; i < 4; i++) mouse_event(1, 14, 6, 0, UIntPtr.Zero); }
  public static void Press(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); keybd_event(vk, 0, 2, UIntPtr.Zero); }
  // The size, the magenta square (its middle and how many pixels), how many are orange and how many are not black.
  public static string Look(string path) {
    using (var b = new Bitmap(path)) {
      int w = b.Width, h = b.Height; long sx = 0, sy = 0; int n = 0, orange = 0, lit = 0;
      var d = b.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
      var p = new byte[d.Stride * h]; Marshal.Copy(d.Scan0, p, 0, p.Length); b.UnlockBits(d);
      for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
        int i = y * d.Stride + x * 4, B = p[i], G = p[i + 1], R = p[i + 2];
        if (R > 185 && G < 60 && B > 115 && B < 180) { sx += x; sy += y; n++; }
        if (R > 230 && G > 50 && G < 110 && B < 50) orange++;
        if (R + G + B > 30) lit++;
      }
      return String.Format(System.Globalization.CultureInfo.InvariantCulture, "{{\"w\":{0},\"h\":{1},\"x\":{2:0.0},\"y\":{3:0.0},\"n\":{4},\"orange\":{5},\"lit\":{6}}}", w, h, n > 0 ? (double)sx / n : 0, n > 0 ? (double)sy / n : 0, n, orange, lit);
    }
  }
  public static void Shot(string path) {
    var r = System.Windows.Forms.Screen.PrimaryScreen.Bounds;
    using (var b = new Bitmap(r.Width, r.Height)) { using (var g = Graphics.FromImage(b)) g.CopyFromScreen(r.Location, Point.Empty, r.Size); b.Save(path, ImageFormat.Jpeg); }
  }
}
'@
[Person]::Begin()
[Console]::Out.WriteLine('"ready"')
while ($null -ne ($line = [Console]::In.ReadLine())) {
  $what, $with = $line -split ' ', 2
  $said = 'true'
  try {
    switch ($what) {
      'nudge' { [Person]::Nudge() }
      'key' { [Person]::Press([byte]$with) }
      'look' { $said = [Person]::Look($with) }
      'shot' { [Person]::Shot($with) }
      # Ends the part of Glyphs with this name, and says how many there were.
      'end' { $p = @(Get-CimInstance Win32_Process -Filter "Name='glyphs-panel.exe'" | Where-Object { $_.CommandLine -match " $with( |`$)" }); $p | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }; $said = "$($p.Count)" }
      # What a program and all that it has started take, in MB, without what they share with others.
      'size' {
        $all = Get-CimInstance Win32_Process; $mb = @{}; Get-CimInstance Win32_PerfRawData_PerfProc_Process | ForEach-Object { $mb[[int]$_.IDProcess] = $_.WorkingSetPrivate / 1MB }
        $ids = @([int]$with); do { $n = $ids.Count; $ids += @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object { [int]$_.ProcessId }) } while ($ids.Count -gt $n)
        $said = @{ all = [math]::Round(($ids | ForEach-Object { $mb[$_] } | Measure-Object -Sum).Sum, 1); each = @($all | Where-Object { $_.ProcessId -in $ids } | ForEach-Object { "$(if ($_.CommandLine -match 'glyphs-panel.exe"? +(\w+)|helper.exe"? +(\w+)') { "$($matches[1])$($matches[2])" } else { $_.Name }) $([math]::Round($mb[[int]$_.ProcessId], 1))" }) } | ConvertTo-Json -Compress
      }
    }
  } catch { $said = (@{ error = "$_" } | ConvertTo-Json -Compress) }
  [Console]::Out.WriteLine($said)
}
