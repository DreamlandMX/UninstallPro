# 构建发布版：单文件 exe + 命令行版 + NSIS 安装包，复制到 dist\ 并输出大小和 SHA256。
# 用法：powershell -ExecutionPolicy Bypass -File scripts\release.ps1
#
# 代码签名（可选）：把代码签名证书导入「当前用户\个人」证书库，然后设置环境变量
#   $env:UNINSTALLPRO_SIGN_THUMBPRINT = '<证书指纹>'
# 没设置就不签名。证书文件和密码不要放进项目文件夹（.gitignore 也挡着 *.pfx / *.key）。
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$app  = Join-Path $root 'app'
$dist = Join-Path $root 'dist'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

$conf = Get-Content (Join-Path $app 'src-tauri\tauri.conf.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$ver  = $conf.version

# ---------- 签名设置 ----------
$thumb = $env:UNINSTALLPRO_SIGN_THUMBPRINT
$timestamp = 'http://timestamp.digicert.com'
$signtool = $null
if ($thumb) {
  $thumb = ($thumb -replace '[^0-9A-Fa-f]', '').ToUpper()
  $cert = Get-ChildItem Cert:\CurrentUser\My, Cert:\LocalMachine\My -CodeSigningCert -ErrorAction SilentlyContinue |
    Where-Object { $_.Thumbprint -eq $thumb } | Select-Object -First 1
  if (-not $cert) { throw "证书库里找不到指纹为 $thumb 的代码签名证书" }
  if ($cert.NotAfter -lt (Get-Date)) { throw "签名证书已在 $($cert.NotAfter) 过期" }
  $signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
  if (-not $signtool) { throw '找不到 signtool.exe：请安装 Windows SDK（Visual Studio 安装程序里勾选「Windows SDK」）' }
  Write-Host "签名：$($cert.Subject)，有效期到 $($cert.NotAfter)"
} else {
  Write-Host '没有设置 UNINSTALLPRO_SIGN_THUMBPRINT，这次不签名'
}

# ---------- 更新签名（自动更新用，和代码签名无关）----------
# 私钥在 %USERPROFILE%\.tauri\uninstallpro-updater.key，不在项目文件夹里。丢了它，已发出去的版本就收不到更新。
$updKey = Join-Path $env:USERPROFILE '.tauri\uninstallpro-updater.key'
$updater = Test-Path $updKey
if ($updater) {
  $env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content $updKey -Raw).Trim()
  if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = '' }
  Write-Host '更新签名：会生成 latest.json 和安装包的 .sig'
} else {
  Write-Host "没有 $updKey，这次不生成自动更新文件"
}

# ---------- 脱敏：编译进 exe 的源码路径里不能有本机用户名和项目所在位置 ----------
# Rust 会把依赖库的源码路径（%USERPROFILE%\.cargo\registry\...）写进 exe 的出错信息里，这里换成占位符。
$env:CARGO_ENCODED_RUSTFLAGS = @(
  "--remap-path-prefix=$env:USERPROFILE=~"
  "--remap-path-prefix=$root=."
) -join [char]0x1f

function Assert-Clean($file) {
  $b = [IO.File]::ReadAllBytes($file)
  $text = [Text.Encoding]::GetEncoding(28591).GetString($b) + [Text.Encoding]::Unicode.GetString($b)
  foreach ($p in $env:USERPROFILE, $root, "\$env:USERNAME\", "/$env:USERNAME/") {
    if ($text.IndexOf($p, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$(Split-Path $file -Leaf) 里还有本机路径，不能发布" }
  }
}

function Sign-File($file) {
  if (-not $signtool) { return }
  & $signtool sign /sha1 $thumb /fd sha256 /tr $timestamp /td sha256 /q $file
  if ($LASTEXITCODE -ne 0) { throw "签名失败：$file" }
}

Push-Location $app
try {
  & npm run check
  if ($LASTEXITCODE -ne 0) { throw 'svelte-check 没通过' }
  # 命令行版是单独的包（见 src-tauri\cli\Cargo.toml），先编出来、签好名，再让安装包把它放进安装目录
  & cargo build --release -p uninstallpro-cli --manifest-path src-tauri\Cargo.toml
  if ($LASTEXITCODE -ne 0) { throw '命令行版编译失败' }
  Sign-File (Join-Path $app 'src-tauri\target\release\UninstallPro-cli.exe')

  # 只在发布时加的设置：把命令行版放进安装包；有证书时让 tauri 给主程序和安装包签名
  $extra = @{ bundle = @{ resources = @{ 'target/release/UninstallPro-cli.exe' = 'UninstallPro-cli.exe' } } }
  if ($signtool) {
    $extra.bundle.windows = @{ certificateThumbprint = $thumb; digestAlgorithm = 'sha256'; timestampUrl = $timestamp }
  }
  if ($updater) { $extra.bundle.createUpdaterArtifacts = $true }
  $extraConf = Join-Path $env:TEMP 'uninstallpro-release-conf.json'
  $extra | ConvertTo-Json -Depth 6 | Set-Content $extraConf -Encoding ASCII
  & npm run tauri build -- --config $extraConf
  if ($LASTEXITCODE -ne 0) { throw 'tauri build 失败' }
} finally { Pop-Location }

$rel = Join-Path $app 'src-tauri\target\release'
$exe = Join-Path $rel 'UninstallPro.exe'
$cli = Join-Path $rel 'UninstallPro-cli.exe'
$setup = Join-Path $rel "bundle\nsis\UninstallPro_${ver}_x64-setup.exe"
foreach ($f in $exe, $cli, $setup) { if (-not (Test-Path $f)) { throw "没有生成 $f" } }
# 安装包是压缩的，扫不出来；它装的就是这两个 exe
foreach ($f in $exe, $cli) { Assert-Clean $f }
Write-Host '脱敏检查通过：exe 里没有本机用户路径'

New-Item -ItemType Directory -Force $dist | Out-Null
$outExe   = Join-Path $dist "UninstallPro-$ver.exe"
$outCli   = Join-Path $dist "UninstallPro-cli-$ver.exe"
$outSetup = Join-Path $dist "UninstallPro-$ver-setup.exe"
Copy-Item $exe $outExe -Force
Copy-Item $cli $outCli -Force
Copy-Item $setup $outSetup -Force

if ($signtool) {
  foreach ($f in $outExe, $outCli, $outSetup) {
    $s = Get-AuthenticodeSignature $f
    if ($s.Status -ne 'Valid') { throw "签名检查没通过：$f（$($s.Status)）" }
  }
  Write-Host '三个文件的签名都有效'
}

$lines = foreach ($f in $outExe, $outCli, $outSetup) {
  $h = (Get-FileHash $f -Algorithm SHA256).Hash
  $mb = '{0:N1} MB' -f ((Get-Item $f).Length / 1MB)
  "{0}  {1}  {2}" -f (Split-Path $f -Leaf), $mb, $h
}
$lines | Set-Content (Join-Path $dist 'SHA256.txt') -Encoding UTF8
$lines

# ---------- latest.json：和三个文件一起上传到 GitHub 发布页（标签 v版本号）----------
if ($updater) {
  $sigFile = "$setup.sig"
  if (-not (Test-Path $sigFile)) { throw "没有生成 $sigFile" }
  $sig = (Get-Content $sigFile -Raw).Trim()
  # 签名里必须带版本号（tauri.conf.json 打开了 requireSignedVersion）
  $comment = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($sig))
  if ($comment -notmatch "version:$([regex]::Escape($ver))") { throw '更新签名里没有版本号，客户端会拒绝这个更新' }
  $notesFile = Join-Path $dist "notes-$ver.txt"
  $notes = if (Test-Path $notesFile) { (Get-Content $notesFile -Raw -Encoding UTF8).Trim() } else { '' }
  $latest = [ordered]@{
    version   = $ver
    notes     = $notes
    pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    platforms = [ordered]@{
      'windows-x86_64' = [ordered]@{
        signature = $sig
        url       = "https://github.com/DreamlandMX/UninstallPro/releases/download/v$ver/UninstallPro-$ver-setup.exe"
      }
    }
  }
  # 不带 BOM 的 UTF-8
  [IO.File]::WriteAllText((Join-Path $dist 'latest.json'), ($latest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding $false))
  Write-Host "已生成 dist\latest.json（更新说明取自 dist\notes-$ver.txt，没有就留空）"
}
