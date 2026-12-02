//! 纯文本解析函数，不碰系统，方便单元测试。

use std::path::{Path, PathBuf};

/// 注册表 InstallDate 一般是 "YYYYMMDD"，转成 "YYYY-MM-DD"；格式不对返回 None。
pub fn parse_install_date(s: &str) -> Option<String> {
    let s = s.trim();
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (&s[0..4], &s[4..6], &s[6..8]);
    let (yi, mi, di): (u32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1990..=2100).contains(&yi) || !(1..=12).contains(&mi) || !(1..=31).contains(&di) {
        return None;
    }
    Some(format!("{y}-{m}-{d}"))
}

/// 展开 %VAR% 形式的环境变量；找不到的变量原样保留。
pub fn expand_env(s: &str) -> String {
    expand_env_with(s, |k| std::env::var(k).ok())
}

pub fn expand_env_with(s: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match lookup(name) {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// 拆分 DisplayIcon："C:\a\b.exe",0 / C:\a\b.exe,-101 / C:\a\b.ico
pub fn parse_icon_spec(s: &str) -> Option<(PathBuf, i32)> {
    let s = expand_env(s.trim());
    if s.is_empty() {
        return None;
    }
    let (path, index) = match s.rfind(',') {
        Some(i) if s[i + 1..].trim().parse::<i32>().is_ok() => {
            (s[..i].to_string(), s[i + 1..].trim().parse::<i32>().unwrap())
        }
        _ => (s.clone(), 0),
    };
    let path = path.trim().trim_matches('"').trim();
    if path.is_empty() {
        return None;
    }
    Some((PathBuf::from(path), index))
}

/// 从命令行里取出可执行文件路径：支持带引号、不带引号含空格（取到 .exe 为止）。
pub fn exe_from_command(cmd: &str) -> Option<PathBuf> {
    let cmd = expand_env(cmd.trim());
    if let Some(rest) = cmd.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(PathBuf::from(&rest[..end]));
    }
    let lower = cmd.to_ascii_lowercase();
    if let Some(i) = lower.find(".exe") {
        return Some(PathBuf::from(&cmd[..i + 4]));
    }
    cmd.split_whitespace().next().map(PathBuf::from)
}

/// 这个可执行文件是不是 Windows 自带的（msiexec、rundll32 等），不能用来推测安装位置。
pub fn is_windows_path(p: &Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase();
    let windir = std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".into())
        .to_ascii_lowercase();
    s.starts_with(&windir) || !s.contains('\\')
}

/// 这些位置放的是安装包缓存，不是程序本体
pub fn is_cache_path(p: &Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase();
    s.contains(r"\package cache\")
        || s.contains(r"\installshield installation information\")
        || s.contains(r"\appdata\local\temp\")
        || s.contains(r"\windows\installer\")
}

/// 推测安装目录：取命令中 exe 所在的文件夹，排除系统目录和安装包缓存。
pub fn guess_dir_from_exe(exe: &Path) -> Option<PathBuf> {
    if is_windows_path(exe) || is_cache_path(exe) {
        return None;
    }
    let dir = exe.parent()?;
    // 卸载程序有时放在子目录 "uninstall" / "_uninst" 里
    let name = dir.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name.contains("uninst") {
        return dir.parent().map(Path::to_path_buf);
    }
    Some(dir.to_path_buf())
}

/// 运行库、驱动、SDK 一类归到「系统组件」
pub fn is_system_like(name: &str) -> bool {
    const PATTERNS: &[&str] = &[
        "microsoft visual c++",
        "microsoft .net",
        ".net runtime",
        ".net framework",
        "windows desktop runtime",
        "asp.net core",
        "microsoft asp.net",
        "windows software development kit",
        "windows sdk",
        "webview2 runtime",
        "update health tools",
        "windows driver package",
        "microsoft gameinput",
        "directx",
        "vs_",
        "windows app runtime",
        "winappruntime",
        "windows pc health check",
    ];
    let n = name.to_ascii_lowercase();
    PATTERNS.iter().any(|p| n.contains(p))
}

/// 补丁和更新包不当作独立程序
pub fn is_update_release(release_type: Option<&str>) -> bool {
    matches!(
        release_type.map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("update" | "hotfix" | "security update" | "service pack")
    )
}

/// UserAssist 的值名是 ROT13 编码的
pub fn rot13(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
            _ => c,
        })
        .collect()
}

/// FILETIME（1601 年起的 100 纳秒）转 Unix 毫秒
pub fn filetime_to_unix_ms(ft: u64) -> Option<i64> {
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    if ft <= EPOCH_DIFF {
        return None;
    }
    Some(((ft - EPOCH_DIFF) / 10_000) as i64)
}

/// UserAssist 的数据（Win7 及以后，72 字节），最近运行时间在偏移 60
pub fn userassist_last_run(data: &[u8]) -> Option<i64> {
    if data.len() < 68 {
        return None;
    }
    let ft = u64::from_le_bytes(data[60..68].try_into().ok()?);
    if ft == 0 {
        return None;
    }
    filetime_to_unix_ms(ft)
}

/// Prefetch 文件名 "CHROME.EXE-1A2B3C4D.pf" → "CHROME.EXE"
pub fn prefetch_exe_name(file: &str) -> Option<String> {
    let stem = file.strip_suffix(".pf").or_else(|| file.strip_suffix(".PF"))?;
    let (exe, hash) = stem.rsplit_once('-')?;
    if hash.len() != 8 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(exe.to_ascii_uppercase())
}

/// 卸载程序本身不能代表「用过这个软件」
pub fn is_uninstaller_name(exe: &str) -> bool {
    let n = exe.to_ascii_lowercase();
    n.starts_with("unins") || n.starts_with("uninst") || n == "au_.exe"
}

/// 天数 → 公历日期（Howard Hinnant 算法），用于把注册表键的写入时间转成日期
pub fn unix_days_to_ymd(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn unix_ms_to_date(ms: i64) -> String {
    let (y, m, d) = unix_days_to_ymd(ms.div_euclid(86_400_000));
    format!("{y:04}-{m:02}-{d:02}")
}

/// 解码 file:/// URI 里的 %XX
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("x"), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// "file:///C:/Program%20Files/x.png" → "C:\Program Files\x.png"
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file:///").or_else(|| uri.strip_prefix("FILE:///"))?;
    Some(PathBuf::from(percent_decode(rest).replace('/', "\\")))
}

/// 商店应用的 Logo 往往写成 "StoreLogo.png"，实际文件是 "StoreLogo.scale-100.png" 等。
/// 从候选文件名中挑一个：优先 scale-100，其次 targetsize-48/32，再其次任意匹配。
pub fn pick_scaled_asset<'a>(wanted: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let wanted = wanted.to_ascii_lowercase();
    let (stem, ext) = wanted.rsplit_once('.')?;
    let prefix = format!("{stem}.");
    let suffix = format!(".{ext}");
    let matches: Vec<&str> = candidates
        .iter()
        .copied()
        .filter(|c| {
            let l = c.to_ascii_lowercase();
            l == wanted || (l.starts_with(&prefix) && l.ends_with(&suffix))
        })
        .collect();
    const PREF: &[&str] = &["scale-100", "targetsize-48", "targetsize-32", "scale-125", "scale-150", "scale-200"];
    for p in PREF {
        if let Some(m) = matches.iter().find(|c| {
            let l = c.to_ascii_lowercase();
            l.contains(p) && !l.contains("contrast")
        }) {
            return Some(m);
        }
    }
    matches
        .iter()
        .find(|c| !c.to_ascii_lowercase().contains("contrast"))
        .or(matches.first())
        .copied()
}

/// 只保留字母和数字，转小写："Node.js (LTS)" → "nodejslts"
fn alnum(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// 程序没有登记图标时，从安装目录里的文件（相对路径，至多两层）挑一个能代表它的。
/// 名字对得上的 exe 最好，其次名字对得上的 .ico、目录里唯一的普通 exe、通用名的 .ico，
/// 最后才是根目录的 Update.exe（Squirrel 安装的程序，例如聊天软件，它带的就是程序图标）。
/// 卸载器、更新器、崩溃上报等不选。
pub fn pick_main_exe<'a>(name: &str, files: &[&'a str]) -> Option<&'a str> {
    let whole = alnum(name);
    let tokens: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .map(alnum)
        .filter(|t| t.chars().count() >= 3)
        .collect();
    let named = |stem: &str| -> u32 {
        let s = alnum(stem);
        if s.chars().count() < 2 {
            0
        } else if s == whole {
            4
        } else if tokens.iter().any(|t| *t == s) {
            3
        } else if s.chars().count() >= 4 && (whole.starts_with(&s) || s.starts_with(&whole)) {
            2
        } else {
            0
        }
    };
    let plain_exes: Vec<&&str> = files
        .iter()
        .filter(|f| {
            let leaf = f.rsplit('\\').next().unwrap_or(f).to_ascii_lowercase();
            leaf.ends_with(".exe") && !is_background_exe(&leaf)
        })
        .collect();
    let mut best: Option<(u32, usize, &'a str)> = None;
    for &f in files {
        let leaf = f.rsplit('\\').next().unwrap_or(f);
        let lower = leaf.to_ascii_lowercase();
        let depth = f.matches('\\').count();
        let Some((stem, ext)) = lower.rsplit_once('.') else { continue };
        let score = match ext {
            "exe" if is_background_exe(&lower) => {
                if lower == "update.exe" && depth == 0 { 1 } else { 0 }
            }
            "exe" => match named(stem) {
                0 if plain_exes.len() == 1 => 3,
                0 => 0,
                n => n * 2 + 2, // 6..10：名字对上的 exe 比任何 .ico 都优先
            },
            "ico" => match named(stem) {
                0 if matches!(stem, "app" | "icon" | "main" | "logo") => 2,
                0 => 0,
                n => n + 1, // 3..5
            },
            _ => 0,
        };
        if score == 0 {
            continue;
        }
        // 分数高的优先；同分时层级浅的优先
        if best.is_none_or(|(s, d, _)| score > s || (score == s && depth < d)) {
            best = Some((score, depth, f));
        }
    }
    best.map(|(_, _, f)| f)
}

/// 后台常驻或自动运行的 exe（更新器、崩溃上报、服务），不能代表用户用过
pub fn is_background_exe(exe: &str) -> bool {
    const WORDS: &[&str] = &[
        "update", "crash", "report", "helper", "service", "svc", "elevat", "setup", "install",
        "unins", "notif", "broker", "maintenance", "telemetry", "launcher_bg",
    ];
    let n = exe.to_ascii_lowercase();
    is_uninstaller_name(&n) || WORDS.iter().any(|w| n.contains(w))
}

/// UserAssist 里的路径常以已知文件夹 GUID 开头，换成真实路径
pub fn expand_known_folder(path: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    const MAP: &[(&str, &str)] = &[
        ("{6D809377-6AF0-444B-8957-A3773F02200E}", "ProgramW6432"),
        ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", "ProgramFiles(x86)"),
        ("{F38BF404-1D43-42F2-9305-67DE0B28FC23}", "SystemRoot"),
        ("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}", "__System32"),
        ("{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}", "__SysWOW64"),
    ];
    for (guid, var) in MAP {
        if path.len() >= guid.len() && path[..guid.len()].eq_ignore_ascii_case(guid) {
            let base = match *var {
                "__System32" => lookup("SystemRoot").map(|r| format!(r"{r}\System32")),
                "__SysWOW64" => lookup("SystemRoot").map(|r| format!(r"{r}\SysWOW64")),
                v => lookup(v),
            };
            if let Some(b) = base {
                return format!("{b}{}", &path[guid.len()..]);
            }
        }
    }
    path.to_string()
}

/// 路径 p 是否在目录 dir 之下（不区分大小写）
pub fn path_under(p: &str, dir: &str) -> bool {
    let p = p.to_ascii_lowercase().replace('/', "\\");
    let mut d = dir.to_ascii_lowercase().replace('/', "\\");
    if !d.ends_with('\\') {
        d.push('\\');
    }
    p.starts_with(&d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_exe() {
        // Squirrel：真正的程序在版本子目录里，根目录只有 Update.exe
        let chat = ["Update.exe", "app.ico", r"app-1.0.9000\Chatly.exe", r"app-1.0.9000\squirrel.exe"];
        assert_eq!(pick_main_exe("Chatly", &chat), Some(r"app-1.0.9000\Chatly.exe"));
        // 只有 Update.exe 时退而求其次（app.ico 更好）
        assert_eq!(pick_main_exe("Chatly", &["Update.exe", "app.ico"]), Some("app.ico"));
        assert_eq!(pick_main_exe("Chatly", &["Update.exe"]), Some("Update.exe"));
        // 名字里的某个词对上
        let node = [r"node-v20.11.0-win-x64\node.exe", r"node-v20.11.0-win-x64\npm.cmd"];
        assert_eq!(pick_main_exe("Node.js (LTS)", &node), Some(r"node-v20.11.0-win-x64\node.exe"));
        assert_eq!(pick_main_exe("Acme Code", &["acme.exe"]), Some("acme.exe"));
        assert_eq!(pick_main_exe("uv", &["uv.exe", "uvx.exe", "uvw.exe"]), Some("uv.exe"));
        // 卸载器、更新器不算；唯一的普通 exe 可以用
        assert_eq!(pick_main_exe("FooMgr 3.1.0-build9", &["unins000.exe", "FooMgr.exe"]), Some("FooMgr.exe"));
        assert_eq!(pick_main_exe("Foo Suite", &["unins000.exe", "crashpad_handler.exe", "bar.exe"]), Some("bar.exe"));
        assert_eq!(pick_main_exe("Foo", &["unins000.exe", "updater.exe"]), None);
        // 多个不相干的 exe：不乱猜
        assert_eq!(pick_main_exe("Foo", &["a.exe", "b.exe"]), None);
        // 同分时取层级浅的
        assert_eq!(pick_main_exe("Foo", &[r"bin\foo.exe", "foo.exe"]), Some("foo.exe"));
    }

    #[test]
    fn install_date() {
        assert_eq!(parse_install_date("20240315").as_deref(), Some("2024-03-15"));
        assert_eq!(parse_install_date(" 20240315 ").as_deref(), Some("2024-03-15"));
        assert_eq!(parse_install_date("2024-03-15"), None);
        assert_eq!(parse_install_date("20241399"), None);
        assert_eq!(parse_install_date(""), None);
        assert_eq!(parse_install_date("19000101"), None);
    }

    #[test]
    fn env_expansion() {
        let look = |k: &str| (k == "ProgramFiles").then(|| r"C:\Program Files".to_string());
        assert_eq!(expand_env_with(r"%ProgramFiles%\7-Zip", look), r"C:\Program Files\7-Zip");
        assert_eq!(expand_env_with(r"%Nope%\x", look), r"%Nope%\x");
        assert_eq!(expand_env_with("100%", look), "100%");
        assert_eq!(expand_env_with("a%%b", look), "a%%b");
    }

    #[test]
    fn icon_spec() {
        assert_eq!(
            parse_icon_spec(r#""C:\Program Files\App\app.exe",0"#),
            Some((PathBuf::from(r"C:\Program Files\App\app.exe"), 0))
        );
        assert_eq!(
            parse_icon_spec(r"C:\App\app.exe,-101"),
            Some((PathBuf::from(r"C:\App\app.exe"), -101))
        );
        assert_eq!(parse_icon_spec(r"C:\App\app.ico"), Some((PathBuf::from(r"C:\App\app.ico"), 0)));
        // 路径里本身带逗号、后面不是数字
        assert_eq!(
            parse_icon_spec(r"C:\A,B\app.exe"),
            Some((PathBuf::from(r"C:\A,B\app.exe"), 0))
        );
        assert_eq!(parse_icon_spec("  "), None);
    }

    #[test]
    fn exe_extraction() {
        assert_eq!(
            exe_from_command(r#""C:\Program Files\App\unins000.exe" /SILENT"#),
            Some(PathBuf::from(r"C:\Program Files\App\unins000.exe"))
        );
        assert_eq!(
            exe_from_command(r"C:\Program Files\App\uninstall.exe /S"),
            Some(PathBuf::from(r"C:\Program Files\App\uninstall.exe"))
        );
        assert_eq!(
            exe_from_command("MsiExec.exe /X{1234}"),
            Some(PathBuf::from("MsiExec.exe"))
        );
    }

    #[test]
    fn dir_guessing() {
        assert_eq!(
            guess_dir_from_exe(Path::new(r"D:\Apps\Foo\unins000.exe")),
            Some(PathBuf::from(r"D:\Apps\Foo"))
        );
        assert_eq!(
            guess_dir_from_exe(Path::new(r"D:\Apps\Foo\Uninstall\uninst.exe")),
            Some(PathBuf::from(r"D:\Apps\Foo"))
        );
        assert_eq!(guess_dir_from_exe(Path::new("MsiExec.exe")), None);
        assert_eq!(
            guess_dir_from_exe(Path::new(r"C:\ProgramData\Package Cache\{x}\setup.exe")),
            None
        );
    }

    #[test]
    fn system_like() {
        assert!(is_system_like("Microsoft Visual C++ 2015-2022 Redistributable (x64)"));
        assert!(is_system_like("Microsoft .NET Runtime - 8.0.10 (x64)"));
        assert!(!is_system_like("Visual Studio Code"));
        assert!(!is_system_like("7-Zip 24.08"));
    }

    #[test]
    fn rot13_roundtrip() {
        assert_eq!(rot13("P:\\Hfref\\nqzva.rkr"), "C:\\Users\\admin.exe");
        assert_eq!(rot13(&rot13("Hello, World!")), "Hello, World!");
    }

    #[test]
    fn userassist_parse() {
        let mut data = vec![0u8; 72];
        // 2024-01-01T00:00:00Z = 133485408000000000
        data[60..68].copy_from_slice(&133_485_408_000_000_000u64.to_le_bytes());
        assert_eq!(userassist_last_run(&data), Some(1_704_067_200_000));
        assert_eq!(userassist_last_run(&[0u8; 72]), None);
        assert_eq!(userassist_last_run(&[0u8; 16]), None);
    }

    #[test]
    fn prefetch_name() {
        assert_eq!(prefetch_exe_name("CHROME.EXE-1A2B3C4D.pf").as_deref(), Some("CHROME.EXE"));
        assert_eq!(prefetch_exe_name("MY-APP.EXE-0000ABCD.pf").as_deref(), Some("MY-APP.EXE"));
        assert_eq!(prefetch_exe_name("Layout.ini"), None);
        assert_eq!(prefetch_exe_name("NOHASH.pf"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(unix_ms_to_date(0), "1970-01-01");
        assert_eq!(unix_ms_to_date(1_704_067_200_000), "2024-01-01");
        assert_eq!(unix_ms_to_date(951_782_400_000), "2000-02-29");
    }

    #[test]
    fn uri_and_assets() {
        assert_eq!(
            file_uri_to_path("file:///C:/Program%20Files/WindowsApps/a/Assets/Logo.png"),
            Some(PathBuf::from(r"C:\Program Files\WindowsApps\a\Assets\Logo.png"))
        );
        assert_eq!(file_uri_to_path("ms-appx:///x.png"), None);
        assert_eq!(percent_decode("a%2"), "a%2");
        let c = [
            "StoreLogo.scale-200.png",
            "StoreLogo.scale-100_contrast-black.png",
            "StoreLogo.scale-100.png",
            "Other.png",
        ];
        assert_eq!(pick_scaled_asset("StoreLogo.png", &c), Some("StoreLogo.scale-100.png"));
        assert_eq!(pick_scaled_asset("StoreLogo.png", &["StoreLogo.scale-200.png"]), Some("StoreLogo.scale-200.png"));
        assert_eq!(pick_scaled_asset("StoreLogo.png", &["Other.png"]), None);
    }

    #[test]
    fn background_and_paths() {
        assert!(is_background_exe("GoogleUpdate.exe"));
        assert!(is_background_exe("unins000.exe"));
        assert!(!is_background_exe("chrome.exe"));
        let look = |k: &str| match k {
            "ProgramW6432" => Some(r"C:\Program Files".to_string()),
            "SystemRoot" => Some(r"C:\Windows".to_string()),
            _ => None,
        };
        assert_eq!(
            expand_known_folder(r"{6D809377-6AF0-444B-8957-A3773F02200E}\7-Zip\7zFM.exe", look),
            r"C:\Program Files\7-Zip\7zFM.exe"
        );
        assert_eq!(
            expand_known_folder(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe", look),
            r"C:\Windows\System32\cmd.exe"
        );
        assert_eq!(expand_known_folder(r"D:\x\y.exe", look), r"D:\x\y.exe");
        assert!(path_under(r"C:\Program Files\7-Zip\7zFM.exe", r"c:\program files\7-zip"));
        assert!(!path_under(r"C:\Program Files\7-Zip2\a.exe", r"C:\Program Files\7-Zip"));
    }
}
