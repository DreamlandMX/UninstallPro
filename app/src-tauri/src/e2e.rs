//! Windows Sandbox 里的端到端测试：卸载 sandbox\setup-fake.ps1 装的假程序，扫描、清理、再还原。
//! 只在 Sandbox 账户（WDAGUtilityAccount）且 UP_SANDBOX=1 时运行；结果写到 UP_OUT 目录的 report.txt。
//! 用法见 sandbox\run.ps1。

#![cfg(test)]

use crate::cleanup::{self, journal::{Journal, Status}, reg, system};
use crate::inventory;
use crate::leftovers::{Leftover, LeftoverKind, scan, snapshot};
use crate::links::{Index, regkeys};
use crate::uninstall::{command, restore, runner};
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

struct Report {
    text: String,
    fails: usize,
}

impl Report {
    fn line(&mut self, s: impl AsRef<str>) {
        println!("{}", s.as_ref());
        let _ = writeln!(self.text, "{}", s.as_ref());
    }
    fn check(&mut self, ok: bool, what: impl AsRef<str>) {
        if !ok {
            self.fails += 1;
        }
        self.line(format!("[{}] {}", if ok { "PASS" } else { "FAIL" }, what.as_ref()));
    }
}

fn exists(l: &Leftover) -> bool {
    match l.kind {
        LeftoverKind::File | LeftoverKind::Dir => Path::new(&l.target).exists(),
        LeftoverKind::RegKey | LeftoverKind::Service => reg::key_exists(&l.target),
        LeftoverKind::RegValue => reg::value_exists(&l.target, l.value.as_deref().unwrap_or("")),
        LeftoverKind::Task => system::task_exists(&l.target),
    }
}

fn describe(l: &Leftover) -> String {
    let v = l.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default();
    format!(
        "{:?}/{:?}{}{} {}{}  ({}){}",
        l.kind,
        l.confidence,
        if l.checked { " [x]" } else { " [ ]" },
        l.bytes.map(|b| format!(" {b}B")).unwrap_or_default(),
        l.target,
        v,
        l.reason,
        l.blocked.as_deref().map(|b| format!(" BLOCKED: {b}")).unwrap_or_default(),
    )
}

#[test]
#[ignore]
fn sandbox_e2e() {
    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = std::path::PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };

    let user = std::env::var("USERPROFILE").unwrap();
    let appdata = std::env::var("APPDATA").unwrap();
    let local = std::env::var("LOCALAPPDATA").unwrap();
    let app_dir = r"C:\Program Files\UPTest Labs\UPTest App";

    // ---------- 1. 找到程序、准备卸载命令、记快照 ----------
    let programs = inventory::list_all();
    let Some(p) = programs.iter().find(|p| p.name == "UPTest App").cloned() else {
        r.check(false, "列表里有 UPTest App");
        std::fs::write(out.join("report.txt"), &r.text).unwrap();
        panic!("没找到 UPTest App");
    };
    r.check(true, format!("列表里有 UPTest App（{} 个程序）", programs.len()));
    let launch = command::prepare(&p);
    r.check(launch.is_ok(), format!("卸载命令：{:?}", launch.as_ref().map(|l| l.command_line())));
    let launch = launch.unwrap();

    let idx = (Index::build(), regkeys::SoftwareRoots::scan());
    let snap = snapshot::build(&p, &programs, &idx);
    r.line("--- 快照 ---");
    for d in &snap.dirs {
        r.line(format!("dir  {:?} {}{}", d.kind, d.path, if d.shared { " (shared)" } else { "" }));
    }
    for l in &snap.links {
        r.line(format!("link {:?}", l));
    }
    for k in &snap.regkeys {
        r.line(format!("reg  {} ({})", k.path, k.why));
    }
    for s in snap.shortcuts.iter().chain(&snap.start_menu_dirs) {
        r.line(format!("lnk  {s}"));
    }

    // ---------- 2. 还原点 ----------
    let t = Instant::now();
    let rp = restore::create("UninstallPro sandbox test");
    r.line(format!("还原点：{rp:?}（{:.1}s）", t.elapsed().as_secs_f32()));

    // ---------- 3. 运行卸载程序，等进程树结束 ----------
    let t = Instant::now();
    let run = runner::Running::start(&launch).expect("启动卸载程序");
    while run.active() > 0 && t.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(300));
    }
    let waited = t.elapsed();
    r.check(waited >= Duration::from_secs(3), format!("等到了子进程结束（{:.1}s，exit {:?}）", waited.as_secs_f32(), run.exit_code()));
    std::thread::sleep(Duration::from_millis(1500));
    let key = p.reg_key.clone().unwrap_or_default();
    r.check(!reg::key_exists(&key), "卸载项已消失");
    r.check(!Path::new(&format!(r"{app_dir}\uptest.exe")).exists(), "uptest.exe 已被卸载程序删除");

    // ---------- 4. 扫描残留 ----------
    let now = inventory::list_all();
    let others = scan::Others::from(&now, &p.id);
    let t = Instant::now();
    let items = scan::scan(&snap, &others);
    r.line(format!("--- 残留 {} 项（{:.1}s）---", items.len(), t.elapsed().as_secs_f32()));
    for l in &items {
        r.line(describe(l));
    }

    let find = |pred: &dyn Fn(&Leftover) -> bool| items.iter().find(|l| pred(l)).cloned();
    let eq = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    // 必须找到并默认勾选的
    let expect_checked: Vec<(&str, Box<dyn Fn(&Leftover) -> bool>)> = vec![
        ("安装目录", Box::new(|l: &Leftover| eq(&l.target, app_dir))),
        ("Roaming 数据", Box::new(|l: &Leftover| eq(&l.target, &format!(r"{appdata}\UPTest Labs\UPTest App")))),
        ("Local 缓存", Box::new(|l: &Leftover| eq(&l.target, &format!(r"{local}\UPTest App")))),
        ("ProgramData", Box::new(|l: &Leftover| eq(&l.target, r"C:\ProgramData\UPTest App"))),
        ("HKLM 键", Box::new(|l: &Leftover| eq(&l.target, r"HKLM\SOFTWARE\UPTest Labs\UPTest App"))),
        ("HKCU 键", Box::new(|l: &Leftover| eq(&l.target, r"HKCU\Software\UPTest Labs\UPTest App"))),
        ("开机自启", Box::new(|l: &Leftover| l.kind == LeftoverKind::RegValue && l.value.as_deref() == Some("UPTest App"))),
        ("服务", Box::new(|l: &Leftover| l.kind == LeftoverKind::Service && l.name.as_deref() == Some("UPTestSvc"))),
        ("计划任务", Box::new(|l: &Leftover| l.kind == LeftoverKind::Task && l.target.contains("UPTest"))),
        ("开始菜单文件夹", Box::new(|l: &Leftover| l.target.ends_with(r"Start Menu\Programs\UPTest App"))),
        ("桌面快捷方式", Box::new(|l: &Leftover| l.target.ends_with(r"Desktop\UPTest App.lnk"))),
    ];
    for (what, pred) in &expect_checked {
        match find(pred.as_ref()) {
            Some(l) => r.check(l.checked && l.blocked.is_none(), format!("找到并勾选：{what}")),
            None => r.check(false, format!("找到并勾选：{what}（没找到）")),
        }
    }
    // 应该找到（勾不勾都行，记录下来）
    for (what, pred) in [
        ("右键菜单", Box::new(|l: &Leftover| l.target.contains(r"\shell\UPTest")) as Box<dyn Fn(&Leftover) -> bool>),
        ("文件关联", Box::new(|l: &Leftover| l.target.contains("UPTest.Document") || l.target.ends_with(".uptest"))),
        ("App Paths", Box::new(|l: &Leftover| l.target.contains(r"App Paths\uptest.exe"))),
    ] {
        let f = find(pred.as_ref());
        r.check(f.is_some(), format!("找到：{what}{}", f.map(|l| if l.checked { "（已勾选）" } else { "（未勾选）" }).unwrap_or("")));
    }
    // 绝不能勾选的
    let user_doc = format!(r"{user}\Documents\UPTest App");
    for (what, t) in [
        ("用户文档", user_doc.as_str()),
        ("厂商目录（里面还有别的程序）", r"C:\Program Files\UPTest Labs"),
        ("另一个程序的目录", r"C:\Program Files\UPTest Labs\UPTest Other"),
        ("另一个程序的注册表", r"HKCU\Software\UPTest Labs\UPTest Other"),
        ("厂商注册表键", r"HKCU\Software\UPTest Labs"),
        ("厂商注册表键 HKLM", r"HKLM\SOFTWARE\UPTest Labs"),
    ] {
        let f = items.iter().find(|l| eq(&l.target, t));
        r.check(f.is_none_or(|l| !l.checked), format!("没有勾选：{what}{}", if f.is_some() { "（列出但未勾选）" } else { "" }));
    }

    let svc_before = system::query_service_config("UPTestSvc");
    r.check(svc_before.is_ok(), format!("清理前服务配置：{svc_before:?}"));

    // ---------- 5. 清理勾选项 ----------
    let chosen: Vec<Leftover> = items.iter().filter(|l| l.checked && l.blocked.is_none()).cloned().collect();
    let mut j = Journal::new(p.name.clone(), p.publisher.clone(), p.version.clone());
    j.ran_uninstaller = true;
    let t = Instant::now();
    let res = cleanup::clean(&chosen, &mut j, &others.dirs, cleanup::DeleteMode::Recycle);
    r.check(res.is_ok(), format!("清理 {} 项（{:.1}s）：{res:?}", chosen.len(), t.elapsed().as_secs_f32()));
    r.line("--- 清理记录 ---");
    for e in &j.items {
        r.line(format!("{:?} {:?} {} {:?} backup={:?} recycled={:?}", e.status, e.kind, e.target, e.detail, e.backup, e.recycled));
    }
    for l in &chosen {
        r.check(!exists(l), format!("已删除：{}", describe(l)));
    }
    r.check(Path::new(&format!(r"{user_doc}\my-project.txt")).exists(), "用户文档还在");
    r.check(Path::new(r"C:\Program Files\UPTest Labs\UPTest Other\other.exe").exists(), "另一个程序还在");
    r.check(reg::key_exists(r"HKCU\Software\UPTest Labs\UPTest Other"), "另一个程序的注册表还在");
    r.check(Journal::load(&j.id).is_ok(), "历史记录已保存");
    r.check(!system::service_registered("UPTestSvc"), "服务管理器里已没有 UPTestSvc");

    // ---------- 6. 从历史还原 ----------
    let mut j2 = Journal::load(&j.id).unwrap();
    let t = Instant::now();
    let res = cleanup::undo(&mut j2);
    r.check(res.is_ok(), format!("还原（{:.1}s）：{res:?}", t.elapsed().as_secs_f32()));
    for e in &j2.items {
        r.line(format!("restored {:?} {} -> {:?}", e.kind, e.target, e.restored));
    }
    for l in &chosen {
        r.check(exists(l), format!("已还原：{:?} {}{}", l.kind, l.target, l.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default()));
    }
    r.check(system::service_registered("UPTestSvc"), "还原后服务管理器能查到 UPTestSvc（不用重启）");
    let svc_after = system::query_service_config("UPTestSvc");
    r.check(
        svc_after.is_ok() && svc_before.as_ref().ok() == svc_after.as_ref().ok(),
        format!("服务配置还原一致：{svc_after:?}"),
    );
    let sc = std::process::Command::new("sc.exe").args(["query", "UPTestSvc"]).output();
    r.check(sc.is_ok_and(|o| o.status.success()), "sc query UPTestSvc 成功");
    r.check(Path::new(&format!(r"{local}\UPTest App\cache\blob.bin")).metadata().map(|m| m.len()) .ok() == Some(5 * 1024 * 1024), "缓存文件内容完整");
    r.check(
        reg::open(r"HKLM\SOFTWARE\UPTest Labs\UPTest App", winreg::enums::KEY_READ)
            .and_then(|k| k.get_value::<String, _>("InstallDir"))
            .is_ok_and(|v| v == app_dir),
        "注册表值还原正确",
    );

    r.line(format!("=== {} 项失败 ===", r.fails));
    std::fs::write(out.join("report.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report.txt");
}

// ======================= 第二期 A：批量卸载 =======================

/// 和 commands::run_batch 一样：启动、等整棵进程树结束、再等 1.5 秒让注册表更新
fn run_and_wait(l: &command::Launch) -> (Duration, Option<u32>) {
    let t = Instant::now();
    let run = runner::Running::start(l).expect("启动卸载程序");
    while run.active() > 0 && t.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(300));
    }
    let code = run.exit_code();
    std::thread::sleep(Duration::from_millis(1500));
    (t.elapsed(), code)
}

#[test]
#[ignore]
fn batch_e2e() {
    use crate::uninstall::batch;
    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = std::path::PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };
    let appdata = std::env::var("APPDATA").unwrap();
    let eq = |a: &str, b: &str| a.eq_ignore_ascii_case(b);

    // ---------- 1. 准备：三个程序，选卸载命令 ----------
    let programs = inventory::list_all();
    let names = ["UPBatch Quiet", "UPBatch Loud", "UPBatch Fail"];
    let found: Vec<_> = names.iter().map(|n| programs.iter().find(|p| p.name == *n).cloned()).collect();
    for (n, p) in names.iter().zip(&found) {
        r.check(p.is_some(), format!("列表里有 {n}"));
    }
    if found.iter().any(|p| p.is_none()) {
        std::fs::write(out.join("report-batch.txt"), &r.text).unwrap();
        panic!("缺少假程序");
    }
    let progs: Vec<_> = found.into_iter().flatten().collect();
    let quiet = command::prepare_quiet(&progs[0]);
    r.check(
        quiet.as_ref().is_some_and(|l| l.command_line().contains("-Silent")),
        format!("Quiet 用 QuietUninstallString：{:?}", quiet.as_ref().map(|l| l.command_line())),
    );
    r.check(command::prepare_quiet(&progs[1]).is_none(), "Loud 没有静默卸载命令");
    match programs.iter().find(|p| p.name == "UPReg Msi") {
        Some(m) => {
            let q = command::prepare_quiet(m);
            r.check(
                q.as_ref().is_some_and(|l| { let c = l.command_line().to_lowercase(); c.contains("/qn") && c.contains("/norestart") }),
                format!("MSI 静默参数：{:?}", q.map(|l| l.command_line())),
            );
        }
        None => r.line("（没有 UPReg Msi，跳过 MSI 静默参数检查）"),
    }

    let idx = (Index::build(), regkeys::SoftwareRoots::scan());
    let snaps: Vec<_> = progs.iter().map(|p| snapshot::build(p, &programs, &idx)).collect();

    // ---------- 2. 依次运行（勾了「尽量静默」：Quiet 用静默命令，其余用普通命令） ----------
    let launches = [quiet.unwrap(), command::prepare(&progs[1]).unwrap(), command::prepare(&progs[2]).unwrap()];
    let mut finished = Vec::new();
    for (i, l) in launches.iter().enumerate() {
        let (took, code) = run_and_wait(l);
        let gone = !reg::key_exists(progs[i].reg_key.as_deref().unwrap_or(""));
        r.line(format!("{}：{:.1}s exit {code:?}，卸载项{}", names[i], took.as_secs_f32(), if gone { "已消失" } else { "还在" }));
        if gone {
            finished.push(i);
        }
    }
    let mark = |n: &str| std::fs::read_to_string(format!(r"C:\UPBatchMarks\{n}.txt")).unwrap_or_default().trim().to_string();
    r.check(mark("Quiet") == "quiet", format!("Quiet 以静默方式运行（{}）", mark("Quiet")));
    r.check(mark("Loud") == "normal", format!("Loud 以普通方式运行（{}）", mark("Loud")));
    r.check(mark("Fail") == "ran", "Fail 的卸载程序运行过");
    r.check(finished == vec![0, 1], format!("只有 Quiet 和 Loud 算卸载完成：{finished:?}"));

    // ---------- 3. 一起扫描、跨程序去重 ----------
    let now = inventory::list_all();
    let mut per_item = Vec::new();
    let mut dirs = Vec::new();
    for &i in &finished {
        let others = scan::Others::from(&now, &progs[i].id);
        per_item.push((i, scan::scan(&snaps[i], &others)));
        dirs.push((i, others.dirs.clone()));
    }
    let before: usize = per_item.iter().map(|(_, v)| v.len()).sum();
    let groups = batch::merge(per_item);
    let all: Vec<&Leftover> = groups.iter().flat_map(|(_, v)| v.iter()).collect();
    r.line(format!("--- 合并后 {} 项（合并前 {before}）---", all.len()));
    for (i, v) in &groups {
        r.line(format!("[{}]", names[*i]));
        for l in v {
            r.line(format!("  #{} {}", l.id, describe(l)));
        }
    }
    let ids: std::collections::HashSet<usize> = all.iter().map(|l| l.id).collect();
    r.check(ids.len() == all.len() && ids.iter().all(|&x| x < all.len()), "编号全局唯一且连续");
    let keys: std::collections::HashSet<_> = all.iter().map(|l| (l.kind, l.target.to_lowercase(), l.value.clone().map(|v| v.to_lowercase()))).collect();
    r.check(keys.len() == all.len(), "没有重复项");
    for (gi, n) in [(0usize, "Quiet"), (1, "Loud")] {
        let g = groups.iter().find(|(i, _)| *i == gi).map(|(_, v)| v.as_slice()).unwrap_or(&[]);
        let data = format!(r"{appdata}\UPBatch {n}");
        r.check(g.iter().any(|l| eq(&l.target, &data) && l.checked), format!("{n} 组里有并勾选了 {data}"));
        r.check(g.iter().any(|l| eq(&l.target, &format!(r"HKCU\Software\UPBatch {n}")) && l.checked), format!("{n} 组里有并勾选了 HKCU 键"));
    }
    r.check(
        !all.iter().any(|l| l.checked && (l.target.to_lowercase().contains("upbatch fail") || l.target.to_lowercase().contains(r"upbatch\fail"))),
        "没有勾选卸载失败的 Fail 的任何东西",
    );

    // ---------- 4. 清理：每个程序一条历史记录，共用批次号 ----------
    let batch_id = cleanup::journal::now_ms().to_string();
    let chosen_ids: Vec<usize> = all.iter().filter(|l| l.checked && l.blocked.is_none()).map(|l| l.id).collect();
    let mut journals = Vec::new();
    for (i, ls) in batch::pick(&groups, &chosen_ids) {
        let p = &progs[i];
        let mut j = Journal::new(p.name.clone(), p.publisher.clone(), p.version.clone());
        j.ran_uninstaller = true;
        j.batch = Some(batch_id.clone());
        let items: Vec<Leftover> = ls.into_iter().cloned().collect();
        let res = cleanup::clean(&items, &mut j, &dirs.iter().find(|(x, _)| *x == i).unwrap().1, cleanup::DeleteMode::Recycle);
        r.check(res.is_ok(), format!("清理 {}（{} 项）：{res:?}", p.name, items.len()));
        for l in &items {
            r.check(!exists(l), format!("已删除：{}", describe(l)));
        }
        journals.push(j);
    }
    r.check(journals.len() == 2, format!("两条历史记录（{}）", journals.len()));
    r.check(journals.windows(2).all(|w| w[0].id != w[1].id), "历史记录编号不同");
    for j in &journals {
        r.check(Journal::load(&j.id).is_ok_and(|l| l.batch.as_deref() == Some(batch_id.as_str())), format!("{} 的历史记录带批次号", j.program));
    }
    r.check(Path::new(r"C:\Program Files\UPBatch\Fail\upbatch.exe").exists(), "Fail 的程序文件还在");
    r.check(Path::new(&format!(r"{appdata}\UPBatch Fail\settings.ini")).exists(), "Fail 的用户数据还在");
    r.check(reg::key_exists(r"HKCU\Software\UPBatch Fail"), "Fail 的注册表还在");

    r.line(format!("=== {} 项失败 ===", r.fails));
    std::fs::write(out.join("report-batch.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-batch.txt");
}

// ======================= 阶段 4：注册表页 =======================

const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const UNINST: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const MSI: &str = "{0B5E7C11-0000-4000-8000-0000005E9001}";

fn reg_exists(kind: LeftoverKind, target: &str, value: Option<&str>) -> bool {
    match kind {
        LeftoverKind::RegValue => reg::value_exists(target, value.unwrap_or("")),
        _ => reg::key_exists(target),
    }
}

fn reg_string(key: &str, value: &str) -> Option<String> {
    reg::open(key, winreg::enums::KEY_READ).ok()?.get_value::<String, _>(value).ok()
}

/// 只在 Sandbox 里运行：setup-fake.ps1 造了一批名字带 UPReg 的失效项和对照项。
/// 扫描 → 核对分组 / 可信度 / 勾选 → 清理已勾选的 → 核对删除 → 从历史还原 → 核对还原。
#[test]
#[ignore]
fn registry_e2e() {
    use crate::leftovers::Confidence::{self, *};
    use crate::registry::{self, Finding, Group, remaining};
    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = std::path::PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };

    // 之前某次卸载没清理的键，记在 remaining.json 里
    let rec = remaining::Record {
        program: "UPReg Removed".into(),
        publisher: None,
        at: 1_780_000_000_000,
        items: vec![remaining::Item {
            kind: LeftoverKind::RegKey,
            target: r"HKCU\Software\UPReg Removed".into(),
            value: None,
            confidence: High,
        }],
    };
    r.check(remaining::add(rec).is_ok(), "写入 remaining.json");

    // ---------- 1. 扫描 ----------
    let t = Instant::now();
    let programs = inventory::list_all();
    let found = registry::scan(&programs);
    r.line(format!("扫描 {:.1}s，共 {} 项", t.elapsed().as_secs_f32(), found.len()));
    let mine: Vec<Finding> = found
        .iter()
        .filter(|f| format!("{} {}", f.item.target, f.item.value.as_deref().unwrap_or("")).to_lowercase().contains("upreg"))
        .cloned()
        .collect();
    for f in &mine {
        r.line(format!("  {:?} {} | {}", f.group, f.tag, describe(&f.item)));
    }

    // (分组, 标签, 类型, 键, 值, 可信度, 默认勾选)
    let expected: Vec<(Group, &str, LeftoverKind, String, Option<&str>, Confidence, bool)> = vec![
        (Group::BrokenRef, "路径", LeftoverKind::RegKey, r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\upreg.exe".into(), None, High, true),
        (Group::BrokenRef, "关联", LeftoverKind::RegKey, r"HKLM\SOFTWARE\Classes\UPReg.Doc".into(), None, High, true),
        (Group::BrokenRef, "关联", LeftoverKind::RegValue, r"HKLM\SOFTWARE\Classes\.upreg\OpenWithProgids".into(), Some("UPReg.Missing"), High, true),
        (Group::BrokenRef, "右键", LeftoverKind::RegKey, r"HKLM\SOFTWARE\Classes\Directory\shell\UPReg".into(), None, High, true),
        (Group::Uninstall, "卸载项", LeftoverKind::RegKey, format!(r"{UNINST}\UPRegGone"), None, High, true),
        (Group::Orphan, "键", LeftoverKind::RegKey, r"HKCU\Software\UPReg Removed".into(), None, High, true),
        (Group::Orphan, "键", LeftoverKind::RegKey, r"HKLM\SOFTWARE\UPRegVendor\Old Tool".into(), None, Medium, false),
    ];
    let same = |f: &Finding, target: &str, value: Option<&str>| {
        f.item.target.eq_ignore_ascii_case(target)
            && f.item.value.as_deref().map(str::to_lowercase) == value.map(str::to_lowercase)
    };
    for (g, tag, kind, target, value, conf, checked) in &expected {
        let what = format!("{target}{}", value.map(|v| format!(" -> {v}")).unwrap_or_default());
        match mine.iter().find(|f| same(f, target, *value)) {
            Some(f) => r.check(
                f.group == *g
                    && f.tag == *tag
                    && f.item.kind == *kind
                    && f.item.confidence == *conf
                    && f.item.checked == *checked
                    && f.item.blocked.is_none(),
                format!(
                    "找到 {what}：{:?}/{}/{:?}/{}",
                    f.group,
                    f.tag,
                    f.item.confidence,
                    if f.item.checked { "勾选" } else { "不勾选" }
                ),
            ),
            None => r.check(false, format!("找到 {what}")),
        }
    }
    r.check(mine.len() == expected.len(), format!("没有多余的 UPReg 项（{} 项）", mine.len()));
    let decoys: Vec<(LeftoverKind, String, Option<&str>)> = vec![
        (LeftoverKind::RegValue, RUN.into(), Some("UPReg Valid")),
        (LeftoverKind::RegValue, RUN.into(), Some("UPReg Usb")),
        // 指向不存在文件的开机自启项归「孤儿项」页，注册表页不再列出
        (LeftoverKind::RegValue, RUN.into(), Some("UPReg Run")),
        (LeftoverKind::RegValue, RUN.into(), Some("UPReg Sys")),
        (LeftoverKind::RegKey, r"HKLM\SOFTWARE\UPReg Live".into(), None),
        (LeftoverKind::RegKey, format!(r"{UNINST}\UPRegLive"), None),
        (LeftoverKind::RegKey, format!(r"{UNINST}\{MSI}"), None),
    ];
    for (kind, target, value) in &decoys {
        r.check(reg_exists(*kind, target, *value), format!("对照项存在：{target} {value:?}"));
        r.check(!found.iter().any(|f| same(f, target, *value)), format!("没有报告：{target} {value:?}"));
    }

    // ---------- 2. 清理已勾选的；其中一项在扫描后恢复正常，应跳过 ----------
    std::fs::create_dir_all(r"C:\UPRegLater").unwrap();
    std::fs::copy(r"C:\Windows\System32\cmd.exe", r"C:\UPRegLater\apppath.exe").unwrap();
    let chosen: Vec<Finding> = mine.iter().filter(|f| f.item.checked).cloned().collect();
    let t = Instant::now();
    let j = registry::clean_findings(chosen.clone());
    r.check(j.is_ok(), format!("清理 {} 项（{:.1}s）：{:?}", chosen.len(), t.elapsed().as_secs_f32(), j.as_ref().err()));
    let Ok(j) = j else {
        std::fs::write(out.join("report-registry.txt"), &r.text).unwrap();
        panic!("清理失败");
    };
    for e in &j.items {
        r.line(format!(
            "  {:?} {}{} -> {:?} {}",
            e.kind,
            e.target,
            e.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default(),
            e.status,
            e.detail.as_deref().unwrap_or("")
        ));
    }
    r.check(
        j.source.as_deref() == Some("registry") && !j.ran_uninstaller && j.program == "注册表清理",
        "历史记录标为注册表清理",
    );
    let app_paths = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\upreg.exe";
    for f in &chosen {
        let e = j.items.iter().find(|e| e.target.eq_ignore_ascii_case(&f.item.target) && e.value == f.item.value);
        let still = reg_exists(f.item.kind, &f.item.target, f.item.value.as_deref());
        if f.item.target.eq_ignore_ascii_case(app_paths) {
            r.check(e.is_some_and(|e| e.status == Status::Skipped) && still, "扫描后恢复正常的 App Paths 被跳过，没有删除");
        } else {
            r.check(
                e.is_some_and(|e| e.status == Status::Done && e.backup.is_some()) && !still,
                format!("已删除并备份：{}{}", f.item.target, f.item.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default()),
            );
        }
    }
    r.check(reg::key_exists(r"HKLM\SOFTWARE\UPRegVendor\Old Tool"), "没勾选的厂商键还在");
    for (kind, target, value) in &decoys {
        r.check(reg_exists(*kind, target, *value), format!("对照项还在：{target} {value:?}"));
    }
    r.check(reg_string(r"HKLM\SOFTWARE\Classes\.upreg", "").as_deref() == Some("UPReg.Doc"), "扩展名键和默认值没动");
    r.check(!inventory::list_all().iter().any(|p| p.name == "UPReg Gone"), "程序列表里已没有 UPReg Gone");
    r.check(Journal::load(&j.id).is_ok(), "历史记录已保存");

    // ---------- 3. 从历史还原 ----------
    let mut j2 = Journal::load(&j.id).unwrap();
    let res = cleanup::undo(&mut j2);
    r.check(res.is_ok(), format!("还原：{res:?}"));
    for f in &chosen {
        r.check(
            reg_exists(f.item.kind, &f.item.target, f.item.value.as_deref()),
            format!("已还原：{}{}", f.item.target, f.item.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default()),
        );
    }
    r.check(reg_string(r"HKCU\Software\UPReg Removed", "Theme").as_deref() == Some("dark"), "键里的值还原一致");
    r.check(
        reg_string(r"HKLM\SOFTWARE\Classes\UPReg.Doc\shell\open\command", "").is_some_and(|v| v.contains(r"C:\UPRegGone\upreg.exe")),
        "ProgID 的子键还原一致",
    );
    r.check(inventory::list_all().iter().any(|p| p.name == "UPReg Gone"), "还原后程序列表里又有 UPReg Gone");

    r.line(format!("=== {} 项失败 ===", r.fails));
    std::fs::write(out.join("report-registry.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-registry.txt");
}

/// 空间页：缓存（永久删除 + 被占用的文件）、已卸载软件的残留文件夹（三档）、回收站删除和还原
#[test]
#[ignore]
fn space_e2e() {
    use crate::cleanup::DeleteMode;
    use crate::leftovers::Confidence;
    use crate::registry::remaining;
    use crate::space::{self, SpaceGroup, SpaceItem};
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::PathBuf;
    use std::time::SystemTime;

    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };

    let roaming = PathBuf::from(std::env::var("APPDATA").unwrap());
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap());
    let old = SystemTime::now() - Duration::from_secs(40 * 86_400);
    let fill = |dir: &Path, files: usize, mtime: Option<SystemTime>| {
        fs::create_dir_all(dir.join("sub")).unwrap();
        for i in 0..files {
            let p = if i % 2 == 0 { dir.join(format!("f{i}.bin")) } else { dir.join("sub").join(format!("f{i}.bin")) };
            fs::write(&p, vec![7u8; 50_000]).unwrap();
            if let Some(t) = mtime {
                fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
            }
        }
    };

    // ---------- 准备 ----------
    // 已安装的 UPReg Live（setup-fake 装的）的缓存，里面有一个被占用的文件
    let live_local = local.join("UPReg Live");
    let cache = live_local.join("Cache");
    fill(&live_local, 2, None);
    fill(&cache, 6, None);
    fs::write(cache.join("locked.bin"), vec![1u8; 10_000]).unwrap();
    let lock = fs::OpenOptions::new().read(true).share_mode(0).open(cache.join("locked.bin")).unwrap();
    // 不应该列出：已安装程序的数据（即使很旧）
    let live_roaming = roaming.join("UPReg Live");
    fill(&live_roaming, 3, Some(old));
    // 卸载历史里有 UPSpace Gone → 高
    let mut hist = Journal::new("UPSpace Gone".into(), None, None);
    hist.ran_uninstaller = true;
    r.check(hist.save().is_ok(), "写入一条假的卸载历史");
    let gone = roaming.join("UPSpace Gone");
    fill(&gone, 4, Some(old));
    // remaining.json 里记着 → 高
    let remembered = PathBuf::from(r"C:\ProgramData\UPSpaceRemembered");
    fill(&remembered, 3, None);
    let rec = remaining::Record {
        program: "UPSpace Remembered".into(),
        publisher: None,
        at: 1_780_000_000_000,
        items: vec![remaining::Item {
            kind: LeftoverKind::Dir,
            target: remembered.to_string_lossy().into_owned(),
            value: None,
            confidence: Confidence::High,
        }],
    };
    r.check(remaining::add(rec).is_ok(), "写入 remaining.json");
    // 没人认领：40 天前 → 中；最近 → 低
    let stale = local.join("UPSpaceOld");
    fill(&stale, 4, Some(old));
    let fresh = local.join("UPSpaceFresh");
    fill(&fresh, 4, None);
    // 不应该列出：里面有正在运行的程序
    let running = local.join("UPSpaceRunning");
    fill(&running, 2, Some(old));
    fs::copy(r"C:\Windows\System32\PING.EXE", running.join("ping.exe")).unwrap();
    let mut child = std::process::Command::new(running.join("ping.exe")).args(["-n", "300", "127.0.0.1"]).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(500));

    // ---------- 1. 列出 ----------
    let t = Instant::now();
    let programs = inventory::list_all();
    let fps = space::compute_footprints(&programs);
    let refs: Vec<String> = Index::build().items.iter().map(|i| i.target.clone()).collect();
    let items = space::list(&programs, &fps, &refs);
    r.line(format!("占用 + 列表 {:.1}s，共 {} 项", t.elapsed().as_secs_f32(), items.len()));
    for x in items.iter().filter(|x| x.item.target.to_lowercase().contains("upspace") || x.item.target.to_lowercase().contains("upreg")) {
        r.line(format!("  {:?} {}", x.group, describe(&x.item)));
    }
    let find = |items: &[SpaceItem], p: &Path| -> Option<SpaceItem> {
        let k = p.to_string_lossy().to_lowercase();
        items.iter().find(|x| x.item.target.to_lowercase() == k).cloned()
    };
    let c = find(&items, &cache);
    r.check(
        c.as_ref().is_some_and(|x| x.group == SpaceGroup::Cache && x.item.checked && x.program_id.is_some()),
        format!("UPReg Live 的缓存：默认勾选 {:?}", c.as_ref().map(|x| &x.item.reason)),
    );
    let want: [(&Path, Confidence, bool, &str); 4] = [
        (&gone, Confidence::High, true, "UPSpace Gone"),
        (&remembered, Confidence::High, true, "UPSpace Remembered"),
        (&stale, Confidence::Medium, false, "30 天"),
        (&fresh, Confidence::Low, false, "最近"),
    ];
    for (p, conf, checked, why) in want {
        let x = find(&items, p);
        r.check(
            x.as_ref().is_some_and(|x| {
                x.group == SpaceGroup::Orphan && x.item.confidence == conf && x.item.checked == checked && x.item.reason.contains(why)
            }),
            format!("{}：{conf:?}{} 理由含「{why}」 实际 {:?}", p.display(), if checked { " 勾选" } else { " 不勾选" }, x.map(|x| describe(&x.item))),
        );
    }
    for p in [&live_roaming, &live_local, &running, &PathBuf::from(r"C:\UPRegLive")] {
        r.check(find(&items, p).is_none(), format!("没有列出：{}", p.display()));
    }

    // ---------- 2. 永久删除：缓存 + 中档文件夹；正在运行的文件夹即使选了也跳过 ----------
    let mut chosen: Vec<SpaceItem> = [&cache, &stale].iter().filter_map(|p| find(&items, p)).collect();
    let mut fake = chosen.iter().find(|x| x.group == SpaceGroup::Orphan).cloned().expect("中档项");
    fake.item.target = running.to_string_lossy().into_owned();
    chosen.push(fake);
    let j1 = space::clean(chosen, &programs, DeleteMode::Permanent);
    r.check(j1.is_ok(), format!("永久删除：{:?}", j1.as_ref().err()));
    let j1 = j1.unwrap();
    for e in &j1.items {
        r.line(format!("  {:?} {:?} purged={} {} {}", e.kind, e.status, e.purged, e.target, e.detail.as_deref().unwrap_or("")));
    }
    r.check(j1.source.as_deref() == Some("space") && j1.program == "缓存清理", "历史记录标为「缓存清理」");
    r.check(!stale.exists(), "UPSpaceOld 已删除");
    r.check(cache.exists(), "缓存文件夹本身还在");
    let left: Vec<String> =
        fs::read_dir(&cache).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    r.check(left == vec!["locked.bin".to_string()], format!("缓存里只剩被占用的文件：{left:?}"));
    r.check(live_local.join("f0.bin").exists(), "缓存旁边的数据没动");
    let locked = j1.items.iter().find(|e| e.target.to_lowercase().ends_with("locked.bin"));
    r.check(
        locked.is_some_and(|e| e.status == Status::Failed && e.detail.as_deref().is_some_and(|d| d.contains("占用")) && !e.purged),
        "被占用的文件：失败，写明被占用",
    );
    r.check(
        j1.items.iter().filter(|e| e.status == Status::Done).all(|e| e.purged && e.recycled.is_none()),
        "删掉的项都标为永久删除",
    );
    let run_e = j1.items.iter().find(|e| e.target.eq_ignore_ascii_case(&running.to_string_lossy()));
    r.check(run_e.is_some_and(|e| e.status == Status::Skipped), format!("正在运行的文件夹跳过：{:?}", run_e.map(|e| &e.detail)));
    r.check(running.join("ping.exe").exists(), "正在运行的程序还在");
    r.check(Journal::load(&j1.id).is_ok_and(|j| j.items.iter().any(|e| e.purged)), "永久删除标记已存进历史");

    // ---------- 3. 移到回收站：高档 + 低档 ----------
    drop(lock);
    let items = space::list(&programs, &fps, &refs);
    let chosen: Vec<SpaceItem> = [&gone, &remembered, &fresh].iter().filter_map(|p| find(&items, p)).collect();
    r.check(chosen.len() == 3, "重新列出后还能找到三个文件夹");
    let j2 = space::clean(chosen, &programs, DeleteMode::Recycle);
    r.check(j2.is_ok(), format!("移到回收站：{:?}", j2.as_ref().err()));
    let j2 = j2.unwrap();
    for e in &j2.items {
        r.line(format!("  {:?} {:?} {}", e.kind, e.status, e.target));
    }
    for p in [&gone, &remembered, &fresh] {
        r.check(!p.exists(), format!("已移走：{}", p.display()));
    }
    r.check(j2.items.iter().all(|e| e.status == Status::Done && e.recycled.is_some() && !e.purged), "都在回收站里");

    // ---------- 4. 还原 ----------
    let mut j2b = Journal::load(&j2.id).unwrap();
    let res = cleanup::undo(&mut j2b);
    r.check(res.is_ok(), format!("还原回收站里的：{res:?}"));
    for p in [&gone, &remembered, &fresh] {
        r.check(p.join("sub").join("f1.bin").exists(), format!("已还原：{}", p.display()));
    }
    let mut j1b = Journal::load(&j1.id).unwrap();
    let res = cleanup::undo(&mut j1b);
    r.check(res.is_ok(), format!("还原永久删除的那次：{res:?}"));
    r.check(!stale.exists(), "永久删除的不会被「还原」出来");
    r.check(j1b.items.iter().filter(|e| e.purged).all(|e| e.restored.is_none()), "永久删除的项没有还原结果");

    let _ = child.kill();
    let _ = child.wait();
    r.line(format!("=== {} 项失败 ===", r.fails));
    fs::write(out.join("report-space.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-space.txt");
}

/// 阶段 6：孤儿项（扫描 → 清理 → 还原）、启动项的禁用和启用、商店应用移除。
/// setup-fake.ps1 造了一批名字带 UPOrph 的孤儿项和对照项。
#[test]
#[ignore]
fn orphan_e2e() {
    use crate::autoruns::{self, Autorun, AutorunKind, toggle};
    use crate::cleanup::DeleteMode;
    use crate::inventory::model::{Category, Kind};
    use crate::leftovers::{Confidence::{self, *}, orphan_links};
    use crate::uninstall::appx;
    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = std::path::PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };

    // ---------- 1. 孤儿项扫描 ----------
    let t = Instant::now();
    let programs = inventory::list_all();
    let found = orphan_links::candidates(&Index::build(), &programs);
    r.line(format!("孤儿项扫描 {:.1}s，共 {} 项", t.elapsed().as_secs_f32(), found.len()));
    for l in &found {
        r.line(format!("  {}", describe(l)));
    }
    let key = |l: &Leftover| format!("{} {}", l.target, l.value.as_deref().unwrap_or("")).to_lowercase();
    let mine: Vec<Leftover> = found.iter().filter(|l| key(l).contains("uporph")).cloned().collect();
    // (类型, 目标结尾, 值, 可信度, 默认勾选)
    let expected: Vec<(LeftoverKind, &str, Option<&str>, Confidence, bool)> = vec![
        (LeftoverKind::Service, r"\services\uporphsvc", None, High, true),
        (LeftoverKind::Task, r"\uporph\gone", None, High, true),
        (LeftoverKind::RegValue, r"\currentversion\run", Some("UPOrph Run"), High, true),
        (LeftoverKind::File, r"\startup\uporph.lnk", None, High, true),
        (LeftoverKind::RegValue, r"\currentversion\run", Some("UPOrph Half"), Medium, false),
    ];
    let hit = |l: &Leftover, kind: LeftoverKind, tail: &str, value: Option<&str>| {
        l.kind == kind
            && l.target.to_lowercase().ends_with(tail)
            && l.value.as_deref().map(str::to_lowercase) == value.map(str::to_lowercase)
    };
    for (kind, tail, value, conf, checked) in &expected {
        let what = format!("{kind:?} …{tail}{}", value.map(|v| format!(" -> {v}")).unwrap_or_default());
        match mine.iter().find(|l| hit(l, *kind, tail, *value)) {
            Some(l) => r.check(
                l.confidence == *conf && l.checked == *checked && l.blocked.is_none(),
                format!("找到孤儿项 {what}：{:?}/{}", l.confidence, if l.checked { "勾选" } else { "不勾选" }),
            ),
            None => r.check(false, format!("找到孤儿项 {what}")),
        }
    }
    r.check(mine.len() == expected.len(), format!("没有多余的 UPOrph 孤儿项（{} 项）", mine.len()));
    r.check(
        mine.iter().find(|l| l.value.as_deref() == Some("UPOrph Half")).is_some_and(|l| l.reason.contains("UPReg Live")),
        "理由里写了原来属于「UPReg Live」",
    );

    // ---------- 2. 清理已勾选的，再从历史还原 ----------
    let chosen: Vec<Leftover> = mine.iter().filter(|l| l.checked).cloned().collect();
    let t = Instant::now();
    let j = orphan_links::clean(chosen.clone(), &programs, DeleteMode::Recycle);
    r.check(j.is_ok(), format!("清理 {} 项（{:.1}s）：{:?}", chosen.len(), t.elapsed().as_secs_f32(), j.as_ref().err()));
    if let Ok(j) = j {
        for e in &j.items {
            r.line(format!(
                "  {:?} {}{} -> {:?} {}",
                e.kind,
                e.target,
                e.value.as_deref().map(|v| format!(" -> {v}")).unwrap_or_default(),
                e.status,
                e.detail.as_deref().unwrap_or("")
            ));
        }
        r.check(j.source.as_deref() == Some("orphans") && j.program == "孤儿项清理" && !j.ran_uninstaller, "历史记录标为孤儿项清理");
        for l in &chosen {
            let e = j.items.iter().find(|e| e.kind == l.kind && e.target.eq_ignore_ascii_case(&l.target) && e.value == l.value);
            let backed = l.kind == LeftoverKind::File || e.is_some_and(|e| e.backup.is_some());
            r.check(e.is_some_and(|e| e.status == Status::Done) && backed && !exists(l), format!("已删除：{}", describe(l)));
        }
        let half = mine.iter().find(|l| l.value.as_deref() == Some("UPOrph Half")).cloned();
        r.check(half.as_ref().is_some_and(exists), "没勾选的 UPOrph Half 还在");
        r.check(!system::service_registered("UPOrphSvc"), "服务 UPOrphSvc 已不在服务管理器里");
        let mut j2 = Journal::load(&j.id).unwrap();
        let res = cleanup::undo(&mut j2);
        r.check(res.is_ok(), format!("还原：{res:?}"));
        for l in &chosen {
            r.check(exists(l), format!("已还原：{}", describe(l)));
        }
        r.check(system::service_registered("UPOrphSvc"), "服务 UPOrphSvc 又能在服务管理器里看到");
    }

    // ---------- 3. 启动项：对照项、禁用、启用 ----------
    let list = autoruns::list(&programs, &Index::build());
    r.line(format!("启动项 {} 项，第三方 {} 项", list.len(), list.iter().filter(|a| !a.builtin).count()));
    for a in list.iter().filter(|a| a.name.to_lowercase().contains("uporph") || a.location.to_lowercase().contains("uporph")) {
        r.line(format!("  {:?} {} | {} | owner={:?} builtin={} enabled={} note={:?} locked={:?}", a.kind, a.name, a.location, a.owner, a.builtin, a.enabled, a.note, a.locked));
    }
    let pick = |list: &[Autorun], kind: AutorunKind, tail: &str| {
        list.iter().find(|a| a.kind == kind && a.location.to_lowercase().ends_with(tail)).cloned()
    };
    let ms = pick(&list, AutorunKind::Task, r"\microsoft\uporph\ms");
    r.check(ms.as_ref().is_some_and(|a| a.builtin && a.locked.is_some()), "\\Microsoft\\ 下的任务算 Windows 自带，只读");
    if let Some(a) = &ms {
        r.check(toggle::set_enabled(a, false).is_err(), "不能禁用 Windows 自带的任务");
    }
    let valid = pick(&list, AutorunKind::Startup, r"\run\upreg valid");
    r.check(valid.as_ref().is_some_and(|a| a.builtin), "指向 System32 的开机自启算 Windows 自带");
    for (kind, tail, label) in [
        (AutorunKind::Service, r"\uporphlivesvc", "服务"),
        (AutorunKind::Task, r"\uporph\live", "计划任务"),
        (AutorunKind::Startup, r"\run\uporph liverun", "开机自启"),
    ] {
        let Some(a) = pick(&list, kind, tail) else {
            r.check(false, format!("找到{label} …{tail}"));
            continue;
        };
        r.check(
            !a.builtin && a.locked.is_none() && a.enabled && a.owner.as_deref() == Some("UPReg Live"),
            format!("{label} {}：第三方、已启用、属于 UPReg Live", a.name),
        );
        let res = toggle::set_enabled(&a, false);
        let now = pick(&autoruns::list(&programs, &Index::build()), kind, tail);
        r.check(res.is_ok() && now.as_ref().is_some_and(|x| !x.enabled), format!("禁用{label}：{res:?}"));
        if kind == AutorunKind::Service {
            let st = system::query_service_config("UPOrphLiveSvc").map(|c| c.start_type);
            r.check(st == Ok(4), format!("服务启动类型改为已禁用：{st:?}"));
        }
        if kind == AutorunKind::Startup {
            let off = toggle::approved_slot(&a.location).is_some_and(|(k, v)| !toggle::read_approved(&k, &v));
            r.check(off, "StartupApproved 记为禁用");
            r.check(reg::value_exists(RUN, "UPOrph LiveRun"), "禁用开机自启不删除原来的值");
        }
        let Some(now) = now else { continue };
        let res = toggle::set_enabled(&now, true);
        let back = pick(&autoruns::list(&programs, &Index::build()), kind, tail);
        r.check(res.is_ok() && back.as_ref().is_some_and(|x| x.enabled), format!("重新启用{label}：{res:?}"));
        if kind == AutorunKind::Service {
            let st = system::query_service_config("UPOrphLiveSvc").map(|c| c.start_type);
            r.check(st == Ok(3), format!("服务启动类型恢复为手动：{st:?}"));
        }
    }

    // ---------- 4. 商店应用 ----------
    if let Some(p) = programs.iter().find(|p| p.kind == Kind::Appx && p.category == Category::System) {
        r.check(command::prepare(p).is_err(), format!("系统应用 {} 不能卸载", p.name));
    }
    match programs.iter().find(|p| p.kind == Kind::Appx && p.category != Category::System) {
        None => r.line("[SKIP] 沙盒里没有可以移除的商店应用"),
        Some(p) => {
            r.line(format!("移除商店应用 {}（{}）", p.name, p.id));
            let launch = command::prepare(p);
            r.check(launch.as_ref().is_ok_and(|l| l.appx.as_deref() == Some(p.id.as_str())), "准备移除应用包");
            let t = Instant::now();
            let res = appx::remove(&p.id);
            r.check(res.is_ok(), format!("移除应用包（{:.1}s）：{res:?}", t.elapsed().as_secs_f32()));
            r.check(!appx::installed(&p.id), "应用包已不在");
            r.check(!inventory::list_all().iter().any(|x| x.id == p.id), "程序列表里已没有它");
        }
    }
    r.check(appx::remove("UPOrph.NotThere_1.0.0.0_x64__0000000000000").is_err(), "移除不存在的包会报错");

    r.line(format!("=== {} 项失败 ===", r.fails));
    std::fs::write(out.join("report-orphans.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-orphans.txt");
}

include!("e2e_disk.rs");
include!("e2e_forced.rs");
include!("e2e_winget.rs");
include!("e2e_ext.rs");
include!("e2e_trace.rs");
include!("e2e_cli.rs");
