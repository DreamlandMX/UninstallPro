# 只在 Windows Sandbox 里运行：装一个假的程序「UPTest App」，它的卸载程序只删掉自己的 exe 和卸载项，
# 其余东西都留下来当残留。另外装一个同厂商的「UPTest Other」和一个用户文件，用来检查不会误删。
$ErrorActionPreference = 'Stop'
function Step($m) { Add-Content C:\up\out\progress.txt "$(Get-Date -f HH:mm:ss) $m" }
Step 'start'
if ($env:USERNAME -ne 'WDAGUtilityAccount') { throw '只能在 Windows Sandbox 里运行' }

$pub   = 'C:\Program Files\UPTest Labs'
$dir   = "$pub\UPTest App"
$other = "$pub\UPTest Other"
$exe   = "$dir\uptest.exe"
$ps    = 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe'
$U     = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'

New-Item -ItemType Directory -Force $dir, $other, "$dir\plugins" | Out-Null
Copy-Item C:\Windows\System32\cmd.exe $exe
Copy-Item C:\Windows\System32\cmd.exe "$dir\plugins\helper.exe"
Copy-Item C:\Windows\System32\cmd.exe "$other\other.exe"
Set-Content "$dir\readme.txt" 'UPTest App'

# 卸载程序：自己马上退出，留一个子进程 3 秒后才删卸载项（像 NSIS 那样），测试是否等子进程
@"
Remove-Item -LiteralPath '$exe' -Force
Start-Process '$ps' -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Start-Sleep 3; Remove-Item -LiteralPath ''$U\UPTestApp'' -Recurse -Force'
"@ | Set-Content "$dir\uninstall.ps1" -Encoding UTF8

function Add-Uninstall($key, $name, $loc, $cmd) {
  New-Item -Force "$U\$key" | Out-Null
  Set-ItemProperty "$U\$key" DisplayName $name
  Set-ItemProperty "$U\$key" Publisher 'UPTest Labs'
  Set-ItemProperty "$U\$key" DisplayVersion '1.0'
  Set-ItemProperty "$U\$key" InstallLocation $loc
  Set-ItemProperty "$U\$key" UninstallString $cmd
}
Add-Uninstall 'UPTestApp' 'UPTest App' $dir "`"$ps`" -NoProfile -ExecutionPolicy Bypass -File `"$dir\uninstall.ps1`""
Add-Uninstall 'UPTestOther' 'UPTest Other' $other "`"$other\other.exe`" /uninstall"

# 用户数据和缓存
New-Item -ItemType Directory -Force "$env:APPDATA\UPTest Labs\UPTest App", "$env:LOCALAPPDATA\UPTest App\cache", 'C:\ProgramData\UPTest App' | Out-Null
Set-Content "$env:APPDATA\UPTest Labs\UPTest App\settings.ini" '[ui]'
[IO.File]::WriteAllBytes("$env:LOCALAPPDATA\UPTest App\cache\blob.bin", (New-Object byte[] 5MB))
Set-Content 'C:\ProgramData\UPTest App\db.dat' 'db'

# 不能动的：同名的用户文档、同厂商另一个程序的设置
New-Item -ItemType Directory -Force "$env:USERPROFILE\Documents\UPTest App" | Out-Null
Set-Content "$env:USERPROFILE\Documents\UPTest App\my-project.txt" 'user data'
New-Item -Force 'HKCU:\Software\UPTest Labs\UPTest Other' | Out-Null
Set-ItemProperty 'HKCU:\Software\UPTest Labs\UPTest Other' Theme 'dark'

# 程序自己的注册表
New-Item -Force 'HKLM:\SOFTWARE\UPTest Labs\UPTest App' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\UPTest Labs\UPTest App' InstallDir $dir
New-Item -Force 'HKCU:\Software\UPTest Labs\UPTest App' | Out-Null
Set-ItemProperty 'HKCU:\Software\UPTest Labs\UPTest App' LastFile 'x'

# 开机自启、右键菜单、文件关联、App Paths
Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' 'UPTest App' "`"$exe`" /tray"
# 路径里有 *，PowerShell 会当成通配符（会遍历所有类型），所以用 reg.exe 写
& reg.exe add 'HKLM\SOFTWARE\Classes\*\shell\UPTest\command' /ve /d "\`"$exe\`" \`"%1\`"" /f | Out-Null
Step 'context menu done'
New-Item -Force 'HKLM:\SOFTWARE\Classes\.uptest' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Classes\.uptest' '(default)' 'UPTest.Document'
New-Item -Force 'HKLM:\SOFTWARE\Classes\UPTest.Document\shell\open\command' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Classes\UPTest.Document\shell\open\command' '(default)' "`"$exe`" `"%1`""
New-Item -Force 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\uptest.exe' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\uptest.exe' '(default)' $exe

Step 'registry done'
# 服务（程序文件不存在）和计划任务
& sc.exe create UPTestSvc binPath= "`"$dir\uptest-svc.exe`"" start= demand DisplayName= 'UPTest Service' | Out-Null
$act = New-ScheduledTaskAction -Execute $exe -Argument '/update'
$trg = New-ScheduledTaskTrigger -Daily -At 3am
Register-ScheduledTask -TaskPath '\UPTest\' -TaskName 'Updater' -Action $act -Trigger $trg -Force | Out-Null

# 快捷方式：开始菜单文件夹 + 桌面
$sh = New-Object -ComObject WScript.Shell
$sm = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\UPTest App"
New-Item -ItemType Directory -Force $sm | Out-Null
foreach ($l in "$sm\UPTest App.lnk", "$env:PUBLIC\Desktop\UPTest App.lnk") {
  $s = $sh.CreateShortcut($l); $s.TargetPath = $exe; $s.Save()
}
# ---------- 阶段 4：注册表页的假数据（名字都带 UPReg，路径 C:\UPRegGone 不存在） ----------
$gone = 'C:\UPRegGone'
$Run  = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
# 应该找到并默认勾选
Set-ItemProperty $Run 'UPReg Run' "`"$gone\run.exe`" /tray"
New-Item -Force 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\upreg.exe' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\upreg.exe' '(default)' 'C:\UPRegLater\apppath.exe'
New-Item -Force 'HKLM:\SOFTWARE\Classes\UPReg.Doc\shell\open\command' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Classes\UPReg.Doc\shell\open\command' '(default)' "`"$gone\upreg.exe`" `"%1`""
New-Item -Force 'HKLM:\SOFTWARE\Classes\.upreg\OpenWithProgids' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Classes\.upreg' '(default)' 'UPReg.Doc'
New-ItemProperty -Force 'HKLM:\SOFTWARE\Classes\.upreg\OpenWithProgids' 'UPReg.Missing' -PropertyType String -Value '' | Out-Null
New-Item -Force 'HKLM:\SOFTWARE\Classes\Directory\shell\UPReg\command' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\Classes\Directory\shell\UPReg\command' '(default)' "`"$gone\upreg.exe`" `"%1`""
New-Item -Force "$U\UPRegGone" | Out-Null
Set-ItemProperty "$U\UPRegGone" DisplayName 'UPReg Gone'
Set-ItemProperty "$U\UPRegGone" InstallLocation $gone
Set-ItemProperty "$U\UPRegGone" UninstallString "`"$gone\unins000.exe`""
# 已卸载软件留下的（之前的卸载里没清理的），remaining.json 由测试写入
New-Item -Force 'HKCU:\Software\UPReg Removed' | Out-Null
Set-ItemProperty 'HKCU:\Software\UPReg Removed' Theme 'dark'
# 应该找到但默认不选：厂商键（中）、Windows 目录下不存在的文件（低）
New-Item -Force 'HKLM:\SOFTWARE\UPRegVendor\Old Tool' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\UPRegVendor\Old Tool' InstallDir "$gone\OldTool"
Set-ItemProperty $Run 'UPReg Sys' 'C:\Windows\System32\upreg-missing.exe'
# 不应该找到
Set-ItemProperty $Run 'UPReg Valid' 'C:\Windows\System32\cmd.exe'
Set-ItemProperty $Run 'UPReg Usb' 'Z:\UPReg\x.exe'
New-Item -ItemType Directory -Force 'C:\UPRegLive' | Out-Null
Copy-Item C:\Windows\System32\cmd.exe 'C:\UPRegLive\live.exe'
New-Item -Force "$U\UPRegLive" | Out-Null
Set-ItemProperty "$U\UPRegLive" DisplayName 'UPReg Live'
Set-ItemProperty "$U\UPRegLive" InstallLocation 'C:\UPRegLive'
Set-ItemProperty "$U\UPRegLive" UninstallString '"C:\UPRegLive\live.exe" /uninstall'
New-Item -Force 'HKLM:\SOFTWARE\UPReg Live' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\UPReg Live' InstallDir "$gone\Live"
$msi = '{0B5E7C11-0000-4000-8000-0000005E9001}'
New-Item -Force "$U\$msi" | Out-Null
Set-ItemProperty "$U\$msi" DisplayName 'UPReg Msi'
Set-ItemProperty "$U\$msi" InstallLocation "$gone\Msi"
Set-ItemProperty "$U\$msi" UninstallString "MsiExec.exe /X$msi"
New-ItemProperty -Force "$U\$msi" WindowsInstaller -PropertyType DWord -Value 1 | Out-Null
Step 'registry stage 4 done'
# ---------- 阶段 6：孤儿项和启动项（名字都带 UPOrph，C:\UPOrphGone 不存在，C:\UPRegLive 存在） ----------
$og   = 'C:\UPOrphGone'
$live = 'C:\UPRegLive\live.exe'
# 孤儿项（高）：服务、计划任务、开机自启值、启动文件夹快捷方式
& sc.exe create UPOrphSvc binPath= "`"$og\svc.exe`"" start= demand DisplayName= 'UPOrph Service' | Out-Null
Register-ScheduledTask -TaskPath '\UPOrph\' -TaskName 'Gone' -Action (New-ScheduledTaskAction -Execute "$og\task.exe") -Trigger (New-ScheduledTaskTrigger -Daily -At 4am) -Force | Out-Null
Set-ItemProperty $Run 'UPOrph Run' "`"$og\run.exe`" /min"
$startup = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Startup"
New-Item -ItemType Directory -Force $startup | Out-Null
$s = $sh.CreateShortcut("$startup\UPOrph.lnk"); $s.TargetPath = "$og\lnk.exe"; $s.Save()
# 孤儿项（中）：文件夹还在，文件不在
Set-ItemProperty $Run 'UPOrph Half' 'C:\UPRegLive\gone.exe'
# 对照：目标存在的服务、计划任务、开机自启，以及 \Microsoft\ 下的任务
& sc.exe create UPOrphLiveSvc binPath= "`"$live`"" start= demand DisplayName= 'UPOrph Live Service' | Out-Null
Register-ScheduledTask -TaskPath '\UPOrph\' -TaskName 'Live' -Action (New-ScheduledTaskAction -Execute $live) -Trigger (New-ScheduledTaskTrigger -Daily -At 4am) -Force | Out-Null
Register-ScheduledTask -TaskPath '\Microsoft\UPOrph\' -TaskName 'Ms' -Action (New-ScheduledTaskAction -Execute $live) -Trigger (New-ScheduledTaskTrigger -Daily -At 4am) -Force | Out-Null
Set-ItemProperty $Run 'UPOrph LiveRun' "`"$live`" /tray"
Step 'stage 6 done'
# ---------- 第二期 A：批量卸载（名字都带 UPBatch） ----------
# Quiet：有 QuietUninstallString；Loud：只有普通卸载命令；Fail：卸载程序返回 1602，卸载项留着
# 卸载程序把「用哪种方式运行的」写到 C:\UPBatchMarks\<名字>.txt
New-Item -ItemType Directory -Force 'C:\UPBatchMarks' | Out-Null
foreach ($n in 'Quiet', 'Loud', 'Fail') {
  $bd = "C:\Program Files\UPBatch\$n"
  New-Item -ItemType Directory -Force $bd | Out-Null
  Copy-Item C:\Windows\System32\cmd.exe "$bd\upbatch.exe"
  if ($n -eq 'Fail') {
    "Set-Content 'C:\UPBatchMarks\$n.txt' 'ran'; exit 1602" | Set-Content "$bd\unins.ps1" -Encoding UTF8
  } else {
@"
param([switch]`$Silent)
Set-Content 'C:\UPBatchMarks\$n.txt' `$(if (`$Silent) { 'quiet' } else { 'normal' })
Remove-Item -LiteralPath '$bd\upbatch.exe' -Force
Remove-Item -LiteralPath '$U\UPBatch$n' -Recurse -Force
"@ | Set-Content "$bd\unins.ps1" -Encoding UTF8
  }
  New-Item -Force "$U\UPBatch$n" | Out-Null
  Set-ItemProperty "$U\UPBatch$n" DisplayName "UPBatch $n"
  Set-ItemProperty "$U\UPBatch$n" Publisher 'UPBatch Labs'
  Set-ItemProperty "$U\UPBatch$n" DisplayVersion '1.0'
  Set-ItemProperty "$U\UPBatch$n" InstallLocation $bd
  Set-ItemProperty "$U\UPBatch$n" UninstallString "`"$ps`" -NoProfile -ExecutionPolicy Bypass -File `"$bd\unins.ps1`""
  if ($n -eq 'Quiet') {
    Set-ItemProperty "$U\UPBatch$n" QuietUninstallString "`"$ps`" -NoProfile -ExecutionPolicy Bypass -File `"$bd\unins.ps1`" -Silent"
  }
  New-Item -ItemType Directory -Force "$env:APPDATA\UPBatch $n" | Out-Null
  Set-Content "$env:APPDATA\UPBatch $n\settings.ini" '[ui]'
  New-Item -Force "HKCU:\Software\UPBatch $n" | Out-Null
  Set-ItemProperty "HKCU:\Software\UPBatch $n" Theme 'dark'
}
Step 'batch done'
Step 'setup ok'
'setup ok'
