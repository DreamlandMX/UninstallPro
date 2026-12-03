//! 卸载后：对照快照看哪些还在，再按名字补找一些，打分，过禁删名单。

use crate::i18n::tr;
use super::confidence as conf;
use super::snapshot::{self, Snapshot};
use super::{Confidence, Leftover, LeftoverKind};
use crate::cleanup::{guard, reg, system};
use crate::footprint::{PartKind, locate, size};
use crate::inventory::Program;
use crate::links::{self, LinkKind};
use crate::names::Keys;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 其他仍然安装着的程序
pub struct Others {
    pub dirs: Vec<String>,
    keys: Vec<Keys>,
    claims: HashSet<String>,
}

impl Others {
    pub fn from(programs_now: &[Program], uninstalled_id: &str) -> Others {
        let rest: Vec<Program> = programs_now.iter().filter(|p| p.id != uninstalled_id).cloned().collect();
        let (cands, _) = locate::locate_all(&rest);
        Others {
            dirs: rest.iter().filter_map(links::owned_dir).collect(),
            keys: rest.iter().map(Keys::for_program).collect(),
            claims: cands.iter().flatten().map(|c| locate::path_key(&c.path)).collect(),
        }
    }

    /// 这个文件夹也属于别的程序（被认领，或在别的程序的安装目录里，或包含别的程序）
    fn uses_dir(&self, p: &str) -> bool {
        let k = locate::path_key(Path::new(p));
        self.claims.contains(&k)
            || self.dirs.iter().any(|d| {
                let dk = d.to_ascii_lowercase();
                dk == k || k.starts_with(&(dk.clone() + "\\")) || dk.starts_with(&(k.clone() + "\\"))
            })
    }

    /// 键名（最后一段）和别的程序的名字相符
    fn uses_name(&self, name: &str) -> bool {
        self.keys.iter().any(|k| k.matches_top(name) || k.matches_product(name))
    }

    fn target_owned(&self, target: &str) -> bool {
        self.dirs.iter().any(|d| crate::inventory::parse::path_under(target, d))
    }
}

struct Out {
    items: Vec<Leftover>,
    seen: HashSet<(LeftoverKind, String, Option<String>)>,
}

impl Out {
    fn push(&mut self, kind: LeftoverKind, target: String, value: Option<String>, name: Option<String>, c: Confidence, reason: String) {
        let key = (kind, target.to_ascii_lowercase(), value.as_ref().map(|v| v.to_ascii_lowercase()));
        if !self.seen.insert(key) {
            return;
        }
        self.items.push(Leftover {
            id: 0,
            kind,
            target,
            value,
            name,
            bytes: None,
            confidence: c,
            reason,
            checked: false,
            blocked: None,
            driver: false,
        });
    }
}

fn part_label(k: PartKind) -> &'static str {
    match k {
        PartKind::Install => tr("安装目录", "Install folder"),
        PartKind::Roaming => "AppData\\Roaming",
        PartKind::Local => "AppData\\Local",
        PartKind::LocalLow => "AppData\\LocalLow",
        PartKind::ProgramData => "ProgramData",
        PartKind::Package => tr("应用数据", "App data"),
    }
}

fn exists(p: &str) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

fn last(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

pub fn scan(snap: &Snapshot, others: &Others) -> Vec<Leftover> {
    let mut o = Out { items: Vec::new(), seen: HashSet::new() };
    let keys = Keys::for_program(&snap.program);

    // 0. 安装时记录的（放在最前面：同一项以它的原因为准）
    if let Some(t) = &snap.trace {
        from_trace(t, others, &mut o);
    }

    // 1. 文件夹
    for d in &snap.dirs {
        if !exists(&d.path) {
            continue;
        }
        let c = conf::recorded_dir(d.shared, others.uses_dir(&d.path));
        let reason = match (d.kind, c) {
            (PartKind::Install, _) => tr("安装目录，卸载程序没有删掉", "Install folder the uninstaller didn't remove").to_string(),
            (_, Confidence::Low) => tf!("{}，和其他程序共用", "{}, shared with other programs", part_label(d.kind)),
            _ => tf!("{}，卸载前已记录", "{}, recorded before uninstall", part_label(d.kind)),
        };
        o.push(LeftoverKind::Dir, d.path.clone(), None, None, c, reason);
    }

    // 2. 关联项
    let mut link_locations: HashSet<String> = HashSet::new();
    for l in &snap.links {
        link_locations.insert(l.location.to_ascii_lowercase());
        let target_exists = exists(&l.target);
        let used = others.target_owned(&l.target);
        let c = conf::link(l.kind, target_exists, used);
        let because = if target_exists { tr("，指向的文件还在", ", target file still exists") } else { tr("，指向的文件已不存在", ", target file is gone") };
        match l.kind {
            LinkKind::Service | LinkKind::Driver => {
                if !reg::key_exists(&l.location) {
                    continue;
                }
                let svc = last(&l.location).to_string();
                let what = if l.kind == LinkKind::Driver { tr("驱动", "Driver") } else { tr("服务", "Service") };
                o.push(LeftoverKind::Service, l.location.clone(), None, Some(svc), c, format!("{what}「{}」{because}", l.name));
            }
            LinkKind::Task => {
                if !system::task_exists(&l.name) {
                    continue;
                }
                o.push(LeftoverKind::Task, l.name.clone(), None, Some(l.name.clone()), c, tf!("计划任务{because}", "Scheduled task{because}"));
            }
            LinkKind::Startup if l.location.starts_with("HK") => {
                let Some((key, value)) = l.location.rsplit_once('\\') else { continue };
                if !reg::value_exists(key, value) {
                    continue;
                }
                o.push(LeftoverKind::RegValue, key.to_string(), Some(value.to_string()), Some(l.name.clone()), c, tf!("开机自启{because}", "Startup item{because}"));
            }
            LinkKind::Startup => {
                if exists(&l.location) {
                    o.push(LeftoverKind::File, l.location.clone(), None, None, c, tf!("启动文件夹里的快捷方式{because}", "Shortcut in the Startup folder{because}"));
                }
            }
            LinkKind::ContextMenu | LinkKind::FileAssoc | LinkKind::AppPath => {
                if !reg::key_exists(&l.location) {
                    continue;
                }
                let what = match l.kind {
                    LinkKind::ContextMenu => tr("右键菜单", "Context menu"),
                    LinkKind::FileAssoc => tr("文件关联", "File association"),
                    _ => tr("程序路径", "App path"),
                };
                o.push(LeftoverKind::RegKey, l.location.clone(), None, Some(l.name.clone()), c, format!("{what}{because}"));
            }
        }
    }

    // 3. 注册表键（关联项登记的位置已经在上面处理）
    for r in &snap.regkeys {
        if link_locations.contains(&r.path.to_ascii_lowercase()) || !reg::key_exists(&r.path) {
            continue;
        }
        let entry = r.why == "卸载项" || r.why == "Uninstall entry";
        let c = conf::recorded_key(!entry && others.uses_name(last(&r.path)));
        let reason = if entry { tr("卸载项还在注册表里", "Uninstall entry is still in the registry").to_string() } else { tf!("{}，卸载前已记录", "{}, recorded before uninstall", r.why) };
        o.push(LeftoverKind::RegKey, r.path.clone(), None, None, c, reason);
    }

    // 4. 快捷方式
    for f in &snap.start_menu_dirs {
        if exists(f) {
            o.push(LeftoverKind::Dir, f.clone(), None, None, Confidence::High, tr("开始菜单文件夹，里面只有它的快捷方式", "Start menu folder holding only its shortcuts").into());
        }
    }
    for f in &snap.shortcuts {
        if exists(f) {
            o.push(LeftoverKind::File, f.clone(), None, None, Confidence::High, tr("指向安装目录的快捷方式", "Shortcut to the install folder").into());
        }
    }

    // 5. 只按名字找到的（中）
    if !keys.is_empty() {
        for root in snapshot::start_menu_roots() {
            for (p, is_dir) in children(&root) {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                if !keys.matches_top(&name) {
                    continue;
                }
                let ps = p.to_string_lossy().into_owned();
                if is_dir && snapshot::only_lnks(&p) {
                    o.push(LeftoverKind::Dir, ps, None, None, conf::name_only(others.uses_name(&name)), tr("开始菜单里和程序同名的文件夹", "Start menu folder with the program's name").into());
                } else if !is_dir && is_lnk(&p) && dead_lnk(&p) {
                    o.push(LeftoverKind::File, ps, None, None, conf::name_only(others.uses_name(&name)), tr("同名快捷方式，指向的文件已不存在", "Shortcut with the program's name; target file is gone").into());
                }
            }
        }
        for d in snapshot::desktops() {
            for (p, is_dir) in children(&d) {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                if !is_dir && is_lnk(&p) && keys.matches_top(&name) && dead_lnk(&p) {
                    o.push(LeftoverKind::File, p.to_string_lossy().into_owned(), None, None, conf::name_only(others.uses_name(&name)), tr("桌面上的同名快捷方式，指向的文件已不存在", "Desktop shortcut with the program's name; target file is gone").into());
                }
            }
        }
    }
    // 发布者文件夹 / 键：里面只剩这个程序时一起删（子项在前删，删到它时已经空了）
    let dir_items: Vec<String> = o.items.iter().filter(|l| l.kind == LeftoverKind::Dir && l.confidence != Confidence::Low).map(|l| l.target.clone()).collect();
    for t in dir_items {
        if let Some(parent) = publisher_parent_dir(&t) {
            if !others.uses_dir(&parent) && !others.uses_name(last(&parent)) {
                o.push(LeftoverKind::Dir, parent, None, None, Confidence::Medium, tr("发布者文件夹，里面只有这个程序的数据", "Publisher folder holding only this program's data").into());
            }
        }
    }
    let key_items: Vec<String> = o.items.iter().filter(|l| l.kind == LeftoverKind::RegKey && l.confidence != Confidence::Low).map(|l| l.target.clone()).collect();
    for t in key_items {
        if let Some(parent) = publisher_parent_key(&t) {
            if !others.uses_name(last(&parent)) {
                o.push(LeftoverKind::RegKey, parent, None, None, Confidence::Medium, tr("发布者键，里面只有这个程序", "Publisher key holding only this program").into());
            }
        }
    }

    // 大小、禁删、默认勾选
    for (i, l) in o.items.iter_mut().enumerate() {
        l.id = i;
        l.blocked = match l.kind {
            LeftoverKind::File | LeftoverKind::Dir => guard::check_path(Path::new(&l.target), &others.dirs).err(),
            LeftoverKind::RegKey => guard::check_reg(&l.target, false).err(),
            LeftoverKind::Service => guard::check_reg(&l.target, true).err(),
            LeftoverKind::RegValue => guard::check_reg_value(&l.target, l.value.as_deref().unwrap_or("")).err(),
            LeftoverKind::Task => None,
        };
        l.checked = conf::default_checked(l.confidence, l.kind, &l.target, l.blocked.is_some());
    }
    // 大小：并行计算；被禁删的不算（可能很大，比如整个游戏库）
    use rayon::prelude::*;
    o.items.par_iter_mut().filter(|l| l.blocked.is_none()).for_each(|l| {
        l.bytes = match l.kind {
            LeftoverKind::Dir => Some(size::measure_excluding(Path::new(&l.target), false, Vec::new(), &|| false).bytes),
            LeftoverKind::File => std::fs::metadata(&l.target).ok().map(|m| m.len()),
            _ => None,
        };
    });
    o.items
}

/// 追踪记录里还在的东西。和「卸载前记录」一样分级：别的程序也在用的降为低；
/// HKCR 下的类注册（COM 组件、文件类型）可能被共用，定为中，不默认勾选；驱动定为中。
fn from_trace(t: &crate::trace::Trace, others: &Others, o: &mut Out) {
    use crate::trace::TraceItem;
    for TraceItem { kind, target, value, name, driver, .. } in &t.items {
        let (c, reason) = match kind {
            LeftoverKind::Dir => {
                if !exists(target) {
                    continue;
                }
                (conf::recorded_dir(false, others.uses_dir(target)), tr("安装时记录：新增的文件夹", "Recorded at install: new folder"))
            }
            LeftoverKind::File => {
                if !exists(target) {
                    continue;
                }
                (if others.target_owned(target) { Confidence::Low } else { Confidence::High }, tr("安装时记录：新增的文件", "Recorded at install: new file"))
            }
            LeftoverKind::RegKey => {
                if !reg::key_exists(target) {
                    continue;
                }
                if target.to_ascii_uppercase().starts_with("HKCR\\") {
                    (Confidence::Medium, tr("安装时记录：新增的类注册（COM 组件或文件类型），可能和别的程序共用", "Recorded at install: new class registration (COM component or file type), possibly shared with other programs"))
                } else {
                    (conf::recorded_key(others.uses_name(last(target))), tr("安装时记录：新增的注册表键", "Recorded at install: new registry key"))
                }
            }
            LeftoverKind::RegValue => {
                let Some(v) = value else { continue };
                if !reg::value_exists(target, v) {
                    continue;
                }
                (Confidence::High, tr("安装时记录：新增的开机自启", "Recorded at install: new startup item"))
            }
            LeftoverKind::Service => {
                if !reg::key_exists(target) {
                    continue;
                }
                if *driver { (Confidence::Medium, tr("安装时记录：新增的驱动", "Recorded at install: new driver")) } else { (Confidence::High, tr("安装时记录：新增的服务", "Recorded at install: new service")) }
            }
            LeftoverKind::Task => {
                if !system::task_exists(target) {
                    continue;
                }
                (Confidence::High, tr("安装时记录：新增的计划任务", "Recorded at install: new scheduled task"))
            }
        };
        o.push(*kind, target.clone(), value.clone(), name.clone(), c, reason.to_string());
    }
}

fn children(dir: &Path) -> Vec<(PathBuf, bool)> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| (e.path(), e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false)))
                .collect()
        })
        .unwrap_or_default()
}

fn is_lnk(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
}

fn dead_lnk(p: &Path) -> bool {
    links::startup::resolve_lnk(p).is_some_and(|t| !Path::new(&t).exists())
}

/// X:\…\AppData\Roaming\Publisher\Product → …\Publisher，前提是 Publisher 里只有 Product 这一个东西，
/// 且 Publisher 不是数据根目录本身
pub fn publisher_parent_dir(t: &str) -> Option<String> {
    let p = Path::new(t);
    let parent = p.parent()?;
    if crate::safety::is_protected(parent) {
        return None;
    }
    let grand = parent.parent()?;
    // 父目录的上一层必须是数据根（Roaming、Local、ProgramData…）或 Program Files
    if !crate::safety::is_protected(grand) {
        return None;
    }
    let entries: Vec<_> = std::fs::read_dir(parent).ok()?.flatten().collect();
    if entries.len() != 1 || !entries[0].file_name().eq_ignore_ascii_case(p.file_name()?) {
        return None;
    }
    Some(parent.to_string_lossy().into_owned())
}

/// HKxx\Software\Publisher\Product → HKxx\Software\Publisher，前提是它只有这一个子键、没有值
pub fn publisher_parent_key(t: &str) -> Option<String> {
    let parts: Vec<&str> = t.split('\\').collect();
    // HKCU\Software\Pub\Prod 或 HKLM\SOFTWARE\WOW6432Node\Pub\Prod
    let base = if parts.len() == 4 && parts[1].eq_ignore_ascii_case("software") {
        3
    } else if parts.len() == 5 && parts[1].eq_ignore_ascii_case("software") && parts[2].eq_ignore_ascii_case("wow6432node") {
        4
    } else {
        return None;
    };
    let parent = parts[..base].join("\\");
    guard::check_reg(&parent, false).ok()?;
    let k = reg::open(&parent, winreg::enums::KEY_READ).ok()?;
    let subs: Vec<String> = k.enum_keys().flatten().collect();
    let values = k.enum_values().count();
    (values == 0 && subs.len() == 1 && subs[0].eq_ignore_ascii_case(parts[base])).then_some(parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只读：对本机几个已安装程序做「假装已卸载」的残留扫描（程序还在，所以几乎全部会列出来），
    /// 用来检查分级、禁删和默认勾选是否合理。`cargo test --lib smoke3 -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn smoke3_scan_installed() {
        let all = crate::inventory::list_all();
        let idx = (crate::links::Index::build(), crate::links::regkeys::SoftwareRoots::scan());
        let wanted = std::env::var("SMOKE_PROGRAMS").unwrap_or_else(|_| "7-Zip,Git,Notepad++,Google Chrome,Mozilla Firefox".into());
        for w in wanted.split(',') {
            let Some(p) = all.iter().find(|p| p.name.starts_with(w)) else { continue };
            let t = std::time::Instant::now();
            let snap = super::snapshot::build(p, &all, &idx);
            let others = Others::from(&all, &p.id);
            let items = scan(&snap, &others);
            println!("\n== {} ({} 项, {:?})", p.name, items.len(), t.elapsed());
            for l in &items {
                println!(
                    "  [{}] {:?} {:?} {}{} — {}{}",
                    if l.checked { "x" } else { " " },
                    l.confidence,
                    l.kind,
                    l.target,
                    l.value.as_deref().map(|v| format!(" : {v}")).unwrap_or_default(),
                    l.reason,
                    l.blocked.as_deref().map(|b| format!("  ⛔ {b}")).unwrap_or_default()
                );
            }
        }
    }

    #[test]
    fn trace_items_become_leftovers() {
        use crate::trace::{Trace, TraceItem};
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let _g = crate::TEST_REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = r"Software\UninstallProTest\TraceScan";
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"{base}\App")).unwrap();
        k.set_value("Run", &"x").unwrap();
        let tmp = std::env::temp_dir().join(format!("up-trace-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("App")).unwrap();
        std::fs::create_dir_all(tmp.join("Shared").join("OtherApp")).unwrap();
        std::fs::write(tmp.join("App.lnk"), b"x").unwrap();
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let it = |id, kind, target: String, value: Option<&str>, driver| TraceItem { id, kind, target, value: value.map(String::from), name: None, driver, owner: None };
        let items = vec![
            it(0, LeftoverKind::Dir, s(&tmp.join("App")), None, false),
            it(1, LeftoverKind::Dir, s(&tmp.join("Gone")), None, false),
            it(2, LeftoverKind::File, s(&tmp.join("App.lnk")), None, false),
            it(3, LeftoverKind::RegKey, format!(r"HKCU\{base}\App"), None, false),
            it(4, LeftoverKind::RegKey, format!(r"HKCU\{base}\Gone"), None, false),
            it(5, LeftoverKind::RegValue, format!(r"HKCU\{base}\App"), Some("Run"), false),
            it(6, LeftoverKind::RegValue, format!(r"HKCU\{base}\App"), Some("NoSuchValue"), false),
            it(7, LeftoverKind::Service, r"HKLM\SYSTEM\CurrentControlSet\Services\UPNoSuchService".into(), None, false),
            it(8, LeftoverKind::Task, r"\UPNoSuchTask".into(), None, false),
            it(9, LeftoverKind::Dir, s(&tmp.join("Shared")), None, false),
        ];
        let t = Trace { id: "1".into(), installer: "setup.exe".into(), at: 1, program_key: "K".into(), program_name: "Traced".into(), also: vec![], items, used_at: None };
        let program = crate::leftovers::orphan_files::tests::program("UPTracedZzz", None, None);
        let snap = Snapshot { program, dirs: vec![], links: vec![], regkeys: vec![], shortcuts: vec![], start_menu_dirs: vec![], trace: Some(t) };
        let other = crate::leftovers::orphan_files::tests::program("UPOtherZzz", None, Some(&tmp.join("Shared").join("OtherApp")));
        let others = Others::from(&[other], "none");
        let out = scan(&snap, &others);
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(base);
        let _ = std::fs::remove_dir_all(&tmp);
        let find = |kind: LeftoverKind, target: &str| out.iter().find(|l| l.kind == kind && l.target.eq_ignore_ascii_case(target));
        for (kind, target) in [
            (LeftoverKind::Dir, s(&tmp.join("App"))),
            (LeftoverKind::File, s(&tmp.join("App.lnk"))),
            (LeftoverKind::RegKey, format!(r"HKCU\{base}\App")),
        ] {
            let l = find(kind, &target).unwrap_or_else(|| panic!("缺 {target}：{out:#?}"));
            assert_eq!(l.confidence, Confidence::High, "{l:?}");
            assert!(l.checked && l.reason.starts_with("安装时记录"), "{l:?}");
        }
        let v = out.iter().find(|l| l.kind == LeftoverKind::RegValue).unwrap();
        assert_eq!(v.value.as_deref(), Some("Run"));
        let shared = find(LeftoverKind::Dir, &s(&tmp.join("Shared"))).unwrap();
        assert_eq!(shared.confidence, Confidence::Low);
        assert!(!shared.checked);
        assert_eq!(out.iter().filter(|l| l.reason.starts_with("安装时记录")).count(), 5, "{out:#?}");
    }

    #[test]
    fn publisher_key_shape() {
        // 形状不对的直接 None（不碰注册表）
        assert_eq!(publisher_parent_key(r"HKCU\Software\Only"), None);
        assert_eq!(publisher_parent_key(r"HKCR\X\Y\Z"), None);
        assert_eq!(publisher_parent_key(r"HKLM\SOFTWARE\Microsoft\Windows"), None); // 禁删
    }
}
