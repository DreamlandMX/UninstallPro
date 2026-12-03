//! 失效的快捷方式：桌面和开始菜单里，指向的程序和所在文件夹都已经不存在的 .lnk。
//!
//! 只认本机固定磁盘上「确实不存在」的目标；U 盘、网络盘、没展开的变量、系统目录下的目标一律不算失效。
//! 开机自启文件夹不在这里看（「孤儿项」页管它）。

use crate::i18n::tr;
use crate::footprint::caches::is_link;
use crate::registry::paths::{PathState, Probe, classify};
use std::path::{Component, Path, PathBuf};

/// 桌面（自己的和公用的）、开始菜单程序（自己的和所有用户的）
pub fn roots() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::*;
    let ids = [&FOLDERID_Desktop, &FOLDERID_PublicDesktop, &FOLDERID_Programs, &FOLDERID_CommonPrograms];
    ids.iter()
        .filter_map(|id| unsafe {
            SHGetKnownFolderPath(*id, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
                let s = p.to_string().ok();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
                s
            })
        })
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .collect()
}

fn is_lnk(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

fn is_startup(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Startup"))
}

/// 根目录下所有的 .lnk（开始菜单往下最多 6 层，跳过链接和开机自启文件夹）
pub fn list(roots: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(d: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if is_link(&p) {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if depth < 6 && !is_startup(&p) {
                        walk(&p, depth + 1, out);
                    }
                }
                Ok(t) if t.is_file() && is_lnk(&p) => out.push(p),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for r in roots {
        if !is_link(r) {
            walk(r, 0, &mut out);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 目标确实不存在，所在的文件夹也不存在（文件夹还在的可能只是升级换了文件名）
pub fn is_broken(target: &str, fs: &dyn Probe) -> bool {
    if classify(target, false, fs) != PathState::Missing {
        return false;
    }
    let t = target.trim().trim_matches('"').trim_end_matches('\\');
    match t.rsplit_once('\\') {
        Some((dir, _)) if dir.len() > 3 => classify(dir, false, fs) == PathState::Missing,
        _ => false,
    }
}

/// 读快捷方式指向的路径。读不了、或者指向的不是文件（控制面板、商店应用、MSI 广告快捷方式）返回 None
pub fn target_of(lnk: &Path) -> Option<String> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    use windows::core::{HSTRING, Interface};
    let lnk = lnk.to_path_buf();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = (|| -> windows::core::Result<String> {
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let pf: IPersistFile = sl.cast()?;
            pf.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ)?;
            let mut buf = [0u16; 1024];
            sl.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Ok(String::from_utf16_lossy(&buf[..n]))
        })();
        CoUninitialize();
        r.ok().filter(|s| !s.trim().is_empty())
    })
    .join()
    .ok()
    .flatten()
}

/// 删除前的检查：是 .lnk，在桌面或开始菜单里（不是开机自启文件夹），路径上没有链接
pub fn check(p: &Path, roots: &[PathBuf]) -> Result<(), String> {
    if !is_lnk(p) || !p.is_absolute() {
        return Err(tr("不是快捷方式", "Not a shortcut").into());
    }
    if p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return Err(tr("路径里有 ..", "Path contains ..").into());
    }
    let key = |x: &Path| x.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    let k = key(p);
    let Some(root) = roots.iter().find(|r| k.starts_with(&(key(r) + "\\"))) else {
        return Err(tr("不在桌面或开始菜单里", "Not on the desktop or in the Start menu").into());
    };
    let mut cur = p.parent();
    while let Some(d) = cur {
        if key(d) == key(root) {
            break;
        }
        if is_link(d) || is_startup(d) {
            return Err(tr("路径里有链接或开机自启文件夹", "Path contains a link or the Startup folder").into());
        }
        cur = d.parent();
    }
    if is_link(p) || is_link(root) {
        return Err(tr("是符号链接", "Is a symbolic link").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Fake(HashMap<&'static str, bool>);
    impl Probe for Fake {
        fn exists(&self, p: &str) -> Option<bool> {
            Some(*self.0.get(p).unwrap_or(&false))
        }
        fn fixed_drive(&self, l: char) -> bool {
            l == 'C' || l == 'D'
        }
        fn windows_dir(&self) -> String {
            r"C:\Windows".into()
        }
    }

    #[test]
    fn broken_rules() {
        let fs = Fake(HashMap::from([(r"C:\Kept", true), (r"C:\Kept\app.exe", true), (r"C:\Half", true)]));
        assert!(is_broken(r"C:\Gone\app.exe", &fs));
        assert!(is_broken(r"D:\Games\Gone\game.exe", &fs));
        assert!(!is_broken(r"C:\Kept\app.exe", &fs), "目标还在");
        assert!(!is_broken(r"C:\Half\new-name.exe", &fs), "文件夹还在，可能只是改名");
        assert!(!is_broken(r"E:\Usb\app.exe", &fs), "U 盘 / 网络盘不算");
        assert!(!is_broken(r"C:\Windows\System32\gone.exe", &fs), "系统目录不算");
        assert!(!is_broken(r"%ProgramFiles%\x.exe", &fs), "没展开的变量不算");
        assert!(!is_broken(r"C:\app.exe", &fs), "盘符根下的不算");
    }

    #[test]
    fn check_paths() {
        let roots = vec![PathBuf::from(r"C:\Users\u\Desktop"), PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs")];
        assert!(check(Path::new(r"C:\Users\u\Desktop\Gone.lnk"), &roots).is_ok());
        assert!(check(Path::new(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Gone\Gone.lnk"), &roots).is_ok());
        assert!(check(Path::new(r"C:\Users\u\Desktop\Gone.exe"), &roots).is_err());
        assert!(check(Path::new(r"C:\Users\u\Documents\Gone.lnk"), &roots).is_err());
        assert!(check(Path::new(r"C:\Users\u\Desktop\..\Documents\x.lnk"), &roots).is_err());
        assert!(check(Path::new(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup\x.lnk"), &roots).is_err());
    }

    /// 用 IShellLink 真的建一个快捷方式，再读回来
    #[test]
    fn resolve_real_lnk() {
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::Shell::*;
        use windows::core::{HSTRING, Interface};
        let d = std::env::temp_dir().join(format!("up-lnk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let lnk = d.join("x.lnk");
        let target = r"C:\UpTestGoneDir\gone.exe";
        let l2 = lnk.clone();
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            sl.SetPath(&HSTRING::from(target)).unwrap();
            let pf: IPersistFile = sl.cast().unwrap();
            pf.Save(&HSTRING::from(l2.as_os_str()), true).unwrap();
            CoUninitialize();
        })
        .join()
        .unwrap();
        assert_eq!(target_of(&lnk).as_deref(), Some(target));
        assert_eq!(list(std::slice::from_ref(&d)), vec![lnk]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
