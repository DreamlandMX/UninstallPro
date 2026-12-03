//! 已卸载软件留下的文件夹（空间页「已卸载软件的残留」）。
//!
//! 在 Roaming / Local / LocalLow / ProgramData / Program Files / Program Files (x86) 的第一层找
//! 「没有任何已安装程序认领」的文件夹；发布者文件夹（名字等于某个已安装程序的发布者）往下看一层。
//!
//! 分级：
//! - 高（默认勾选）：remaining.json 里记着的，或名字对上本工具卸载历史里的程序；
//! - 中（不勾选）：没人认领、30 天以上没改动；
//! - 低（不勾选）：没人认领，但最近 30 天还有改动（「最近还在被使用」）。
//!
//! 跳过（不列出）：系统 / 共用文件夹、禁删名单、符号链接、系统属性的文件夹、里面有正在运行的 exe 的文件夹。

use crate::i18n::tr;
use super::{Confidence, Leftover, LeftoverKind};
use crate::footprint::caches::is_link;
use crate::footprint::locate::path_key;
use crate::inventory::Program;
use crate::inventory::parse::unix_ms_to_date;
use crate::names::{self, Keys};
use crate::registry::remaining::Item;
use crate::safety;
use crate::uninstall::procs;
use rayon::prelude::*;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const RECENT: Duration = Duration::from_secs(30 * 24 * 3600);

/// 系统 / 共用的文件夹名（规范化后），既不列出也不往下看
const SKIP: &[&str] = &[
    "microsoft", "windows", "packages", "temp", "tmp", "commonfiles", "windowsapps", "modifiablewindowsapps",
    "uninstallinformation", "internetexplorer", "referenceassemblies", "msbuild", "dotnet", "packagemanagement",
    "packagecache", "virtualstore", "programs", "crashdumps", "d3dscache", "connecteddevicesplatform", "comms",
    "peerdistrepub", "placeholdertilelogofolder", "publishers", "iconcache", "history", "ssh", "usoshared",
    "usoprivate", "softwaredistribution", "regid199106commicrosoft", "desktop", "documents", "startmenu",
    "templates", "applicationdata", "favorites", "intel", "intelcorporation", "nvidia", "nvidiacorporation",
    "amd", "ati", "realtek", "uninstallpro", "microsoftcorporation", "windowspowershell", "windowsnt",
    "dbg", "devicesync", "wsl", "docker", "fontcache", "nuget", "npm", "npmcache", "pip",
    "squirreltemp", "elevateddiagnostics", "diagnostics", "windowsholographicdevices", "spatialstore",
    // 多个程序共用的运行库 / 框架目录
    "ebwebview", "cef", "toastnotificationmanagercompat", "crashreporter", "backup", "fontconfig", "plogs",
    "squirrel", "electron", "tauri",
];

/// 常见的大厂名：没有它的程序装着时也往下看一层（如 Google\Chrome）
const VENDORS: &[&str] = &["google", "googlellc", "adobe", "adobeinc", "apple", "appleinc", "oracle", "asus"];

fn skipped(n: &str) -> bool {
    SKIP.contains(&n) || n.starts_with("windows") || n.starts_with("microsoft") || names::is_generic(n)
}

/// 搜索的根目录
pub fn roots() -> Vec<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let locallow = local.as_ref().and_then(|l| l.parent()).map(|a| a.join("LocalLow"));
    let mut v: Vec<PathBuf> = [
        std::env::var_os("APPDATA").map(PathBuf::from),
        local,
        locallow,
        std::env::var_os("ProgramData").map(PathBuf::from),
        std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).map(PathBuf::from),
        std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    .collect();
    v.dedup_by_key(|p| path_key(p));
    v
}

/// 已安装程序：用来判断一个文件夹「有人认领」。名字比较放宽（包含即可），宁可漏报。
pub struct Installed {
    /// 程序名、去版本名、安装目录名、商店包名（规范化）。不含发布者：发布者文件夹要往下看一层
    tokens: Vec<String>,
    /// 精确的发布者名：这样的文件夹往下看一层
    publishers: Vec<String>,
    /// 安装目录（path_key）。装着程序的上层文件夹可以往下看一层
    dirs: Vec<String>,
    /// 还被引用着的目录（服务、计划任务、开机自启、右键菜单、文件关联的目标所在目录，PATH）。
    /// 包含它们的文件夹整个不算残留
    refs: Vec<String>,
}

impl Installed {
    /// `referenced`：系统里还有东西指向的文件（服务 / 任务 / 自启 / 右键 / 文件关联的目标）或目录（PATH）
    pub fn from(programs: &[Program], referenced: &[String]) -> Installed {
        let mut tokens = Vec::new();
        let mut publishers = Vec::new();
        let mut dirs = Vec::new();
        let mut refs = Vec::new();
        for p in programs {
            let loc = p.install_location.as_deref().map(Path::new);
            let mut add = |s: &str| {
                let n = names::norm(s);
                if n.chars().count() >= 3 {
                    tokens.push(n);
                }
            };
            add(&p.name);
            add(&names::strip_version(&p.name));
            if let Some(f) = &p.family_name {
                add(f.split('_').next().unwrap_or(f));
            }
            if let Some(l) = loc {
                if let Some(n) = l.file_name() {
                    add(&n.to_string_lossy());
                }
                if l.to_string_lossy().len() > 3 {
                    dirs.push(path_key(l));
                }
            }
            publishers.extend(Keys::for_program(p).publisher);
        }
        for r in referenced {
            let k = path_key(Path::new(r.trim().trim_matches('"')));
            // 目标是文件时取它所在的目录；太短的（盘符根目录）不算
            let d = if Path::new(&k).extension().is_some() { k.rsplit_once('\\').map(|x| x.0.to_string()).unwrap_or_default() } else { k };
            // 盘符根目录、Program Files 这类系统目录本身被引用时不算（否则什么都被认领了）
            if d.len() > 3 && !safety::is_protected(Path::new(&d)) {
                refs.push(d);
            }
        }
        dirs.sort();
        dirs.dedup();
        refs.sort();
        refs.dedup();
        tokens.sort();
        tokens.dedup();
        publishers.sort();
        publishers.dedup();
        Installed { tokens, publishers, dirs, refs }
    }

    fn claims_name(&self, n: &str) -> bool {
        self.tokens.iter().any(|t| t.contains(n) || (t.chars().count() >= 4 && n.contains(t.as_str())))
    }

    /// 文件夹在某个安装目录里面，或就是安装目录
    fn claims_path(&self, key: &str) -> bool {
        self.dirs.iter().chain(&self.refs).any(|d| key == d || key.starts_with(&format!("{d}\\")))
    }

    /// 文件夹里面有还被引用着的东西
    fn has_ref(&self, key: &str) -> bool {
        let prefix = format!("{key}\\");
        self.refs.iter().any(|r| r.starts_with(&prefix))
    }

    /// 文件夹里面装着某个程序
    fn contains_install(&self, key: &str) -> bool {
        let prefix = format!("{key}\\");
        self.dirs.iter().any(|d| d.starts_with(&prefix))
    }
}

/// 本工具卸载过的程序（来自卸载历史）
pub struct Uninstalled {
    pub program: String,
    pub publisher: Option<String>,
    pub at: i64,
}

pub struct Inputs<'a> {
    pub roots: Vec<PathBuf>,
    pub installed: &'a Installed,
    pub history: &'a [Uninstalled],
    /// remaining.json 里还存在的文件 / 文件夹：(程序名, 卸载时间, 项)
    pub remaining: &'a [(String, i64, Item)],
    /// 正在运行的 exe（小写完整路径）
    pub running: &'a [String],
    pub protected: &'a [PathBuf],
    pub now: SystemTime,
}

fn list_dirs(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| e.path())
        .filter(|p| !is_link(p))
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_SYSTEM == 0))
        .collect();
    v.sort();
    v
}

fn leaf(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 大小和最近一次文件改动（不跟链接；子目录并行）
pub fn measure(p: &Path) -> (u64, Option<SystemTime>) {
    fn walk(p: &Path) -> (u64, Option<SystemTime>) {
        let Ok(rd) = std::fs::read_dir(p) else { return (0, None) };
        let mut bytes = 0;
        let mut newest: Option<SystemTime> = None;
        let mut subdirs = Vec::new();
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.file_type().is_symlink() || m.file_attributes() & 0x400 != 0 {
                continue;
            }
            if m.is_dir() {
                subdirs.push(e.path());
            } else {
                bytes += m.len();
                // 只看文件的改动时间：文件夹的时间在里面有东西被删时也会变
                if let Ok(t) = m.modified() {
                    newest = newest.max(Some(t));
                }
            }
        }
        let (b, n) = subdirs.par_iter().map(|d| walk(d)).reduce(|| (0, None), |a, b| (a.0 + b.0, a.1.max(b.1)));
        (bytes + b, newest.max(n))
    }
    let (bytes, newest) = if p.is_dir() {
        walk(p)
    } else {
        (std::fs::metadata(p).map(|m| m.len()).unwrap_or(0), None)
    };
    // 空文件夹 / 单个文件：用它自己的时间
    (bytes, newest.or_else(|| std::fs::metadata(p).ok().and_then(|m| m.modified().ok())))
}

struct Found {
    path: PathBuf,
    kind: LeftoverKind,
    /// 对上了历史 / remaining.json：(程序名, 卸载时间)
    known: Option<(String, i64)>,
}

fn history_match<'a>(h: &'a [Uninstalled], top: &str, sub: Option<&str>) -> Option<&'a Uninstalled> {
    h.iter().find(|u| {
        let k = Keys::from_parts(&u.program, u.publisher.as_deref(), None);
        match sub {
            None => k.matches_top(top),
            Some(s) => k.matches_top(s) || (k.matches_publisher(top) && k.matches_product(s)),
        }
    })
}

pub fn candidates(inp: &Inputs) -> Vec<Leftover> {
    let ins = inp.installed;
    let ok_path = |p: &Path| {
        let k = path_key(p);
        !safety::is_protected_with(p, inp.protected)
            && !safety::is_under_windows(p)
            && !ins.claims_path(&k)
            && !ins.contains_install(&k)
            && !ins.has_ref(&k)
            && !procs::runs_under(&k, inp.running)
    };
    let mut found: Vec<Found> = Vec::new();

    // 1. remaining.json 记着的
    for (prog, at, it) in inp.remaining {
        let p = PathBuf::from(&it.target);
        if !is_link(&p) && ok_path(&p) {
            found.push(Found { path: p, kind: it.kind, known: Some((prog.clone(), *at)) });
        }
    }

    // 2. 根目录第一层（发布者文件夹往下一层）
    let consider = |p: PathBuf, top: &str, sub: Option<&str>, found: &mut Vec<Found>| {
        let n = names::norm(sub.unwrap_or(top));
        if skipped(&n) || ins.claims_name(&n) || !ok_path(&p) {
            return;
        }
        let known = history_match(inp.history, top, sub).map(|u| (u.program.clone(), u.at));
        found.push(Found { path: p, kind: LeftoverKind::Dir, known });
    };
    for root in &inp.roots {
        for d in list_dirs(root) {
            let top = leaf(&d);
            let n = names::norm(&top);
            let key = path_key(&d);
            if SKIP.contains(&n.as_str()) || n.starts_with("microsoft") || n.starts_with("windows") {
                continue;
            }
            // 整个文件夹属于某个已安装的程序（名字对得上，或就在它的安装目录里）
            if ins.claims_name(&n) || ins.claims_path(&key) || ins.has_ref(&key) {
                continue;
            }
            // 发布者文件夹（已安装程序的发布者、常见的大厂名、或里面装着程序）：往下看一层
            if ins.publishers.contains(&n) || VENDORS.contains(&n.as_str()) || ins.contains_install(&key) {
                for s in list_dirs(&d) {
                    let sn = leaf(&s);
                    consider(s, &top, Some(&sn), &mut found);
                }
                continue;
            }
            consider(d, &top, None, &mut found);
        }
    }

    // 去重（remaining.json 和扫描可能找到同一个），去掉被别的候选包含的
    found.sort_by_key(|f| (path_key(&f.path), f.known.is_none()));
    let mut kept: Vec<Found> = Vec::new();
    for f in found {
        let k = path_key(&f.path);
        if kept.iter().any(|y| {
            let yk = path_key(&y.path);
            k == yk || k.starts_with(&format!("{yk}\\"))
        }) {
            continue;
        }
        kept.push(f);
    }

    let measured: Vec<(u64, Option<SystemTime>)> = kept.par_iter().map(|f| measure(&f.path)).collect();
    kept.into_iter()
        .zip(measured)
        .enumerate()
        .map(|(i, (f, (bytes, newest)))| {
            let recent = newest.is_some_and(|t| inp.now.duration_since(t).map_or(true, |d| d < RECENT));
            let (confidence, checked, reason) = match &f.known {
                Some((prog, at)) => (Confidence::High, true, tf!("{prog} · {} 已卸载", "{prog} · uninstalled {}", unix_ms_to_date(*at))),
                None if recent => (Confidence::Low, false, tr("没有已安装的程序认领，但最近还在被使用", "No installed program claims it, but it was used recently").to_string()),
                None => (Confidence::Medium, false, tr("没有已安装的程序认领，30 天以上没有改动", "No installed program claims it, and it hasn't changed in 30+ days").to_string()),
            };
            Leftover {
                id: i,
                kind: f.kind,
                target: f.path.to_string_lossy().into_owned(),
                value: None,
                name: f.known.as_ref().map(|k| k.0.clone()).or_else(|| Some(leaf(&f.path))),
                bytes: Some(bytes),
                confidence,
                reason,
                checked,
                blocked: None,
                driver: false,
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::inventory::model::{Category, Kind, Scope};
    use std::fs;

    pub fn program(name: &str, publisher: Option<&str>, loc: Option<&Path>) -> Program {
        Program {
            id: name.into(),
            name: name.into(),
            publisher: publisher.map(str::to_string),
            version: None,
            category: Category::Program,
            kind: Kind::Win32,
            scope: Scope::Machine,
            arch: None,
            install_date: None,
            install_location: loc.map(|l| l.to_string_lossy().into_owned()),
            location_guessed: false,
            declared_size: None,
            uninstall_cmd: None,
            quiet_uninstall_cmd: None,
            reg_key: None,
            family_name: None,
            is_self: false,
            icon_source: None,
        }
    }

    fn set_old(p: &Path) {
        // 把文件夹里的东西都改成 40 天前
        let old = SystemTime::now() - Duration::from_secs(40 * 24 * 3600);
        for e in walkdir(p) {
            let f = fs::File::options().write(true).open(&e).or_else(|_| fs::File::open(&e));
            if let Ok(f) = f {
                let _ = f.set_modified(old);
            }
        }
    }
    fn walkdir(p: &Path) -> Vec<PathBuf> {
        let mut v = vec![p.to_path_buf()];
        if let Ok(rd) = fs::read_dir(p) {
            for e in rd.flatten() {
                v.extend(walkdir(&e.path()));
            }
        }
        v
    }

    #[test]
    fn tiers_and_skips() {
        let root = std::env::temp_dir().join(format!("uninstallpro-orphans-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let data = root.join("Roaming");
        let pf = root.join("Program Files");
        let mk = |p: &Path| {
            fs::create_dir_all(p).unwrap();
            fs::write(p.join("x.dat"), vec![0u8; 100]).unwrap();
        };
        mk(&data.join("GoneHistory")); // 卸载历史里有 → 高
        mk(&data.join("OldThing")); // 没人认领、旧 → 中
        mk(&data.join("FreshThing")); // 没人认领、新 → 低
        mk(&data.join("Live App")); // 已安装程序的名字 → 不列
        mk(&data.join("Code")); // 已安装「Microsoft Visual Studio Code」→ 不列（包含）
        mk(&data.join("Microsoft")); // 系统 → 不列
        mk(&data.join(r"Acme\Live Tool")); // 发布者文件夹：已安装 → 不列
        mk(&data.join(r"Acme\Old Tool")); // 发布者文件夹：没人认领 → 中，路径到第二层
        mk(&data.join("RunningThing")); // 里面有正在运行的 exe → 不列
        mk(&pf.join(r"Vendor\Installed")); // 装着已安装程序 → 不列（也不列 Vendor）
        mk(&pf.join("Remembered")); // remaining.json → 高
        mk(&data.join("ServiceThing")); // 服务还指向里面的 exe → 不列
        mk(&data.join("OnPath")); // 在 PATH 里 → 不列
        mk(&data.join(r"OnPath\lib")); // 同一个文件夹里没被引用的子文件夹也不列
        set_old(&data.join("ServiceThing"));
        set_old(&data.join("OnPath"));
        set_old(&data.join("OldThing"));
        set_old(&data.join("Acme"));
        set_old(&pf.join("Remembered"));

        let programs = vec![
            program("Live App 2.0", None, None),
            program("Microsoft Visual Studio Code", Some("Microsoft Corporation"), None),
            program("Live Tool", Some("Acme"), None),
            program("Something", Some("Other"), Some(&pf.join(r"Vendor\Installed"))),
        ];
        let refs = vec![
            format!("\"{}\"", data.join(r"ServiceThing\svc.exe").display()),
            data.join(r"OnPath\bin").to_string_lossy().into_owned(),
        ];
        let installed = Installed::from(&programs, &refs);
        let history = vec![Uninstalled { program: "GoneHistory 1.0".into(), publisher: None, at: 1_786_000_000_000 }];
        let remaining = vec![(
            "Remembered App".to_string(),
            1_786_000_000_000,
            Item { kind: LeftoverKind::Dir, target: pf.join("Remembered").to_string_lossy().into_owned(), value: None, confidence: Confidence::High },
        )];
        let running = vec![path_key(&data.join(r"RunningThing\bin\run.exe"))];
        let out = candidates(&Inputs {
            roots: vec![data.clone(), pf.clone()],
            installed: &installed,
            history: &history,
            remaining: &remaining,
            running: &running,
            protected: &[],
            now: SystemTime::now(),
        });
        let got: Vec<(String, Confidence, bool)> = out
            .iter()
            .map(|l| (l.target.strip_prefix(&*root.to_string_lossy()).unwrap().to_string(), l.confidence, l.checked))
            .collect();
        assert_eq!(
            got,
            vec![
                (r"\Program Files\Remembered".to_string(), Confidence::High, true),
                (r"\Roaming\Acme\Old Tool".to_string(), Confidence::Medium, false),
                (r"\Roaming\FreshThing".to_string(), Confidence::Low, false),
                (r"\Roaming\GoneHistory".to_string(), Confidence::High, true),
                (r"\Roaming\OldThing".to_string(), Confidence::Medium, false),
            ]
        );
        assert!(out.iter().all(|l| l.bytes == Some(100)));
        assert!(out[0].reason.starts_with("Remembered App · 2026-"));
        fs::remove_dir_all(&root).unwrap();
    }
}
