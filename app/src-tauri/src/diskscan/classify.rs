//! 扫描结果的解释：每个文件夹 / 文件是什么、建议删不删、为什么不能在这里删；
//! 整盘分成 程序 / 用户文件 / 可以清理 / 系统 / 其他；按扩展名归成十来类。

use crate::i18n::tr;
use super::{ExtStat, ScanResult};
use crate::cleanup::guard;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Rec {
    /// 推荐清理
    Ok,
    /// 看情况
    Mid,
    /// 不建议
    No,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Explain {
    /// 「这是什么」
    pub note: Option<String>,
    pub rec: Option<Rec>,
    /// 是某个已安装程序的安装目录
    pub program_id: Option<String>,
    /// 是空间页「可以清理」里的一项（编号同 list_space_items）
    pub cleanable_id: Option<usize>,
}

/// 判断需要的上下文：一次扫描建一次
#[derive(Default)]
pub struct Known {
    /// 盘根，小写，如 "c:"
    pub root: String,
    pub windows: String,
    pub program_files: Vec<String>,
    pub program_data: String,
    pub users: String,
    /// 当前用户的用户文件夹
    pub home: String,
    /// (安装目录, 程序 id, 程序名)，长的在前
    pub installs: Vec<(String, String, String)>,
    /// (路径, 空间页编号, 是缓存吗)
    pub cleanable: Vec<(String, usize, bool)>,
    /// 正在运行的程序（小写完整路径）
    pub running: Vec<String>,
    /// 原样的安装目录，给 guard 用
    pub install_dirs: Vec<String>,
}

pub fn key(s: &str) -> String {
    s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

fn env_key(name: &str, default: &str) -> String {
    key(&std::env::var(name).unwrap_or_else(|_| default.into()))
}

fn under(k: &str, dir: &str) -> bool {
    !dir.is_empty() && k.len() > dir.len() && k.starts_with(dir) && k.as_bytes()[dir.len()] == b'\\'
}

fn at_or_under(k: &str, dir: &str) -> bool {
    !dir.is_empty() && (k == dir || under(k, dir))
}

impl Known {
    /// `drive` 如 "C:"。`installs`：(安装目录, id, 名字)；`cleanable`：(路径, 编号, 是缓存吗)
    pub fn new(drive: &str, installs: Vec<(String, String, String)>, cleanable: Vec<(String, usize, bool)>, running: Vec<String>) -> Known {
        let install_dirs: Vec<String> = installs.iter().map(|x| x.0.clone()).filter(|l| l.len() > 3).collect();
        let mut installs: Vec<(String, String, String)> =
            installs.into_iter().map(|(p, id, n)| (key(&p), id, n)).filter(|x| x.0.len() > 3).collect();
        installs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        let mut pf = vec![env_key("ProgramFiles", r"C:\Program Files"), env_key("ProgramFiles(x86)", r"C:\Program Files (x86)")];
        pf.dedup();
        Known {
            root: key(drive),
            windows: env_key("SystemRoot", r"C:\Windows"),
            program_files: pf,
            program_data: env_key("ProgramData", r"C:\ProgramData"),
            users: key(&format!("{}\\Users", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()))),
            home: env_key("USERPROFILE", ""),
            installs,
            cleanable: cleanable.into_iter().map(|(p, id, c)| (key(&p), id, c)).collect(),
            running,
            install_dirs,
        }
    }

    fn install_of(&self, k: &str) -> Option<&(String, String, String)> {
        self.installs.iter().find(|x| at_or_under(k, &x.0))
    }
}

const SHELL_FOLDERS: &[(&str, (&str, &str))] = &[
    ("desktop", ("桌面上的文件", "Files on the desktop")),
    ("documents", ("文档", "Documents")),
    ("downloads", ("下载的文件，常有装完就没用的安装包", "Downloads, often holding installers you no longer need")),
    ("pictures", ("图片", "Pictures")),
    ("videos", ("视频", "Videos")),
    ("music", ("音乐", "Music")),
    ("onedrive", ("OneDrive 同步的文件，删了云端也会删", "Files synced by OneDrive; deleting them also deletes them in the cloud")),
    ("saved games", ("游戏存档", "Saved games")),
    ("favorites", ("收藏夹", "Favorites")),
    ("contacts", ("联系人", "Contacts")),
    ("links", ("快速访问链接", "Quick access links")),
    ("searches", ("保存的搜索", "Saved searches")),
    ("3d objects", ("3D 对象", "3D Objects")),
];

const ROOT_FILES: &[(&str, (&str, &str), Rec)] = &[
    ("pagefile.sys", ("虚拟内存文件，由 Windows 管理", "Virtual memory file managed by Windows"), Rec::No),
    ("swapfile.sys", ("商店应用用的虚拟内存，由 Windows 管理", "Virtual memory for Store apps, managed by Windows"), Rec::No),
    ("hiberfil.sys", ("休眠文件；不用休眠的话可以用 powercfg /h off 关掉休眠去掉它", "Hibernation file; if you don't use hibernation, run powercfg /h off to remove it"), Rec::Mid),
    ("dumpstack.log.tmp", ("系统崩溃记录用的临时文件", "Temporary file used to record system crashes"), Rec::No),
];

/// 一个文件夹或文件是什么
pub fn explain(path: &Path, is_file: bool, k: &Known) -> Explain {
    let s = key(&path.to_string_lossy());
    let name = s.rsplit('\\').next().unwrap_or("").to_string();
    let mut e = Explain::default();
    let set = |e: &mut Explain, t: &str, r: Option<Rec>| {
        e.note = Some(t.to_string());
        e.rec = r;
    };

    if let Some(c) = k.cleanable.iter().find(|c| c.0 == s) {
        e.cleanable_id = Some(c.1);
        let t = if c.2 { tr("缓存，删了会自己重新生成", "Cache; recreated automatically if deleted") } else { tr("已卸载软件留下的文件夹", "Folder left by uninstalled software") };
        set(&mut e, t, Some(Rec::Ok));
        return e;
    }
    if let Some(i) = k.install_of(&s) {
        if i.0 == s {
            e.program_id = Some(i.1.clone());
            set(&mut e, &tf!("「{}」的安装目录，到「所有程序」里卸载", "Install folder of \"{}\"; uninstall it from All programs", i.2), Some(Rec::Mid));
        } else {
            set(&mut e, &tf!("「{}」的一部分", "Part of \"{}\"", i.2), Some(Rec::No));
        }
        return e;
    }

    // 盘根上的东西
    let parent = s.rsplit_once('\\').map(|x| x.0).unwrap_or("");
    if parent == k.root {
        if is_file {
            if let Some((_, t, r)) = ROOT_FILES.iter().find(|x| x.0 == name) {
                set(&mut e, tr(t.0, t.1), Some(*r));
                return e;
            }
        }
        let t: Option<(&str, Rec)> = match name.as_str() {
            "$recycle.bin" => Some((tr("回收站；在桌面上清空回收站即可", "Recycle Bin; empty it from the desktop"), Rec::Mid)),
            "system volume information" => Some((tr("系统还原点和卷影副本，由 Windows 管理", "Restore points and shadow copies, managed by Windows"), Rec::No)),
            "recovery" | "$winreagent" => Some((tr("Windows 恢复环境，不能删", "Windows Recovery Environment; don't delete"), Rec::No)),
            "windows.old" => Some((tr("旧版 Windows 的备份，用系统自带的「磁盘清理」删除", "Backup of the previous Windows; remove it with Disk Cleanup"), Rec::Mid)),
            "$windows.~bt" | "$windows.~ws" => Some((tr("Windows 升级留下的临时文件，用「磁盘清理」删除", "Temporary files from a Windows upgrade; remove them with Disk Cleanup"), Rec::Mid)),
            "perflogs" => Some((tr("系统性能日志，通常是空的", "System performance logs, usually empty"), Rec::Mid)),
            "msocache" => Some((tr("Office 安装缓存，删了修复 Office 时要原安装包", "Office install cache; without it, repairing Office needs the original installer"), Rec::Mid)),
            "intel" | "amd" | "nvidia" => Some((tr("显卡 / 芯片驱动安装时解压的文件，通常可以删", "Files unpacked by graphics or chipset driver installers; usually safe to delete"), Rec::Mid)),
            "inetpub" => Some((tr("IIS 网站文件夹，Windows 更新会自动建，空的", "IIS web folder created by Windows Update; empty"), Rec::No)),
            "programdata" => Some((tr("程序的共享数据，删之前先确认是哪个程序的", "Shared program data; check which program it belongs to before deleting"), Rec::Mid)),
            "users" => Some((tr("所有用户的文件夹", "Folders of all users"), Rec::No)),
            _ => None,
        };
        if let Some((t, r)) = t {
            set(&mut e, t, Some(r));
            return e;
        }
    }

    // Windows 目录
    if at_or_under(&s, &k.windows) {
        let rel = s[k.windows.len()..].trim_start_matches('\\');
        let (t, r) = match rel {
            "" => (tr("Windows 系统文件，不能删", "Windows system files; don't delete"), Rec::No),
            "winsxs" => (tr("系统组件备份，只能用系统自带的「磁盘清理」瘦身", "Component store; shrink it only with Disk Cleanup"), Rec::No),
            "system32" | "syswow64" => (tr("系统核心，不能删", "Core of Windows; don't delete"), Rec::No),
            "installer" => (tr("已安装程序的安装缓存，删了会导致程序无法卸载或修复", "Install cache of installed programs; deleting it breaks uninstall and repair"), Rec::No),
            "softwaredistribution" => (tr("Windows 更新的下载缓存，用「磁盘清理」清理", "Windows Update download cache; clean it with Disk Cleanup"), Rec::Mid),
            "temp" => (tr("系统临时文件，可在「垃圾清理」里清", "System temp files; clean them in Junk cleanup"), Rec::Ok),
            "logs" => (tr("系统日志", "System logs"), Rec::Mid),
            "fonts" => (tr("字体", "Fonts"), Rec::No),
            "assembly" | "microsoft.net" => (tr(".NET 组件，不能删", ".NET components; don't delete"), Rec::No),
            _ => (tr("Windows 的一部分，不能在这里删", "Part of Windows; can't be deleted here"), Rec::No),
        };
        set(&mut e, t, Some(r));
        return e;
    }

    // Program Files
    if let Some(pf) = k.program_files.iter().find(|pf| at_or_under(&s, pf)) {
        if &s == pf {
            let bits = if pf.ends_with("(x86)") { tr("32 位", " 32-bit") } else { "" };
            set(&mut e, &tf!("已安装的{bits}程序，到「所有程序」里卸载", "Installed{bits} programs; uninstall them from All programs"), Some(Rec::Mid));
        } else if name == "windowsapps" {
            set(&mut e, tr("商店应用，由 Windows 管理，到「所有程序」里卸载", "Store apps, managed by Windows; uninstall them from All programs"), Some(Rec::No));
        } else if parent == pf.as_str() {
            set(&mut e, tr("不在已安装列表里的程序文件夹；可能是便携软件或卸载残留", "Program folder not in the installed list; maybe portable software or uninstall leftovers"), Some(Rec::Mid));
        }
        return e;
    }

    // 用户文件夹
    if under(&s, &k.users) {
        let rel: Vec<&str> = s[k.users.len() + 1..].split('\\').collect();
        let mine = at_or_under(&s, &k.home) && !k.home.is_empty();
        let t: Option<(String, Option<Rec>)> = match rel.as_slice() {
            ["public"] => Some((tr("所有用户共用的文件夹", "Folder shared by all users").into(), None)),
            ["default"] | ["default user"] | ["all users"] => Some((tr("新用户的模板，不能删", "Template for new users; don't delete").into(), Some(Rec::No))),
            [u] => Some((if mine { tr("你的用户文件夹", "Your user folder").into() } else { tf!("用户 {u} 的文件夹", "Folder of user {u}") }, None)),
            [_, "appdata"] => Some((tr("程序的数据和设置", "Program data and settings").into(), None)),
            [_, "appdata", "local"] => Some((tr("程序的本地数据和缓存", "Local program data and caches").into(), None)),
            [_, "appdata", "roaming"] => Some((tr("程序的设置和数据", "Program settings and data").into(), None)),
            [_, "appdata", "locallow"] => Some((tr("低权限程序的数据（多为游戏和浏览器插件）", "Data of low-integrity programs (mostly games and browser plug-ins)").into(), None)),
            [_, "appdata", "local", "temp"] => Some((tr("临时文件，可在「垃圾清理」里清", "Temp files; clean them in Junk cleanup").into(), Some(Rec::Ok))),
            [_, "appdata", "local", "packages"] => Some((tr("商店应用的数据", "Store app data").into(), Some(Rec::No))),
            [_, "appdata", "local", "microsoft"] | [_, "appdata", "roaming", "microsoft"] => {
                Some((tr("Windows 和微软软件的数据", "Data of Windows and Microsoft software").into(), Some(Rec::No)))
            }
            [_, f] => SHELL_FOLDERS.iter().find(|x| x.0 == *f).map(|x| (tr(x.1.0, x.1.1).to_string(), None)),
            _ => None,
        };
        if let Some((t, r)) = t {
            set(&mut e, &t, r);
            return e;
        }
    }

    // 任何位置都适用的规则
    if !is_file {
        let t: Option<(&str, Rec)> = match name.as_str() {
            "node_modules" => Some((tr("Node.js 依赖，在项目里重新 npm install 就能恢复", "Node.js dependencies; npm install in the project restores them"), Rec::Ok)),
            "__pycache__" => Some((tr("Python 编译缓存，会自动重新生成", "Python bytecode cache; recreated automatically"), Rec::Ok)),
            ".gradle" | ".m2" | ".nuget" | ".cargo" | ".rustup" | "go" => Some((tr("开发工具的依赖缓存，删了要重新下载", "Developer tool dependency cache; redownloaded if deleted"), Rec::Mid)),
            "target" | "build" | "dist" | "obj" => Some((tr("编译输出（如果这是代码项目），可以重新生成", "Build output (if this is a code project); can be rebuilt"), Rec::Mid)),
            "cache" | "caches" | ".cache" | "cache2" | "code cache" | "gpucache" => Some((tr("缓存，删了会自己重新生成", "Cache; recreated automatically if deleted"), Rec::Ok)),
            "crashdumps" | "crashpad" | "crash reports" => Some((tr("崩溃记录，可以删", "Crash records; safe to delete"), Rec::Ok)),
            "logs" | "log" => Some((tr("日志", "Logs"), Rec::Mid)),
            _ => None,
        };
        if let Some((t, r)) = t {
            set(&mut e, t, Some(r));
        }
        return e;
    }
    let in_downloads = s.contains("\\downloads\\");
    let ext = super::ext_of(&name);
    let t: Option<(&str, Rec)> = match ext.as_str() {
        ".iso" | ".img" | ".esd" | ".wim" => Some((tr("系统或软件镜像，装完通常可以删", "System or software image; usually safe to delete after installing"), Rec::Ok)),
        ".vhd" | ".vhdx" | ".vmdk" | ".vdi" | ".qcow2" => Some((tr("虚拟机磁盘，删了虚拟机里的东西就没了", "Virtual machine disk; deleting it loses everything in the VM"), Rec::No)),
        ".exe" | ".msi" | ".msix" | ".appx" if in_downloads => Some((tr("安装包，装完通常可以删", "Installer; usually safe to delete after installing"), Rec::Ok)),
        ".zip" | ".rar" | ".7z" | ".tar" | ".gz" if in_downloads => Some((tr("压缩包，解压后通常可以删", "Archive; usually safe to delete after extracting"), Rec::Mid)),
        ".dmp" | ".mdmp" | ".hdmp" => Some((tr("崩溃转储，可以删", "Crash dump; safe to delete"), Rec::Ok)),
        ".log" | ".etl" => Some((tr("日志", "Logs"), Rec::Mid)),
        ".tmp" | ".temp" | ".bak" | ".old" => Some((tr("临时或备份文件", "Temporary or backup file"), Rec::Mid)),
        ".pst" | ".ost" => Some((tr("Outlook 邮件数据", "Outlook mail data"), Rec::No)),
        _ => None,
    };
    if let Some((t, r)) = t {
        set(&mut e, t, Some(r));
    }
    e
}

/// 为什么不能在这里删（None = 可以放进回收站）
pub fn block(path: &Path, is_file: bool, k: &Known) -> Option<String> {
    let s = key(&path.to_string_lossy());
    if s.len() <= 3 || !s.contains('\\') {
        return Some(tr("整个盘", "Whole drive").into());
    }
    if let Some(i) = k.install_of(&s) {
        return Some(tf!("属于已安装的「{}」，请在「所有程序」里卸载", "Belongs to the installed \"{}\"; uninstall it from All programs", i.2));
    }
    if let Err(why) = guard::check_path(path, &k.install_dirs) {
        return Some(why);
    }
    let name = s.rsplit('\\').next().unwrap_or("");
    let parent = s.rsplit_once('\\').map(|x| x.0).unwrap_or("");
    if parent == k.root && ROOT_FILES.iter().any(|x| x.0 == name) {
        return Some(tr("Windows 正在使用", "In use by Windows").into());
    }
    if parent == k.root && matches!(name, "recovery" | "$winreagent" | "boot" | "bootmgr" | "efi") {
        return Some(tr("Windows 启动和恢复要用", "Needed to start and recover Windows").into());
    }
    if k.program_files.iter().any(|pf| at_or_under(&s, pf)) {
        return Some(tr("已安装的程序请在「所有程序」里卸载", "Uninstall installed programs from All programs").into());
    }
    // 系统文件夹本身（里面的东西可以删）
    let rel_users = under(&s, &k.users).then(|| s[k.users.len() + 1..].to_string());
    let is_shell = match rel_users.as_deref().map(|r| r.split('\\').collect::<Vec<_>>()) {
        Some(v) => match v.as_slice() {
            [_] => true,
            [_, "appdata"] | [_, "appdata", "local" | "roaming" | "locallow"] => true,
            [_, f] => SHELL_FOLDERS.iter().any(|x| x.0 == *f),
            _ => false,
        },
        None => false,
    };
    if is_shell || s == k.program_data || s == k.users {
        return Some(tr("系统文件夹本身不能删，可以删里面的东西", "The system folder itself can't be deleted, but its contents can").into());
    }
    if !is_file {
        let prefix = format!("{s}\\");
        if k.running.iter().any(|r| r.starts_with(&prefix)) {
            return Some(tr("里面有正在运行的程序", "Contains a running program").into());
        }
    } else if k.running.iter().any(|r| *r == s) {
        return Some(tr("正在运行", "Running").into());
    }
    None
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    /// program / user / cleanable / system / other
    pub key: &'static str,
    pub label: &'static str,
    pub bytes: u64,
}

/// 整盘分成五段（加上可用空间就是整个盘）。
/// `programs`：已算好的程序占用（安装目录 + 数据，不含缓存）；None 表示还没算完，用 Program Files 等估算。
/// `cleanable`：(路径, 大小)。系统 = 已用 − 其他各段，WinSxS 的硬链接重复计算不影响它。
pub fn segments(r: &ScanResult, used: u64, programs: Option<u64>, cleanable: &[(String, u64)], k: &Known) -> (Vec<Segment>, bool) {
    let size_at = |p: &str| r.find(Path::new(p)).map(|i| r.dirs[i as usize].size).unwrap_or(0);
    let clean_total: u64 = cleanable.iter().map(|c| c.1).sum();
    let clean_in = |pred: &dyn Fn(&str) -> bool| -> u64 { cleanable.iter().filter(|c| pred(&key(&c.0))).map(|c| c.1).sum() };

    // 用户文件：Users\每个人，去掉 AppData
    let mut user = 0u64;
    if let Some(u) = r.find(Path::new(&k.users)) {
        for &c in &r.dirs[u as usize].children {
            let n = &r.dirs[c as usize];
            let appdata = n.children.iter().map(|&x| &r.dirs[x as usize]).find(|x| x.name.eq_ignore_ascii_case("AppData")).map(|x| x.size).unwrap_or(0);
            user += n.size.saturating_sub(appdata);
        }
    }
    let users = k.users.clone();
    user = user.saturating_sub(clean_in(&|c| under(c, &users) && !c.split('\\').any(|p| p == "appdata")));

    let estimated = programs.is_none();
    let program = match programs {
        Some(b) => b,
        None => {
            let mut roots: Vec<String> = k.program_files.clone();
            roots.push(k.program_data.clone());
            let total: u64 = roots.iter().map(|p| size_at(p)).sum();
            total.saturating_sub(clean_in(&|c| roots.iter().any(|p| under(c, p))))
        }
    };

    let scanned = r.dirs.first().map(|d| d.size).unwrap_or(0);
    let windows = size_at(&k.windows);
    let root_files = r.dirs.first().map(|d| d.own_size).unwrap_or(0);
    let other = scanned.saturating_sub(windows).saturating_sub(root_files).saturating_sub(user).saturating_sub(program).saturating_sub(clean_total);
    let system = used.saturating_sub(program + user + clean_total + other);
    (
        vec![
            Segment { key: "program", label: tr("程序", "Programs"), bytes: program },
            Segment { key: "user", label: tr("用户文件", "User files"), bytes: user },
            Segment { key: "system", label: tr("系统", "System"), bytes: system },
            Segment { key: "other", label: tr("其他", "Other"), bytes: other },
            Segment { key: "cleanable", label: tr("可以清理", "Can be cleaned"), bytes: clean_total },
        ],
        estimated,
    )
}

/// 扩展名归类：(分类键, 分类名)
pub fn ext_group(ext: &str) -> (&'static str, &'static str) {
    match ext {
        ".mp4" | ".mkv" | ".avi" | ".mov" | ".wmv" | ".flv" | ".webm" | ".m4v" | ".ts" | ".m2ts" | ".rmvb" => ("video", tr("视频", "Video")),
        ".jpg" | ".jpeg" | ".png" | ".gif" | ".bmp" | ".webp" | ".heic" | ".tif" | ".tiff" | ".raw" | ".cr2" | ".nef" | ".arw" | ".dng" | ".psd" | ".svg" | ".ico" => {
            ("image", tr("图片", "Images"))
        }
        ".mp3" | ".flac" | ".wav" | ".aac" | ".m4a" | ".ogg" | ".wma" | ".ape" => ("audio", tr("音频", "Audio")),
        ".pdf" | ".doc" | ".docx" | ".xls" | ".xlsx" | ".ppt" | ".pptx" | ".txt" | ".md" | ".rtf" | ".odt" | ".epub" | ".csv" => ("doc", tr("文档", "Documents")),
        ".zip" | ".rar" | ".7z" | ".tar" | ".gz" | ".xz" | ".bz2" | ".zst" | ".cab" => ("archive", tr("压缩包", "Archives")),
        ".msi" | ".msix" | ".msixbundle" | ".appx" | ".msp" => ("installer", tr("安装包", "Installers")),
        ".iso" | ".img" | ".vhd" | ".vhdx" | ".vmdk" | ".vdi" | ".wim" | ".esd" | ".qcow2" => ("disk", tr("磁盘镜像", "Disk images")),
        ".exe" | ".dll" | ".ocx" | ".so" | ".node" | ".pyd" | ".jar" | ".winmd" | ".mui" | ".manifest" => ("program", tr("程序组件", "Program components")),
        ".sys" | ".cat" | ".inf" | ".evtx" | ".etl" | ".pf" | ".dat" | ".regtrans-ms" | ".blf" => ("system", tr("系统文件", "System files")),
        ".pak" | ".bundle" | ".assets" | ".uasset" | ".ubulk" | ".vpk" | ".bsa" | ".ba2" | ".forge" | ".rpf" | ".bin" => ("game", tr("游戏和程序资源", "Game and app assets")),
        ".py" | ".pyc" | ".js" | ".mjs" | ".tsx" | ".rs" | ".c" | ".h" | ".cpp" | ".hpp" | ".cs" | ".java" | ".class" | ".go" | ".rlib" | ".pdb" | ".lib" | ".obj" | ".o" | ".map" | ".json" | ".html" | ".css" => {
            ("code", tr("代码和开发文件", "Code and dev files"))
        }
        ".db" | ".sqlite" | ".sqlite3" | ".ldb" | ".log" | ".edb" | ".mdf" | ".ldf" | ".pst" | ".ost" => ("data", tr("数据库和日志", "Databases and logs")),
        _ => ("other", tr("其他文件", "Other files")),
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TypeRow {
    /// ".mp4"；没有扩展名是 ""；合并的剩余项是 "*"
    pub ext: String,
    pub group: &'static str,
    pub label: &'static str,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ByType {
    /// 按分类合计，从大到小
    pub groups: Vec<TypeRow>,
    /// 最大的 `limit` 种扩展名，剩下的合成一行（ext = "*"）
    pub exts: Vec<TypeRow>,
}

pub fn by_type(by_ext: &HashMap<String, ExtStat>, limit: usize) -> ByType {
    let mut exts: Vec<TypeRow> = by_ext
        .iter()
        .map(|(e, s)| {
            let (g, l) = ext_group(e);
            TypeRow { ext: e.clone(), group: g, label: l, bytes: s.bytes, files: s.files }
        })
        .collect();
    exts.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.ext.cmp(&b.ext)));
    let mut groups: HashMap<&'static str, TypeRow> = HashMap::new();
    for x in &exts {
        let g = groups.entry(x.group).or_insert(TypeRow { ext: String::new(), group: x.group, label: x.label, bytes: 0, files: 0 });
        g.bytes += x.bytes;
        g.files += x.files;
    }
    let mut groups: Vec<TypeRow> = groups.into_values().collect();
    groups.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    if exts.len() > limit {
        let rest = exts.split_off(limit);
        exts.push(TypeRow {
            ext: "*".into(),
            group: "other",
            label: tr("其他扩展名", "Other extensions"),
            bytes: rest.iter().map(|x| x.bytes).sum(),
            files: rest.iter().map(|x| x.files).sum(),
        });
    }
    ByType { groups, exts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn known() -> Known {
        let mut k = Known::new(
            "C:",
            vec![(r"C:\Program Files\Foo".into(), "foo".into(), "Foo".into()), (r"D:\Games\Bar\".into(), "bar".into(), "Bar".into())],
            vec![(r"C:\Users\me\AppData\Local\Foo\Cache".into(), 7, true), (r"C:\Users\me\AppData\Roaming\Gone".into(), 8, false)],
            vec![r"c:\tools\run\x.exe".into()],
        );
        // 固定成测试用的值，不依赖本机环境变量
        k.windows = r"c:\windows".into();
        k.program_files = vec![r"c:\program files".into(), r"c:\program files (x86)".into()];
        k.program_data = r"c:\programdata".into();
        k.users = r"c:\users".into();
        k.home = r"c:\users\me".into();
        k
    }

    fn ex(p: &str, f: bool) -> Explain {
        explain(Path::new(p), f, &known())
    }

    #[test]
    fn explains_known_places() {
        assert_eq!(ex(r"C:\Windows\WinSxS", false).rec, Some(Rec::No));
        assert_eq!(ex(r"C:\Windows\Temp", false).rec, Some(Rec::Ok));
        assert_eq!(ex(r"C:\Windows\Whatever", false).rec, Some(Rec::No));
        let f = ex(r"C:\Program Files\Foo", false);
        assert_eq!(f.program_id.as_deref(), Some("foo"));
        assert_eq!(f.rec, Some(Rec::Mid));
        assert_eq!(ex(r"C:\Program Files\Foo\bin", false).program_id, None);
        let c = ex(r"c:\users\me\appdata\local\foo\cache", false);
        assert_eq!(c.cleanable_id, Some(7));
        assert_eq!(c.rec, Some(Rec::Ok));
        assert_eq!(ex(r"C:\Users\me\AppData\Roaming\Gone", false).cleanable_id, Some(8));
        assert_eq!(ex(r"C:\Users\me", false).note.as_deref(), Some("你的用户文件夹"));
        assert!(ex(r"C:\Users\other", false).note.unwrap().contains("other"));
        assert_eq!(ex(r"C:\Users\me\AppData\Local\Temp", false).rec, Some(Rec::Ok));
        assert!(ex(r"C:\Users\me\Downloads", false).note.is_some());
        assert_eq!(ex(r"C:\Users\me\Downloads\setup.exe", true).rec, Some(Rec::Ok));
        assert_eq!(ex(r"C:\Users\me\Documents\tool.exe", true).rec, None);
        assert_eq!(ex(r"C:\pagefile.sys", true).rec, Some(Rec::No));
        assert_eq!(ex(r"C:\hiberfil.sys", true).rec, Some(Rec::Mid));
        assert_eq!(ex(r"C:\code\app\node_modules", false).rec, Some(Rec::Ok));
        assert_eq!(ex(r"D:\stuff\win.iso", true).rec, Some(Rec::Ok));
        assert_eq!(ex(r"D:\vm\disk.vhdx", true).rec, Some(Rec::No));
        assert_eq!(ex(r"D:\random", false), Explain::default());
    }

    #[test]
    fn blocks_protected_places() {
        let k = known();
        let b = |p: &str, f: bool| block(&PathBuf::from(p), f, &k);
        assert!(b(r"C:\", false).is_some());
        assert!(b(r"C:\Windows\Temp", false).is_some());
        assert!(b(r"C:\Program Files\Foo\data", false).unwrap().contains("Foo"));
        assert!(b(r"D:\Games\Bar", false).unwrap().contains("Bar"));
        assert!(b(r"C:\Program Files\Unknown", false).is_some());
        assert!(b(r"C:\pagefile.sys", true).is_some());
        assert!(b(r"C:\Users\me", false).is_some());
        assert!(b(r"C:\Users\me\Downloads", false).is_some());
        assert!(b(r"C:\Users\me\AppData\Local", false).is_some());
        assert!(b(r"C:\tools\run", false).unwrap().contains("运行"));
        assert!(b(r"C:\tools\run\x.exe", true).is_some());
        // 普通的东西可以进回收站
        assert_eq!(b(r"C:\Users\me\Downloads\old.iso", true), None);
        assert_eq!(b(r"C:\Users\me\Downloads\Some Folder", false), None);
        assert_eq!(b(r"C:\Users\me\AppData\Local\Foo\Cache", false), None);
        assert_eq!(b(r"D:\random", false), None);
    }

    #[test]
    fn groups_extensions() {
        assert_eq!(ext_group(".mp4").0, "video");
        assert_eq!(ext_group(".dll").0, "program");
        assert_eq!(ext_group(".iso").0, "disk");
        assert_eq!(ext_group("").0, "other");
        let mut m = HashMap::new();
        m.insert(".mp4".to_string(), ExtStat { bytes: 100, files: 2 });
        m.insert(".mkv".to_string(), ExtStat { bytes: 50, files: 1 });
        m.insert(".dll".to_string(), ExtStat { bytes: 70, files: 9 });
        m.insert("".to_string(), ExtStat { bytes: 5, files: 3 });
        let t = by_type(&m, 2);
        assert_eq!(t.groups[0].group, "video");
        assert_eq!(t.groups[0].bytes, 150);
        assert_eq!(t.exts.len(), 3);
        assert_eq!(t.exts[0].ext, ".mp4");
        assert_eq!(t.exts[1].ext, ".dll");
        assert_eq!(t.exts[2].ext, "*");
        assert_eq!(t.exts[2].bytes, 55);
        assert_eq!(t.exts[2].files, 4);
    }

    /// 在临时目录里搭一个假盘，检查分段加起来等于已用
    #[test]
    fn segments_add_up() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("uninstallpro-seg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let w = |p: &str, n: usize| {
            let f = root.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, vec![0u8; n]).unwrap();
        };
        w("pagefile.sys", 50);
        w("Windows/System32/k.dll", 300);
        w("Program Files/Foo/foo.exe", 200);
        w("ProgramData/Foo/x.dat", 20);
        w("Users/me/Documents/a.docx", 100);
        w("Users/me/AppData/Local/Foo/Cache/c.bin", 30);
        w("Users/me/AppData/Local/Foo/data.bin", 10);
        w("Data/big.bin", 70);
        let r = super::super::scan(&root, &std::sync::atomic::AtomicBool::new(false), &super::super::Progress::default());
        let rk = key(&root.to_string_lossy());
        let mut k = Known::new(&root.to_string_lossy(), vec![], vec![], vec![]);
        k.root = rk.clone();
        k.windows = format!(r"{rk}\windows");
        k.program_files = vec![format!(r"{rk}\program files")];
        k.program_data = format!(r"{rk}\programdata");
        k.users = format!(r"{rk}\users");
        let cache = (root.join(r"Users\me\AppData\Local\Foo\Cache").to_string_lossy().into_owned(), 30u64);
        let used = 900u64;

        // 已算好程序占用：Foo 安装 200 + 数据 20 + 10
        let (s, est) = segments(&r, used, Some(230), &[cache.clone()], &k);
        assert!(!est);
        let get = |s: &Vec<Segment>, key: &str| s.iter().find(|x| x.key == key).unwrap().bytes;
        assert_eq!(get(&s, "program"), 230);
        assert_eq!(get(&s, "user"), 100);
        assert_eq!(get(&s, "cleanable"), 30);
        assert_eq!(get(&s, "other"), 70);
        assert_eq!(s.iter().map(|x| x.bytes).sum::<u64>(), used);
        assert_eq!(get(&s, "system"), 900 - 430);

        // 还没算：用 Program Files + ProgramData 估算
        let (s, est) = segments(&r, used, None, &[cache], &k);
        assert!(est);
        assert_eq!(get(&s, "program"), 220);
        assert_eq!(s.iter().map(|x| x.bytes).sum::<u64>(), used);
        fs::remove_dir_all(&root).unwrap();
    }
}
