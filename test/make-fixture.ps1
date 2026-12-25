param([Parameter(Mandatory=$true)][string]$Destination)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$bitmap = [System.Drawing.Bitmap]::new(1200, 420)
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$graphics.Clear([System.Drawing.Color]::White)
$pen = [System.Drawing.Pen]::new([System.Drawing.Color]::Black, 2)
$brush = [System.Drawing.Brushes]::Black
$font = [System.Drawing.Font]::new('Segoe UI Symbol', 85, [System.Drawing.GraphicsUnit]::Pixel)
$timeFont = [System.Drawing.Font]::new('Georgia', 28, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
try {
  for ($y = 130; $y -le 210; $y += 20) { $graphics.DrawLine($pen, 60, $y, 1140, $y) }
  $graphics.DrawString([char]::ConvertFromUtf32(0x1D11E), $font, $brush, 68, 80)
  $graphics.DrawString('4', $timeFont, $brush, 165, 121)
  $graphics.DrawString('4', $timeFont, $brush, 165, 141)
  foreach ($x in @(260, 440, 620, 800)) {
    $graphics.FillEllipse($brush, $x, 182, 25, 16)
    $graphics.DrawLine($pen, ($x + 23), 190, ($x + 23), 125)
  }
  $graphics.DrawLine($pen, 1000, 130, 1000, 210)
  $bitmap.Save($Destination, [System.Drawing.Imaging.ImageFormat]::Png)
} finally {
  $font.Dispose(); $timeFont.Dispose(); $pen.Dispose(); $graphics.Dispose(); $bitmap.Dispose()
}
