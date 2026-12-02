//! 服务和驱动：HKLM\SYSTEM\CurrentControlSet\Services

use super::{LinkItem, LinkKind, target_of};
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

const ROOT: &str = r"SYSTEM\CurrentControlSet\Services";

pub fn list() -> Vec<LinkItem> {
    let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(ROOT) else { return Vec::new() };
    let mut out = Vec::new();
    for name in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey(&name) else { continue };
        let Ok(image) = k.get_value::<String, _>("ImagePath") else { continue };
        let Some(target) = target_of(&image) else { continue };
        let ty: u32 = k.get_value("Type").unwrap_or(0);
        let start: u32 = k.get_value("Start").unwrap_or(99);
        let display: Option<String> = k.get_value("DisplayName").ok();
        // DisplayName 可能是 "@C:\x.dll,-101" 这样的资源引用，读不出来就用键名
        let shown = display.filter(|d| !d.starts_with('@') && !d.trim().is_empty()).unwrap_or_else(|| name.clone());
        out.push(LinkItem {
            kind: if ty & 0x3 != 0 { LinkKind::Driver } else { LinkKind::Service },
            name: shown,
            target,
            location: format!(r"HKLM\{ROOT}\{name}"),
            note: Some(start_name(start).to_string()),
        });
    }
    out
}

pub fn start_name(start: u32) -> &'static str {
    match start {
        0 => "引导",
        1 => "系统",
        2 => "自动",
        3 => "手动",
        4 => "已禁用",
        _ => "未知",
    }
}
