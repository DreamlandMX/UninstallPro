//! 注册表里写的文件路径是不是真的不存在。拿不准的一律算「不确定」，不报告。

use crate::inventory::parse::path_under;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathState {
    Exists,
    /// 本机固定磁盘上，确实不存在
    Missing,
    /// 不存在，但在 Windows 目录下（32/64 位重定向常造成假的「不存在」）
    MissingSystem,
    /// 拿不准：U 盘 / 网络盘、没展开的变量、相对路径、读不了
    Unknown,
}

pub trait Probe {
    /// Some(true) 存在，Some(false) 不存在，None 读不了
    fn exists(&self, p: &str) -> Option<bool>;
    fn fixed_drive(&self, letter: char) -> bool;
    fn windows_dir(&self) -> String;
}

/// `wow`：路径来自 32 位视图（WOW6432Node），其中的 System32 实际是 SysWOW64
pub fn classify(path: &str, wow: bool, fs: &dyn Probe) -> PathState {
    let p = path.trim().trim_matches('"').trim_end_matches('\\');
    if p.contains(['%', ';', '|', '*', '?', '"', '<', '>', '\r', '\n']) {
        return PathState::Unknown;
    }
    let b = p.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || !(b[2] == b'\\' || b[2] == b'/') {
        return PathState::Unknown;
    }
    if !fs.fixed_drive(b[0].to_ascii_uppercase() as char) {
        return PathState::Unknown;
    }
    let win = fs.windows_dir();
    let under_win = path_under(p, &win);
    let mut real = p.to_string();
    let sys32 = format!(r"{win}\System32");
    if wow && path_under(p, &sys32) {
        real = format!(r"{win}\SysWOW64{}", &p[sys32.len()..]);
    }
    let leaf = real.rsplit(['\\', '/']).next().unwrap_or("");
    if leaf.contains(',') {
        return PathState::Unknown; // 「dll,入口」这类写法
    }
    // 不带扩展名时 Windows 会补上 .exe（如 system32\perfmon）
    if !leaf.contains('.') && fs.exists(&format!("{real}.exe")) == Some(true) {
        return PathState::Exists;
    }
    match fs.exists(&real) {
        Some(true) => PathState::Exists,
        Some(false) if under_win => PathState::MissingSystem,
        Some(false) => PathState::Missing,
        None => PathState::Unknown,
    }
}

/// 真实文件系统
pub struct RealFs {
    win: String,
    drives: Mutex<HashMap<char, bool>>,
}

impl RealFs {
    pub fn new() -> RealFs {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        RealFs { win: win.trim_end_matches('\\').to_string(), drives: Mutex::new(HashMap::new()) }
    }
}

impl Probe for RealFs {
    fn exists(&self, p: &str) -> Option<bool> {
        match std::fs::symlink_metadata(p) {
            Ok(_) => Some(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
            Err(_) => None,
        }
    }

    fn fixed_drive(&self, letter: char) -> bool {
        *self.drives.lock().unwrap().entry(letter).or_insert_with(|| {
            use windows::Win32::Storage::FileSystem::GetDriveTypeW;
            // DRIVE_FIXED = 3
            unsafe { GetDriveTypeW(&windows::core::HSTRING::from(format!("{letter}:\\"))) == 3 }
        })
    }

    fn windows_dir(&self) -> String {
        self.win.clone()
    }
}

#[cfg(test)]
pub mod fake {
    use super::Probe;

    /// 只有 `files` 里的路径存在；C、D 是固定磁盘
    pub struct FakeFs {
        pub files: Vec<&'static str>,
    }

    impl Probe for FakeFs {
        fn exists(&self, p: &str) -> Option<bool> {
            if p.to_ascii_lowercase().contains("denied") {
                return None;
            }
            Some(self.files.iter().any(|f| f.eq_ignore_ascii_case(p)))
        }
        fn fixed_drive(&self, letter: char) -> bool {
            matches!(letter, 'C' | 'D')
        }
        fn windows_dir(&self) -> String {
            r"C:\Windows".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PathState::*;
    use super::*;

    #[test]
    fn states() {
        let fs = fake::FakeFs { files: vec![r"C:\App\a.exe", r"C:\Windows\SysWOW64\x.dll"] };
        assert_eq!(classify(r"C:\App\a.exe", false, &fs), Exists);
        assert_eq!(classify(r"c:\app\A.EXE", false, &fs), Exists);
        assert_eq!(classify(r"C:\Gone\a.exe", false, &fs), Missing);
        assert_eq!(classify(r"D:\Gone\", false, &fs), Missing);
        assert_eq!(classify(r"Z:\Gone\a.exe", false, &fs), Unknown); // 不是固定磁盘
        assert_eq!(classify(r"\\server\share\a.exe", false, &fs), Unknown);
        assert_eq!(classify(r"%ProgramFiles%\a.exe", false, &fs), Unknown);
        assert_eq!(classify(r"a.exe", false, &fs), Unknown);
        assert_eq!(classify(r"C:\a;C:\b", false, &fs), Unknown);
        assert_eq!(classify(r"C:\Denied\a.exe", false, &fs), Unknown);
        assert_eq!(classify(r"C:\Windows\System32\gone.dll", false, &fs), MissingSystem);
        // 32 位视图里的 System32 实际是 SysWOW64
        assert_eq!(classify(r"C:\Windows\System32\x.dll", true, &fs), Exists);
        assert_eq!(classify(r"C:\Windows\System32\x.dll", false, &fs), MissingSystem);
        assert_eq!(classify(r"C:\App\a", false, &fs), Exists); // 补 .exe
        assert_eq!(classify(r"C:\Gone\x.dll,Entry", false, &fs), Unknown);
    }
}
