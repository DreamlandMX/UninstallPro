//! 空间页：可清理的缓存 + 已卸载软件留下的文件夹。

use crate::i18n::tr;
use crate::cleanup::{self, DeleteMode, journal::{Entry, Journal, Status}};
use crate::footprint::{Footprint, PartKind, caches, locate::path_key};
use crate::inventory::Program;
use crate::leftovers::{Confidence, Leftover, LeftoverKind, orphan_files};
use crate::uninstall::procs;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SpaceGroup {
    Cache,
    Orphan,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SpaceItem {
    #[serde(flatten)]
    pub item: Leftover,
    pub group: SpaceGroup,
    /// 缓存属于哪个程序
    pub program_id: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DriveUsage {
    pub drive: String,
    pub used: u64,
    pub total: u64,
}

/// 系统盘的已用 / 总容量
pub fn system_drive() -> Result<DriveUsage, String> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::HSTRING;
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let mut free = 0u64;
    let mut total = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(format!("{drive}\\")), None, Some(&mut total), Some(&mut free)) }
        .map_err(|e| e.to_string())?;
    Ok(DriveUsage { drive, used: total.saturating_sub(free), total })
}

/// 卸载历史里由卸载流程产生的记录（不含注册表页、空间页）
fn uninstalled_history() -> Vec<orphan_files::Uninstalled> {
    cleanup::journal::list()
        .into_iter()
        .filter(|j| j.source.is_none())
        .map(|j| orphan_files::Uninstalled { program: j.program, publisher: j.publisher, at: j.created })
        .collect()
}

/// 缓存项：从已算好的占用里取，同一路径只算一次
pub fn cache_items(programs: &[Program], footprints: &HashMap<String, Footprint>, running: &[String]) -> Vec<SpaceItem> {
    let roots = caches::data_roots();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for p in programs {
        let Some(fp) = footprints.get(&p.id) else { continue };
        let busy = p
            .install_location
            .as_deref()
            .filter(|l| l.len() > 3)
            .is_some_and(|l| procs::runs_under(&path_key(Path::new(l)), running));
        for part in fp.parts.iter().filter(|x| x.kind != PartKind::Install) {
            for c in &part.caches {
                let path = PathBuf::from(&c.path);
                if c.bytes == 0 || !seen.insert(path_key(&path)) || caches::check_with(&path, &roots).is_err() {
                    continue;
                }
                let busy = busy || procs::runs_under(&path_key(&path), running);
                out.push(SpaceItem {
                    item: Leftover {
                        id: 0,
                        kind: LeftoverKind::Dir,
                        target: c.path.clone(),
                        value: None,
                        name: Some(p.name.clone()),
                        bytes: Some(c.bytes),
                        confidence: Confidence::High,
                        reason: if busy { tr("程序正在运行", "Program is running").into() } else { tr("缓存，程序需要时会重新生成", "Cache; the program recreates it when needed").into() },
                        checked: !busy,
                        blocked: None,
                        driver: false,
                    },
                    group: SpaceGroup::Cache,
                    program_id: Some(p.id.clone()),
                });
            }
        }
    }
    out.sort_by(|a, b| b.item.bytes.cmp(&a.item.bytes));
    out
}

/// 已卸载软件留下的文件夹
/// `referenced`：链接索引里所有条目的目标文件（服务、任务、自启…），指向的文件夹不算残留
pub fn orphan_items(programs: &[Program], referenced: &[String], running: &[String]) -> Vec<SpaceItem> {
    let installed_names: HashSet<String> =
        programs.iter().map(|p| crate::names::norm(&crate::names::strip_version(&p.name))).collect();
    let remaining = crate::registry::remaining::file_items(&installed_names);
    let history = uninstalled_history();
    let mut refs: Vec<String> = referenced.to_vec();
    if let Some(path) = std::env::var_os("PATH") {
        refs.extend(std::env::split_paths(&path).map(|p| p.to_string_lossy().into_owned()));
    }
    let installed = orphan_files::Installed::from(programs, &refs);
    let protected = crate::safety::protected_roots();
    orphan_files::candidates(&orphan_files::Inputs {
        roots: orphan_files::roots(),
        installed: &installed,
        history: &history,
        remaining: &remaining,
        running,
        protected: &protected,
        now: std::time::SystemTime::now(),
    })
    .into_iter()
    .map(|item| SpaceItem { item, group: SpaceGroup::Orphan, program_id: None })
    .collect()
}

pub fn list(programs: &[Program], footprints: &HashMap<String, Footprint>, referenced: &[String]) -> Vec<SpaceItem> {
    let running = procs::running_exes();
    let mut v = cache_items(programs, footprints, &running);
    v.extend(orphan_items(programs, referenced, &running));
    for (i, x) in v.iter_mut().enumerate() {
        x.item.id = i;
    }
    v
}

/// 一个缓存文件夹里要删的东西（第一层，文件夹本身留着）。删除前再过一遍缓存检查。
pub fn cache_contents(cache: &Leftover, roots: &[PathBuf]) -> Result<Vec<Leftover>, String> {
    let path = PathBuf::from(&cache.target);
    caches::check_with(&path, roots)?;
    Ok(caches::children(&path)
        .into_iter()
        .map(|c| {
            let (bytes, _) = orphan_files::measure(&c);
            Leftover {
                id: 0,
                kind: if c.is_dir() { LeftoverKind::Dir } else { LeftoverKind::File },
                target: c.to_string_lossy().into_owned(),
                value: None,
                name: cache.name.clone(),
                bytes: Some(bytes),
                confidence: Confidence::High,
                reason: String::new(),
                checked: true,
                blocked: None,
                driver: false,
            }
        })
        .collect())
}

pub(crate) fn skipped(l: &Leftover, why: String) -> Entry {
    Entry {
        kind: l.kind,
        target: l.target.clone(),
        value: None,
        name: l.name.clone(),
        bytes: l.bytes,
        status: Status::Skipped,
        detail: Some(why),
        backup: None,
        recycled: None,
        purged: false,
        restored: None,
    }
}

/// 清理选中的项：缓存删里面的东西（文件夹本身留着），残留文件夹整个删。一次清理一条历史。
pub fn clean(chosen: Vec<SpaceItem>, programs: &[Program], mode: DeleteMode) -> Result<Journal, String> {
    let mut j = Journal::new(tr("缓存清理", "Cache cleanup").into(), None, None);
    j.source = Some("space".into());
    let running = procs::running_exes();
    let install_dirs: Vec<String> = programs.iter().filter_map(|p| p.install_location.clone()).filter(|l| l.len() > 3).collect();
    let roots = caches::data_roots();
    let mut items: Vec<Leftover> = Vec::new();
    for x in chosen {
        let path = PathBuf::from(&x.item.target);
        if procs::runs_under(&path_key(&path), &running) {
            j.items.push(skipped(&x.item, tr("里面有正在运行的程序", "Contains a running program").into()));
            continue;
        }
        match x.group {
            SpaceGroup::Cache => match cache_contents(&x.item, &roots) {
                Ok(v) => items.extend(v),
                Err(why) => j.items.push(skipped(&x.item, why)),
            },
            SpaceGroup::Orphan => {
                if caches::is_link(&path) {
                    j.items.push(skipped(&x.item, tr("是符号链接或目录联接", "Is a symbolic link or junction").into()));
                    continue;
                }
                items.push(x.item);
            }
        }
    }
    if items.is_empty() && j.items.is_empty() {
        return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
    }
    // 其他已安装程序的目录：包含它们的文件夹不删
    cleanup::clean(&items, &mut j, &install_dirs, mode)?;
    Ok(j)
}

/// 测试用：按后台扫描同样的方式算所有程序的占用
#[cfg(test)]
pub fn compute_footprints(programs: &[Program]) -> HashMap<String, Footprint> {
    use crate::footprint::{CacheDir, Part, locate, size};
    use rayon::prelude::*;
    let (cands, _) = locate::locate_all(programs);
    let nested = locate::nested_claims(&cands);
    programs
        .par_iter()
        .zip(cands.par_iter())
        .map(|(p, cs)| {
            let parts = cs
                .iter()
                .map(|c| {
                    let skip = nested.get(&path_key(&c.path)).cloned().unwrap_or_default();
                    let m = size::measure_excluding(&c.path, c.kind != PartKind::Install, skip, &|| false);
                    Part {
                        kind: c.kind,
                        path: c.path.to_string_lossy().into_owned(),
                        bytes: m.bytes,
                        cache_bytes: m.cache_bytes,
                        files: m.files,
                        shared: false,
                        caches: m.caches.iter().map(|(p, b)| CacheDir { path: p.to_string_lossy().into_owned(), bytes: *b }).collect(),
                    }
                })
                .collect::<Vec<_>>();
            (p.id.clone(), Footprint { id: p.id.clone(), total: 0, parts, partial: false })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 本机只读扫描：`cargo test --release --lib space::tests::real_machine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_machine() {
        let t = std::time::Instant::now();
        let programs = crate::inventory::list_all();
        let fps = compute_footprints(&programs);
        println!("footprints: {:?}", t.elapsed());
        let d = system_drive().unwrap();
        println!("{} used {:.1} / {:.1} GB", d.drive, d.used as f64 / 1e9, d.total as f64 / 1e9);
        let idx = crate::links::Index::build();
        let refs: Vec<String> = idx.items.iter().map(|i| i.target.clone()).collect();
        let t = std::time::Instant::now();
        let items = list(&programs, &fps, &refs);
        println!("list: {:?}", t.elapsed());
        let gb = |b: u64| b as f64 / 1e6;
        let caches: Vec<_> = items.iter().filter(|x| x.group == SpaceGroup::Cache).collect();
        let total: u64 = caches.iter().filter_map(|x| x.item.bytes).sum();
        let checked: u64 = caches.iter().filter(|x| x.item.checked).filter_map(|x| x.item.bytes).sum();
        println!("== 缓存 {} 个，共 {:.1} MB，默认勾选 {:.1} MB", caches.len(), gb(total), gb(checked));
        for x in caches.iter().take(25) {
            println!("  {:>9.1} MB {} {} | {}", gb(x.item.bytes.unwrap_or(0)), if x.item.checked { "[x]" } else { "[ ]" }, x.item.target, x.item.reason);
        }
        let orphans: Vec<_> = items.iter().filter(|x| x.group == SpaceGroup::Orphan).collect();
        println!("== 残留文件夹 {} 个，共 {:.1} MB", orphans.len(), gb(orphans.iter().filter_map(|x| x.item.bytes).sum()));
        for x in &orphans {
            println!("  {:>9.1} MB {:?} {} | {}", gb(x.item.bytes.unwrap_or(0)), x.item.confidence, x.item.target, x.item.reason);
        }
    }
}
