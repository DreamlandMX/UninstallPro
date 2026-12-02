// 第二期 F：安装追踪（由 e2e.rs 末尾 include!；只在 Windows Sandbox 里运行）

/// 假安装包（PowerShell 脚本）放进安装目录、Roaming 数据、两个注册表键、服务、计划任务、开机自启、
/// 开始菜单文件夹、公共桌面文件和卸载项，装完后留一个长时间运行的进程，还往 Temp 里写杂项。
/// 它的卸载程序只删安装目录和卸载项。检查：追踪记录到了这些东西，卸载后作为残留列出、清理、再还原。
const TRACE_INSTALLER: &str = r#"
Start-Transcript -Path "$env:UP_OUT\trace-installer.txt" -Force | Out-Null
Set-Location C:\
$dir = 'C:\Program Files\UPTrace'
New-Item -ItemType Directory -Force $dir | Out-Null
Set-Content "$dir\uptrace.exe" 'fake'
@'
Set-Location C:\
Remove-Item 'C:\Program Files\UPTrace' -Recurse -Force
Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UPTrace' -Recurse -Force
'@ | Set-Content "$dir\unins.ps1"
New-Item -ItemType Directory -Force "$env:APPDATA\UPTrace Data" | Out-Null
Set-Content "$env:APPDATA\UPTrace Data\settings.ini" 'a=1'
New-Item -Force 'HKLM:\SOFTWARE\ZqTrace Soft\Engine' | Out-Null
Set-ItemProperty 'HKLM:\SOFTWARE\ZqTrace Soft\Engine' Path $dir
New-Item -Force 'HKCU:\Software\ZqTrace Prefs' | Out-Null
Set-ItemProperty 'HKCU:\Software\ZqTrace Prefs' Theme 'dark'
& sc.exe create UPTraceSvc binPath= "`"$dir\uptrace.exe`"" start= demand DisplayName= 'UPTrace Service' | Out-Null
Register-ScheduledTask -TaskPath '\UPTrace\' -TaskName 'Update' -Action (New-ScheduledTaskAction -Execute "$dir\uptrace.exe" -Argument '/update') -Trigger (New-ScheduledTaskTrigger -Daily -At 9am) -Force | Out-Null
Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' 'UPTrace Tray' "`"$dir\uptrace.exe`" /tray"
$sm = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\UPTrace"
New-Item -ItemType Directory -Force $sm | Out-Null
Set-Content "$sm\UPTrace.url" "[InternetShortcut]`r`nURL=file:///C:/Program%20Files/UPTrace/uptrace.exe"
Set-Content "$env:PUBLIC\Desktop\UPTrace.url" "[InternetShortcut]`r`nURL=file:///C:/Program%20Files/UPTrace/uptrace.exe"
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Temp\UPTraceNoise" | Out-Null
Set-Content "$env:LOCALAPPDATA\Temp\UPTraceNoise\x.dat" 'noise'
$U = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UPTrace'
New-Item -Force $U | Out-Null
Set-ItemProperty $U DisplayName 'UPTrace'
Set-ItemProperty $U Publisher 'UPTrace Soft'
Set-ItemProperty $U DisplayVersion '1.0'
Set-ItemProperty $U InstallLocation $dir
Set-ItemProperty $U UninstallString "`"$PSHOME\powershell.exe`" -NoProfile -ExecutionPolicy Bypass -File `"$dir\unins.ps1`""
# 装完后「自己打开了软件」：一个长时间运行的进程
Stop-Transcript | Out-Null
Start-Process -FilePath "$env:SystemRoot\System32\ping.exe" -ArgumentList '-n','900','127.0.0.1' -WorkingDirectory 'C:\' -WindowStyle Hidden
"#;

#[test]
#[ignore]
fn trace_e2e() {
    use crate::trace::{self, shot};
    use std::path::PathBuf;

    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };
    let finish = |r: &mut Report| {
        r.line(format!("=== {} 项失败 ===", r.fails));
        std::fs::write(out.join("report-trace.txt"), &r.text).unwrap();
    };

    let appdata = std::env::var("APPDATA").unwrap();
    let local = std::env::var("LOCALAPPDATA").unwrap();
    let public = std::env::var("PUBLIC").unwrap_or(r"C:\Users\Public".into());
    let pdata = std::env::var("ProgramData").unwrap_or(r"C:\ProgramData".into());
    let win = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    let app_dir = r"C:\Program Files\UPTrace";
    let ukey = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UPTrace";
    let eq = |a: &str, b: &str| a.eq_ignore_ascii_case(b);

    // 安装包放在 Temp（快照不看 Temp）
    let setup_dir = PathBuf::from(&local).join(r"Temp\uptrace-setup");
    std::fs::create_dir_all(&setup_dir).unwrap();
    let script = setup_dir.join("install.ps1");
    // PowerShell 5 按系统代码页读没有 BOM 的脚本，脚本里有中文注释，所以加 BOM
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(TRACE_INSTALLER.as_bytes());
    std::fs::write(&script, bytes).unwrap();

    // ---------- 1. 安装前状态 ----------
    let t = Instant::now();
    let before = shot::take();
    r.line(format!(
        "安装前：{} 个键、{} 个文件夹、{} 个文件、{} 个服务、{} 个任务、{} 个程序（{:.1}s）",
        before.reg_keys.len(), before.dirs.len(), before.files.len(), before.services.len(), before.tasks.len(),
        before.programs.len(), t.elapsed().as_secs_f32()
    ));
    r.check(!before.tasks.is_empty(), "管理员身份能读到计划任务");
    r.check(!reg::key_exists(ukey), "安装前没有 UPTrace 卸载项");

    // ---------- 2. 运行安装包；装完后还有进程在跑，相当于点「已经装完了」 ----------
    let launch = command::Launch {
        exe: PathBuf::from(&win).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        args: format!(r#" -NoProfile -ExecutionPolicy Bypass -File "{}""#, script.display()),
        msi: false,
        appx: None,
    };
    let t = Instant::now();
    let run = runner::Running::start(&launch).expect("启动安装包");
    let mut early = false;
    let mut seen_key: Option<Instant> = None;
    while run.active() > 0 && t.elapsed() < Duration::from_secs(120) {
        if seen_key.is_none() && reg::key_exists(ukey) {
            seen_key = Some(Instant::now());
        }
        // 卸载项出现后再等 5 秒让脚本走完
        if seen_key.is_some_and(|s| s.elapsed() > Duration::from_secs(5)) {
            early = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    r.check(
        early && run.active() > 0,
        format!("安装包装完后还有进程在跑，用「已经装完了」结束等待（{:.1}s，还有 {} 个进程）", t.elapsed().as_secs_f32(), run.active()),
    );

    // ---------- 3. 安装后状态、对比 ----------
    let t = Instant::now();
    let after = shot::take();
    let mut items = trace::diff(&before, &after);
    let programs = trace::new_programs(&before, &after);
    trace::assign_owners(&mut items, &programs);
    let suggested = trace::suggest(&programs, &items);
    r.line(format!("--- 对比：{} 项，新程序 {} 个（{:.1}s）---", items.len(), programs.len(), t.elapsed().as_secs_f32()));
    for it in &items {
        r.line(format!(
            "{:?} {}{}{}{}",
            it.kind,
            it.target,
            it.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default(),
            if it.driver { " (driver)" } else { "" },
            it.owner.as_deref().map(|o| format!(" owner={o}")).unwrap_or_default()
        ));
    }
    for p in &programs {
        r.line(format!("新程序：{} ({:?})", p.name, p.reg_key));
    }
    let Some(prog) = programs.iter().find(|p| p.name == "UPTrace").cloned() else {
        r.check(false, "新程序里有 UPTrace");
        finish(&mut r);
        panic!("没找到 UPTrace");
    };
    r.check(true, "新程序里有 UPTrace");
    r.check(suggested.as_deref() == Some(prog.id.as_str()), format!("默认选 UPTrace：{suggested:?}"));

    let has = |kind: LeftoverKind, pred: &dyn Fn(&trace::TraceItem) -> bool| items.iter().any(|i| i.kind == kind && pred(i));
    let roaming = format!(r"{appdata}\UPTrace Data");
    let start_menu = format!(r"{pdata}\Microsoft\Windows\Start Menu\Programs\UPTrace");
    let desktop = format!(r"{public}\Desktop\UPTrace.url");
    let expect: Vec<(&str, LeftoverKind, Box<dyn Fn(&trace::TraceItem) -> bool>)> = vec![
        ("安装目录", LeftoverKind::Dir, Box::new(|i: &trace::TraceItem| eq(&i.target, app_dir) && i.owner.as_deref() == Some(prog.id.as_str()))),
        ("Roaming 数据", LeftoverKind::Dir, Box::new(|i: &trace::TraceItem| eq(&i.target, &roaming))),
        ("HKLM 键（只记最上层）", LeftoverKind::RegKey, Box::new(|i: &trace::TraceItem| eq(&i.target, r"HKLM\SOFTWARE\ZqTrace Soft"))),
        ("HKCU 键", LeftoverKind::RegKey, Box::new(|i: &trace::TraceItem| eq(&i.target, r"HKCU\Software\ZqTrace Prefs"))),
        ("服务", LeftoverKind::Service, Box::new(|i: &trace::TraceItem| i.name.as_deref() == Some("UPTraceSvc") && !i.driver)),
        ("计划任务", LeftoverKind::Task, Box::new(|i: &trace::TraceItem| eq(&i.target, r"\UPTrace\Update"))),
        ("开机自启", LeftoverKind::RegValue, Box::new(|i: &trace::TraceItem| i.value.as_deref() == Some("UPTrace Tray"))),
        ("开始菜单文件夹", LeftoverKind::Dir, Box::new(|i: &trace::TraceItem| eq(&i.target, &start_menu))),
        ("公共桌面文件", LeftoverKind::File, Box::new(|i: &trace::TraceItem| eq(&i.target, &desktop))),
    ];
    for (what, kind, pred) in &expect {
        r.check(has(*kind, pred.as_ref()), format!("记录到：{what}"));
    }
    r.check(!items.iter().any(|i| i.target.to_ascii_lowercase().contains(r"\temp\")), "没有记录 Temp 里的杂项");
    r.check(!items.iter().any(|i| i.target.to_ascii_lowercase().contains(r"\engine")), "没有记录新键下面的子键");
    r.check(!items.iter().any(|i| i.target.to_ascii_lowercase().contains(r"\uptrace\uptrace.exe")), "没有记录新文件夹里面的文件");

    // ---------- 4. 保存（去掉一项看看「取消勾选」生效） ----------
    let skip = items.iter().find(|i| i.kind == LeftoverKind::Dir && eq(&i.target, &start_menu)).map(|i| i.id);
    let unchecked: Vec<usize> = skip.into_iter().collect();
    let kept = trace::finalize(&items, &prog.id, &unchecked);
    r.check(kept.len() + unchecked.len() <= items.len() && !kept.iter().any(|i| eq(&i.target, &start_menu)), format!("取消勾选的不保存（保存 {} 项）", kept.len()));
    let dir = trace::root().unwrap();
    let mut at = cleanup::journal::now_ms();
    while dir.join(format!("{at}.json")).exists() {
        at += 1;
    }
    let rec = trace::Trace {
        id: at.to_string(),
        installer: script.display().to_string(),
        at,
        program_key: prog.reg_key.clone().unwrap_or_else(|| prog.id.clone()),
        program_name: prog.name.clone(),
        also: programs.iter().filter(|o| o.id != prog.id).map(|o| o.name.clone()).collect(),
        items: kept,
        used_at: None,
    };
    let saved = rec.save_in(&dir);
    r.check(saved.is_ok(), format!("保存记录：{saved:?}"));
    r.check(trace::for_program(ukey).is_some_and(|t| t.id == rec.id), "按卸载项找得到记录");

    // ---------- 5. 卸载（只删安装目录和卸载项） ----------
    let list = inventory::list_all();
    let Some(p) = list.iter().find(|p| p.name == "UPTrace").cloned() else {
        r.check(false, "程序列表里有 UPTrace");
        finish(&mut r);
        panic!("列表里没有 UPTrace");
    };
    let idx = (Index::build(), regkeys::SoftwareRoots::scan());
    let snap = snapshot::build(&p, &list, &idx);
    r.check(snap.trace.as_ref().is_some_and(|t| t.id == rec.id), "卸载快照带上了安装记录");
    let ul = command::prepare(&p);
    r.check(ul.is_ok(), format!("卸载命令：{:?}", ul.as_ref().map(|l| l.command_line())));
    let (waited, code) = run_and_wait(&ul.unwrap());
    r.line(format!("卸载程序结束（{:.1}s，exit {code:?}）", waited.as_secs_f32()));
    r.check(!reg::key_exists(ukey) && !Path::new(app_dir).exists(), "卸载程序删掉了安装目录和卸载项");

    // ---------- 6. 残留 ----------
    let now = inventory::list_all();
    let others = scan::Others::from(&now, &p.id);
    let found = scan::scan(&snap, &others);
    r.line(format!("--- 残留 {} 项 ---", found.len()));
    for l in &found {
        r.line(describe(l));
    }
    let traced = |pred: &dyn Fn(&Leftover) -> bool| found.iter().find(|l| pred(l) && l.reason.starts_with("安装时记录"));
    let want: Vec<(&str, Box<dyn Fn(&Leftover) -> bool>)> = vec![
        ("Roaming 数据", Box::new(|l: &Leftover| eq(&l.target, &roaming))),
        ("HKLM 键", Box::new(|l: &Leftover| eq(&l.target, r"HKLM\SOFTWARE\ZqTrace Soft"))),
        ("HKCU 键", Box::new(|l: &Leftover| eq(&l.target, r"HKCU\Software\ZqTrace Prefs"))),
        ("服务", Box::new(|l: &Leftover| l.kind == LeftoverKind::Service && l.name.as_deref() == Some("UPTraceSvc"))),
        ("计划任务", Box::new(|l: &Leftover| l.kind == LeftoverKind::Task && l.target.contains("UPTrace"))),
        ("开机自启", Box::new(|l: &Leftover| l.kind == LeftoverKind::RegValue && l.value.as_deref() == Some("UPTrace Tray"))),
        ("公共桌面文件", Box::new(|l: &Leftover| eq(&l.target, &desktop))),
    ];
    for (what, pred) in &want {
        match traced(pred.as_ref()) {
            Some(l) => r.check(l.checked && l.blocked.is_none(), format!("按安装记录找到并勾选：{what}")),
            None => r.check(false, format!("按安装记录找到并勾选：{what}（没找到）")),
        }
    }
    r.check(
        found.iter().find(|l| eq(&l.target, &start_menu)).is_none_or(|l| !l.reason.starts_with("安装时记录")),
        "取消勾选没保存的项不按安装记录列出",
    );

    // ---------- 7. 清理，记录用掉 ----------
    let chosen: Vec<Leftover> = found.iter().filter(|l| l.checked && l.blocked.is_none()).cloned().collect();
    let mut j = Journal::new(p.name.clone(), p.publisher.clone(), p.version.clone());
    j.ran_uninstaller = true;
    j.trace = snap.trace.as_ref().map(|t| t.id.clone());
    let res = cleanup::clean(&chosen, &mut j, &others.dirs, cleanup::DeleteMode::Recycle);
    r.check(res.is_ok(), format!("清理 {} 项：{res:?}", chosen.len()));
    if let Some(id) = &j.trace {
        let _ = trace::mark_used(id);
    }
    for l in &chosen {
        r.check(!exists(l), format!("已删除：{}", describe(l)));
    }
    r.check(!system::service_registered("UPTraceSvc"), "服务管理器里已没有 UPTraceSvc");
    r.check(trace::for_program(ukey).is_none(), "记录用过后不再使用");
    r.check(dir.join(format!("{}.json", rec.id)).exists(), "用过的记录文件还留着");
    r.check(Journal::load(&j.id).is_ok_and(|j| j.trace.as_deref() == Some(rec.id.as_str())), "历史记录里写了用到的安装记录");

    // ---------- 8. 还原 ----------
    let mut j2 = Journal::load(&j.id).unwrap();
    let res = cleanup::undo(&mut j2);
    r.check(res.is_ok(), format!("还原：{res:?}"));
    for l in &chosen {
        r.check(exists(l), format!("已还原：{:?} {}{}", l.kind, l.target, l.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default()));
    }
    r.check(system::service_registered("UPTraceSvc"), "还原后服务管理器能查到 UPTraceSvc");

    // 收尾：结束长时间运行的进程
    let _ = std::process::Command::new("taskkill.exe").args(["/F", "/IM", "ping.exe"]).output();

    finish(&mut r);
    assert_eq!(r.fails, 0, "有检查没通过，见 report-trace.txt");
}
