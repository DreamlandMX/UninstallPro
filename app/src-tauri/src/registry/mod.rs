//! 注册表页：只列出能确定已经没用的项——所属程序已经卸载，或者指向的文件已经不存在。
//!
//! 先由各个读取函数列出「候选」（每个带着判断依据），再统一判断、打分、过禁删名单。
//! 判断依据会留在结果里，删除前用它再确认一次。

pub mod orphans;
pub mod paths;
pub mod refs;
pub mod remaining;

use crate::i18n::tr;
use crate::cleanup::{guard, reg};
use crate::inventory::Program;
use crate::leftovers::{Confidence, Leftover, LeftoverKind, confidence::default_checked};
use crate::names;
use paths::{PathState, Probe, classify};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    /// 已卸载软件留下的键
    Orphan,
    /// 卸载列表里的失效项
    Uninstall,
    /// 指向不存在文件的项
    BrokenRef,
}

#[derive(Clone, Debug)]
pub enum Check {
    /// 这些路径全都确实不存在才算失效
    Paths { paths: Vec<String>, wow: bool },
    /// OpenWithProgids 里的 ProgID 在 HKCR 里不存在
    NoProgId(String),
    /// 以前用本工具卸载时找到、没有清理的残留（带着当时的把握）
    Remaining(Confidence),
}

/// 读取到的一项，还没判断
#[derive(Clone, Debug)]
pub struct Candidate {
    pub group: Group,
    /// 右侧的类别标签：右键、关联、路径、卸载项、COM、键、值
    pub tag: &'static str,
    pub kind: LeftoverKind,
    pub target: String,
    pub value: Option<String>,
    pub name: Option<String>,
    pub reason: String,
    pub check: Check,
    /// 把握最高到哪一级（COM 组件最高「低」，按安装路径推断的孤儿键最高「中」）
    pub cap: Confidence,
}

impl Candidate {
    pub fn new(group: Group, tag: &'static str, kind: LeftoverKind, target: String, reason: impl Into<String>, check: Check) -> Candidate {
        Candidate { group, tag, kind, target, value: None, name: None, reason: reason.into(), check, cap: Confidence::High }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    #[serde(flatten)]
    pub item: Leftover,
    pub group: Group,
    pub tag: &'static str,
    /// 证据：确实不存在的路径（多条用换行分隔）
    pub detail: Option<String>,
    /// 键里一共多少个值（只对已卸载软件留下的键统计）
    pub values: Option<u32>,
    #[serde(skip)]
    pub check: Check,
}

/// 判断一项是否失效。None = 没有失效（或拿不准）。
pub fn judge(c: &Check, fs: &dyn Probe, progid_exists: &dyn Fn(&str) -> bool) -> Option<(Confidence, Option<String>)> {
    match c {
        Check::Paths { paths, wow } => {
            if paths.is_empty() {
                return None;
            }
            let mut system = false;
            for p in paths {
                match classify(p, *wow, fs) {
                    PathState::Missing => {}
                    PathState::MissingSystem => system = true,
                    PathState::Exists | PathState::Unknown => return None,
                }
            }
            Some((if system { Confidence::Low } else { Confidence::High }, Some(paths.join("\n"))))
        }
        Check::NoProgId(p) => (!progid_exists(p)).then_some((Confidence::High, None)),
        Check::Remaining(c) => Some((*c, None)),
    }
}

/// 判断、去重、打分、过禁删名单、排序编号
pub fn evaluate(cands: Vec<Candidate>, fs: &dyn Probe, progid_exists: &dyn Fn(&str) -> bool) -> Vec<Finding> {
    let mut seen: HashSet<(String, Option<String>)> = HashSet::new();
    let mut out: Vec<Finding> = Vec::new();
    for c in cands {
        let Some((judged, detail)) = judge(&c.check, fs, progid_exists) else { continue };
        let key = (c.target.to_ascii_lowercase(), c.value.as_ref().map(|v| v.to_ascii_lowercase()));
        if !seen.insert(key) {
            continue;
        }
        let confidence = judged.max(c.cap);
        let mut reason = c.reason;
        if matches!(c.check, Check::Paths { .. }) && judged == Confidence::Low {
            reason.push_str(tr("（在 Windows 目录下，默认不选）", " (under the Windows folder; not selected by default)"));
        }
        let blocked = match c.kind {
            LeftoverKind::RegValue => guard::check_reg_value(&c.target, c.value.as_deref().unwrap_or("")).err(),
            _ => guard::check_reg(&c.target, false).err(),
        };
        let checked = default_checked(confidence, c.kind, &c.target, blocked.is_some());
        out.push(Finding {
            item: Leftover {
                id: 0,
                kind: c.kind,
                target: c.target,
                value: c.value,
                name: c.name,
                bytes: None,
                confidence,
                reason,
                checked,
                blocked,
                driver: false,
            },
            group: c.group,
            tag: c.tag,
            detail,
            values: None,
            check: c.check,
        });
    }
    renumber(&mut out);
    out
}

/// 按分组、把握、路径排序，重新编号
pub fn renumber(out: &mut [Finding]) {
    out.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then(a.item.confidence.cmp(&b.item.confidence))
            .then(a.item.target.to_ascii_lowercase().cmp(&b.item.target.to_ascii_lowercase()))
            .then(a.item.value.cmp(&b.item.value))
    });
    for (i, f) in out.iter_mut().enumerate() {
        f.item.id = i;
    }
}

/// 指向的文件在某个还装着的程序的目录里（目录本身还在）：程序没卸载，只是少了这个文件。
/// 降为「中」并且不默认勾选。
pub fn downgrade_owned(f: &mut [Finding], installed_dirs: &[String], fs: &dyn Probe) {
    for x in f.iter_mut().filter(|x| x.group != Group::Orphan && x.item.confidence == Confidence::High) {
        let Some(d) = &x.detail else { continue };
        let owner = d.lines().find_map(|p| {
            installed_dirs.iter().find(|dir| crate::inventory::parse::path_under(p, dir) && fs.exists(dir) == Some(true))
        });
        if owner.is_some() {
            x.item.confidence = Confidence::Medium;
            x.item.checked = false;
            x.item.reason.push_str(tr("（所属程序还装着，默认不选）", " (its program is still installed; not selected by default)"));
        }
    }
}

pub fn hkcr_has(progid: &str) -> bool {
    !progid.is_empty() && !progid.contains("..") && reg::key_exists(&format!(r"HKCR\{progid}"))
}

/// 删除前再确认一次：依据还成立，东西也还在
pub fn still_valid(f: &Finding, fs: &dyn Probe) -> bool {
    judge(&f.check, fs, &hkcr_has).is_some()
}

/// 现在装着的程序的名字（规范化、去掉版本号），用来判断「已卸载」的程序是不是又装回来了
pub fn installed_names(programs: &[Program]) -> HashSet<String> {
    programs.iter().map(|p| names::norm(&names::strip_version(&p.name))).filter(|s| !s.is_empty()).collect()
}

/// 在本机完整扫描一次（只读）
/// 清理选中的项：删除前再确认一次依据还成立，然后备份、删除，写一条「注册表清理」历史
pub fn clean_findings(chosen: Vec<Finding>) -> Result<crate::cleanup::journal::Journal, String> {
    use crate::cleanup::{self, journal::{Journal, Status}};
    let fs = paths::RealFs::new();
    let mut j = Journal::new(tr("注册表清理", "Registry cleanup").into(), None, None);
    j.ran_uninstaller = false;
    j.source = Some("registry".into());
    let (items, stale): (Vec<Finding>, Vec<Finding>) = chosen.into_iter().partition(|f| still_valid(f, &fs));
    let items: Vec<Leftover> = items.into_iter().map(|f| f.item).collect();
    if !items.is_empty() {
        cleanup::clean(&items, &mut j, &[], cleanup::DeleteMode::Recycle)?;
    }
    for f in &stale {
        j.items.push(cleanup::entry(&f.item, Status::Skipped, Some(tr("扫描后又恢复正常了，没有删除", "Back to normal since the scan; not deleted").into())));
    }
    j.save()?;
    Ok(j)
}

pub fn scan(programs: &[Program]) -> Vec<Finding> {
    let fs = paths::RealFs::new();
    let keys: Vec<names::Keys> = programs.iter().map(names::Keys::for_program).collect();
    let mut c = Vec::new();
    c.extend(refs::uninstall_entries(programs));
    c.extend(refs::app_paths());
    for root in refs::CLASSES_ROOTS {
        c.extend(refs::classes(root));
    }
    c.extend(refs::clsids());
    c.extend(remaining::candidates(&installed_names(programs)));
    c.extend(orphans::candidates(orphans::SOFTWARE_ROOTS, &keys));
    let mut f = evaluate(c, &fs, &hkcr_has);
    // 卸载项本身就是这个程序的，不按「还装着」降级
    let dirs: Vec<String> = programs.iter().filter_map(crate::links::owned_dir).collect();
    let (mut uninstall, mut rest): (Vec<Finding>, Vec<Finding>) = f.into_iter().partition(|x| x.group == Group::Uninstall);
    downgrade_owned(&mut rest, &dirs, &fs);
    uninstall.append(&mut rest);
    f = uninstall;
    renumber(&mut f);
    for x in f.iter_mut().filter(|x| x.group == Group::Orphan && x.item.kind == LeftoverKind::RegKey) {
        x.values = Some(crate::links::regkeys::count_values(&x.item.target).0);
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use paths::fake::FakeFs;

    fn cand(target: &str, check: Check) -> Candidate {
        Candidate::new(Group::BrokenRef, "路径", LeftoverKind::RegKey, target.into(), "x", check)
    }

    fn paths(p: &[&str]) -> Check {
        Check::Paths { paths: p.iter().map(|s| s.to_string()).collect(), wow: false }
    }

    #[test]
    fn judging() {
        let fs = FakeFs { files: vec![r"C:\Here\a.exe"] };
        let none = |_: &str| false;
        assert_eq!(judge(&paths(&[r"C:\Gone\a.exe"]), &fs, &none).unwrap().0, Confidence::High);
        assert!(judge(&paths(&[r"C:\Here\a.exe"]), &fs, &none).is_none());
        // 卸载项：卸载程序没了但安装目录还在 → 不算
        assert!(judge(&paths(&[r"C:\Gone\u.exe", r"C:\Here\a.exe"]), &fs, &none).is_none());
        assert!(judge(&paths(&[r"Z:\Gone\a.exe"]), &fs, &none).is_none());
        assert!(judge(&paths(&[]), &fs, &none).is_none());
        assert_eq!(judge(&paths(&[r"C:\Windows\System32\gone.dll"]), &fs, &none).unwrap().0, Confidence::Low);
        assert!(judge(&Check::NoProgId("A.Doc".into()), &fs, &|p| p == "A.Doc").is_none());
        assert!(judge(&Check::NoProgId("B.Doc".into()), &fs, &|p| p == "A.Doc").is_some());
        assert_eq!(judge(&Check::Remaining(Confidence::Medium), &fs, &none).unwrap().0, Confidence::Medium);
    }

    /// 在本机只读扫描一次，打印统计：`cargo test --release --lib registry::tests::real_machine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_machine() {
        let t = std::time::Instant::now();
        let programs = crate::inventory::list_all();
        let t_list = t.elapsed();
        let f = scan(&programs);
        println!("读程序列表 {:?}，扫描共 {:?}，{} 项", t_list, t.elapsed(), f.len());
        let mut by: std::collections::BTreeMap<String, usize> = Default::default();
        for x in &f {
            *by.entry(format!("{:?} {} {:?} checked={}", x.group, x.tag, x.item.confidence, x.item.checked)).or_default() += 1;
        }
        for (k, n) in by {
            println!("  {n:>5}  {k}");
        }
        for x in &f {
            println!(
                "[{}] {:?}/{:?} {} {}{} — {} | {}",
                if x.item.checked { "x" } else { " " },
                x.group,
                x.item.confidence,
                x.tag,
                x.item.target,
                x.item.value.as_ref().map(|v| format!(" → {v}")).unwrap_or_default(),
                x.item.reason,
                x.detail.as_deref().unwrap_or("").replace('\n', " ; ")
            );
        }
    }

    #[test]
    fn evaluating() {
        let fs = FakeFs { files: vec![r"C:\Here\a.exe"] };
        let mut com = cand(r"HKLM\SOFTWARE\Classes\CLSID\{1}", paths(&[r"C:\Gone\x.dll"]));
        com.cap = Confidence::Low;
        let mut orphan = cand(r"HKCU\Software\Gone", paths(&[r"D:\Gone"]));
        orphan.group = Group::Orphan;
        orphan.cap = Confidence::Medium;
        let cands = vec![
            cand(r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\x.exe", paths(&[r"C:\Gone\x.exe"])),
            cand(r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\X.EXE", paths(&[r"C:\Gone\x.exe"])), // 重复
            cand(r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\ok.exe", paths(&[r"C:\Here\a.exe"])),
            cand(r"HKLM\SOFTWARE\Microsoft", paths(&[r"C:\Gone\y.exe"])), // 禁删
            com,
            orphan,
        ];
        let f = evaluate(cands, &fs, &|_| false);
        assert_eq!(f.len(), 4, "{f:#?}");
        // 已卸载软件留下的键排最前
        assert_eq!(f[0].group, Group::Orphan);
        assert_eq!(f[0].item.confidence, Confidence::Medium);
        assert!(!f[0].item.checked);
        let by = |t: &str| f.iter().find(|x| x.item.target.ends_with(t)).unwrap();
        assert!(by(r"App Paths\x.exe").item.checked);
        assert_eq!(by(r"App Paths\x.exe").detail.as_deref(), Some(r"C:\Gone\x.exe"));
        assert!(by("Microsoft").item.blocked.is_some() && !by("Microsoft").item.checked);
        assert_eq!(by("{1}").item.confidence, Confidence::Low);
        assert!(!by("{1}").item.checked);
        assert_eq!(f.iter().map(|x| x.item.id).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
    }

    #[test]
    fn owned_by_installed_program() {
        let fs = FakeFs { files: vec![r"C:\VS\BuildTools"] };
        let mut f = evaluate(
            vec![
                cand(r"HKLM\SOFTWARE\Classes\VS.dmp", paths(&[r"C:\VS\BuildTools\devenv.exe"])),
                cand(r"HKLM\SOFTWARE\Classes\Gone.dmp", paths(&[r"C:\Gone\devenv.exe"])),
                cand(r"HKLM\SOFTWARE\Classes\Uninstalled.dmp", paths(&[r"C:\VS\Removed\x.exe"])),
            ],
            &fs,
            &|_| false,
        );
        let dirs = vec![r"C:\VS\BuildTools".to_string(), r"C:\VS\Removed".to_string()];
        downgrade_owned(&mut f, &dirs, &fs);
        let by = |t: &str| f.iter().find(|x| x.item.target.ends_with(t)).unwrap();
        assert_eq!(by("VS.dmp").item.confidence, Confidence::Medium);
        assert!(!by("VS.dmp").item.checked);
        assert!(by("Gone.dmp").item.checked);
        // 目录也不在了：不算「还装着」
        assert!(by("Uninstalled.dmp").item.checked);
    }
}
