# Installs winget (App Installer) inside Windows Sandbox, which ships without it.
# Packages come from the official microsoft/winget-cli GitHub release and are cached in C:\up\cache.
param([string]$Log = 'C:\up\out\winget-install.txt')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
function Log($m) { "$(Get-Date -Format HH:mm:ss) $m" | Add-Content $Log }
try {
  $cache = 'C:\up\cache'
  New-Item -ItemType Directory -Force $cache | Out-Null
  $bundle = Join-Path $cache 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle'
  $deps = Join-Path $cache 'DesktopAppInstaller_Dependencies.zip'
  if (-not (Test-Path $bundle) -or -not (Test-Path $deps)) {
    [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
    $rel = Invoke-RestMethod 'https://api.github.com/repos/microsoft/winget-cli/releases/latest' -Headers @{ 'User-Agent' = 'sandbox-test' }
    Log "release $($rel.tag_name)"
    foreach ($name in @('Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle', 'DesktopAppInstaller_Dependencies.zip')) {
      $a = $rel.assets | Where-Object name -eq $name | Select-Object -First 1
      if (-not $a) { throw "asset $name not found" }
      Log "download $($a.browser_download_url) ($([math]::Round($a.size / 1MB, 1)) MB)"
      Invoke-WebRequest $a.browser_download_url -OutFile (Join-Path $cache "$name.part") -UseBasicParsing
      Move-Item (Join-Path $cache "$name.part") (Join-Path $cache $name) -Force
    }
  } else { Log 'using cached packages' }

  $sig = Get-AuthenticodeSignature $bundle
  Log "bundle signature: $($sig.Status) $($sig.SignerCertificate.Subject)"
  if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { throw 'bundle signature is not a valid Microsoft signature' }

  $tmp = Join-Path $env:TEMP 'winget-deps'
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
  Expand-Archive $deps $tmp
  foreach ($p in Get-ChildItem $tmp -Recurse -Include *.appx, *.msix | Where-Object { $_.FullName -match '\\x64\\' }) {
    Log "add dependency $($p.Name)"
    Add-AppxPackage -Path $p.FullName -ErrorAction Continue
  }
  Log 'add App Installer'
  Add-AppxPackage -Path $bundle

  $exe = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\winget.exe'
  for ($i = 0; $i -lt 30 -and -not (Test-Path $exe); $i++) { Start-Sleep 1 }
  if (-not (Test-Path $exe)) { throw "winget.exe alias did not appear at $exe" }
  if ($env:PATH -notlike "*WindowsApps*") { $env:PATH += ";$(Split-Path $exe)" }
  Log "winget version: $(& $exe --version)"
  return $true
} catch {
  Log "FAILED: $($_.Exception.Message)"
  return $false
}
