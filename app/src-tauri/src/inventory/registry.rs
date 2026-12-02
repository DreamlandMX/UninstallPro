//! 从注册表卸载项读取 Win32 / MSI 程序。

use super::model::{Category, IconSource, Kind, Program, Scope};
use super::parse;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

struct Root {
    hive: RegKey,
    flags: u32,
    /// 展示给用户的键路径前缀
    display_prefix: &'static str,
    scope: Scope,
    arch: Option<&'static str>,
}

fn roots() -> Vec<Root> {
    vec![
        Root {
            hive: RegKey::predef(HKEY_LOCAL_MACHINE),
            flags: KEY_WOW64_64KEY,
            display_prefix: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            scope: Scope::Machine,
            arch: Some("x64"),
        },
        Root {
            hive: RegKey::predef(HKEY_LOCAL_MACHINE),
            flags: KEY_WOW64_32KEY,
            display_prefix: r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            scope: Scope::Machine,
            arch: Some("x86"),
        },
        Root {
            hive: RegKey::predef(HKEY_CURRENT_USER),
            flags: 0,
            display_prefix: r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            scope: Scope::User,
            arch: None,
        },
    ]
}

pub fn list() -> Vec<Program> {
    let mut out = Vec::new();
    for root in roots() {
        let Ok(uninstall) = root.hive.open_subkey_with_flags(UNINSTALL, KEY_READ | root.flags) else {
            continue;
        };
        for name in uninstall.enum_keys().flatten() {
            let Ok(key) = uninstall.open_subkey_with_flags(&name, KEY_READ | root.flags) else {
                continue;
            };
            if let Some(p) = read_entry(&root, &name, &key) {
                out.push(p);
            }
        }
    }
    out
}

fn get_str(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name)
        .ok()
        .map(|s| s.trim().trim_matches('\0').trim().to_string())
        .filter(|s| !s.is_empty())
}

fn get_u32(key: &RegKey, name: &str) -> Option<u32> {
    key.get_value::<u32, _>(name).ok()
}

fn read_entry(root: &Root, key_name: &str, key: &RegKey) -> Option<Program> {
    let name = get_str(key, "DisplayName")?;
    // 和「设置 → 应用」一样：隐藏系统组件、子组件和补丁
    if get_u32(key, "SystemComponent") == Some(1)
        || get_str(key, "ParentKeyName").is_some()
        || parse::is_update_release(get_str(key, "ReleaseType").as_deref())
    {
        return None;
    }
    let uninstall_cmd = get_str(key, "UninstallString");
    let quiet_uninstall_cmd = get_str(key, "QuietUninstallString");
    let is_msi = get_u32(key, "WindowsInstaller") == Some(1);
    if uninstall_cmd.is_none() && !is_msi {
        return None;
    }

    let display_icon = get_str(key, "DisplayIcon").and_then(|s| parse::parse_icon_spec(&s));

    // 安装位置：优先用注册表给的；没有或不存在时从卸载命令 / 图标路径推测
    let mut location_guessed = false;
    let install_location = get_str(key, "InstallLocation")
        .map(|s| PathBuf::from(parse::expand_env(s.trim_matches('"'))))
        .filter(|p| p.is_dir())
        .or_else(|| {
            let from_cmd = uninstall_cmd.as_deref().and_then(parse::exe_from_command);
            let from_icon = display_icon.as_ref().map(|(p, _)| p.clone());
            let guess = [from_icon, from_cmd]
                .into_iter()
                .flatten()
                .filter_map(|exe| parse::guess_dir_from_exe(&exe))
                .find(|d| d.is_dir());
            location_guessed = guess.is_some();
            guess
        });

    let install_date = get_str(key, "InstallDate")
        .and_then(|s| parse::parse_install_date(&s))
        .or_else(|| key_write_date(key));

    let icon_source = display_icon
        .filter(|(p, _)| p.is_file())
        .map(|(path, index)| IconSource::Resource { path, index })
        .or_else(|| msi_icon(key_name))
        .or_else(|| install_location.as_deref().and_then(|d| guess_icon(d, &name)));

    let category = if parse::is_system_like(&name) { Category::System } else { Category::Program };

    Some(Program {
        id: format!(r"{}\{}", root.display_prefix, key_name),
        reg_key: Some(format!(r"{}\{}", root.display_prefix, key_name)),
        publisher: get_str(key, "Publisher"),
        version: get_str(key, "DisplayVersion"),
        category,
        kind: if is_msi { Kind::Msi } else { Kind::Win32 },
        scope: root.scope,
        arch: root.arch,
        install_date,
        install_location: install_location.map(|p| p.to_string_lossy().into_owned()),
        location_guessed,
        declared_size: get_u32(key, "EstimatedSize").filter(|&kb| kb > 0).map(|kb| kb as u64 * 1024),
        uninstall_cmd,
        quiet_uninstall_cmd,
        family_name: None,
        is_self: false,
        icon_source,
        name,
    })
}

/// 没有 InstallDate 时，用卸载项最后写入的日期代替（通常就是安装那天）
fn key_write_date(key: &RegKey) -> Option<String> {
    let st = key.query_info().ok()?.get_last_write_time_system();
    if st.wYear < 1990 {
        return None;
    }
    Some(format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay))
}

/// 没有登记图标时，在安装目录（至多两层）里找能代表程序的 exe 或 .ico。只读目录，不打开文件。
pub(super) fn guess_icon(dir: &Path, name: &str) -> Option<IconSource> {
    // 安装位置写成了 Program Files、用户目录这类大目录时不去翻
    if crate::safety::is_protected(dir) {
        return None;
    }
    const MAX_ENTRIES: usize = 1500;
    let mut seen = 0usize;
    let mut files: Vec<String> = Vec::new();
    let mut stack: Vec<(PathBuf, String, usize)> = vec![(dir.to_path_buf(), String::new(), 0)];
    while let Some((path, rel, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&path) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                break;
            }
            let fname = e.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() { fname.clone() } else { format!(r"{rel}\{fname}") };
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 2 {
                    stack.push((e.path(), r, depth + 1));
                }
            } else if ft.is_file() {
                let l = fname.to_ascii_lowercase();
                if l.ends_with(".exe") || l.ends_with(".ico") {
                    files.push(r);
                }
            }
        }
    }
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    let pick = parse::pick_main_exe(name, &refs)?;
    Some(IconSource::Resource { path: dir.join(pick), index: 0 })
}

/// MSI 程序常常没有 DisplayIcon，但会把图标缓存在 C:\Windows\Installer\{ProductCode}\
fn msi_icon(key_name: &str) -> Option<IconSource> {
    if !(key_name.starts_with('{') && key_name.ends_with('}')) {
        return None;
    }
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let dir = Path::new(&windir).join("Installer").join(key_name);
    let entry = std::fs::read_dir(dir).ok()?.flatten().find(|e| {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        n.ends_with(".ico") || n.ends_with(".exe")
    })?;
    Some(IconSource::Resource { path: entry.path(), index: 0 })
}
