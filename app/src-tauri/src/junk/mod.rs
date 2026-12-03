//! 垃圾清理页：系统垃圾、常用软件垃圾（缓存）、注册表垃圾、失效的快捷方式、使用痕迹。
//!
//! 先扫描（只读），界面按类列出、用户勾选，再清理。清理时不信任扫描结果里的路径：
//! 每一类都按当时的情况重新列一遍、重新检查，然后才删。一次清理写一条「垃圾清理」历史。

pub mod files;
pub mod shortcuts;

use crate::i18n::tr;
use crate::cleanup::{self, DeleteMode, guard, journal::{Entry, Journal, Status}};
use crate::footprint::{Footprint, caches, locate::path_key};
use crate::inventory::Program;
use crate::leftovers::{Confidence, Leftover, LeftoverKind};
use crate::registry::{self, Finding, Group, paths::RealFs};
use crate::space;
use crate::uninstall::procs;
use files::{AreaId, Roots};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    System,
    Software,
    Registry,
    Shortcut,
    Traces,
}

/// 界面上的一行
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JunkItem {
    pub id: usize,
    pub category: Category,
    pub label: String,
    /// 位置（文件夹、快捷方式路径、注册表键），只用来显示
    pub target: String,
    pub bytes: Option<u64>,
    /// 包含多少个文件 / 注册表项
    pub count: usize,
    pub checked: bool,
    pub reason: String,
    /// 具体会删掉哪些东西（按大小排，最多 DETAIL_MAX 条），只用来显示
    pub details: Vec<Detail>,
    /// details 没列出来的还有多少条
    pub more: usize,
    /// 软件缓存属于哪个程序（界面用它显示程序图标）
    pub program_id: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub path: String,
    pub note: String,
    pub bytes: Option<u64>,
}

const DETAIL_MAX: usize = 100;

/// 截到 DETAIL_MAX 条，返回 (列出的, 剩下多少)
fn cap(mut v: Vec<Detail>) -> (Vec<Detail>, usize) {
    v.sort_by(|a, b| b.bytes.unwrap_or(0).cmp(&a.bytes.unwrap_or(0)));
    let more = v.len().saturating_sub(DETAIL_MAX);
    v.truncate(DETAIL_MAX);
    (v, more)
}

/// 每一行背后清理时要做的事
#[derive(Clone, Debug)]
enum Source {
    Area(AreaId),
    Cache(Leftover),
    Registry(Vec<Finding>),
    Lnk(PathBuf),
    RegValues(&'static str),
}

pub struct Scan {
    pub items: Vec<JunkItem>,
    sources: Vec<Source>,
}

/// 「运行」框和资源管理器地址栏的历史
const REG_TRACES: &[(&str, (&str, &str), (&str, &str))] = &[
    (
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU",
        ("「运行」框历史", "Run box history"),
        ("按 Win+R 打开的「运行」框里输入过的命令。", "Commands typed into the Run box (Win+R)."),
    ),
    (
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\TypedPaths",
        ("资源管理器地址栏历史", "File Explorer address bar history"),
        ("在资源管理器地址栏里输入过的路径。", "Paths typed into the File Explorer address bar."),
    ),
];

/// (值名, 内容)，给界面看「运行」框里输入过什么
fn value_data(key: &str) -> Vec<(String, String)> {
    use winreg::enums::KEY_READ;
    cleanup::reg::open(key, KEY_READ)
        .map(|k| {
            k.enum_values()
                .flatten()
                .filter(|(n, _)| !n.is_empty() && !n.eq_ignore_ascii_case("MRUList"))
                .map(|(n, v)| (n, v.to_string().trim_end_matches(r"\1").to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn value_names(key: &str) -> Vec<String> {
    use winreg::enums::KEY_READ;
    cleanup::reg::open(key, KEY_READ)
        .map(|k| k.enum_values().flatten().map(|(n, _)| n).filter(|n| !n.is_empty()).collect())
        .unwrap_or_default()
}

const REG_GROUPS: &[(Group, (&str, &str), (&str, &str))] = &[
    (Group::Orphan, ("已卸载软件留下的注册表项", "Registry entries left by removed software"), ("软件卸载后留在注册表里的设置，没有程序会再用到。", "Settings left in the registry after software was uninstalled; no program uses them anymore.")),
    (Group::Uninstall, ("卸载列表里的失效项", "Broken entries in the uninstall list"), ("「设置 → 应用」里点了只会报错的条目，对应的程序文件已经没了。", "Entries in Settings → Apps that only show an error; the program files are gone.")),
    (Group::BrokenRef, ("指向不存在文件的注册表项", "Registry entries pointing to missing files"), ("失效的右键菜单、文件关联、程序路径等，指向的文件已经不存在。", "Broken context menu items, file associations, app paths and so on whose target files no longer exist.")),
];

/// 扫描（只读）。`footprints`：程序列表页已经算好的占用，用来找缓存。
pub fn scan(programs: &[Program], footprints: &HashMap<String, Footprint>) -> Scan {
    let now = SystemTime::now();
    let mut items = Vec::new();
    let mut sources = Vec::new();
    let mut push = |category, label: String, target: String, bytes: Option<u64>, count: usize, checked, reason: String, src, details: Vec<Detail>| {
        let (details, more) = cap(details);
        items.push(JunkItem { id: items.len(), category, label, target, bytes, count, checked, reason, details, more, program_id: None });
        sources.push(src);
    };

    // 系统垃圾 + 使用痕迹里的文件
    for a in files::areas(&Roots::real()) {
        let e = files::entries(&a, now);
        if e.is_empty() {
            continue;
        }
        let traces = matches!(a.id, AreaId::RecentFiles | AreaId::JumpLists);
        let target = a.dirs.first().or(a.files.first()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = e.iter().map(|x| x.1).sum();
        let details = e
            .iter()
            .map(|(p, b)| Detail {
                path: p.to_string_lossy().into_owned(),
                note: if p.is_dir() { tr("文件夹", "Folder").into() } else { tr("文件", "File").into() },
                bytes: Some(*b),
            })
            .collect();
        push(
            if traces { Category::Traces } else { Category::System },
            a.label.to_string(), target, Some(bytes), e.len(), !traces, a.reason.to_string(), Source::Area(a.id), details,
        );
    }

    // 常用软件垃圾：和空间页同一份缓存列表
    let running = procs::running_exes();
    let mut owners: HashMap<String, String> = HashMap::new();
    for x in space::cache_items(programs, footprints, &running) {
        let l = x.item;
        if let Some(pid) = x.program_id {
            owners.insert(l.target.clone(), pid);
        }
        // 不到 1 MB 的缓存清了也腾不出空间，只会把列表撑长
        if l.bytes.unwrap_or(0) < 1_000_000 {
            continue;
        }
        push(
            Category::Software,
            tf!("{} 的缓存", "{} cache", l.name.clone().unwrap_or_default()),
            l.target.clone(), l.bytes, 1, l.checked,
            if l.checked { tr("软件临时存的网页图片、显卡着色器、更新包等，删掉后会按需重新生成，不影响设置和文档。", "Web images, shader caches, update packages and so on that software keeps temporarily. They're recreated as needed; settings and documents aren't affected.").into() } else { tr("程序正在运行，默认不勾。", "Program is running; not selected by default.").into() },
            Source::Cache(l),
            Vec::new(),
        );
    }

    // 注册表垃圾：和注册表页同一套扫描，只要那边默认勾选的
    let found: Vec<Finding> = registry::scan(programs).into_iter().filter(|f| f.item.checked && f.item.blocked.is_none()).collect();
    for (g, label, reason) in REG_GROUPS {
        let (label, reason) = (tr(label.0, label.1), tr(reason.0, reason.1));
        let v: Vec<Finding> = found.iter().filter(|f| f.group == *g).cloned().collect();
        if !v.is_empty() {
            let details = v
                .iter()
                .map(|f| Detail {
                    path: match &f.item.value {
                        Some(n) => format!(r"{}\{}", f.item.target, n),
                        None => f.item.target.clone(),
                    },
                    note: [f.item.name.clone().unwrap_or_default(), f.tag.to_string(), f.detail.clone().unwrap_or_default().replace('\n', "；")]
                        .into_iter()
                        .filter(|x| !x.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                    bytes: None,
                })
                .collect();
            push(Category::Registry, label.to_string(), String::new(), None, v.len(), true, reason.to_string(), Source::Registry(v), details);
        }
    }

    // 失效的快捷方式
    let fs = RealFs::new();
    for p in shortcuts::list(&shortcuts::roots()) {
        let Some(t) = shortcuts::target_of(&p) else { continue };
        if shortcuts::is_broken(&t, &fs) {
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let bytes = std::fs::metadata(&p).map(|m| m.len()).ok();
            push(Category::Shortcut, name, p.to_string_lossy().into_owned(), bytes, 1, true, tf!("指向的 {t} 已经不存在", "Target {t} no longer exists"), Source::Lnk(p), Vec::new());
        }
    }

    // 使用痕迹：注册表里的历史
    for (key, label, reason) in REG_TRACES {
        let (label, reason) = (tr(label.0, label.1), tr(reason.0, reason.1));
        let n = value_names(key).len();
        if n > 0 {
            let details = value_data(key).into_iter().map(|(_, data)| Detail { path: data, note: String::new(), bytes: None }).collect();
            push(Category::Traces, label.to_string(), key.to_string(), None, n, false, reason.to_string(), Source::RegValues(key), details);
        }
    }
    for x in items.iter_mut().filter(|x| x.category == Category::Software) {
        x.program_id = owners.get(&x.target).cloned();
    }
    Scan { items, sources }
}

fn leftover(kind: LeftoverKind, target: String, value: Option<String>, name: &str, bytes: Option<u64>) -> Leftover {
    Leftover {
        id: 0,
        kind,
        target,
        value,
        name: Some(name.to_string()),
        bytes,
        confidence: Confidence::High,
        reason: String::new(),
        checked: true,
        blocked: None,
        driver: false,
    }
}

fn skipped(target: &str, name: &str, why: &str) -> Entry {
    cleanup::entry(&leftover(LeftoverKind::Dir, target.to_string(), None, name, None), Status::Skipped, Some(why.to_string()))
}

/// 被占用、没权限的文件不算失败：垃圾文件正在被用很正常，跳过即可
fn soften(e: &mut Entry) {
    if e.status != Status::Failed || !matches!(e.kind, LeftoverKind::File | LeftoverKind::Dir) {
        return;
    }
    let d = e.detail.clone().unwrap_or_default();
    // 中英文的说明都要认（说明文字随界面语言）
    if ["占用", "权限", "in use", "ccess denied"].iter().any(|k| d.contains(k)) {
        e.status = Status::Skipped;
        e.detail = Some(if d.contains("其余已删除") || d.contains("the rest were deleted") {
            tf!("{d}（正在使用的跳过了）", "{d} (files in use were skipped)")
        } else {
            tr("正在使用或没有权限，跳过", "In use or access denied; skipped").into()
        });
    }
}

/// 清理选中的行。`ids` 只认这次扫描给出的编号。
pub fn clean(scan: &Scan, ids: &[usize], programs: &[Program], mode: DeleteMode) -> Result<Journal, String> {
    clean_with(scan, ids, programs, mode, &files::areas(&Roots::real()), &shortcuts::roots())
}

fn clean_with(scan: &Scan, ids: &[usize], programs: &[Program], mode: DeleteMode, areas: &[files::Area], lnk_roots: &[PathBuf]) -> Result<Journal, String> {
    let mut j = Journal::new(tr("垃圾清理", "Junk cleanup").into(), None, None);
    j.source = Some("junk".into());
    let now = SystemTime::now();
    let running = procs::running_exes();
    let cache_roots = caches::data_roots();
    let install_dirs: Vec<String> = programs.iter().filter_map(|p| p.install_location.clone()).filter(|l| l.len() > 3).collect();
    let fs = RealFs::new();

    let (mut area_files, mut lnk_files, mut cache_files, mut regs) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for &id in ids {
        let (Some(item), Some(src)) = (scan.items.get(id), scan.sources.get(id)) else { continue };
        match src {
            Source::Area(aid) => {
                // 按现在的情况重新列一遍（24 小时规则也重新算）
                let Some(a) = areas.iter().find(|a| a.id == *aid) else { continue };
                for (p, b) in files::entries(a, now) {
                    let kind = if p.is_dir() { LeftoverKind::Dir } else { LeftoverKind::File };
                    area_files.push(leftover(kind, p.to_string_lossy().into_owned(), None, a.label, Some(b)));
                }
            }
            Source::Cache(l) => {
                if procs::runs_under(&path_key(Path::new(&l.target)), &running) {
                    j.items.push(skipped(&l.target, &item.label, tr("程序正在运行，跳过", "Program is running; skipped")));
                    continue;
                }
                match space::cache_contents(l, &cache_roots) {
                    Ok(v) => cache_files.extend(v),
                    Err(why) => j.items.push(skipped(&l.target, &item.label, &why)),
                }
            }
            Source::Registry(found) => {
                for f in found {
                    if registry::still_valid(f, &fs) {
                        regs.push(f.item.clone());
                    } else {
                        j.items.push(cleanup::entry(&f.item, Status::Skipped, Some(tr("扫描后又恢复正常了，没有删除", "Back to normal since the scan; not deleted").into())));
                    }
                }
            }
            Source::Lnk(p) => {
                let still = shortcuts::target_of(p).is_some_and(|t| shortcuts::is_broken(&t, &fs));
                let s = p.to_string_lossy().into_owned();
                if still {
                    let b = std::fs::metadata(p).map(|m| m.len()).ok();
                    lnk_files.push(leftover(LeftoverKind::File, s, None, &item.label, b));
                } else {
                    j.items.push(skipped(&s, &item.label, tr("指向的程序又存在了，没有删除", "The target program exists again; not deleted")));
                }
            }
            Source::RegValues(key) => {
                for v in value_names(key) {
                    regs.push(leftover(LeftoverKind::RegValue, key.to_string(), Some(v), &item.label, None));
                }
            }
        }
    }
    if area_files.is_empty() && lnk_files.is_empty() && cache_files.is_empty() && regs.is_empty() && j.items.is_empty() {
        return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
    }

    // 注册表：先导出 .reg 再删（和其他页面一样）
    if !regs.is_empty() {
        cleanup::clean(&regs, &mut j, &[], mode)?;
    }
    // 文件：每一类用自己的检查
    fn refs(v: &[Leftover]) -> Vec<&Leftover> {
        v.iter().collect()
    }
    cleanup::delete_files(&refs(&area_files), &mut j, mode, &|p| files::check(p, areas))?;
    cleanup::delete_files(&refs(&lnk_files), &mut j, mode, &|p| shortcuts::check(p, lnk_roots))?;
    cleanup::delete_files(&refs(&cache_files), &mut j, mode, &|p| guard::check_path(p, &install_dirs))?;
    j.items.iter_mut().for_each(soften);
    j.save()?;
    Ok(j)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn set_old(p: &Path) {
        let t = SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
        fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    /// 被占用的说明不管是中文还是英文，都算跳过而不是失败
    #[test]
    fn soften_reads_both_languages() {
        let mk = |d: &str| {
            let mut e = cleanup::entry(&leftover(LeftoverKind::File, r"C:x".into(), None, "x", None), Status::Failed, Some(d.into()));
            soften(&mut e);
            e
        };
        for d in ["文件被其他程序占用", "File is in use by another program", "Access denied"] {
            assert_eq!(mk(d).status, Status::Skipped, "{d}");
        }
        let e = crate::i18n::with_lang(true, || mk("2 files in use or access denied; the rest were deleted"));
        assert_eq!(e.status, Status::Skipped);
        assert!(e.detail.unwrap().ends_with("(files in use were skipped)"));
        assert_eq!(mk("Internal error").status, Status::Failed);
    }

    /// 在假目录里完整跑一遍：扫描结果 → 永久删除 / 回收站 → 还原
    #[test]
    fn clean_fake_areas() {
        let base = std::env::temp_dir().join(format!("up-junk-clean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let win_temp = base.join(r"Win\Temp");
        fs::create_dir_all(&win_temp).unwrap();
        fs::create_dir_all(base.join("Temp")).unwrap();
        let roots = Roots {
            user_temp: Some(base.join("Temp")),
            windows: Some(base.join("Win")),
            program_data: None,
            local_app_data: None,
            app_data: None,
        };
        let mk = |name: &str, old: bool| {
            let p = win_temp.join(name);
            fs::write(&p, b"junk").unwrap();
            if old {
                set_old(&p);
            }
            p
        };
        let a = mk("a.tmp", true);
        let fresh = mk("fresh.tmp", false);
        let areas = files::areas(&roots);
        let scan = Scan {
            items: vec![JunkItem {
                id: 0, category: Category::System, label: "Windows 临时文件".into(), target: String::new(),
                bytes: None, count: 1, checked: true, reason: String::new(), details: Vec::new(), more: 0, program_id: None,
            }],
            sources: vec![Source::Area(AreaId::WinTemp)],
        };

        let j = clean_with(&scan, &[0], &[], DeleteMode::Permanent, &areas, &[]).unwrap();
        assert!(!a.exists(), "旧文件应删掉");
        assert!(fresh.exists(), "24 小时内的文件不删");
        assert!(win_temp.exists(), "文件夹本身留着");
        assert_eq!(j.source.as_deref(), Some("junk"));
        assert_eq!(j.items.len(), 1);
        assert!(j.items[0].purged && j.items[0].status == Status::Done);
        let _ = fs::remove_dir_all(j.dir().unwrap());

        // 回收站模式：能从历史还原
        let b = mk("b.tmp", true);
        let mut j = clean_with(&scan, &[0], &[], DeleteMode::Recycle, &areas, &[]).unwrap();
        assert!(!b.exists());
        cleanup::undo(&mut j).unwrap();
        assert!(b.exists(), "还原后文件回来");
        let _ = fs::remove_dir_all(j.dir().unwrap());
        let _ = fs::remove_dir_all(&base);
    }

    /// 本机只读扫描：`cargo test --lib junk::tests::real_machine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_machine() {
        let t = std::time::Instant::now();
        let programs = crate::inventory::list_all();
        let fps = space::compute_footprints(&programs);
        let s = scan(&programs, &fps);
        println!("scan: {:?}", t.elapsed());
        for x in &s.items {
            println!(
                "{:?} [{}] {} | {} | {:.1} MB | {} 项 | {}",
                x.category, if x.checked { "x" } else { " " }, x.label, x.target,
                x.bytes.unwrap_or(0) as f64 / 1e6, x.count, x.reason
            );
            for d in x.details.iter().take(3) {
                println!("    - {} | {} | {:?}", d.path, d.note, d.bytes);
            }
            if x.more > 0 {
                println!("    ... 还有 {}", x.more);
            }
        }
    }
}
