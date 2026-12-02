// 第二期 C：强制卸载列表外的程序（由 e2e.rs 末尾 include!；只在 Windows Sandbox 里运行）

/// 强制卸载：一个卸载项已经没了的程序，从它的 exe / 快捷方式 / 文件夹 / 进程出发，结束进程、扫描、清理、还原
#[test]
#[ignore]
fn forced_e2e() {
    use crate::uninstall::forced::{self, ForceInput};
    use std::fs;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };
    let eq = |a: &str, b: &str| a.trim_end_matches('\\').eq_ignore_ascii_case(b.trim_end_matches('\\'));

    let appdata = std::env::var("APPDATA").unwrap();
    let local = std::env::var("LOCALAPPDATA").unwrap();
    let win = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    let sys32 = PathBuf::from(&win).join("System32");

    // ---------- 准备：一个卸载项已经被删掉的程序 ----------
    let dir = PathBuf::from(r"C:\Program Files\UPForce");
    let exe = dir.join("upforce.exe");
    let helper = dir.join("upforce-helper.exe");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("data")).unwrap();
    // 主程序用测试程序自己的副本：没有版本信息，名字应该退回到文件夹名
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    fs::copy(sys32.join("PING.EXE"), &helper).unwrap();
    fs::write(dir.join(r"data\db.bin"), vec![7u8; 1024 * 1024]).unwrap();
    let roaming = PathBuf::from(&appdata).join("UPForce");
    let cache = PathBuf::from(&local).join(r"UPForce\cache");
    fs::create_dir_all(&roaming).unwrap();
    fs::create_dir_all(&cache).unwrap();
    fs::write(roaming.join("settings.ini"), "[ui]").unwrap();
    fs::write(cache.join("blob.bin"), vec![1u8; 2 * 1024 * 1024]).unwrap();
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (k, _) = hkcu.create_subkey(r"Software\UPForce").unwrap();
    k.set_value("LastFile", &"x").unwrap();
    let lnk = PathBuf::from(&appdata).join(r"Microsoft\Windows\Start Menu\Programs\UPForce.lnk");
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Save()",
        lnk.display(),
        exe.display()
    );
    let made = Command::new(sys32.join(r"WindowsPowerShell\v1.0\powershell.exe")).args(["-NoProfile", "-Command", &ps]).output();
    r.check(made.is_ok_and(|o| o.status.success()) && lnk.exists(), "开始菜单里有一个指向 upforce.exe 的快捷方式");

    // 一个「已安装」的程序（有卸载项）：它的文件应该转到正常卸载
    let inst = PathBuf::from(r"C:\UPForceInstalled");
    fs::create_dir_all(&inst).unwrap();
    fs::copy(sys32.join("PING.EXE"), inst.join("inst.exe")).unwrap();
    let hklm = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let (u, _) = hklm.create_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UPForceInstalled").unwrap();
    u.set_value("DisplayName", &"UPForce Installed").unwrap();
    u.set_value("InstallLocation", &inst.to_string_lossy().into_owned()).unwrap();
    u.set_value("UninstallString", &format!("\"{}\" /x", inst.join("inst.exe").display())).unwrap();

    // 它的一个程序正在运行；另外开一个系统里的 ping 当「系统进程」
    let mut child = Command::new(&helper).args(["-n", "600", "127.0.0.1"]).stdout(Stdio::null()).spawn().expect("启动 helper");
    let mut sys_child = Command::new(sys32.join("PING.EXE")).args(["-n", "600", "127.0.0.1"]).stdout(Stdio::null()).spawn().expect("启动 ping");
    std::thread::sleep(Duration::from_millis(800));

    let programs = inventory::list_all();
    r.check(!programs.iter().any(|p| p.name.contains("UPForce") && p.name != "UPForce Installed"), "UPForce 不在程序列表里");
    r.check(programs.iter().any(|p| p.name == "UPForce Installed"), "UPForce Installed 在程序列表里");

    // ---------- 识别 ----------
    let dir_s = dir.to_string_lossy().into_owned();
    for (what, input) in [
        ("exe", ForceInput::File { path: exe.to_string_lossy().into_owned() }),
        ("快捷方式", ForceInput::File { path: lnk.to_string_lossy().into_owned() }),
        ("文件夹", ForceInput::Folder { path: dir_s.clone() }),
        ("进程", ForceInput::Process { pid: child.id() }),
    ] {
        match forced::resolve(&input, &programs) {
            Ok(t) => {
                r.line(format!("{what} → {} / {} / 发布者 {:?} / 运行中 {:?}", t.dir, t.name, t.publisher, t.running.iter().map(|p| &p.path).collect::<Vec<_>>()));
                r.check(eq(&t.dir, &dir_s) && t.matched.is_none(), format!("从{what}认出安装文件夹 {}", t.dir));
                r.check(t.name == "UPForce", format!("从{what}认出名字（按主程序认，没有版本信息时用文件夹名）：{}", t.name));
                r.check(t.running.iter().any(|p| p.path.to_ascii_lowercase().ends_with("upforce-helper.exe") && p.pids.contains(&child.id())), format!("从{what}看到正在运行的 helper"));
            }
            Err(e) => r.check(false, format!("从{what}识别失败：{e}")),
        }
    }
    let m = forced::resolve(&ForceInput::File { path: inst.join("inst.exe").to_string_lossy().into_owned() }, &programs);
    r.check(
        m.as_ref().is_ok_and(|t| t.matched.as_ref().is_some_and(|x| x.name == "UPForce Installed")),
        format!("已安装程序的文件转到它的正常卸载：{:?}", m.map(|t| t.matched)),
    );
    let v = forced::version_info(&sys32.join("PING.EXE"));
    r.check(v.company.as_deref().is_some_and(|c| c.contains("Microsoft")), format!("能读 exe 的版本信息：{v:?}"));
    for (what, input) in [
        ("Program Files 根目录", ForceInput::Folder { path: r"C:\Program Files".into() }),
        ("Windows 里的 exe", ForceInput::File { path: sys32.join("notepad.exe").to_string_lossy().into_owned() }),
        ("系统进程", ForceInput::Process { pid: sys_child.id() }),
        ("用户目录", ForceInput::Folder { path: std::env::var("USERPROFILE").unwrap() }),
        ("整个磁盘", ForceInput::Folder { path: r"C:\".into() }),
        ("不存在的文件", ForceInput::File { path: r"C:\nope\x.exe".into() }),
        ("自己", ForceInput::Process { pid: std::process::id() }),
    ] {
        let e = forced::resolve(&input, &programs);
        r.check(e.is_err(), format!("拒绝{what}：{:?}", e.err()));
    }
    let _ = sys_child.kill();

    // ---------- 合成程序 → 快照 → 结束进程 → 扫描 ----------
    let t = forced::resolve(&ForceInput::File { path: exe.to_string_lossy().into_owned() }, &programs).unwrap();
    let p = forced::synthetic_program(&t);
    let mut all = programs.clone();
    all.push(p.clone());
    let idx = (Index::build(), regkeys::SoftwareRoots::scan());
    let snap = snapshot::build(&p, &all, &idx);
    for d in &snap.dirs {
        r.line(format!("dir  {:?} {}", d.kind, d.path));
    }
    for s in snap.shortcuts.iter().chain(&snap.start_menu_dirs) {
        r.line(format!("lnk  {s}"));
    }
    r.check(snap.dirs.iter().any(|d| eq(&d.path, &dir_s)), "快照里有安装文件夹");

    let k = forced::kill_under(&dir);
    r.line(format!("结束进程：{k:?}"));
    std::thread::sleep(Duration::from_millis(300));
    r.check(k.failed.is_empty() && !k.killed.is_empty(), "结束了 helper");
    r.check(child.try_wait().ok().flatten().is_some(), "helper 确实退出了");
    r.check(forced::running_under(&dir).is_empty(), "安装文件夹里没有在运行的程序了");

    let now = inventory::list_all();
    let others = scan::Others::from(&now, &p.id);
    let items = scan::scan(&snap, &others);
    r.line(format!("--- 残留 {} 项 ---", items.len()));
    for l in &items {
        r.line(describe(l));
    }
    let find = |pred: &dyn Fn(&Leftover) -> bool| items.iter().find(|l| pred(l)).cloned();
    let roaming_s = roaming.to_string_lossy().into_owned();
    let local_s = PathBuf::from(&local).join("UPForce").to_string_lossy().into_owned();
    let lnk_s = lnk.to_string_lossy().into_owned();
    for (what, pred) in [
        ("安装文件夹", Box::new(|l: &Leftover| eq(&l.target, &dir_s)) as Box<dyn Fn(&Leftover) -> bool>),
        ("Roaming 数据", Box::new(|l: &Leftover| eq(&l.target, &roaming_s))),
        ("Local 缓存", Box::new(|l: &Leftover| eq(&l.target, &local_s) || eq(&l.target, &cache.to_string_lossy()))),
        ("HKCU 键", Box::new(|l: &Leftover| eq(&l.target, r"HKCU\Software\UPForce"))),
        ("开始菜单快捷方式", Box::new(|l: &Leftover| eq(&l.target, &lnk_s))),
    ] {
        match find(pred.as_ref()) {
            Some(l) => r.check(l.checked && l.blocked.is_none(), format!("找到并勾选：{what}")),
            None => r.check(false, format!("找到并勾选：{what}（没找到）")),
        }
    }
    r.check(!items.iter().any(|l| l.target.to_ascii_lowercase().starts_with(r"c:\upforceinstalled")), "没有碰已安装的 UPForce Installed");

    // ---------- 清理 → 还原 ----------
    let chosen: Vec<Leftover> = items.iter().filter(|l| l.checked && l.blocked.is_none()).cloned().collect();
    let mut j = Journal::new(p.name.clone(), p.publisher.clone(), p.version.clone());
    j.ran_uninstaller = false; // 和 clean_leftovers 一样：没有 launch
    let res = cleanup::clean(&chosen, &mut j, &others.dirs, cleanup::DeleteMode::Recycle);
    r.check(res.is_ok(), format!("清理 {} 项：{res:?}", chosen.len()));
    for e in &j.items {
        r.line(format!("{:?} {:?} {} {:?}", e.status, e.kind, e.target, e.detail));
    }
    r.check(!dir.exists() && !roaming.exists() && !lnk.exists(), "安装文件夹、Roaming 数据、快捷方式都删掉了");
    r.check(!reg::key_exists(r"HKCU\Software\UPForce"), "HKCU 键删掉了");
    r.check(inst.join("inst.exe").exists(), "UPForce Installed 的文件还在");
    r.check(Journal::load(&j.id).is_ok_and(|x| x.program == "UPForce" && !x.ran_uninstaller), "历史记录：UPForce，没有运行卸载程序");
    let mut j2 = Journal::load(&j.id).unwrap();
    let u = cleanup::undo(&mut j2);
    r.check(u.is_ok() && exe.exists() && dir.join(r"data\db.bin").exists() && lnk.exists(), format!("从历史还原：{u:?}"));
    r.check(reg::key_exists(r"HKCU\Software\UPForce"), "HKCU 键还原了");

    // 收尾
    let _ = child.kill();
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&inst);
    let _ = fs::remove_dir_all(&roaming);
    let _ = fs::remove_dir_all(PathBuf::from(&local).join("UPForce"));
    let _ = fs::remove_file(&lnk);
    let _ = hkcu.delete_subkey_all(r"Software\UPForce");
    let _ = hklm.delete_subkey_all(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UPForceInstalled");

    r.line(format!("=== {} 项失败 ===", r.fails));
    fs::write(out.join("report-forced.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-forced.txt");
}
