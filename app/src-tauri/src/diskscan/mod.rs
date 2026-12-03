//! 整盘扫描：并行遍历一个盘，得到文件夹树（扁平数组，父在子前）、最大的文件、按扩展名的统计。
//!
//! 用标准库的 read_dir 而不是 jwalk：Windows 上 read_dir 的每一项自带大小和时间（来自 FindNextFile），
//! 不用再对每个文件单独查一次，整盘能快几倍。符号链接和目录联接不跟随、不计。

pub mod classify;
pub mod mft;

use crate::i18n::tr;
use rayon::prelude::*;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Instant, UNIX_EPOCH};

/// 记住多少个最大的文件
pub const TOP_FILES: usize = 500;
pub const NO_PARENT: u32 = u32::MAX;

#[derive(Clone, Debug)]
pub struct DirNode {
    pub name: String,
    pub parent: u32,
    /// 整个子树的大小 / 文件数
    pub size: u64,
    pub files: u64,
    /// 直接放在这个文件夹里的文件
    pub own_size: u64,
    pub own_files: u32,
    /// 子树里最新的文件修改时间（毫秒）
    pub modified: i64,
    /// 按大小从大到小
    pub children: Vec<u32>,
    /// 这个文件夹（或其中一部分）读不了
    pub denied: bool,
    /// 已经从这里删掉（进了回收站）
    pub removed: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BigFile {
    pub path: String,
    pub size: u64,
    pub modified: i64,
}

#[derive(Clone, Debug, Default)]
pub struct ExtStat {
    pub bytes: u64,
    pub files: u64,
}

pub struct ScanResult {
    pub root: PathBuf,
    pub dirs: Vec<DirNode>,
    /// 从大到小
    pub top_files: Vec<BigFile>,
    /// 扩展名（小写、带点；没有扩展名是空串）→ 统计
    pub by_ext: HashMap<String, ExtStat>,
    pub unreadable: u32,
    pub files: u64,
    pub elapsed_ms: u64,
    pub finished_at: i64,
    pub cancelled: bool,
}

/// 扫描进度：扫描线程写，事件线程定时读
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub dirs: AtomicU64,
    pub current: Mutex<String>,
}

struct Raw {
    name: String,
    own_size: u64,
    own_files: u32,
    modified: i64,
    denied: bool,
    children: Vec<Raw>,
}

struct Ctx<'a> {
    cancel: &'a AtomicBool,
    progress: &'a Progress,
    /// 最小堆：堆顶是目前记住的最小的那个
    top: Mutex<BinaryHeap<Reverse<(u64, String, i64)>>>,
    /// 堆满之后，比它小的文件不用再去抢锁
    floor: AtomicU64,
    ext: Mutex<HashMap<String, ExtStat>>,
}

impl Ctx<'_> {
    fn offer(&self, path: &Path, size: u64, modified: i64) {
        let mut h = self.top.lock().unwrap();
        if h.len() < TOP_FILES {
            h.push(Reverse((size, path.to_string_lossy().into_owned(), modified)));
        } else if h.peek().is_some_and(|m| size > m.0.0) {
            h.pop();
            h.push(Reverse((size, path.to_string_lossy().into_owned(), modified)));
        } else {
            return;
        }
        if h.len() == TOP_FILES {
            self.floor.store(h.peek().map(|m| m.0.0).unwrap_or(0), Relaxed);
        }
    }
}

/// 扩展名：小写、带点；没有扩展名、或者以点开头的文件名（.gitignore）返回空串
pub fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() && name.len() - i <= 16 => name[i..].to_lowercase(),
        _ => String::new(),
    }
}

fn mtime(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn walk(path: &Path, name: String, ctx: &Ctx) -> Raw {
    let mut raw = Raw { name, own_size: 0, own_files: 0, modified: 0, denied: false, children: Vec::new() };
    if ctx.cancel.load(Relaxed) {
        return raw;
    }
    let rd = match std::fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => {
            raw.denied = true;
            return raw;
        }
    };
    let mut subdirs: Vec<String> = Vec::new();
    let mut ext: HashMap<String, ExtStat> = HashMap::new();
    for e in rd {
        let Ok(e) = e else {
            raw.denied = true;
            continue;
        };
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue; // 符号链接 / 目录联接：不跟随、不计
        }
        if ft.is_dir() {
            subdirs.push(e.file_name().to_string_lossy().into_owned());
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        let len = m.len();
        let mt = mtime(&m);
        raw.own_size += len;
        raw.own_files += 1;
        raw.modified = raw.modified.max(mt);
        let fname = e.file_name();
        let x = ext.entry(ext_of(&fname.to_string_lossy())).or_default();
        x.bytes += len;
        x.files += 1;
        if len > ctx.floor.load(Relaxed) {
            ctx.offer(&path.join(&fname), len, mt);
        }
    }
    if !ext.is_empty() {
        let mut g = ctx.ext.lock().unwrap();
        for (k, v) in ext {
            let x = g.entry(k).or_default();
            x.bytes += v.bytes;
            x.files += v.files;
        }
    }
    let p = ctx.progress;
    p.files.fetch_add(raw.own_files as u64, Relaxed);
    p.bytes.fetch_add(raw.own_size, Relaxed);
    if p.dirs.fetch_add(1, Relaxed) % 256 == 0 {
        if let Ok(mut c) = p.current.try_lock() {
            *c = path.to_string_lossy().into_owned();
        }
    }
    raw.children = subdirs.into_par_iter().map(|n| walk(&path.join(&n), n, ctx)).collect();
    raw
}

/// 把递归结果摊平成数组：父在子前，子按大小从大到小。返回这个节点的编号。
fn flatten(raw: Raw, parent: u32, out: &mut Vec<DirNode>, unreadable: &mut u32) -> u32 {
    let idx = out.len() as u32;
    if raw.denied {
        *unreadable += 1;
    }
    out.push(DirNode {
        name: raw.name,
        parent,
        size: raw.own_size,
        files: raw.own_files as u64,
        own_size: raw.own_size,
        own_files: raw.own_files,
        modified: raw.modified,
        children: Vec::with_capacity(raw.children.len()),
        denied: raw.denied,
        removed: false,
    });
    let mut kids = Vec::with_capacity(raw.children.len());
    let (mut size, mut files, mut modified) = (raw.own_size, raw.own_files as u64, raw.modified);
    for c in raw.children {
        let ci = flatten(c, idx, out, unreadable);
        let n = &out[ci as usize];
        size += n.size;
        files += n.files;
        modified = modified.max(n.modified);
        kids.push(ci);
    }
    kids.sort_by(|a, b| out[*b as usize].size.cmp(&out[*a as usize].size));
    let me = &mut out[idx as usize];
    me.size = size;
    me.files = files;
    me.modified = modified;
    me.children = kids;
    idx
}

/// 扫描 `root`（文件夹或盘根，如 `C:\`）。`cancel` 置位后尽快返回（结果标记 cancelled）。
pub fn scan(root: &Path, cancel: &AtomicBool, progress: &Progress) -> ScanResult {
    let t = Instant::now();
    let ctx = Ctx {
        cancel,
        progress,
        top: Mutex::new(BinaryHeap::with_capacity(TOP_FILES + 1)),
        floor: AtomicU64::new(0),
        ext: Mutex::new(HashMap::new()),
    };
    let name = root.to_string_lossy().trim_end_matches('\\').to_string();
    let raw = walk(root, name, &ctx);
    let mut dirs = Vec::new();
    let mut unreadable = 0;
    flatten(raw, NO_PARENT, &mut dirs, &mut unreadable);
    let mut top: Vec<BigFile> = ctx
        .top
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|Reverse((size, path, modified))| BigFile { path, size, modified })
        .collect();
    top.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    let files = dirs.first().map(|d| d.files).unwrap_or(0);
    ScanResult {
        root: root.to_path_buf(),
        dirs,
        top_files: top,
        by_ext: ctx.ext.into_inner().unwrap(),
        unreadable,
        files,
        elapsed_ms: t.elapsed().as_millis() as u64,
        finished_at: crate::cleanup::journal::now_ms(),
        cancelled: cancel.load(Relaxed),
    }
}

/// 扫描整个盘：NTFS 且是管理员时直接读主文件表（几秒），否则或读失败时逐个文件夹遍历。
/// 返回结果和用的是哪种方式（写日志用）。
pub fn scan_drive(drive: &str, cancel: &AtomicBool, progress: &Progress) -> (ScanResult, &'static str) {
    let root = PathBuf::from(format!("{drive}\\"));
    if crate::elevation::is_elevated() {
        match mft::scan(&root, cancel, progress) {
            Ok(r) => return (r, tr("主文件表", "MFT")),
            Err(e) => {
                crate::applog::error(&tf!("读 {drive} 的主文件表失败，改用逐个文件夹扫描：{e}", "Reading the MFT of {drive} failed; scanning folder by folder instead: {e}"));
                progress.files.store(0, Relaxed);
                progress.bytes.store(0, Relaxed);
                progress.dirs.store(0, Relaxed);
            }
        }
    }
    (scan(&root, cancel, progress), tr("逐个文件夹", "folder by folder"))
}

impl ScanResult {
    /// 节点的完整路径
    pub fn path_of(&self, id: u32) -> PathBuf {
        let mut names = Vec::new();
        let mut i = id;
        while i != NO_PARENT && i != 0 {
            let n = &self.dirs[i as usize];
            names.push(n.name.as_str());
            i = n.parent;
        }
        let mut p = self.root.clone();
        for n in names.into_iter().rev() {
            p.push(n);
        }
        p
    }

    /// 按路径找文件夹节点（不区分大小写）；不在这次扫描里返回 None
    pub fn find(&self, path: &Path) -> Option<u32> {
        let root = self.root.to_string_lossy().trim_end_matches('\\').to_ascii_lowercase();
        let p = path.to_string_lossy().replace('/', "\\");
        let pl = p.to_ascii_lowercase();
        if !(pl.trim_end_matches('\\') == root || pl.starts_with(&format!("{root}\\"))) {
            return None;
        }
        let mut cur = 0u32;
        for name in p[root.len()..].split('\\').filter(|s| !s.is_empty()) {
            cur = *self.dirs[cur as usize]
                .children
                .iter()
                .find(|&&c| {
                    let n = &self.dirs[c as usize];
                    !n.removed && (n.name.eq_ignore_ascii_case(&name) || n.name.to_lowercase() == name.to_lowercase())
                })?;
        }
        (!self.dirs[cur as usize].removed).then_some(cur)
    }

    /// 文件夹 / 文件已经删掉：从树里减掉（祖先的大小、文件数跟着减）
    pub fn forget(&mut self, path: &Path) {
        if let Some(id) = self.find(path) {
            if id == 0 {
                return;
            }
            let (size, files) = (self.dirs[id as usize].size, self.dirs[id as usize].files);
            self.dirs[id as usize].removed = true;
            let parent = self.dirs[id as usize].parent;
            self.dirs[parent as usize].children.retain(|&c| c != id);
            self.subtract(parent, size, files);
            let prefix = format!("{}\\", path.to_string_lossy().to_lowercase());
            self.top_files.retain(|f| !f.path.to_lowercase().starts_with(&prefix));
            return;
        }
        // 是文件
        let key = path.to_string_lossy().to_lowercase();
        let size = std::fs::symlink_metadata(path).map(|m| m.len()).ok();
        let from_top = self.top_files.iter().position(|f| f.path.to_lowercase() == key).map(|i| self.top_files.remove(i).size);
        let Some(size) = from_top.or(size) else { return };
        if let Some(dir) = path.parent().and_then(|d| self.find(d)) {
            let d = &mut self.dirs[dir as usize];
            d.own_size = d.own_size.saturating_sub(size);
            d.own_files = d.own_files.saturating_sub(1);
            self.subtract(dir, size, 1);
        }
    }

    fn subtract(&mut self, mut i: u32, size: u64, files: u64) {
        while i != NO_PARENT {
            let n = &mut self.dirs[i as usize];
            n.size = n.size.saturating_sub(size);
            n.files = n.files.saturating_sub(files);
            i = n.parent;
        }
        // 父节点的子项顺序可能变了；只差一点点，不重新排
    }
}

/// 本机的盘
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    /// "C:"
    pub drive: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub system: bool,
    pub removable: bool,
}

/// 本机的固定盘和可移动盘（不含光驱、网络盘）
pub fn drives() -> Vec<DriveInfo> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    use windows::core::HSTRING;
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_ascii_uppercase();
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let drive = format!("{}:", (b'A' + i as u8) as char);
        let root = HSTRING::from(format!("{drive}\\"));
        let t = unsafe { GetDriveTypeW(&root) };
        // 2 = 可移动，3 = 固定
        if t != 2 && t != 3 {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)) }.is_err() || total == 0 {
            continue; // 没插卡的读卡器之类
        }
        let mut name = [0u16; 261];
        let label = if unsafe { GetVolumeInformationW(&root, Some(&mut name), None, None, None, None) }.is_ok() {
            String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(0)])
        } else {
            String::new()
        };
        let system = drive == sys;
        out.push(DriveInfo { drive, label, total, free, system, removable: t == 2 });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tree(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("uninstallpro-disk-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::create_dir_all(root.join("c")).unwrap();
        fs::create_dir_all(root.join("Empty")).unwrap();
        fs::write(root.join("top.txt"), vec![0u8; 5]).unwrap();
        fs::write(root.join("a/one.ISO"), vec![0u8; 1000]).unwrap();
        fs::write(root.join("a/b/two.mp4"), vec![0u8; 300]).unwrap();
        fs::write(root.join("a/b/three.mp4"), vec![0u8; 200]).unwrap();
        fs::write(root.join("c/noext"), vec![0u8; 40]).unwrap();
        fs::write(root.join("c/.hidden"), vec![0u8; 2]).unwrap();
        root
    }

    #[test]
    fn ext_rules() {
        assert_eq!(ext_of("a.MP4"), ".mp4");
        assert_eq!(ext_of("archive.tar.gz"), ".gz");
        assert_eq!(ext_of(".gitignore"), "");
        assert_eq!(ext_of("noext"), "");
        assert_eq!(ext_of("trailing."), "");
        assert_eq!(ext_of("x.thisisaverylongextensionname"), "");
    }

    #[test]
    fn scans_temp_tree() {
        let root = tree("scan");
        let p = Progress::default();
        let r = scan(&root, &AtomicBool::new(false), &p);
        assert!(!r.cancelled);
        let n0 = &r.dirs[0];
        assert_eq!(n0.size, 1547);
        assert_eq!(n0.files, 6);
        assert_eq!(n0.own_size, 5);
        assert_eq!(r.files, 6);
        assert_eq!(p.files.load(Relaxed), 6);
        // 子文件夹按大小排：a(1500) c(42) Empty(0)
        let names: Vec<&str> = n0.children.iter().map(|&c| r.dirs[c as usize].name.as_str()).collect();
        assert_eq!(names, vec!["a", "c", "Empty"]);
        // 父在子前
        for (i, d) in r.dirs.iter().enumerate().skip(1) {
            assert!((d.parent as usize) < i);
        }
        let a = r.find(&root.join("A")).unwrap();
        assert_eq!(r.dirs[a as usize].size, 1500);
        let b = r.find(&root.join("a").join("b")).unwrap();
        assert_eq!(r.dirs[b as usize].files, 2);
        assert_eq!(r.path_of(b), root.join("a").join("b"));
        assert!(r.find(&root.join("nope")).is_none());
        assert_eq!(r.find(&root), Some(0));
        // 最大的文件
        assert_eq!(r.top_files[0].size, 1000);
        assert!(r.top_files[0].path.ends_with("one.ISO"));
        assert_eq!(r.top_files.len(), 6);
        // 扩展名
        assert_eq!(r.by_ext[".mp4"].bytes, 500);
        assert_eq!(r.by_ext[".mp4"].files, 2);
        assert_eq!(r.by_ext[".iso"].files, 1);
        assert_eq!(r.by_ext[""].files, 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn forget_dir_and_file() {
        let root = tree("forget");
        let mut r = scan(&root, &AtomicBool::new(false), &Progress::default());
        r.forget(&root.join("a").join("b"));
        assert_eq!(r.dirs[0].size, 1047);
        assert_eq!(r.dirs[0].files, 4);
        assert!(r.find(&root.join("a").join("b")).is_none());
        assert!(!r.top_files.iter().any(|f| f.path.ends_with(".mp4")));
        r.forget(&root.join("a").join("one.ISO"));
        let a = r.find(&root.join("a")).unwrap();
        assert_eq!(r.dirs[a as usize].size, 0);
        assert_eq!(r.dirs[0].size, 47);
        assert_eq!(r.top_files.len(), 3);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn heap_keeps_largest() {
        let root = std::env::temp_dir().join(format!("uninstallpro-disk-heap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for i in 0..(TOP_FILES + 40) {
            fs::write(root.join(format!("f{i}.bin")), vec![0u8; i + 1]).unwrap();
        }
        let r = scan(&root, &AtomicBool::new(false), &Progress::default());
        assert_eq!(r.top_files.len(), TOP_FILES);
        assert_eq!(r.top_files[0].size, (TOP_FILES + 40) as u64);
        assert_eq!(r.top_files.last().unwrap().size, 41);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cancel_returns_quickly() {
        let root = tree("cancel");
        let r = scan(&root, &AtomicBool::new(true), &Progress::default());
        assert!(r.cancelled);
        assert_eq!(r.dirs.len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn missing_root_is_denied() {
        let r = scan(Path::new(r"C:\definitely\not\here"), &AtomicBool::new(false), &Progress::default());
        assert_eq!(r.unreadable, 1);
        assert_eq!(r.files, 0);
    }

    #[test]
    fn lists_system_drive() {
        let d = drives();
        assert!(d.iter().any(|x| x.system && x.total > 0), "{d:?}");
    }

    /// 只读：扫一遍系统盘，报用时和规模。cargo test --release --lib disk_smoke -- --ignored --nocapture
    #[test]
    #[ignore]
    fn disk_smoke() {
        let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let p = Progress::default();
        let r = scan(Path::new(&format!("{sys}\\")), &AtomicBool::new(false), &p);
        println!(
            "{} 用时 {:.1}s，{} 个文件，{} 个文件夹，{:.1} GB，读不了 {} 个",
            sys,
            r.elapsed_ms as f64 / 1000.0,
            r.files,
            r.dirs.len(),
            r.dirs[0].size as f64 / 1e9,
            r.unreadable
        );
        for &c in r.dirs[0].children.iter().take(12) {
            let n = &r.dirs[c as usize];
            println!("  {:<40} {:>8.2} GB {:>9} 个文件", n.name, n.size as f64 / 1e9, n.files);
        }
        for f in r.top_files.iter().take(5) {
            println!("  {:>8.2} GB {}", f.size as f64 / 1e9, f.path);
        }
    }
}
