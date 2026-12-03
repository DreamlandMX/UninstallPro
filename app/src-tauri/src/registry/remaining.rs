//! 用本工具卸载时找到、但没有清理的残留（用户点了「跳过」或没勾选）。
//! 记在 %LOCALAPPDATA%\UninstallPro\remaining.json。
//! 注册表项在注册表页里列为「已卸载软件留下的键」，文件夹 / 文件在空间页里列为「已卸载软件的残留」。

use crate::i18n::tr;
use super::{Candidate, Check, Group};
use crate::cleanup::reg;
use crate::inventory::parse::unix_ms_to_date;
use crate::leftovers::{Confidence, Leftover, LeftoverKind};
use crate::names;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub kind: LeftoverKind,
    pub target: String,
    pub value: Option<String>,
    pub confidence: Confidence,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub program: String,
    pub publisher: Option<String>,
    /// 卸载时间，Unix 毫秒
    pub at: i64,
    pub items: Vec<Item>,
}

const MAX_RECORDS: usize = 200;

pub fn file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("UninstallPro").join("remaining.json"))
}

pub fn load_from(f: &Path) -> Vec<Record> {
    std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_to(f: &Path, recs: &[Record]) -> Result<(), String> {
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_vec_pretty(recs).map_err(|e| e.to_string())?;
    let tmp = f.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, f).map_err(|e| e.to_string())
}

/// 从一次卸载的残留里挑出没清理的注册表项和文件 / 文件夹（能删的才记）
pub fn record_of(program: &str, publisher: Option<&str>, at: i64, leftovers: &[Leftover], cleaned: &HashSet<usize>) -> Option<Record> {
    let items: Vec<Item> = leftovers
        .iter()
        .filter(|l| matches!(l.kind, LeftoverKind::RegKey | LeftoverKind::RegValue | LeftoverKind::File | LeftoverKind::Dir))
        .filter(|l| l.blocked.is_none() && !cleaned.contains(&l.id))
        .map(|l| Item { kind: l.kind, target: l.target.clone(), value: l.value.clone(), confidence: l.confidence })
        .collect();
    (!items.is_empty()).then(|| Record { program: program.to_string(), publisher: publisher.map(str::to_string), at, items })
}

pub fn add_to(f: &Path, rec: Record) -> Result<(), String> {
    let mut all = load_from(f);
    all.push(rec);
    if all.len() > MAX_RECORDS {
        let n = all.len() - MAX_RECORDS;
        all.drain(..n);
    }
    save_to(f, &all)
}

pub fn add(rec: Record) -> Result<(), String> {
    add_to(&file().ok_or(tr("找不到 LOCALAPPDATA", "LOCALAPPDATA not found"))?, rec)
}

fn is_reg(k: LeftoverKind) -> bool {
    matches!(k, LeftoverKind::RegKey | LeftoverKind::RegValue)
}

fn item_exists(i: &Item) -> bool {
    match i.kind {
        LeftoverKind::RegValue => reg::value_exists(&i.target, i.value.as_deref().unwrap_or("")),
        LeftoverKind::RegKey => reg::key_exists(&i.target),
        LeftoverKind::File | LeftoverKind::Dir => std::fs::symlink_metadata(&i.target).is_ok(),
        _ => false,
    }
}

/// 读出还存在的记录（不存在的项从文件里去掉）
fn live_records(f: &Path, exists: &dyn Fn(&Item) -> bool) -> Vec<Record> {
    let all = load_from(f);
    let mut kept: Vec<Record> = Vec::new();
    for mut r in all.clone() {
        r.items.retain(exists);
        if !r.items.is_empty() {
            kept.push(r);
        }
    }
    if kept != all {
        let _ = save_to(f, &kept);
    }
    kept
}

/// 文件 / 文件夹残留（空间页用）：程序又装回来了的跳过。返回 (程序名, 卸载时间, 项)
pub fn file_items_from(f: &Path, installed: &HashSet<String>, exists: &dyn Fn(&Item) -> bool) -> Vec<(String, i64, Item)> {
    let mut out = Vec::new();
    for r in live_records(f, exists) {
        if installed.contains(&names::norm(&names::strip_version(&r.program))) {
            continue;
        }
        for i in r.items.into_iter().filter(|i| !is_reg(i.kind)) {
            out.push((r.program.clone(), r.at, i));
        }
    }
    out
}

pub fn file_items(installed: &HashSet<String>) -> Vec<(String, i64, Item)> {
    match file() {
        Some(f) => file_items_from(&f, installed, &item_exists),
        None => Vec::new(),
    }
}

/// 还在注册表里的项。程序又装回来了的整条跳过；已经不存在的项从文件里去掉。
pub fn candidates_from(f: &Path, installed: &HashSet<String>, exists: &dyn Fn(&Item) -> bool) -> Vec<Candidate> {
    let mut out = Vec::new();
    for r in live_records(f, exists) {
        if installed.contains(&names::norm(&names::strip_version(&r.program))) {
            continue;
        }
        let reason = tf!("{} · {} 已卸载", "{} · uninstalled {}", r.program, unix_ms_to_date(r.at));
        for i in r.items.into_iter().filter(|i| is_reg(i.kind)) {
            let tag = if i.kind == LeftoverKind::RegValue { tr("值", "Value") } else { tr("键", "Key") };
            let mut c = Candidate::new(Group::Orphan, tag, i.kind, i.target, reason.clone(), Check::Remaining(i.confidence));
            c.value = i.value;
            c.name = Some(r.program.clone());
            out.push(c);
        }
    }
    out
}

pub fn candidates(installed: &HashSet<String>) -> Vec<Candidate> {
    match file() {
        Some(f) => candidates_from(&f, installed, &item_exists),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lo(id: usize, kind: LeftoverKind, target: &str, c: Confidence, blocked: bool) -> Leftover {
        Leftover {
            id,
            kind,
            target: target.into(),
            value: None,
            name: None,
            bytes: None,
            confidence: c,
            reason: String::new(),
            checked: false,
            blocked: blocked.then(|| "x".into()),
            driver: false,
        }
    }

    #[test]
    fn record_and_read_back() {
        let f = std::env::temp_dir().join(format!("uninstallpro-remaining-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let left = vec![
            lo(0, LeftoverKind::RegKey, r"HKCU\Software\Gone", Confidence::High, false),
            lo(1, LeftoverKind::RegKey, r"HKCU\Software\Cleaned", Confidence::High, false),
            lo(2, LeftoverKind::RegKey, r"HKLM\SOFTWARE\Microsoft", Confidence::Low, true),
            lo(3, LeftoverKind::Dir, r"C:\Gone", Confidence::High, false),
            lo(4, LeftoverKind::RegKey, r"HKCU\Software\Deleted", Confidence::Medium, false),
        ];
        let cleaned: HashSet<usize> = [1].into();
        let r = record_of("Gone App 1.2.3", None, 1_786_000_000_000, &left, &cleaned).unwrap();
        assert_eq!(r.items.len(), 3); // Gone、C:\Gone、Deleted
        add_to(&f, r).unwrap();
        add_to(&f, record_of("Back App", None, 1, &[lo(0, LeftoverKind::RegKey, r"HKCU\Software\Back", Confidence::High, false)], &HashSet::new()).unwrap()).unwrap();
        assert!(record_of("Nothing", None, 1, &left[2..3], &HashSet::new()).is_none());

        // Deleted 已经不在注册表里；Back App 又装回来了
        let exists = |i: &Item| !i.target.ends_with("Deleted");
        let installed: HashSet<String> = ["backapp".to_string()].into();
        let c = candidates_from(&f, &installed, &exists);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].target, r"HKCU\Software\Gone");
        assert!(c[0].reason.starts_with("Gone App 1.2.3 · 2026-"), "{}", c[0].reason);
        assert!(matches!(c[0].check, Check::Remaining(Confidence::High)));
        // 文件夹只给空间页
        let fi = file_items_from(&f, &installed, &exists);
        assert_eq!(fi.len(), 1);
        assert_eq!(fi[0].2.target, r"C:\Gone");
        assert_eq!(fi[0].0, "Gone App 1.2.3");
        // 文件里去掉了不存在的项，装回来的程序仍然保留
        let back = load_from(&f);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].items.len(), 2);
        std::fs::remove_file(&f).unwrap();
    }
}
