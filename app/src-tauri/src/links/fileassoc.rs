//! 文件关联（ProgID → 打开命令 → 程序）和 App Paths。

use super::{LinkItem, LinkKind, target_of};
use std::collections::HashMap;
use winreg::RegKey;
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

pub fn list() -> Vec<LinkItem> {
    let hkcr = RegKey::predef(HKEY_CLASSES_ROOT);
    let names: Vec<String> = hkcr.enum_keys().flatten().collect();

    // 扩展名 → 关联它的 ProgID（默认值 + OpenWithProgids）
    let mut exts_of: HashMap<String, Vec<String>> = HashMap::new();
    for n in names.iter().filter(|n| n.starts_with('.')) {
        let Ok(k) = hkcr.open_subkey(n) else { continue };
        if let Ok(pid) = k.get_value::<String, _>("") {
            if !pid.is_empty() {
                exts_of.entry(pid.to_ascii_lowercase()).or_default().push(n.clone());
            }
        }
        if let Ok(ow) = k.open_subkey("OpenWithProgids") {
            for (pid, _) in ow.enum_values().flatten() {
                let e = exts_of.entry(pid.to_ascii_lowercase()).or_default();
                if !e.contains(n) {
                    e.push(n.clone());
                }
            }
        }
    }

    let mut out = Vec::new();
    for pid in names.iter().filter(|n| !n.starts_with('.') && !n.starts_with('{') && *n != "*" && *n != "CLSID") {
        let Ok(cmd) = hkcr.open_subkey(format!(r"{pid}\shell\open\command")) else { continue };
        let Ok(line) = cmd.get_value::<String, _>("") else { continue };
        let Some(target) = target_of(&line) else { continue };
        let exts = exts_of.get(&pid.to_ascii_lowercase()).cloned().unwrap_or_default();
        // 没有任何扩展名指向的 ProgID 也算（卸载后同样会留下）
        out.push(LinkItem {
            kind: LinkKind::FileAssoc,
            name: pid.clone(),
            target,
            location: format!(r"HKCR\{pid}"),
            note: (!exts.is_empty()).then(|| exts.join(" ")),
        });
    }
    out
}

pub fn app_paths() -> Vec<LinkItem> {
    const P: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    let mut out = Vec::new();
    for (flags, shown) in [(KEY_WOW64_64KEY, "HKLM\\SOFTWARE"), (KEY_WOW64_32KEY, "HKLM\\SOFTWARE\\WOW6432Node")] {
        let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(P, KEY_READ | flags) else { continue };
        for name in root.enum_keys().flatten() {
            let Ok(k) = root.open_subkey_with_flags(&name, KEY_READ | flags) else { continue };
            let Ok(v) = k.get_value::<String, _>("") else { continue };
            let Some(target) = target_of(&format!("\"{}\"", v.trim_matches('"'))) else { continue };
            // App Paths 是 32/64 位共享的键，两个视图常常读到同一项
            if out.iter().any(|x: &LinkItem| x.name.eq_ignore_ascii_case(&name) && x.target.eq_ignore_ascii_case(&target)) {
                continue;
            }
            out.push(LinkItem {
                kind: LinkKind::AppPath,
                name: name.clone(),
                target,
                location: format!(r"{shown}\Microsoft\Windows\CurrentVersion\App Paths\{name}"),
                note: None,
            });
        }
    }
    out
}
