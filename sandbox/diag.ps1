# 诊断：沙盒里 Application Control 为什么拦截 dist 的 exe。结果写 C:\up\out\diag-package.txt
$out = 'C:\up\out'
$f = "$out\diag-package.txt"
Remove-Item $f, "$out\done-diag.txt" -Force -ErrorAction SilentlyContinue
function L($m) { Add-Content $f $m -Encoding UTF8 }
L "SAC VerifiedAndReputablePolicyState: $((Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy -ErrorAction SilentlyContinue).VerifiedAndReputablePolicyState)"
$dg = Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard -ErrorAction SilentlyContinue
L "UMCI: $($dg.UsermodeCodeIntegrityPolicyEnforcementStatus)  KMCI: $($dg.CodeIntegrityPolicyEnforcementStatus)"
L "CiTool policies:"
try { (& CiTool.exe -lp 2>&1 | Out-String) | ForEach-Object { L $_ } } catch { L "CiTool 失败 $_" }

New-Item -ItemType Directory -Force C:\uptest | Out-Null
$cases = @(
  @{ n = 'portable 原样 C:\dist'; p = 'C:\dist\UninstallPro-1.0.0.exe' },
  @{ n = 'portable 复制到 C:\uptest'; p = 'C:\uptest\UninstallPro.exe'; src = 'C:\dist\UninstallPro-1.0.0.exe' },
  @{ n = 'e2e 测试程序 C:\up\bin'; p = (Get-ChildItem C:\up\bin\*.exe -ErrorAction SilentlyContinue | Select-Object -First 1).FullName },
  @{ n = 'setup 复制到 C:\uptest'; p = 'C:\uptest\setup.exe'; src = 'C:\dist\UninstallPro-1.0.0-setup.exe'; args = '/?' }
)
foreach ($c in $cases) {
  if (-not $c.p) { L "[$($c.n)] 没有文件"; continue }
  if ($c.src) { Copy-Item $c.src $c.p -Force }
  try {
    $pr = Start-Process $c.p -ArgumentList $(if ($c.args) { $c.args } else { '--version' }) -PassThru -ErrorAction Stop
    Start-Sleep 4
    L "[$($c.n)] 启动成功 pid $($pr.Id)"
    Stop-Process -Id $pr.Id -Force -ErrorAction SilentlyContinue
  } catch { L "[$($c.n)] 失败: $($_.Exception.Message)" }
}
Get-Process UninstallPro -ErrorAction SilentlyContinue | Stop-Process -Force

L "`n=== CodeIntegrity/Operational 最近 3018/3033/3077/3089 等事件 ==="
Get-WinEvent -LogName 'Microsoft-Windows-CodeIntegrity/Operational' -MaxEvents 40 -ErrorAction SilentlyContinue |
  ForEach-Object { L "$($_.TimeCreated) id=$($_.Id): $($_.Message -replace '\s+', ' ')" }
"done" | Set-Content "$out\done-diag.txt"
