# 只在 Windows Sandbox 里运行：关掉沙盒自己的智能应用控制（Smart App Control），
# 否则我们自己编译、没有签名的 exe 都会被拦。只改沙盒的注册表，关掉沙盒就丢弃，不影响本机。
# 用法：. C:\up\sac-off.ps1 ；返回 $true 表示现在可以运行未签名程序
function Disable-SandboxSac([string]$log) {
  if ($env:USERNAME -ne 'WDAGUtilityAccount') { throw '只能在 Windows Sandbox 里运行' }
  $key = 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy'
  $before = (Get-ItemProperty $key -ErrorAction SilentlyContinue).VerifiedAndReputablePolicyState
  if ($before -ne 0) {
    Set-ItemProperty $key VerifiedAndReputablePolicyState 0 -Type DWord
    $r = & CiTool.exe --refresh --json 2>&1 | Out-String
    if ($log) { Add-Content $log "SAC $before -> 0, CiTool: $($r.Trim())" }
  } elseif ($log) { Add-Content $log 'SAC 已经是关闭的' }
}
