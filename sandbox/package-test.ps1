# 只在 Windows Sandbox 里运行：测试 dist\ 里的单文件版和安装包。结果写到 C:\up\out\report-package.txt
$out = 'C:\up\out'
New-Item -ItemType Directory -Force $out | Out-Null
Remove-Item "$out\*-package*", "$out\done-package.txt" -Force -ErrorAction SilentlyContinue
$report = "$out\report-package.txt"
$script:fails = 0
function Line($m) { Add-Content $report $m -Encoding UTF8 }
function Check($ok, $what) {
  if (-not $ok) { $script:fails++ }
  Line ("[{0}] {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' })), $what)
}
if ($env:USERNAME -ne 'WDAGUtilityAccount') { Line '只能在 Windows Sandbox 里运行'; exit 1 }
. C:\up\sac-off.ps1
Disable-SandboxSac $report

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
function Shot($name) {
  $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$out\$name-package.png", [Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
}
function Procs { @(Get-Process UninstallPro -ErrorAction SilentlyContinue) }
function WaitWindow($sec) {
  for ($i = 0; $i -lt $sec; $i++) {
    $p = Procs | Where-Object { $_.MainWindowHandle -ne 0 }
    if ($p) { return $p }
    Start-Sleep 1
  }
  $null
}

$ver = '1.0.0'
$portable = "C:\dist\UninstallPro-$ver.exe"
$setup = "C:\dist\UninstallPro-$ver-setup.exe"
$wv = (Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}' -ErrorAction SilentlyContinue).pv
Line "WebView2: $wv"

# ---------- 1. 单文件版 ----------
$desk = "$env:USERPROFILE\Desktop\UninstallPro.exe"
Copy-Item $portable $desk -Force
Start-Process $desk
$p = WaitWindow 30
Check ($null -ne $p) "单文件版启动并出现窗口（$($p.MainWindowTitle)）"
Start-Sleep 8
Shot 'portable'
Check ((Procs).Count -ge 1) '启动 8 秒后进程仍在'
Check (Test-Path "$env:LOCALAPPDATA\com.uninstallpro.app") 'WebView2 数据目录已创建'
$before = (Procs).Count
Start-Process $desk
Start-Sleep 6
Check ((Procs).Count -eq $before) "再次启动没有多开（$((Procs).Count) 个进程）"
Procs | Stop-Process -Force
Start-Sleep 2

# ---------- 2. 安装包 ----------
$marker = "$env:LOCALAPPDATA\UninstallPro\keep-me.txt"
New-Item -ItemType Directory -Force (Split-Path $marker) | Out-Null
Set-Content $marker 'history'
$t = Get-Date
$ip = Start-Process $setup -ArgumentList '/S' -Wait -PassThru
Line ("安装用时 {0:N1}s，退出代码 {1}" -f ((Get-Date) - $t).TotalSeconds, $ip.ExitCode)
$dir = 'C:\Program Files\UninstallPro'
Check (Test-Path "$dir\UninstallPro.exe") '装到了 C:\Program Files\UninstallPro'
$U = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UninstallPro'
$u = Get-ItemProperty $U -ErrorAction SilentlyContinue
Check ($null -ne $u -and $u.DisplayVersion -eq $ver) "注册了卸载项（$($u.DisplayName) $($u.DisplayVersion)）"
$lnk = Get-ChildItem "$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter 'UninstallPro*.lnk' -ErrorAction SilentlyContinue
Check ($lnk.Count -ge 1) "开始菜单有快捷方式（$($lnk.FullName -join ', ')）"
# 命令行版随安装包装在同一个文件夹
$cliExe = "$dir\UninstallPro-cli.exe"
Check (Test-Path $cliExe) '安装目录里有 UninstallPro-cli.exe'
if (Test-Path $cliExe) {
  $h = & $cliExe --help 2>&1 | Out-String
  Check ($LASTEXITCODE -eq 0 -and $h -match '--uninstall') "命令行版能运行（--help 退出 $LASTEXITCODE）"
  $l = & $cliExe --list 2>&1 | Out-String
  Check ($LASTEXITCODE -eq 0 -and $l -match 'UninstallPro') "命令行版 --list 列出了 UninstallPro 自己（退出 $LASTEXITCODE）"
}
Start-Process "$dir\UninstallPro.exe"
$p = WaitWindow 30
Check ($null -ne $p) '安装版启动并出现窗口'
Start-Sleep 6
Shot 'installed'
Procs | Stop-Process -Force
Start-Sleep 2

# ---------- 3. 卸载安装包 ----------
$cmd = $u.UninstallString -replace '"', ''
Start-Process $cmd -ArgumentList '/S' -Wait
for ($i = 0; $i -lt 30 -and (Test-Path "$dir\UninstallPro.exe"); $i++) { Start-Sleep 1 }
Check (-not (Test-Path "$dir\UninstallPro.exe")) '卸载后程序文件已删除'
Check (-not (Test-Path "$dir\UninstallPro-cli.exe")) '卸载后命令行版也已删除'
Check (-not (Test-Path $U)) '卸载后卸载项已删除'
Check (Test-Path $marker) '卸载后保留了 %LOCALAPPDATA%\UninstallPro（卸载历史和备份）'

$Error | ForEach-Object { "$_`n  at $($_.InvocationInfo.PositionMessage)" } | Out-File "$out\errors-package.txt" -Encoding UTF8
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 2; StartTime = (Get-Date).AddMinutes(-10) } -ErrorAction SilentlyContinue |
  ForEach-Object { "$($_.TimeCreated) $($_.ProviderName): $($_.Message)" } | Out-File "$out\events-package.txt" -Encoding UTF8
Line "=== $script:fails 项失败 ==="
"exit $script:fails" | Set-Content "$out\done-package.txt"
