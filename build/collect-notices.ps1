param(
  [Parameter(Mandatory = $true)][string]$Bundle,
  [Parameter(Mandatory = $true)][string]$Notices
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$engineRoot = Join-Path $Bundle 'engines'
$jarNotices = Join-Path $Notices 'audiveris-jar-notices'
New-Item -ItemType Directory -Force $jarNotices | Out-Null
$rows = foreach ($jar in Get-ChildItem (Join-Path $engineRoot 'audiveris') -Recurse -File -Filter '*.jar') {
  $hash = (Get-FileHash -LiteralPath $jar.FullName -Algorithm SHA256).Hash
  $archive = [System.IO.Compression.ZipFile]::OpenRead($jar.FullName)
  $coordinates = @()
  $sourceCandidates = @()
  try {
    foreach ($entry in $archive.Entries) {
      if ($entry.FullName -match '^META-INF/(?:.*[/_-])?(LICENSE|NOTICE|COPYING|COPYRIGHT)(?:[._-].*)?$' -and $entry.Length -gt 0) {
        $directory = Join-Path $jarNotices ($jar.BaseName + '-' + $hash.Substring(0, 8))
        New-Item -ItemType Directory -Force $directory | Out-Null
        $name = $entry.FullName -replace '[^a-zA-Z0-9._-]', '_'
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $directory $name), $true)
      }
      if ($entry.FullName -match '^META-INF/maven/[^/]+/[^/]+/pom\.properties$') {
        $reader = [System.IO.StreamReader]::new($entry.Open())
        try { $properties = $reader.ReadToEnd() } finally { $reader.Dispose() }
        $g = [regex]::Match($properties, '(?m)^groupId\s*=\s*([^\s]+)').Groups[1].Value
        $a = [regex]::Match($properties, '(?m)^artifactId\s*=\s*([^\s]+)').Groups[1].Value
        $v = [regex]::Match($properties, '(?m)^version\s*=\s*([^\s]+)').Groups[1].Value
        if ($g -match '^[\w.-]+$' -and $a -match '^[\w.-]+$' -and $v -match '^[\w.+-]+$') {
          $coordinates += "$g`:$a`:$v"
          $groupPath = $g.Replace('.', '/')
          $sourceCandidates += "https://repo.maven.apache.org/maven2/$groupPath/$a/$v/$a-$v-sources.jar"
        }
      }
    }
  } finally { $archive.Dispose() }
  [pscustomobject]@{
    File = $jar.FullName.Substring($engineRoot.Length + 1)
    SHA256 = $hash
    EmbeddedMavenCoordinates = ($coordinates -join '; ')
    UnverifiedMavenSourceCandidates = ($sourceCandidates -join '; ')
  }
}
$rows | Export-Csv -LiteralPath (Join-Path $Notices 'audiveris-jar-inventory.csv') -NoTypeInformation -Encoding UTF8
