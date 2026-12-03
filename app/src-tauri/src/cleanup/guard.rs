//! 删除前的最后一道检查：系统关键文件夹和注册表键在这里直接拒绝，不靠界面勾选保护。

use crate::i18n::tr;
use crate::safety;
use std::path::Path;

/// 文件 / 文件夹能不能删。返回 Err(原因)。
pub fn check_path(p: &Path, other_install_dirs: &[String]) -> Result<(), String> {
    let s = p.to_string_lossy();
    if !p.is_absolute() || s.starts_with(r"\\") {
        return Err(tr("不是本机的完整路径", "Not a full local path").into());
    }
    if safety::is_protected(p) {
        return Err(tr("系统关键文件夹", "Critical system folder").into());
    }
    if safety::is_under_windows(p) {
        return Err(tr("在 Windows 目录下", "Under the Windows folder").into());
    }
    let k = norm(&s);
    // 商店应用的包文件夹由 Windows 管理（可能还被其他用户使用）
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        let wa = norm(&format!(r"{}\WindowsApps", pf.to_string_lossy()));
        if k == wa || k.starts_with(&(wa + "\\")) {
            return Err(tr("商店应用的系统文件夹，由 Windows 管理", "Store app system folder managed by Windows").into());
        }
    }
    if k.contains(r"\$recycle.bin") || k.contains(r"\system volume information") {
        return Err(tr("系统文件夹", "System folder").into());
    }
    if let Some(own) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| norm(&d.to_string_lossy()))) {
        if own == k || own.starts_with(&(k.clone() + "\\")) {
            return Err(tr("UninstallPro 自己的文件夹", "UninstallPro's own folder").into());
        }
    }
    if let Some(h) = crate::cleanup::journal::root() {
        let hk = norm(&h.to_string_lossy());
        if hk == k || hk.starts_with(&(k.clone() + "\\")) || k.starts_with(&(hk + "\\")) {
            return Err(tr("卸载历史的备份文件夹", "Uninstall history backup folder").into());
        }
    }
    // 不能连带删掉其他已安装程序
    for d in other_install_dirs {
        let dk = norm(d);
        if dk.len() > 3 && (dk == k || dk.starts_with(&(k.clone() + "\\"))) {
            return Err(tr("里面有其他已安装的程序", "Contains other installed programs").into());
        }
    }
    Ok(())
}

fn norm(s: &str) -> String {
    s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

/// 结构性的键：自己不能删（下面属于某个程序的子键可以）
const CONTAINER_NAMES: &[&str] = &[
    "software", "wow6432node", "classes", "microsoft", "windows", "windows nt", "currentversion", "policies",
    "uninstall", "run", "runonce", "explorer", "app paths", "shell", "shellex", "shellnew",
    "contextmenuhandlers", "dragdrophandlers", "propertysheethandlers", "copyhookhandlers", "columnhandlers",
    "shelliconoverlayidentifiers", "background", "openwithprogids", "openwithlist", "defaulticon", "clsid",
    "appid", "typelib", "interface", "installer", "services", "controlset001", "currentcontrolset", "control",
    "inprocserver32", "localserver32", "applications", "capabilities", "registeredapplications",
];

/// HKCR 下这些键（及扩展名键 ".xxx"）本身不能删
const HKCR_PROTECTED: &[&str] = &[
    "*", "directory", "folder", "allfilesystemobjects", "drive", "desktopbackground", "clsid", "interface",
    "typelib", "appid", "systemfileassociations", "exefile", "lnkfile", "batfile", "cmdfile", "comfile",
    "dllfile", "msi.package", "http", "https", "mailto", "ms-settings", "unknown", "network", "printers",
    "installer", "mime", "wow6432node",
];

/// 注册表路径能不能删。`allow_service` 为 true 时允许 HKLM\SYSTEM\CurrentControlSet\Services\<名字>。
pub fn check_reg(path: &str, allow_service: bool) -> Result<(), String> {
    let parts: Vec<&str> = path.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 || path.contains("\\\\") {
        return Err(tr("路径不完整", "Incomplete path").into());
    }
    let hive = parts[0].to_ascii_uppercase();
    let lower: Vec<String> = parts.iter().map(|s| s.to_ascii_lowercase()).collect();
    let last = lower.last().unwrap().as_str();

    match hive.as_str() {
        "HKLM" => {
            match lower[1].as_str() {
                "software" => {}
                "system" => {
                    let svc = lower.len() == 5
                        && lower[2] == "currentcontrolset"
                        && lower[3] == "services"
                        && !CONTAINER_NAMES.contains(&last);
                    return if allow_service && svc { Ok(()) } else { Err(tr("系统注册表 (HKLM\\SYSTEM)", "System registry (HKLM\\SYSTEM)").into()) };
                }
                _ => return Err(tr("系统注册表", "System registry").into()),
            }
            if lower.len() >= 4 && lower[2] == "microsoft" && lower[3] == "windows nt" {
                return Err(tr("Windows NT 系统键", "Windows NT system key").into());
            }
            if lower.len() >= 4 && lower[2] == "wow6432node" && lower[3] == "microsoft" && lower.len() >= 5 && lower[4] == "windows nt" {
                return Err(tr("Windows NT 系统键", "Windows NT system key").into());
            }
            if lower.len() < 3 {
                return Err(tr("顶层系统键", "Top-level system key").into());
            }
        }
        "HKCU" => {
            if lower[1] != "software" {
                return Err(tr("只允许 HKCU\\Software 下的键", "Only keys under HKCU\\Software are allowed").into());
            }
            if lower.len() < 3 {
                return Err(tr("顶层系统键", "Top-level system key").into());
            }
        }
        "HKCR" => {
            if lower.len() == 2 && (last.starts_with('.') || HKCR_PROTECTED.contains(&last)) {
                return Err(tr("系统文件类型键", "System file type key").into());
            }
        }
        _ => return Err(tr("不支持的注册表根", "Unsupported registry root").into()),
    }
    if CONTAINER_NAMES.contains(&last) {
        return Err(tr("系统结构键", "System structure key").into());
    }
    // Classes 下面同样按 HKCR 规则
    if let Some(i) = lower.iter().position(|s| s == "classes") {
        if lower.len() == i + 2 && (last.starts_with('.') || HKCR_PROTECTED.contains(&last)) {
            return Err(tr("系统文件类型键", "System file type key").into());
        }
    }
    Ok(())
}

/// 注册表「键\值名」里的值能不能删：所在的键不能是根，值名不能为空
pub fn check_reg_value(key: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(tr("默认值不单独删除", "Default values aren't deleted on their own").into());
    }
    let parts: Vec<&str> = key.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 3 {
        return Err(tr("路径不完整", "Incomplete path").into());
    }
    let hive = parts[0].to_ascii_uppercase();
    if !matches!(hive.as_str(), "HKLM" | "HKCU") || !parts[1].eq_ignore_ascii_case("software") {
        return Err(tr("只允许 SOFTWARE 下的值", "Only values under SOFTWARE are allowed").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reg_denylist() {
        for bad in [
            r"HKLM\SYSTEM",
            r"HKLM\SYSTEM\CurrentControlSet\Services",
            r"HKLM\SYSTEM\CurrentControlSet\Control\Foo",
            r"HKLM\SOFTWARE",
            r"HKLM\SOFTWARE\Microsoft",
            r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Foo",
            r"HKLM\SOFTWARE\WOW6432Node",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
            r"HKLM\SAM\X",
            r"HKCU\Software",
            r"HKCU\Software\Classes",
            r"HKCU\Environment\X",
            r"HKCR\*",
            r"HKCR\*\shellex\ContextMenuHandlers",
            r"HKCR\Directory",
            r"HKCR\Directory\shell",
            r"HKCR\Folder",
            r"HKCR\.zip",
            r"HKCR\CLSID",
            r"HKLM\SOFTWARE\Classes\.txt",
            r"HKLM\SOFTWARE\Classes\exefile",
            r"HKU\S-1-5\Software\X",
            r"HKLM",
            r"",
        ] {
            assert!(check_reg(bad, true).is_err(), "should block {bad}");
        }
        for ok in [
            r"HKLM\SOFTWARE\7-Zip",
            r"HKLM\SOFTWARE\WOW6432Node\Foxit Software\Foxit PDF Reader",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\7-Zip",
            r"HKCU\Software\Snipaste",
            r"HKCR\*\shellex\ContextMenuHandlers\7-Zip",
            r"HKCR\Directory\shell\git_shell",
            r"HKCR\7-Zip.zip",
            r"HKLM\SOFTWARE\Classes\CLSID\{23170F69-40C1-278A-1000-000100020000}",
        ] {
            assert!(check_reg(ok, false).is_ok(), "should allow {ok}");
        }
        assert!(check_reg(r"HKLM\SYSTEM\CurrentControlSet\Services\ContosoDisplaySvc", true).is_ok());
        assert!(check_reg(r"HKLM\SYSTEM\CurrentControlSet\Services\ContosoDisplaySvc", false).is_err());
        assert!(check_reg(r"HKLM\SYSTEM\CurrentControlSet\Services\Foo\Parameters", true).is_err());
    }

    #[test]
    fn reg_values() {
        assert!(check_reg_value(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "Snipaste").is_ok());
        assert!(check_reg_value(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "").is_err());
        assert!(check_reg_value(r"HKLM\SYSTEM\Setup", "X").is_err());
    }

    #[test]
    fn paths() {
        let none: Vec<String> = vec![];
        assert!(check_path(&PathBuf::from(r"C:\Windows\System32\x"), &none).is_err());
        assert!(check_path(&PathBuf::from(r"C:\Program Files"), &none).is_err());
        let pf = std::env::var("ProgramFiles").unwrap();
        assert!(check_path(&PathBuf::from(format!(r"{pf}\WindowsApps\Vendor.App_1.0_x64__abc")), &none).is_err());
        assert!(check_path(&PathBuf::from(format!(r"{pf}\WindowsAppsX")), &none).is_ok());
        assert!(check_path(&PathBuf::from(r"C:\"), &none).is_err());
        assert!(check_path(&PathBuf::from(r"relative\x"), &none).is_err());
        assert!(check_path(&PathBuf::from(r"\\server\share\x"), &none).is_err());
        assert!(check_path(&PathBuf::from(r"C:\Program Files\7-Zip"), &none).is_ok());
        let others = vec![r"D:\Games\GameHub\library\X".to_string()];
        assert!(check_path(&PathBuf::from(r"D:\Games\GameHub"), &others).is_err());
        assert!(check_path(&PathBuf::from(r"D:\Games\Other"), &others).is_ok());
    }
}
