//! 开机自启：Run / RunOnce 注册表项 + 启动文件夹里的快捷方式。

use crate::i18n::tr;
use super::{LinkItem, LinkKind, target_of};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion";

pub fn list() -> Vec<LinkItem> {
    let mut out = Vec::new();
    let roots = [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "HKLM\\SOFTWARE"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "HKLM\\SOFTWARE\\WOW6432Node"),
        (HKEY_CURRENT_USER, 0, "HKCU\\SOFTWARE"),
    ];
    for (hive, flags, shown) in roots {
        for sub in ["Run", "RunOnce"] {
            let path = format!(r"{RUN}\{sub}");
            let Ok(k) = RegKey::predef(hive).open_subkey_with_flags(&path, KEY_READ | flags) else { continue };
            for (name, _) in k.enum_values().flatten() {
                let Ok(cmd) = k.get_value::<String, _>(&name) else { continue };
                let Some(target) = target_of(&cmd) else { continue };
                out.push(LinkItem {
                    kind: LinkKind::Startup,
                    name: name.clone(),
                    target,
                    location: format!(r"{shown}\Microsoft\Windows\CurrentVersion\{sub}\{name}"),
                    note: (sub == "RunOnce").then(|| tr("仅下次", "Next startup only").to_string()),
                });
            }
        }
    }
    for dir in startup_folders() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let target = match ext.as_str() {
                "lnk" => resolve_lnk(&p),
                "exe" | "bat" | "cmd" => Some(p.to_string_lossy().into_owned()),
                _ => None,
            };
            let Some(target) = target else { continue };
            out.push(LinkItem {
                kind: LinkKind::Startup,
                name: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                target,
                location: p.to_string_lossy().into_owned(),
                note: Some(tr("启动文件夹", "Startup folder").into()),
            });
        }
    }
    out
}

fn startup_folders() -> Vec<PathBuf> {
    let tail = r"Microsoft\Windows\Start Menu\Programs\Startup";
    ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(|v| std::env::var_os(v))
        .map(|b| PathBuf::from(b).join(tail))
        .collect()
}

/// 读取 .lnk 指向的文件
pub fn resolve_lnk(p: &Path) -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..n]);
        (!s.is_empty()).then_some(s)
    }
}
