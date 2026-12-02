//! 系统关键路径。扫描时不把它们算进任何程序；阶段 3 起删除前也必须经过这里。

use std::path::{Path, PathBuf};

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

/// 本身不能当作某个程序的目录、也不能删除的目录
pub fn protected_roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [
        "SystemDrive", "SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData",
        "CommonProgramFiles", "CommonProgramFiles(x86)", "CommonProgramW6432", "USERPROFILE", "APPDATA",
        "LOCALAPPDATA", "PUBLIC", "ALLUSERSPROFILE", "TEMP", "TMP",
    ]
    .iter()
    .filter_map(|v| env_path(v))
    .collect();
    if let Some(d) = env_path("SystemDrive") {
        v.push(d.join("\\"));
        v.push(d.join("Users"));
    }
    if let Some(local) = env_path("LOCALAPPDATA") {
        v.push(local.join("Programs"));
        v.push(local.join("Packages"));
        v.push(local.join("Temp"));
        if let Some(appdata) = local.parent() {
            v.push(appdata.join("LocalLow"));
        }
    }
    if let Some(p) = env_path("USERPROFILE") {
        for d in ["Documents", "Desktop", "Downloads", "Pictures", "Music", "Videos", "OneDrive"] {
            v.push(p.join(d));
        }
    }
    v
}

fn key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    let s = s.trim_end_matches('\\').to_string();
    // "c:" 和 "c:\" 统一成 "c:"
    s
}

/// p 是保护目录本身，或者是某个保护目录的上级（例如盘符根目录）
pub fn is_protected_with(p: &Path, roots: &[PathBuf]) -> bool {
    let k = key(p);
    if k.len() <= 2 {
        return true; // 空路径或 "c:"
    }
    roots.iter().any(|r| {
        let rk = key(r);
        rk == k || rk.starts_with(&(k.clone() + "\\"))
    })
}

pub fn is_protected(p: &Path) -> bool {
    is_protected_with(p, &protected_roots())
}

/// Windows 目录下的任何东西都不属于第三方程序
pub fn is_under_windows(p: &Path) -> bool {
    let win = env_path("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let k = key(p);
    let w = key(&win);
    k == w || k.starts_with(&(w + "\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Vec<PathBuf> {
        [r"C:\", r"C:\Windows", r"C:\Program Files", r"C:\Users\me", r"C:\Users\me\AppData\Roaming"]
            .iter()
            .map(PathBuf::from)
            .collect()
    }

    #[test]
    fn protected() {
        let r = roots();
        assert!(is_protected_with(Path::new(r"C:\"), &r));
        assert!(is_protected_with(Path::new(r"c:"), &r));
        assert!(is_protected_with(Path::new(r"C:\Program Files\"), &r));
        assert!(is_protected_with(Path::new(r"c:\program files"), &r));
        assert!(is_protected_with(Path::new(r"C:\Users"), &r)); // 上级
        assert!(is_protected_with(Path::new(r"C:\Users\me\AppData"), &r)); // 上级
        assert!(!is_protected_with(Path::new(r"C:\Program Files\7-Zip"), &r));
        assert!(!is_protected_with(Path::new(r"C:\Users\me\AppData\Roaming\Code"), &r));
        assert!(!is_protected_with(Path::new(r"D:\Games"), &r));
        assert!(is_protected_with(Path::new(""), &r));
    }

    #[test]
    fn real_roots_include_program_files() {
        assert!(is_protected(Path::new(r"C:\Program Files")));
        assert!(is_protected(Path::new(r"C:\Windows")));
        assert!(is_under_windows(Path::new(r"C:\Windows\System32\drivers")));
        assert!(!is_under_windows(Path::new(r"C:\WindowsApps")));
    }
}
