# 诊断：沙盒里 e2e.exe 为什么没有输出。结果写 C:\up\out\e2edbg.txt
$out = 'C:\up\out'
$f = "$out\e2edbg.txt"
Remove-Item $f, "$out\done-e2edbg.txt" -Force -ErrorAction SilentlyContinue
function L($m) { Add-Content $f $m -Encoding UTF8 }
$exe = 'C:\up\bin\e2e.exe'
. C:\up\sac-off.ps1
Disable-SandboxSac $f
L "exists: $(Test-Path $exe)  size: $((Get-Item $exe -ErrorAction SilentlyContinue).Length)"
L "SAC state: $((Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy -ErrorAction SilentlyContinue).VerifiedAndReputablePolicyState)"

# 1. 和 run.ps1 一样用 & 调用
try {
  $o = & $exe --list --ignored 2>&1 | Out-String
  L "[& 调用] LASTEXITCODE=$LASTEXITCODE 输出前 400 字：$($o.Substring(0, [Math]::Min(400, $o.Length)))"
} catch { L "[& 调用] 异常：$($_.Exception.GetType().Name) $($_.Exception.Message)" }

# 2. Start-Process，拿到真实退出码
foreach ($p in $exe, 'C:\uptest\e2e.exe') {
  if ($p -like 'C:\uptest*') { New-Item -ItemType Directory -Force C:\uptest | Out-Null; Copy-Item $exe $p -Force }
  try {
    $pr = Start-Process $p -ArgumentList '--list', '--ignored' -Wait -PassThru -NoNewWindow -RedirectStandardOutput "$out\e2edbg-stdout.txt" -RedirectStandardError "$out\e2edbg-stderr.txt" -ErrorAction Stop
    L ("[Start-Process $p] exit=0x{0:X8}  stdout={1}B stderr={2}" -f $pr.ExitCode, (Get-Item "$out\e2edbg-stdout.txt").Length, (Get-Content "$out\e2edbg-stderr.txt" -Raw))
  } catch { L "[Start-Process $p] 异常：$($_.Exception.Message)" }
}

# 3. 旧的 UninstallPro.exe 能不能启动（对照）
try {
  $pr = Start-Process C:\up\bin\UninstallPro.exe -PassThru -ErrorAction Stop; Start-Sleep 3
  L "[对照 UninstallPro.exe] 启动 pid $($pr.Id) 退出=$($pr.HasExited)"; Stop-Process -Id $pr.Id -Force -ErrorAction SilentlyContinue
} catch { L "[对照 UninstallPro.exe] 异常：$($_.Exception.Message)" }

L "`n=== CodeIntegrity 最近事件 ==="
Get-WinEvent -LogName 'Microsoft-Windows-CodeIntegrity/Operational' -MaxEvents 15 -ErrorAction SilentlyContinue |
  ForEach-Object { L "$($_.TimeCreated) id=$($_.Id): $(($_.Message -replace '\s+', ' ').Substring(0, [Math]::Min(300, ($_.Message -replace '\s+', ' ').Length)))" }
L "`n=== Application 日志错误 ==="
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 2 } -MaxEvents 5 -ErrorAction SilentlyContinue |
  ForEach-Object { L "$($_.TimeCreated) $($_.ProviderName) id=$($_.Id): $(($_.Message -replace '\s+', ' ').Substring(0, [Math]::Min(300, ($_.Message -replace '\s+', ' ').Length)))" }
'done' | Set-Content "$out\done-e2edbg.txt"
