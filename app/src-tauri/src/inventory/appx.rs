//! 读取当前用户的商店（UWP / MSIX）应用。

use super::model::{Category, IconSource, Kind, Program, Scope};
use super::parse;
use std::path::{Path, PathBuf};
use windows::ApplicationModel::{Package, PackageSignatureKind};
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::HSTRING;

pub fn list() -> windows::core::Result<Vec<Program>> {
    // 调用线程可能还没初始化 COM（spawn_blocking 的工作线程）；已初始化时返回 S_FALSE / RPC_E_CHANGED_MODE，都可以忽略
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let pm = PackageManager::new()?;
    let packages = pm.FindPackagesByUserSecurityId(&HSTRING::new())?;
    let mut out = Vec::new();
    let it = packages.First()?;
    while it.HasCurrent()? {
        if let Ok(pkg) = it.Current() {
            if let Some(p) = read_package(&pkg) {
                out.push(p);
            }
        }
        it.MoveNext()?;
    }
    Ok(out)
}

fn read_package(pkg: &Package) -> Option<Program> {
    // 框架包、资源包不是用户能看到的应用
    if pkg.IsFramework().unwrap_or(false) || pkg.IsResourcePackage().unwrap_or(false) {
        return None;
    }
    let id = pkg.Id().ok()?;
    let full_name = id.FullName().ok()?.to_string();
    let family = id.FamilyName().ok().map(|s| s.to_string());

    let name = pkg
        .DisplayName()
        .ok()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty() && !s.starts_with("ms-resource:"))
        .unwrap_or_else(|| id.Name().map(|s| s.to_string()).unwrap_or_default());
    if name.is_empty() {
        return None;
    }

    let is_system = pkg.SignatureKind().map(|k| k == PackageSignatureKind::System).unwrap_or(false);
    let version = id
        .Version()
        .ok()
        .map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision));
    let location = pkg.InstalledPath().ok().map(|s| s.to_string()).filter(|s| !s.is_empty());
    let install_date = pkg
        .InstalledDate()
        .ok()
        .and_then(|d| parse::filetime_to_unix_ms(d.UniversalTime as u64))
        .map(parse::unix_ms_to_date);
    let logo = pkg
        .Logo()
        .ok()
        .and_then(|u| u.AbsoluteUri().ok())
        .and_then(|u| parse::file_uri_to_path(&u.to_string()));
    let icon_source = logo
        .as_deref()
        .and_then(resolve_logo)
        .or_else(|| external_logo(pkg, logo.as_deref()?, location.as_deref()?))
        .map(IconSource::Image)
        .or_else(|| external_exe_icon(pkg, &name));

    let category = if is_system || parse::is_system_like(&name) { Category::System } else { Category::Store };

    Some(Program {
        id: full_name,
        name,
        publisher: pkg.PublisherDisplayName().ok().map(|s| s.to_string()).filter(|s| !s.is_empty()),
        version,
        category,
        kind: Kind::Appx,
        scope: Scope::User,
        arch: None,
        install_date,
        install_location: location,
        location_guessed: false,
        declared_size: None,
        uninstall_cmd: None,
        quiet_uninstall_cmd: None,
        reg_key: None,
        family_name: family,
        is_self: false,
        icon_source,
    })
}

/// 「稀疏包」（Edge、VS Code、Zed 等桌面程序挂的商店身份）的 Logo 被系统拼到了外部位置下，
/// 但文件实际可能在包目录里（Edge），或者在外部位置的上一级（VS Code、Zed 的 appx 子目录）。
fn external_logo(pkg: &Package, logo: &Path, installed: &str) -> Option<PathBuf> {
    let ext = pkg.EffectiveExternalPath().ok()?.to_string();
    if ext.is_empty() {
        return None;
    }
    let ext = PathBuf::from(ext.trim_end_matches('\\'));
    let rel = logo.strip_prefix(&ext).ok()?;
    [Some(Path::new(installed).to_path_buf()), ext.parent().map(Path::to_path_buf)]
        .into_iter()
        .flatten()
        .find_map(|base| resolve_logo(&base.join(rel)))
}

/// 稀疏包连 Logo 文件都找不到时，在它的外部位置（及上一级）里找主程序 exe
fn external_exe_icon(pkg: &Package, name: &str) -> Option<IconSource> {
    let ext = pkg.EffectiveExternalPath().ok()?.to_string();
    if ext.is_empty() {
        return None;
    }
    let ext = PathBuf::from(ext.trim_end_matches('\\'));
    [Some(ext.clone()), ext.parent().map(Path::to_path_buf)]
        .into_iter()
        .flatten()
        .find_map(|d| super::registry::guess_icon(&d, name))
}

/// Logo 路径常常不带缩放后缀，在同目录里找实际存在的那个文件
fn resolve_logo(p: &Path) -> Option<PathBuf> {
    if p.is_file() {
        return Some(p.to_path_buf());
    }
    let dir = p.parent()?;
    let wanted = p.file_name()?.to_string_lossy().into_owned();
    let names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    parse::pick_scaled_asset(&wanted, &refs).map(|n| dir.join(n))
}
