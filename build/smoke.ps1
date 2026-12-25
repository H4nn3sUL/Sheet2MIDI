param([string]$Bundle = '', [string]$Fixtures = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (!$Bundle) { $Bundle = Join-Path $root 'dist/Sheet2MIDI-portable-win64' }
if (!$Fixtures) { $Fixtures = Join-Path $root 'build/testdata' }
New-Item -ItemType Directory -Force $Fixtures | Out-Null
$original = Join-Path $Fixtures 'fixture.png'
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'test/make-fixture.ps1') -Destination $original
if ($LASTEXITCODE -ne 0) { throw 'Testbild konnte nicht erstellt werden' }
Add-Type -AssemblyName System.Drawing
$image = [System.Drawing.Image]::FromFile($original)
$small = [System.Drawing.Bitmap]::new(420,147)
$g = [System.Drawing.Graphics]::FromImage($small)
try {
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.DrawImage($image,0,0,420,147)
  $small.Save((Join-Path $Fixtures 'low.png'), [System.Drawing.Imaging.ImageFormat]::Png)
  $image.Save((Join-Path $Fixtures 'fixture.jpg'), [System.Drawing.Imaging.ImageFormat]::Jpeg)
} finally { $g.Dispose(); $small.Dispose(); $image.Dispose() }
& node (Join-Path $root 'test/make-pdf-fixture.js') (Join-Path $Fixtures 'fixture.jpg') (Join-Path $Fixtures 'fixture.pdf')
if ($LASTEXITCODE -ne 0) { throw 'Test-PDF konnte nicht erstellt werden' }
$settings = Join-Path $Fixtures 'smoke-settings.json'
$json = @{ defaultBpm=100; overrideBpm=144; transpose=2; pdfPages='2'; exports=@('musicxml'); outputDir=(Join-Path $Fixtures 'smoke-out') } | ConvertTo-Json
[System.IO.File]::WriteAllText($settings, $json)
$exe = Join-Path $Bundle 'Sheet2MIDI.exe'
foreach ($file in @('low.png','fixture.pdf')) {
  $inputFile = Join-Path $Fixtures $file
  $report = Join-Path $Fixtures ($file + '.json')
  $p = Start-Process -FilePath $exe -ArgumentList @('--smoke',('"'+$inputFile+'"'),('"'+$report+'"'),('"'+$settings+'"')) -Wait -PassThru -WindowStyle Hidden
  if ($p.ExitCode -ne 0) { throw "Smoke fehlgeschlagen: $file" }
  $result = Get-Content -Raw $report | ConvertFrom-Json
  $bytes = [System.IO.File]::ReadAllBytes($result.output)
  $tempo = $false
  for ($i=0; $i -lt $bytes.Length-5; $i++) {
    if ($bytes[$i] -eq 255 -and $bytes[$i+1] -eq 81 -and $bytes[$i+2] -eq 3 -and
      $bytes[$i+3] -eq 6 -and $bytes[$i+4] -eq 91 -and $bytes[$i+5] -eq 155) { $tempo = $true; break }
  }
  if (!$tempo) { throw "144 BPM fehlen: $file" }
  Write-Output "OK $file · 144 BPM · $($result.method)"
}
