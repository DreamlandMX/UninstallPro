# Sandbox 登录后自动运行：装假程序 → 跑端到端测试 → 结果写到 C:\up\out
$out = 'C:\up\out'
New-Item -ItemType Directory -Force $out | Out-Null
Remove-Item "$out\*" -Force -ErrorAction SilentlyContinue
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')
"admin=$admin user=$env:USERNAME" | Set-Content "$out\env.txt"
# 沙盒默认开着智能应用控制，会拦未签名的测试程序
. C:\up\sac-off.ps1
Disable-SandboxSac "$out\env.txt"
& C:\up\setup-fake.ps1 *> "$out\setup.txt"
$env:UP_SANDBOX = '1'
$env:UP_OUT = $out

# 运行一个测试；启动失败（比如被拦截）也写进 console 文件，退出码记为 -1
function Run-E2e($name, $file) {
  try {
    & C:\up\bin\e2e.exe $name --ignored --nocapture --test-threads=1 *> "$out\$file"
    return $LASTEXITCODE
  } catch {
    "启动失败：$($_.Exception.Message)" | Set-Content "$out\$file"
    return -1
  }
}
$e1 = Run-E2e sandbox_e2e console.txt
$e5 = Run-E2e batch_e2e console-batch.txt
$e2 = Run-E2e registry_e2e console-registry.txt
$e3 = Run-E2e space_e2e console-space.txt
$e4 = Run-E2e orphan_e2e console-orphans.txt
$e6 = Run-E2e disk_e2e console-disk.txt
$e7 = Run-E2e forced_e2e console-forced.txt
$e9 = Run-E2e ext_e2e console-ext.txt
$e10 = Run-E2e trace_e2e console-trace.txt
$e11 = Run-E2e cli_e2e console-cli.txt
$wg = & C:\up\install-winget.ps1
"winget installed=$wg" | Add-Content "$out\env.txt"
$e8 = Run-E2e winget_e2e console-winget.txt
"exit $e1 $e2 $e3 $e4 batch $e5 disk $e6 forced $e7 winget $e8 ext $e9 trace $e10 cli $e11" | Set-Content "$out\done.txt"
