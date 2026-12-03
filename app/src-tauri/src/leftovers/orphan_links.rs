//! 孤儿项：服务、驱动、计划任务、开机自启里指向的文件已经不存在的条目。
//!
//! 分级：
//! - 高（默认勾选）：文件和它所在的文件夹都不存在，且不在 Windows 目录下
//! - 中：只是文件不存在，文件夹还在（可能正在更新、被杀毒软件隔离）
//! - 低：驱动；目标在 Windows 目录下（32/64 位重定向常造成假的「不存在」）
//! - 引导 / 系统启动的驱动：列出来但不能删
//! - U 盘、网络盘、没展开的变量等拿不准的：不算孤儿

use crate::i18n::tr;
use super::{Confidence, Leftover, LeftoverKind, confidence::default_checked};
use crate::cleanup::{self, DeleteMode, guard, journal::{Journal, Status}};
use crate::inventory::Program;
use crate::inventory::parse::path_under;
use crate::links::{Index, LinkItem, LinkKind, owned_dir};
use crate::registry::paths::{PathState, Probe, RealFs, classify};
use std::collections::HashMap;

fn wow(location: &str) -> bool {
    location.to_ascii_lowercase().contains(r"\wow6432node\")
}

fn parent(p: &str) -> Option<&str> {
    let p = p.trim_end_matches('\\');
    let (dir, _) = p.rsplit_once('\\')?;
    // 「C:」这种盘符根不算文件夹
    (dir.len() > 2).then_some(dir)
}

/// 一个条目（同一位置可能有多个目标，如计划任务的多个操作）全部目标都不存在才算孤儿。
/// 返回把握和说明；None = 不是孤儿或拿不准。
fn judge(targets: &[&str], kind: LinkKind, location: &str, fs: &dyn Probe) -> Option<(Confidence, &'static str)> {
    let mut conf = Confidence::High;
    let mut why = tr("文件和所在的文件夹都已不存在", "the target file and its folder are gone");
    for t in targets {
        match classify(t, wow(location), fs) {
            PathState::Missing => {
                let dir_gone = parent(t).is_some_and(|d| fs.exists(d) == Some(false));
                if !dir_gone && conf < Confidence::Medium {
                    conf = Confidence::Medium;
                    why = tr("文件已不存在，所在的文件夹还在", "the target file is gone, but its folder remains");
                }
            }
            PathState::MissingSystem => {
                conf = Confidence::Low;
                why = tr("文件已不存在，但在 Windows 目录下，可能是系统重定向造成的", "the target file is gone, but it's under the Windows folder and may be a system redirect");
            }
            PathState::Exists | PathState::Unknown => return None,
        }
    }
    if kind == LinkKind::Driver && conf < Confidence::Low {
        conf = Confidence::Low;
    }
    Some((conf, why))
}

fn what(kind: LinkKind) -> &'static str {
    match kind {
        LinkKind::Service => tr("服务", "Service"),
        LinkKind::Driver => tr("驱动", "Driver"),
        LinkKind::Task => tr("计划任务", "Scheduled task"),
        _ => tr("开机自启", "Startup item"),
    }
}

/// 对应的 Leftover 种类、目标、值名、禁删原因
fn shape(l: &LinkItem) -> Option<(LeftoverKind, String, Option<String>, Option<String>, Option<String>)> {
    match l.kind {
        LinkKind::Service | LinkKind::Driver => {
            let svc = l.location.rsplit('\\').next()?.to_string();
            let mut blocked = guard::check_reg(&l.location, true).err();
            if l.kind == LinkKind::Driver && matches!(l.note.as_deref(), Some("引导" | "系统" | "Boot" | "System")) {
                blocked = Some(tr("开机时就加载的驱动，删掉可能无法启动", "Driver loaded at boot; removing it may stop Windows from starting").into());
            }
            Some((LeftoverKind::Service, l.location.clone(), None, Some(svc), blocked))
        }
        LinkKind::Task => Some((LeftoverKind::Task, l.name.clone(), None, Some(l.name.clone()), None)),
        LinkKind::Startup if l.location.starts_with("HK") => {
            let (key, value) = l.location.rsplit_once('\\')?;
            let blocked = guard::check_reg_value(key, value).err();
            Some((LeftoverKind::RegValue, key.to_string(), Some(value.to_string()), Some(l.name.clone()), blocked))
        }
        LinkKind::Startup => {
            let blocked = guard::check_path(std::path::Path::new(&l.location), &[]).err();
            Some((LeftoverKind::File, l.location.clone(), None, Some(l.name.clone()), blocked))
        }
        _ => None,
    }
}

/// 从链接索引里挑出孤儿项。`programs` 只用来在理由里写上原来属于哪个程序。
pub fn evaluate(items: &[LinkItem], programs: &[Program], fs: &dyn Probe) -> Vec<Leftover> {
    // 同一位置的条目合在一起判断
    let mut order: Vec<&str> = Vec::new();
    let mut by_loc: HashMap<&str, Vec<&LinkItem>> = HashMap::new();
    for l in items.iter().filter(|l| matches!(l.kind, LinkKind::Service | LinkKind::Driver | LinkKind::Task | LinkKind::Startup)) {
        let e = by_loc.entry(l.location.as_str()).or_default();
        if e.is_empty() {
            order.push(l.location.as_str());
        }
        e.push(l);
    }
    let dirs: Vec<(String, &str)> = programs.iter().filter_map(|p| owned_dir(p).map(|d| (d, p.name.as_str()))).collect();
    let mut out = Vec::new();
    for loc in order {
        let group = &by_loc[loc];
        let first = group[0];
        let targets: Vec<&str> = group.iter().map(|l| l.target.as_str()).collect();
        let Some((confidence, why)) = judge(&targets, first.kind, loc, fs) else { continue };
        let Some((kind, target, value, name, blocked)) = shape(first) else { continue };
        let owner = dirs.iter().find(|(d, _)| targets.iter().any(|t| path_under(t, d))).map(|(_, n)| *n);
        let mut reason = tf!("{}「{}」指向的{why}", "{} \"{}\": {why}", what(first.kind), first.name);
        if let Some(o) = owner {
            reason.push_str(&tf!("（原属于「{o}」）", " (belonged to \"{o}\")"));
        }
        let checked = default_checked(confidence, kind, &target, blocked.is_some());
        out.push(Leftover { id: 0, kind, target, value, name, bytes: None, confidence, reason, checked, blocked, driver: first.kind == LinkKind::Driver });
    }
    out.sort_by(|a, b| a.confidence.cmp(&b.confidence).then_with(|| a.target.to_lowercase().cmp(&b.target.to_lowercase())));
    for (i, x) in out.iter_mut().enumerate() {
        x.id = i;
    }
    out
}

/// 本机扫描（只读）
pub fn candidates(index: &Index, programs: &[Program]) -> Vec<Leftover> {
    evaluate(&index.items, programs, &RealFs::new())
}

fn same(a: &Leftover, b: &Leftover) -> bool {
    a.kind == b.kind
        && a.target.eq_ignore_ascii_case(&b.target)
        && a.value.as_deref().map(str::to_ascii_lowercase) == b.value.as_deref().map(str::to_ascii_lowercase)
}

/// 清理选中的孤儿项：删除前重新扫描一次，仍是孤儿的才删（注册表先备份），写一条「孤儿项清理」历史
pub fn clean(chosen: Vec<Leftover>, programs: &[Program], mode: DeleteMode) -> Result<Journal, String> {
    let mut j = Journal::new(tr("孤儿项清理", "Orphan cleanup").into(), None, None);
    j.ran_uninstaller = false;
    j.source = Some("orphans".into());
    let fresh = candidates(&Index::build(), programs);
    let mut items: Vec<Leftover> = Vec::new();
    for c in chosen {
        match fresh.iter().find(|f| same(f, &c)) {
            Some(f) if f.blocked.is_some() => {
                j.items.push(cleanup::entry(&c, Status::Skipped, f.blocked.clone()));
            }
            Some(f) => items.push(f.clone()),
            None => j.items.push(cleanup::entry(&c, Status::Skipped, Some(tr("扫描后又恢复正常了，没有删除", "Back to normal since the scan; not deleted").into()))),
        }
    }
    if !items.is_empty() {
        cleanup::clean(&items, &mut j, &[], mode)?;
    }
    if j.items.is_empty() {
        return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
    }
    j.save()?;
    Ok(j)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::paths::fake::FakeFs;

    fn item(kind: LinkKind, name: &str, target: &str, location: &str, note: Option<&str>) -> LinkItem {
        LinkItem { kind, name: name.into(), target: target.into(), location: location.into(), note: note.map(String::from) }
    }

    const SVC: &str = r"HKLM\SYSTEM\CurrentControlSet\Services\";
    const RUN: &str = r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\";

    #[test]
    fn tiers() {
        let fs = FakeFs { files: vec![r"C:\Live\a.exe", r"C:\Half", r"C:\Tasks"] };
        let items = vec![
            // 文件夹也没了 → 高
            item(LinkKind::Service, "Gone", r"C:\Gone\svc.exe", &format!("{SVC}GoneSvc"), Some("自动")),
            // 文件夹还在 → 中
            item(LinkKind::Startup, "Half", r"C:\Half\run.exe", &format!("{RUN}Half"), None),
            // 文件还在 → 不是
            item(LinkKind::Service, "Live", r"C:\Live\a.exe", &format!("{SVC}LiveSvc"), Some("自动")),
            // Windows 目录下 → 低
            item(LinkKind::Task, r"\Vendor\Sys", r"C:\Windows\System32\gone.exe", r"计划任务 \Vendor\Sys", None),
            // 驱动 → 低
            item(LinkKind::Driver, "Drv", r"C:\GoneDrv\x.sys", &format!("{SVC}GoneDrv"), Some("手动")),
            // 开机就加载的驱动 → 不能删
            item(LinkKind::Driver, "Boot", r"C:\GoneBoot\b.sys", &format!("{SVC}GoneBoot"), Some("引导")),
            // U 盘 → 拿不准
            item(LinkKind::Startup, "Usb", r"Z:\Tool\t.exe", &format!("{RUN}Usb"), None),
            // 右键菜单不在这里处理
            item(LinkKind::ContextMenu, "Menu", r"C:\Gone\m.dll", r"HKCU\Software\Classes\*\shellex\x", None),
            // 任务有两个操作，一个还在 → 不是
            item(LinkKind::Task, r"\Vendor\Two", r"C:\Gone\one.exe", r"计划任务 \Vendor\Two", None),
            item(LinkKind::Task, r"\Vendor\Two", r"C:\Live\a.exe", r"计划任务 \Vendor\Two", None),
            // 启动文件夹的快捷方式
            item(LinkKind::Startup, "Lnk", r"C:\GoneLnk\x.exe", r"C:\Users\u\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\Lnk.lnk", Some("启动文件夹")),
        ];
        let out = evaluate(&items, &[], &fs);
        let find = |t: &str| out.iter().find(|x| x.target.ends_with(t)).unwrap_or_else(|| panic!("缺少 {t}: {out:#?}"));
        let g = find("GoneSvc");
        assert_eq!((g.kind, g.confidence, g.checked, g.name.as_deref()), (LeftoverKind::Service, Confidence::High, true, Some("GoneSvc")));
        let h = out.iter().find(|x| x.value.as_deref() == Some("Half")).unwrap();
        assert_eq!((h.kind, h.confidence, h.checked), (LeftoverKind::RegValue, Confidence::Medium, false));
        assert_eq!(h.target, r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run");
        let s = find(r"\Vendor\Sys");
        assert_eq!((s.kind, s.confidence, s.checked), (LeftoverKind::Task, Confidence::Low, false));
        let d = find("GoneDrv");
        assert_eq!((d.confidence, d.checked, d.blocked.is_none()), (Confidence::Low, false, true));
        let b = find("GoneBoot");
        assert!(b.blocked.is_some() && !b.checked);
        let l = find("Lnk.lnk");
        assert_eq!((l.kind, l.confidence, l.checked), (LeftoverKind::File, Confidence::High, true));
        assert!(!out.iter().any(|x| x.target.ends_with("LiveSvc") || x.target.ends_with(r"\Two") || x.value.as_deref() == Some("Usb")));
        assert!(!out.iter().any(|x| x.target.contains("shellex")));
        assert_eq!(out.len(), 6);
        // 按把握排序、编号连续
        assert!(out.windows(2).all(|w| w[0].confidence <= w[1].confidence));
        assert!(out.iter().enumerate().all(|(i, x)| x.id == i));
    }

    #[test]
    fn owner_in_reason() {
        let fs = FakeFs { files: vec![] };
        let p = crate::leftovers::orphan_files::tests::program("Old App", None, Some(std::path::Path::new(r"C:\Program Files\OldApp")));
        let items = vec![item(LinkKind::Service, "OldSvc", r"C:\Program Files\OldApp\s.exe", &format!("{SVC}OldSvc"), Some("自动"))];
        let out = evaluate(&items, &[p], &fs);
        assert!(out[0].reason.contains("Old App"), "{}", out[0].reason);
    }

    #[test]
    fn wow_startup_maps_system32() {
        // 32 位视图里的 System32 是 SysWOW64：那里有文件就不是孤儿
        let fs = FakeFs { files: vec![r"C:\Windows\SysWOW64\t.exe"] };
        let loc = r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run\T";
        let items = vec![item(LinkKind::Startup, "T", r"C:\Windows\System32\t.exe", loc, None)];
        assert!(evaluate(&items, &[], &fs).is_empty());
    }

    /// 本机只读扫描：`cargo test --lib orphan_links::tests::real_machine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_machine() {
        let t = std::time::Instant::now();
        let programs = crate::inventory::list_all();
        let out = candidates(&Index::build(), &programs);
        println!("{} 项，{:?}", out.len(), t.elapsed());
        for x in &out {
            println!("  {:?} {:?} [{}] {} {} | {} {}", x.confidence, x.kind, if x.checked { "x" } else { " " }, x.target, x.value.as_deref().unwrap_or(""), x.reason, x.blocked.as_deref().unwrap_or(""));
        }
    }
}
