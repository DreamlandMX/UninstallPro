//! 右键菜单：文件 / 文件夹 / 桌面背景上的 shell 命令和 ContextMenuHandlers。

use crate::i18n::tr;
use super::{LinkItem, LinkKind, target_of};
use winreg::RegKey;
use winreg::enums::HKEY_CLASSES_ROOT;

const BASES: &[&str] = &[
    "*", "AllFilesystemObjects", "Directory", r"Directory\Background", "Folder", "Drive", "DesktopBackground",
];

pub fn list() -> Vec<LinkItem> {
    let hkcr = RegKey::predef(HKEY_CLASSES_ROOT);
    let mut out = Vec::new();
    for base in BASES {
        // shell\<动词>\command
        if let Ok(shell) = hkcr.open_subkey(format!(r"{base}\shell")) {
            for verb in shell.enum_keys().flatten() {
                let Ok(cmd) = shell.open_subkey(format!(r"{verb}\command")) else { continue };
                let Ok(line) = cmd.get_value::<String, _>("") else { continue };
                let Some(target) = target_of(&line) else { continue };
                let label: Option<String> = shell.open_subkey(&verb).ok().and_then(|k| k.get_value("MUIVerb").ok().or_else(|| k.get_value("").ok()));
                out.push(LinkItem {
                    kind: LinkKind::ContextMenu,
                    name: label.filter(|l| !l.starts_with('@') && !l.is_empty()).unwrap_or_else(|| verb.clone()),
                    target,
                    location: format!(r"HKCR\{base}\shell\{verb}"),
                    note: Some(where_name(base).into()),
                });
            }
        }
        // shellex\ContextMenuHandlers\<名字> → CLSID → InprocServer32 的 dll
        if let Ok(h) = hkcr.open_subkey(format!(r"{base}\shellex\ContextMenuHandlers")) {
            for name in h.enum_keys().flatten() {
                let clsid = if name.starts_with('{') {
                    name.clone()
                } else {
                    match h.open_subkey(&name).and_then(|k| k.get_value::<String, _>("")) {
                        Ok(c) => c,
                        Err(_) => continue,
                    }
                };
                let Some(dll) = clsid_dll(&hkcr, &clsid) else { continue };
                out.push(LinkItem {
                    kind: LinkKind::ContextMenu,
                    name: name.clone(),
                    target: dll,
                    location: format!(r"HKCR\{base}\shellex\ContextMenuHandlers\{name}"),
                    note: Some(where_name(base).into()),
                });
            }
        }
    }
    out
}

fn clsid_dll(hkcr: &RegKey, clsid: &str) -> Option<String> {
    let k = hkcr.open_subkey(format!(r"CLSID\{clsid}\InprocServer32")).ok()?;
    let v: String = k.get_value("").ok()?;
    target_of(&format!("\"{}\"", v.trim_matches('"')))
}

fn where_name(base: &str) -> &'static str {
    match base {
        "*" => tr("所有文件", "All files"),
        "AllFilesystemObjects" => tr("文件和文件夹", "Files and folders"),
        "Directory" | "Folder" => tr("文件夹", "Folders"),
        r"Directory\Background" | "DesktopBackground" => tr("空白处", "Background"),
        "Drive" => tr("磁盘", "Drives"),
        _ => "",
    }
}
