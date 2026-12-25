$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$native = Join-Path $root 'src-tauri'
Push-Location $root
try {
  & node --test test/i18n.test.js
  if ($LASTEXITCODE -ne 0) { throw 'Language tests failed' }
} finally { Pop-Location }
Push-Location $native
try {
  & cargo test --release --locked --features custom-protocol
  if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed' }
  & cargo build --release --locked --features custom-protocol
  if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
} finally { Pop-Location }
$dist = Join-Path $root 'dist'
$bundle = Join-Path $dist 'Sheet2MIDI-portable-win64'
New-Item -ItemType Directory -Force $bundle | Out-Null
Copy-Item -LiteralPath (Join-Path $native 'target/release/Sheet2MIDI.exe') -Destination (Join-Path $bundle 'Sheet2MIDI.exe') -Force
$source = Join-Path $root 'bundle-assets/engines'
$target = Join-Path $bundle 'engines'
& robocopy.exe $source $target /E /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -gt 7) { throw "Engine copy failed: $LASTEXITCODE" }
$licenses = Join-Path $bundle 'licenses'
New-Item -ItemType Directory -Force $licenses | Out-Null
Copy-Item -Path (Join-Path $root 'THIRD_PARTY_NOTICES/*') -Destination $licenses -Recurse -Force
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $licenses 'Sheet2MIDI-LICENSE.txt') -Force
& (Join-Path $PSScriptRoot 'collect-notices.ps1') -Bundle $bundle -Notices $licenses
foreach ($file in @('engines/audiveris/runtime/bin/java.exe','engines/audiveris/app/audiveris.jar',
  'engines/musescore/bin/MuseScore4.exe','engines/poppler/Library/bin/pdftoppm.exe','engines/webview2/msedgewebview2.exe')) {
  if (!(Test-Path -LiteralPath (Join-Path $bundle $file))) { throw "Missing file: $file" }
}
& (Join-Path $PSScriptRoot 'zip.ps1')
