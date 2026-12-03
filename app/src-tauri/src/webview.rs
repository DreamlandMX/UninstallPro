//! 启动前检查 WebView2 运行时。没有它窗口建不起来（发布版 panic=abort 会无声闪退），
//! 所以先检查，缺了就弹系统对话框说明并给出下载页。

use crate::i18n::tr;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

const CLIENT: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const DOWNLOAD: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

/// 注册表里的版本号能不能用：空的或 0.0.0.0 表示装过又卸了
pub fn usable(pv: Option<&str>) -> bool {
    pv.map(str::trim).is_some_and(|v| !v.is_empty() && v != "0.0.0.0")
}

fn registered() -> bool {
    let read = |root, path: String| {
        RegKey::predef(root).open_subkey_with_flags(path, KEY_READ).ok()?.get_value::<String, _>("pv").ok()
    };
    [
        read(HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\WOW6432Node\{CLIENT}")),
        read(HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\{CLIENT}")),
        read(HKEY_CURRENT_USER, format!(r"Software\{CLIENT}")),
    ]
    .iter()
    .any(|v| usable(v.as_deref()))
}

/// 注册表没记录时再看一眼默认安装目录（有的系统镜像只放了文件）
fn on_disk() -> bool {
    let Some(base) = std::env::var_os("ProgramFiles(x86)") else { return false };
    let dir = std::path::Path::new(&base).join(r"Microsoft\EdgeWebView\Application");
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.path().join("msedgewebview2.exe").is_file()))
        .unwrap_or(false)
}

/// 有 WebView2 返回 true；没有就提示（可打开下载页）并返回 false
pub fn ensure() -> bool {
    if registered() || on_disk() {
        return true;
    }
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONERROR, MB_YESNO, MessageBoxW, SW_SHOWNORMAL};
    use windows::core::{HSTRING, w};
    let text = HSTRING::from(tr(
        "UninstallPro 需要 Microsoft Edge WebView2 运行时才能显示界面，这台电脑上没有找到。\n\n\
         Windows 11 自带它；Windows 10 可以从微软官网免费下载安装。\n\n是否现在打开下载页面？",
        "UninstallPro needs the Microsoft Edge WebView2 Runtime to show its window, and it wasn't found on this PC.\n\n\
         Windows 11 includes it; on Windows 10 you can download it free from Microsoft.\n\nOpen the download page now?",
    ));
    unsafe {
        if MessageBoxW(None, &text, w!("UninstallPro"), MB_YESNO | MB_ICONERROR) == IDYES {
            ShellExecuteW(None, w!("open"), &HSTRING::from(DOWNLOAD), None, None, SW_SHOWNORMAL);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::usable;

    #[test]
    fn version_values() {
        assert!(usable(Some("157.0.4341.42")));
        assert!(!usable(Some("0.0.0.0")));
        assert!(!usable(Some("  ")));
        assert!(!usable(None));
    }

    #[test]
    fn this_machine_has_it() {
        // 开发机是 Windows 11，一定有
        assert!(super::registered() || super::on_disk());
    }
}
