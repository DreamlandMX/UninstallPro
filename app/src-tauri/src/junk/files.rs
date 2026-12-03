//! 文件类垃圾：系统临时文件、更新缓存、错误报告、缩略图缓存，以及「使用痕迹」里的最近文件和跳转列表。
//!
//! 这些位置大多在 Windows 目录或受保护目录下，普通清理的 `guard::check_path` 会拦。
//! 这里用一份很窄的白名单代替：只有下面列出的文件夹「里面」的东西、以及列出的单个文件可以删，
//! 白名单每次删除前都按环境变量重新算，不信任扫描时传过来的路径。

use crate::i18n::tr;
use crate::footprint::caches::is_link;
use crate::leftovers::orphan_files;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

/// 临时文件夹里只删 24 小时内没动过的东西，免得删掉正在安装、正在下载的文件
pub const MIN_AGE: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaId {
    UserTemp,
    WinTemp,
    UpdateCache,
    ErrorReports,
    CrashDumps,
    Thumbnails,
    RecentFiles,
    JumpLists,
}

#[derive(Clone, Debug)]
pub struct Area {
    pub id: AreaId,
    pub label: &'static str,
    pub reason: &'static str,
    /// 只删这些文件夹里面的东西，文件夹本身留着
    pub dirs: Vec<PathBuf>,
    /// 单独列出的文件（整个删）
    pub files: Vec<PathBuf>,
    /// 只删多久没动过的（None = 不限）
    pub min_age: Option<Duration>,
    /// 只删这些扩展名的文件（小写，不带点；空 = 不限）
    pub only_ext: &'static [&'static str],
    /// 只看第一层的文件，不碰子文件夹（最近文件夹里还有跳转列表的子文件夹）
    pub files_only: bool,
}

/// 各个位置。测试时用假的根目录构造。
#[derive(Clone, Debug)]
pub struct Roots {
    pub user_temp: Option<PathBuf>,
    pub windows: Option<PathBuf>,
    pub program_data: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub app_data: Option<PathBuf>,
}

impl Roots {
    pub fn real() -> Roots {
        let env = |v: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute());
        Roots {
            user_temp: Some(std::env::temp_dir()).filter(|p| p.is_absolute()),
            windows: env("SystemRoot"),
            program_data: env("ProgramData"),
            local_app_data: env("LOCALAPPDATA"),
            app_data: env("APPDATA"),
        }
    }
}

pub fn areas(r: &Roots) -> Vec<Area> {
    let mut v = Vec::new();
    let mut add = |id, label, reason, dirs: Vec<PathBuf>, files: Vec<PathBuf>, min_age, only_ext, files_only| {
        if !dirs.is_empty() || !files.is_empty() {
            v.push(Area { id, label, reason, dirs, files, min_age, only_ext, files_only });
        }
    };
    let opt = |p: &Option<PathBuf>, rel: &str| p.as_ref().map(|b| b.join(rel));
    let some = |xs: Vec<Option<PathBuf>>| xs.into_iter().flatten().collect::<Vec<_>>();

    add(
        AreaId::UserTemp, tr("用户临时文件", "User temp files"),
        tr("软件安装、解压、运行时临时放的文件，用完常常忘了删。只删 24 小时以前的。", "Files software leaves behind while installing, unpacking or running. Only files older than 24 hours are deleted."),
        some(vec![r.user_temp.clone()]), vec![], Some(MIN_AGE), &[], false,
    );
    add(
        AreaId::WinTemp, tr("Windows 临时文件", "Windows temp files"),
        tr("系统和以管理员身份运行的程序留下的临时文件。只删 24 小时以前的。", "Temporary files left by Windows and programs run as admin. Only files older than 24 hours are deleted."),
        some(vec![opt(&r.windows, "Temp")]), vec![], Some(MIN_AGE), &[], false,
    );
    add(
        AreaId::UpdateCache, tr("Windows 更新下载缓存", "Windows Update download cache"),
        tr("Windows 更新下载的安装包，装完后就用不上了；如果还需要，Windows 会重新下载。只删 24 小时以前的。", "Packages downloaded by Windows Update, unneeded once installed; Windows downloads them again if needed. Only files older than 24 hours are deleted."),
        some(vec![opt(&r.windows, r"SoftwareDistribution\Download")]), vec![], Some(MIN_AGE), &[], false,
    );
    add(
        AreaId::ErrorReports, tr("错误报告", "Error reports"),
        tr("程序崩溃时 Windows 生成的错误报告，发给微软之后就没用了。", "Reports Windows creates when programs crash; useless once sent to Microsoft."),
        some(vec![
            opt(&r.program_data, r"Microsoft\Windows\WER\ReportArchive"),
            opt(&r.program_data, r"Microsoft\Windows\WER\ReportQueue"),
            opt(&r.local_app_data, r"Microsoft\Windows\WER\ReportArchive"),
            opt(&r.local_app_data, r"Microsoft\Windows\WER\ReportQueue"),
        ]),
        vec![], None, &[], false,
    );
    add(
        AreaId::CrashDumps, tr("系统崩溃转储", "System crash dumps"),
        tr("蓝屏时保存的内存转储，只在排查蓝屏原因时有用，往往很大。", "Memory dumps saved on a blue screen; only useful for diagnosing it, and often large."),
        some(vec![opt(&r.windows, "Minidump")]),
        some(vec![opt(&r.windows, "MEMORY.DMP")]),
        None, &[], false,
    );
    // 缩略图缓存是一组 thumbcache_*.db 文件，扫描时列出来
    let thumbs = opt(&r.local_app_data, r"Microsoft\Windows\Explorer")
        .map(|d| {
            std::fs::read_dir(&d)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .filter(|p| is_thumbcache(p))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default();
    add(
        AreaId::Thumbnails, tr("缩略图缓存", "Thumbnail cache"),
        tr("资源管理器为图片、视频预先生成的小图。删掉后打开文件夹时会重新生成，第一次会稍慢。", "Small previews File Explorer makes for images and videos. They're rebuilt when you open a folder, a bit slower the first time."),
        vec![], thumbs, None, &[], false,
    );
    add(
        AreaId::RecentFiles, tr("最近打开的文件列表", "Recent files list"),
        tr("资源管理器「快速访问」和开始菜单里「最近使用」的记录（只是快捷方式，不会删到文件本身）。", "Recent items in File Explorer Quick access and the Start menu (shortcuts only; the files themselves aren't deleted)."),
        some(vec![opt(&r.app_data, r"Microsoft\Windows\Recent")]), vec![], None, &["lnk"], true,
    );
    add(
        AreaId::JumpLists, tr("任务栏跳转列表", "Taskbar jump lists"),
        tr("右键任务栏图标时显示的最近打开记录。", "Recent items shown when you right-click a taskbar icon."),
        some(vec![
            opt(&r.app_data, r"Microsoft\Windows\Recent\AutomaticDestinations"),
            opt(&r.app_data, r"Microsoft\Windows\Recent\CustomDestinations"),
        ]),
        vec![], None, &[], true,
    );
    v
}

fn is_thumbcache(p: &Path) -> bool {
    let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    n.starts_with("thumbcache_") && n.ends_with(".db")
}

fn ext_ok(p: &Path, only: &[&str]) -> bool {
    only.is_empty()
        || p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| only.contains(&e.as_str()))
}

/// 一个位置里现在可以删的东西：(路径, 字节数)。链接、太新的、类型不对的跳过。
pub fn entries(a: &Area, now: SystemTime) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    for d in &a.dirs {
        if is_link(d) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            if is_link(&p) || (a.files_only && m.is_dir()) || (!m.is_dir() && !ext_ok(&p, a.only_ext)) {
                continue;
            }
            let (bytes, newest) = if m.is_dir() { orphan_files::measure(&p) } else { (m.len(), m.modified().ok()) };
            if let Some(age) = a.min_age {
                let t = newest.or_else(|| m.modified().ok());
                let old = t.and_then(|t| now.duration_since(t).ok()).is_some_and(|d| d >= age);
                if !old {
                    continue;
                }
            }
            out.push((p, bytes));
        }
    }
    for f in &a.files {
        if let Ok(m) = std::fs::symlink_metadata(f) {
            if m.is_file() && !is_link(f) {
                out.push((f.clone(), m.len()));
            }
        }
    }
    out.sort();
    out
}

fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

/// 白名单检查：p 必须是某个位置「里面」的东西（不是位置本身），或者正好是列出的单个文件；
/// 路径里不能有 `..`，从位置往下每一级都不能是链接（不跟进链接删到别处）。
pub fn check(p: &Path, areas: &[Area]) -> Result<(), String> {
    if !p.is_absolute() || p.to_string_lossy().starts_with(r"\\") {
        return Err(tr("不是本机的完整路径", "Not a full local path").into());
    }
    if p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return Err(tr("路径里有 ..", "Path contains ..").into());
    }
    let k = key(p);
    for a in areas {
        if a.files.iter().any(|f| key(f) == k) {
            return if is_link(p) { Err(tr("是符号链接", "Is a symbolic link").into()) } else { Ok(()) };
        }
        for d in &a.dirs {
            let dk = key(d);
            if !k.starts_with(&(dk.clone() + "\\")) {
                continue;
            }
            if is_link(d) {
                return Err(tr("垃圾文件夹本身是链接", "The junk folder itself is a link").into());
            }
            let rel = &p.to_string_lossy()[d.to_string_lossy().trim_end_matches(['\\', '/']).len() + 1..];
            let parts: Vec<&str> = rel.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
            if parts.is_empty() {
                continue;
            }
            // 只看第一层文件的位置，不允许删更深的东西
            if a.files_only && parts.len() != 1 {
                continue;
            }
            let mut cur = d.clone();
            for part in &parts[..parts.len() - 1] {
                cur.push(part);
                if is_link(&cur) {
                    return Err(tr("路径里有符号链接或目录联接", "Path contains a symbolic link or junction").into());
                }
            }
            return Ok(());
        }
    }
    Err(tr("不在垃圾清理允许的位置里", "Not in a location junk cleanup may touch").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("up-junk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn fake_roots(base: &Path) -> Roots {
        for d in ["Temp", r"Win\Temp", r"Win\SoftwareDistribution\Download", r"Win\Minidump", r"Local\Microsoft\Windows\Explorer", r"Roaming\Microsoft\Windows\Recent\AutomaticDestinations"] {
            fs::create_dir_all(base.join(d)).unwrap();
        }
        Roots {
            user_temp: Some(base.join("Temp")),
            windows: Some(base.join("Win")),
            program_data: Some(base.join("PD")),
            local_app_data: Some(base.join("Local")),
            app_data: Some(base.join("Roaming")),
        }
    }

    fn set_old(p: &Path) {
        let t = SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
        fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn age_rule_and_types() {
        let base = tmp("age");
        let r = fake_roots(&base);
        let t = base.join("Temp");
        fs::write(t.join("old.tmp"), b"12345").unwrap();
        set_old(&t.join("old.tmp"));
        fs::write(t.join("new.tmp"), b"x").unwrap();
        // 文件夹按里面最新的文件算：有一个新文件就整个不删
        fs::create_dir_all(t.join("mixed")).unwrap();
        fs::write(t.join("mixed").join("a"), b"a").unwrap();
        set_old(&t.join("mixed").join("a"));
        fs::write(t.join("mixed").join("b"), b"b").unwrap();
        fs::create_dir_all(t.join("olddir")).unwrap();
        fs::write(t.join("olddir").join("a"), b"aaa").unwrap();
        set_old(&t.join("olddir").join("a"));

        let a = areas(&r);
        let user = a.iter().find(|x| x.id == AreaId::UserTemp).unwrap();
        let got: Vec<String> = entries(user, SystemTime::now())
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(got, vec!["old.tmp", "olddir"]);

        // 最近文件夹：只要第一层的 .lnk，子文件夹和别的类型不要
        let rec = base.join(r"Roaming\Microsoft\Windows\Recent");
        fs::write(rec.join("doc.lnk"), b"l").unwrap();
        fs::write(rec.join("desktop.ini"), b"i").unwrap();
        let recent = a.iter().find(|x| x.id == AreaId::RecentFiles).unwrap();
        let got: Vec<PathBuf> = entries(recent, SystemTime::now()).into_iter().map(|x| x.0).collect();
        assert_eq!(got, vec![rec.join("doc.lnk")]);

        // 缩略图缓存按文件名挑
        let ex = base.join(r"Local\Microsoft\Windows\Explorer");
        fs::write(ex.join("thumbcache_256.db"), b"t").unwrap();
        fs::write(ex.join("iconcache_16.db"), b"i").unwrap();
        let a = areas(&r);
        let th = a.iter().find(|x| x.id == AreaId::Thumbnails).unwrap();
        assert_eq!(th.files, vec![ex.join("thumbcache_256.db")]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn allowlist() {
        let base = tmp("allow");
        let r = fake_roots(&base);
        let a = areas(&r);
        let win = base.join("Win");
        // 位置里面的东西可以
        assert!(check(&win.join(r"Temp\x.tmp"), &a).is_ok());
        assert!(check(&win.join(r"SoftwareDistribution\Download\abc\f.cab"), &a).is_ok());
        assert!(check(&win.join("MEMORY.DMP"), &a).is_ok());
        // 位置本身、上级、旁边的文件夹都不行
        assert!(check(&win.join("Temp"), &a).is_err());
        assert!(check(&win, &a).is_err());
        assert!(check(&win.join(r"SoftwareDistribution\DataStore\x"), &a).is_err());
        assert!(check(&win.join(r"System32\x.dll"), &a).is_err());
        assert!(check(Path::new(r"C:\Windows\System32\kernel32.dll"), &a).is_err());
        assert!(check(&win.join(r"Temp\..\System32\x.dll"), &a).is_err());
        // 只看第一层的位置不允许删更深的东西
        let rec = base.join(r"Roaming\Microsoft\Windows\Recent");
        assert!(check(&rec.join("a.lnk"), &a).is_ok());
        assert!(check(&rec.join(r"AutomaticDestinations\x.automaticDestinations-ms"), &a).is_ok());
        assert!(check(&rec.join(r"AutomaticDestinations\sub\x"), &a).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn links_not_followed() {
        let base = tmp("link");
        let r = fake_roots(&base);
        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep.txt"), b"keep").unwrap();
        set_old(&outside.join("keep.txt"));
        let j = base.join(r"Temp\jn");
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&j)
            .arg(&outside)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("建不了目录联接，跳过");
            return;
        }
        let a = areas(&r);
        let user = a.iter().find(|x| x.id == AreaId::UserTemp).unwrap();
        assert!(entries(user, SystemTime::now()).is_empty(), "联接不应列出");
        assert!(check(&j.join("keep.txt"), &a).is_err(), "不能穿过联接删除");
        fs::remove_dir(&j).unwrap();
        let _ = fs::remove_dir_all(&base);
    }
}
