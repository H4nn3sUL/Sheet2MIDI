$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dist = Join-Path $root 'dist'
$bundle = Join-Path $dist 'Sheet2MIDI-portable-win64'
$zip = Join-Path $dist 'Sheet2MIDI-portable-win64.zip'
$temporary = Join-Path $dist 'Sheet2MIDI-portable-win64.tmp.zip'
if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary }
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::Open($temporary, [System.IO.Compression.ZipArchiveMode]::Create)
try {
  $files = @((Get-Item -LiteralPath (Join-Path $bundle 'Sheet2MIDI.exe'))) +
    @(Get-ChildItem -LiteralPath (Join-Path $bundle 'engines') -Recurse -File) +
    @(Get-ChildItem -LiteralPath (Join-Path $bundle 'licenses') -Recurse -File)
  foreach ($file in $files) {
    $relative = $file.FullName.Substring($dist.Length + 1).Replace('\', '/')
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, $relative, [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
  }
} finally { $archive.Dispose() }
Move-Item -LiteralPath $temporary -Destination $zip -Force
Get-Item -LiteralPath $zip | Select-Object FullName,Length
