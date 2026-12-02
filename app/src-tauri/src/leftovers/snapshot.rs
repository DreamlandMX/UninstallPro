//! 卸载前的快照：程序的文件夹、关联项、注册表键、快捷方式。和详情面板里看到的是同一套数据。

use crate::footprint::{PartKind, locate};
use crate::inventory::{Program, parse};
use crate::links::{self, Index, LinkItem, regkeys};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct SnapDir {
    pub kind: PartKind,
    pub path: String,
    /// 卸载前就被多个程序认领
    pub shared: bool,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub program: Program,
    pub dirs: Vec<SnapDir>,
    pub links: Vec<LinkItem>,
    pub regkeys: Vec<regkeys::RegKeyItem>,
    /// 指向安装目录的快捷方式（.lnk 文件）
    pub shortcuts: Vec<String>,
    /// 开始菜单里只放着这个程序快捷方式的文件夹
    pub start_menu_dirs: Vec<String>,
    /// 安装时的追踪记录（有的话）
    pub trace: Option<crate::trace::Trace>,
}

pub fn build(p: &Program, programs: &[Program], idx: &(Index, regkeys::SoftwareRoots)) -> Snapshot {
    let (cands, claims) = locate::locate_all(programs);
    let dirs = programs
        .iter()
        .position(|x| x.id == p.id)
        .map(|i| {
            cands[i]
                .iter()
                .map(|c| SnapDir {
                    kind: c.kind,
                    path: c.path.to_string_lossy().into_owned(),
                    shared: claims.get(&locate::path_key(&c.path)).copied().unwrap_or(0) > 1,
                })
                .collect()
        })
        .unwrap_or_default();
    let link_refs = idx.0.for_program(p);
    let regkeys = regkeys::for_program(p, &idx.1, &link_refs);
    let install_dir = links::owned_dir(p);
    let (shortcuts, start_menu_dirs) = match &install_dir {
        Some(d) => find_shortcuts(d),
        None => (Vec::new(), Vec::new()),
    };
    Snapshot {
        program: p.clone(),
        dirs,
        links: link_refs.into_iter().cloned().collect(),
        regkeys,
        shortcuts,
        start_menu_dirs,
        trace: p.reg_key.as_deref().and_then(crate::trace::for_program),
    }
}

pub fn start_menu_roots() -> Vec<PathBuf> {
    let tail = r"Microsoft\Windows\Start Menu\Programs";
    ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(|v| std::env::var_os(v))
        .map(|b| PathBuf::from(b).join(tail))
        .collect()
}

pub fn desktops() -> Vec<PathBuf> {
    ["USERPROFILE", "PUBLIC"]
        .iter()
        .filter_map(|v| std::env::var_os(v))
        .map(|b| PathBuf::from(b).join("Desktop"))
        .collect()
}

/// 所有 .lnk（开始菜单递归 3 层，桌面只看一层）及其目标
pub fn all_lnks(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, Option<String>)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && !ft.is_symlink() {
            if depth > 0 {
                all_lnks(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.push((p.clone(), links::startup::resolve_lnk(&p)));
        }
    }
}

fn find_shortcuts(install_dir: &str) -> (Vec<String>, Vec<String>) {
    let ours = |t: &Option<String>| t.as_deref().is_some_and(|t| parse::path_under(t, install_dir));
    let mut shortcuts = Vec::new();
    let mut folders = Vec::new();
    for root in start_menu_roots() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false) {
                if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Startup")) {
                    continue; // 启动文件夹里的由「开机自启」处理
                }
                let mut l = Vec::new();
                all_lnks(&p, 2, &mut l);
                let mine: Vec<_> = l.iter().filter(|(_, t)| ours(t)).collect();
                if mine.is_empty() {
                    continue;
                }
                // 文件夹里全是它的快捷方式（且没有别的文件）→ 整个文件夹；否则只记快捷方式
                if mine.len() == l.len() && only_lnks(&p) {
                    folders.push(p.to_string_lossy().into_owned());
                } else {
                    shortcuts.extend(mine.into_iter().map(|(f, _)| f.to_string_lossy().into_owned()));
                }
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) && ours(&links::startup::resolve_lnk(&p)) {
                shortcuts.push(p.to_string_lossy().into_owned());
            }
        }
    }
    for d in desktops() {
        let mut l = Vec::new();
        all_lnks(&d, 0, &mut l);
        shortcuts.extend(l.into_iter().filter(|(_, t)| ours(t)).map(|(f, _)| f.to_string_lossy().into_owned()));
    }
    (shortcuts, folders)
}

/// 文件夹（递归）里除了 .lnk / desktop.ini 没有别的文件
pub fn only_lnks(dir: &Path) -> bool {
    jwalk::WalkDir::new(dir).skip_hidden(false).into_iter().flatten().all(|e| {
        e.file_type().is_dir()
            || e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url"))
            || e.file_name().to_string_lossy().eq_ignore_ascii_case("desktop.ini")
    })
}
