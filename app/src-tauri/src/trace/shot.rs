//! 安装前 / 安装后的「快照」：只记名字（注册表键名、文件夹和文件路径、服务名、任务名、开机自启值名），
//! 不记内容，几秒内拍完。排除掉系统和浏览器自己一直在写的地方，免得把噪声记进去。

use crate::inventory::{self, Program};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

/// 小写 → 原样写法
pub type Names = HashMap<String, String>;

#[derive(Default, Clone, Debug)]
pub struct Shot {
    pub reg_keys: Names,
    pub dirs: Names,
    pub files: Names,
    /// 键 + "\0" + 值名（小写）→ (键, 值名)
    pub run_values: HashMap<String, (String, String)>,
    /// 服务名（小写）→ (服务名, 是驱动)
    pub services: HashMap<String, (String, bool)>,
    /// 任务路径（\Vendor\Task）
    pub tasks: Names,
    pub programs: Vec<Program>,
}

fn put(m: &mut Names, s: String) {
    m.insert(s.to_ascii_lowercase(), s);
}

pub fn take() -> Shot {
    let mut s = Shot::default();
    reg_trees(&mut s.reg_keys);
    for (root, skip) in dir_roots() {
        walk_dirs(&root, &skip, &mut s.dirs, &mut s.files);
    }
    for d in startup_folders() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                if e.file_type().is_ok_and(|t| t.is_file()) {
                    put(&mut s.files, e.path().to_string_lossy().into_owned());
                }
            }
        }
    }
    run_values(&mut s.run_values);
    services(&mut s.services);
    tasks(&mut s.tasks);
    s.programs = inventory::list_all();
    s
}

// ───────────── 注册表 ─────────────

/// (显示前缀, 打开方式, 往下记几层, 第一层跳过哪些名字)
struct Tree {
    shown: &'static str,
    hive: winreg::HKEY,
    sub: &'static str,
    depth: usize,
    skip: &'static [&'static str],
}

const SOFTWARE_SKIP: &[&str] = &["microsoft", "classes", "wow6432node", "policies\\microsoft"];

fn trees() -> Vec<Tree> {
    vec![
        Tree { shown: r"HKLM\SOFTWARE", hive: HKEY_LOCAL_MACHINE, sub: "SOFTWARE", depth: 4, skip: SOFTWARE_SKIP },
        Tree { shown: r"HKLM\SOFTWARE\WOW6432Node", hive: HKEY_LOCAL_MACHINE, sub: r"SOFTWARE\WOW6432Node", depth: 4, skip: SOFTWARE_SKIP },
        Tree { shown: r"HKCU\Software", hive: HKEY_CURRENT_USER, sub: "Software", depth: 4, skip: SOFTWARE_SKIP },
        // App Paths 在 Microsoft 下面，单独记一层
        Tree { shown: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths", hive: HKEY_LOCAL_MACHINE, sub: r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths", depth: 1, skip: &[] },
        Tree { shown: r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths", hive: HKEY_LOCAL_MACHINE, sub: r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths", depth: 1, skip: &[] },
        Tree { shown: r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths", hive: HKEY_CURRENT_USER, sub: r"Software\Microsoft\Windows\CurrentVersion\App Paths", depth: 1, skip: &[] },
        // COM 组件和文件类型：只记第一层
        Tree { shown: r"HKCR\CLSID", hive: HKEY_CLASSES_ROOT, sub: "CLSID", depth: 1, skip: &[] },
        Tree { shown: "HKCR", hive: HKEY_CLASSES_ROOT, sub: "", depth: 1, skip: &["clsid", "interface", "typelib", "appid", "wow6432node", "installer", "local settings"] },
    ]
}

fn reg_trees(out: &mut Names) {
    for t in trees() {
        let root = RegKey::predef(t.hive);
        let k = if t.sub.is_empty() { root.open_subkey_with_flags("", KEY_READ) } else { root.open_subkey_with_flags(t.sub, KEY_READ | KEY_WOW64_64KEY) };
        let Ok(k) = k else { continue };
        walk_keys(&k, t.shown, "", t.depth, t.skip, out);
    }
}

fn walk_keys(k: &RegKey, shown: &str, rel: &str, depth: usize, skip: &[&str], out: &mut Names) {
    if depth == 0 {
        return;
    }
    for name in k.enum_keys().flatten() {
        let r = if rel.is_empty() { name.clone() } else { format!(r"{rel}\{name}") };
        if skip.iter().any(|s| s.eq_ignore_ascii_case(&r)) {
            continue;
        }
        put(out, format!(r"{shown}\{r}"));
        if depth > 1 {
            if let Ok(c) = k.open_subkey_with_flags(&name, KEY_READ) {
                walk_keys(&c, shown, &r, depth - 1, skip, out);
            }
        }
    }
}

const RUN_KEYS: &[(&str, &str)] = &[
    (r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
    (r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce", r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce"),
    (r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
    (r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce"),
    (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", ""),
    (r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce", ""),
];

fn run_values(out: &mut HashMap<String, (String, String)>) {
    for (shown, _) in RUN_KEYS {
        let Ok(k) = crate::cleanup::reg::open(shown, KEY_READ) else { continue };
        for (name, _) in k.enum_values().flatten() {
            if name.is_empty() {
                continue;
            }
            out.insert(format!("{}\0{}", shown.to_ascii_lowercase(), name.to_ascii_lowercase()), (shown.to_string(), name));
        }
    }
}

pub const SERVICES: &str = r"HKLM\SYSTEM\CurrentControlSet\Services";

fn services(out: &mut HashMap<String, (String, bool)>) {
    let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Services", KEY_READ) else { return };
    for name in root.enum_keys().flatten() {
        let ty: u32 = root.open_subkey_with_flags(&name, KEY_READ).and_then(|k| k.get_value("Type")).unwrap_or(0);
        out.insert(name.to_ascii_lowercase(), (name, ty & 0x3 != 0));
    }
}

fn tasks(out: &mut Names) {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let root = Path::new(&windir).join("System32").join("Tasks");
    fn walk(root: &Path, dir: &Path, out: &mut Names, depth: usize) {
        if depth > 8 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => walk(root, &p, out, depth + 1),
                Ok(t) if t.is_file() => {
                    if let Ok(r) = p.strip_prefix(root) {
                        put(out, format!(r"\{}", r.display()));
                    }
                }
                _ => {}
            }
        }
    }
    walk(&root, &root, out, 0);
}

// ───────────── 文件夹 ─────────────

fn env(v: &str) -> Option<PathBuf> {
    std::env::var_os(v).map(PathBuf::from)
}

/// 要记的根目录，以及根目录下要跳过的相对路径（小写，最多两段）
pub fn dir_roots() -> Vec<(PathBuf, Vec<&'static str>)> {
    let pf_skip = vec![
        "windowsapps",
        "modifiablewindowsapps",
        "windows defender",
        "windows defender advanced threat protection",
        "microsoft update health tools",
        r"common files\microsoft shared",
        "uninstallpro",
    ];
    let mut out: Vec<(PathBuf, Vec<&'static str>)> = Vec::new();
    let mut pfs: Vec<PathBuf> = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|v| env(v)).collect();
    pfs.dedup_by(|a, b| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()));
    let mut seen: Vec<String> = Vec::new();
    for p in pfs {
        let k = p.to_string_lossy().to_ascii_lowercase();
        if !seen.contains(&k) {
            seen.push(k);
            out.push((p, pf_skip.clone()));
        }
    }
    if let Some(p) = env("ProgramData") {
        out.push((p, vec!["microsoft", "package cache", "packages", "usoshared", "usoprivate", "uninstallpro", "regid.1991-06.com.microsoft"]));
    }
    if let Some(p) = env("APPDATA") {
        out.push((p, vec!["microsoft", "uninstallpro"]));
    }
    if let Some(p) = env("LOCALAPPDATA") {
        out.push((
            p,
            vec!["temp", "microsoft", "packages", "crashdumps", "d3dscache", "uninstallpro", "comms", "connecteddevicesplatform", "peerdistrepub", "programs\\common"],
        ));
    }
    if let Some(p) = env("USERPROFILE") {
        out.push((p.join(r"AppData\LocalLow"), vec!["microsoft", "temp"]));
    }
    for r in crate::leftovers::snapshot::start_menu_roots() {
        out.push((r, vec!["startup"]));
    }
    for d in crate::leftovers::snapshot::desktops() {
        out.push((d, vec![]));
    }
    out
}

pub fn startup_folders() -> Vec<PathBuf> {
    crate::leftovers::snapshot::start_menu_roots().into_iter().map(|r| r.join("Startup")).collect()
}

/// 文件名本身就是噪声
fn noise_file(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "desktop.ini" || n.ends_with(".tmp") || n.starts_with('~') || n.ends_with(".etl") || n.starts_with("ntuser")
}

/// 根目录下两层文件夹，以及根目录里的文件
fn walk_dirs(root: &Path, skip: &[&str], dirs: &mut Names, files: &mut Names) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let Ok(t) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        let lname = name.to_ascii_lowercase();
        if t.is_file() {
            if !noise_file(&name) {
                put(files, e.path().to_string_lossy().into_owned());
            }
            continue;
        }
        if !t.is_dir() || t.is_symlink() || skip.contains(&lname.as_str()) {
            continue;
        }
        put(dirs, e.path().to_string_lossy().into_owned());
        let Ok(rd2) = std::fs::read_dir(e.path()) else { continue };
        for e2 in rd2.flatten() {
            let Ok(t2) = e2.file_type() else { continue };
            if !t2.is_dir() || t2.is_symlink() {
                continue;
            }
            let rel = format!(r"{lname}\{}", e2.file_name().to_string_lossy().to_ascii_lowercase());
            if skip.contains(&rel.as_str()) {
                continue;
            }
            put(dirs, e2.path().to_string_lossy().into_owned());
        }
    }
}
