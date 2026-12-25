$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$assets = Join-Path $root 'bundle-assets'
$engines = Join-Path $assets 'engines'
New-Item -ItemType Directory -Force $engines | Out-Null
function Copy-Engine([string]$Source, [string]$Destination) {
  if (!(Test-Path -LiteralPath $Source)) { throw "Quelle fehlt: $Source" }
  & robocopy.exe $Source $Destination /E /NFL /NDL /NJH /NJS /NP | Out-Null
  if ($LASTEXITCODE -gt 7) { throw "Kopie fehlgeschlagen: $Source" }
}
Copy-Engine 'C:\Program Files\Audiveris' (Join-Path $engines 'audiveris')
Copy-Engine 'C:\Program Files\MuseScore 4' (Join-Path $engines 'musescore')
$pop = (Get-Command pdftoppm.exe -ErrorAction Stop).Source
$popRoot = Split-Path (Split-Path (Split-Path $pop))
Copy-Engine $popRoot (Join-Path $engines 'poppler')
$webview = Join-Path $engines 'webview2'
if (!(Test-Path -LiteralPath (Join-Path $webview 'msedgewebview2.exe'))) {
  $meta = Invoke-RestMethod 'https://developer.microsoft.com/microsoft-edge/api/webview2'
  $url = ($meta[0].builds | Where-Object architecture -eq 'x64').url
  if (!$url -or !$url.StartsWith('https://msedge.sf.dl.delivery.mp.microsoft.com/')) { throw 'Unerwartete Downloadquelle' }
  $cab = Join-Path $assets 'webview2.cab'
  Invoke-WebRequest -Uri $url -OutFile $cab
  $temp = Join-Path $assets 'webview2-extracted'
  New-Item -ItemType Directory -Force $temp | Out-Null
  & expand.exe $cab '-F:*' $temp | Out-Null
  if ($LASTEXITCODE -ne 0) { throw 'WebView2 konnte nicht entpackt werden' }
  $exe = Get-ChildItem -LiteralPath $temp -Recurse -Filter msedgewebview2.exe | Select-Object -First 1
  if (!$exe) { throw 'WebView2 fehlt' }
  Copy-Engine $exe.DirectoryName $webview
}
Write-Output "Ressourcen bereit: $engines"
