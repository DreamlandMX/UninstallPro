//! 失效的引用（开机自启归「孤儿项」页）：App Paths、文件关联、右键菜单、COM 组件、卸载项。
//!
//! 所有路径都按「实际位置」读写：HKCR 是 HKLM 和 HKCU 两处 Classes 的合并视图，
//! 删除时写到哪边不确定，所以这里分别读 HKLM\SOFTWARE\Classes 和 HKCU\Software\Classes。

use crate::i18n::tr;
use super::{Candidate, Check, Group};
use crate::cleanup::reg;
use crate::inventory::Program;
use crate::inventory::model::Kind;
use crate::leftovers::{Confidence, LeftoverKind};
use crate::links::target_of;
use winreg::RegKey;
use winreg::enums::KEY_READ;

pub const CLASSES_ROOTS: &[&str] = &[r"HKLM\SOFTWARE\Classes", r"HKCU\Software\Classes"];

const CLSID_ROOTS: &[(&str, bool)] = &[
    (r"HKLM\SOFTWARE\Classes\CLSID", false),
    (r"HKLM\SOFTWARE\WOW6432Node\Classes\CLSID", true),
    (r"HKCU\Software\Classes\CLSID", false),
];

/// 右键菜单出现的位置（和 links::shellext 一致）
const MENU_BASES: &[&str] = &[
    "*", "AllFilesystemObjects", "Directory", r"Directory\Background", "Folder", "Drive", "DesktopBackground",
];

fn wow(path: &str) -> bool {
    path.to_ascii_lowercase().contains(r"\wow6432node\")
}

fn open(path: &str) -> Option<RegKey> {
    reg::open(path, KEY_READ).ok()
}

fn default_str(k: &RegKey) -> Option<String> {
    k.get_value::<String, _>("").ok().filter(|s| !s.trim().is_empty())
}

/// 注册表里登记的 dll / exe 路径（可能不带引号且含空格）
fn quoted_target(v: &str) -> Option<String> {
    target_of(&format!("\"{}\"", v.trim().trim_matches('"')))
}

fn paths(p: Vec<String>, wow: bool) -> Check {
    Check::Paths { paths: p, wow }
}

/// 卸载项：卸载程序不存在，并且安装目录为空或也不存在。只处理普通 Win32 程序，MSI 不处理。
pub fn uninstall_entries(programs: &[Program]) -> Vec<Candidate> {
    let mut out = Vec::new();
    for p in programs.iter().filter(|p| p.kind == Kind::Win32) {
        let (Some(key), Some(cmd)) = (&p.reg_key, &p.uninstall_cmd) else { continue };
        let Some(exe) = target_of(cmd) else { continue };
        let loc = p.install_location.as_ref().filter(|l| !p.location_guessed && !l.trim().is_empty());
        let mut ps = vec![exe];
        if let Some(l) = loc {
            ps.push(l.trim().to_string());
        }
        let reason = if loc.is_some() {
            tf!("「{}」的程序目录和卸载程序都已不存在", "The program folder and uninstaller of \"{}\" no longer exist", p.name)
        } else {
            tf!("「{}」的卸载程序已不存在", "The uninstaller of \"{}\" no longer exists", p.name)
        };
        let mut c = Candidate::new(Group::Uninstall, tr("卸载项", "Uninstall entry"), LeftoverKind::RegKey, key.clone(), reason, paths(ps, wow(key)));
        c.name = Some(p.name.clone());
        out.push(c);
    }
    out
}

/// App Paths：默认值是程序的完整路径
pub fn app_paths() -> Vec<Candidate> {
    let mut out = Vec::new();
    // App Paths 是 WOW64 共享键：WOW6432Node 下看到的和 64 位是同一份，再读一次会重复报告
    for root in [r"HKLM\SOFTWARE", r"HKCU\Software"] {
        let base = format!(r"{root}\Microsoft\Windows\CurrentVersion\App Paths");
        let Some(k) = open(&base) else { continue };
        for name in k.enum_keys().flatten() {
            let Ok(sub) = k.open_subkey(&name) else { continue };
            let Some(v) = default_str(&sub) else { continue };
            let Some(t) = quoted_target(&crate::inventory::parse::expand_env(&v)) else { continue };
            let target = format!(r"{base}\{name}");
            let mut c = Candidate::new(Group::BrokenRef, tr("路径", "App path"), LeftoverKind::RegKey, target, tr("程序路径 → 文件不存在", "App path → file missing"), paths(vec![t], wow(root)));
            c.name = Some(name);
            out.push(c);
        }
    }
    out
}

/// 一处 Classes 下的文件关联和右键菜单
pub fn classes(root: &str) -> Vec<Candidate> {
    let Some(rk) = open(root) else { return Vec::new() };
    let w = wow(root);
    let mut out = Vec::new();
    let names: Vec<String> = rk.enum_keys().flatten().collect();

    for n in &names {
        if n.starts_with('.') {
            // 扩展名下 OpenWithProgids 里指向不存在的 ProgID 的值；扩展名键本身和默认值不动
            let Ok(ow) = rk.open_subkey(format!(r"{n}\OpenWithProgids")) else { continue };
            for (pid, _) in ow.enum_values().flatten() {
                if pid.is_empty() {
                    continue;
                }
                let mut c = Candidate::new(
                    Group::BrokenRef,
                    tr("关联", "File type"),
                    LeftoverKind::RegValue,
                    format!(r"{root}\{n}\OpenWithProgids"),
                    tf!("{n} 的打开方式 → 「{pid}」已不存在", "{n} opens with → \"{pid}\", which no longer exists"),
                    Check::NoProgId(pid.clone()),
                );
                c.value = Some(pid.clone());
                c.name = Some(pid);
                out.push(c);
            }
        } else if !n.starts_with('{') && !n.eq_ignore_ascii_case("CLSID") && !MENU_BASES.iter().any(|b| b.eq_ignore_ascii_case(n)) {
            // ProgID：打开命令指向的程序不存在 → 整个 ProgID
            let Ok(cmd) = rk.open_subkey(format!(r"{n}\shell\open\command")) else { continue };
            let Some(line) = default_str(&cmd) else { continue };
            let Some(t) = target_of(&line) else { continue };
            let mut c = Candidate::new(Group::BrokenRef, tr("关联", "File type"), LeftoverKind::RegKey, format!(r"{root}\{n}"), tr("文件关联 → 程序已删除", "File association → program removed"), paths(vec![t], w));
            c.name = Some(n.clone());
            out.push(c);
        }
    }

    for base in MENU_BASES {
        let shell = format!(r"{root}\{base}\shell");
        if let Some(sk) = open(&shell) {
            for verb in sk.enum_keys().flatten() {
                let Ok(cmd) = sk.open_subkey(format!(r"{verb}\command")) else { continue };
                let Some(line) = default_str(&cmd) else { continue };
                let Some(t) = target_of(&line) else { continue };
                let mut c = Candidate::new(Group::BrokenRef, tr("右键", "Context menu"), LeftoverKind::RegKey, format!(r"{shell}\{verb}"), tr("右键菜单 → 程序已删除", "Context menu → program removed"), paths(vec![t], w));
                c.name = Some(verb);
                out.push(c);
            }
        }
        // 右键扩展：只删 handler 键，不连带删 CLSID
        let handlers = format!(r"{root}\{base}\shellex\ContextMenuHandlers");
        if let Some(hk) = open(&handlers) {
            for name in hk.enum_keys().flatten() {
                let clsid = if name.starts_with('{') {
                    name.clone()
                } else {
                    match hk.open_subkey(&name).ok().and_then(|k| default_str(&k)) {
                        Some(c) => c,
                        None => continue,
                    }
                };
                let Some(dll) = clsid_server(&clsid) else { continue };
                let mut c = Candidate::new(Group::BrokenRef, tr("右键", "Context menu"), LeftoverKind::RegKey, format!(r"{handlers}\{name}"), tr("右键菜单扩展 → 文件不存在", "Context menu extension → file missing"), paths(vec![dll], false));
                c.name = Some(name);
                out.push(c);
            }
        }
    }
    out
}

/// 64 位视图里 CLSID 的 InprocServer32
fn clsid_server(clsid: &str) -> Option<String> {
    if !clsid.starts_with('{') || clsid.contains('\\') {
        return None;
    }
    let k = open(&format!(r"HKCR\CLSID\{clsid}\InprocServer32"))?;
    quoted_target(&default_str(&k)?)
}

/// COM 组件：InprocServer32 / LocalServer32 指向的文件都不存在。最高「低」，默认不选。
pub fn clsids() -> Vec<Candidate> {
    let mut out = Vec::new();
    for (root, w) in CLSID_ROOTS {
        let Some(rk) = open(root) else { continue };
        for guid in rk.enum_keys().flatten() {
            if !guid.starts_with('{') {
                continue;
            }
            let mut ps = Vec::new();
            for (server, quote) in [("InprocServer32", true), ("LocalServer32", false)] {
                let Ok(s) = rk.open_subkey(format!(r"{guid}\{server}")) else { continue };
                let Some(v) = default_str(&s) else { continue };
                let t = if quote { quoted_target(&v) } else { target_of(&v) };
                match t {
                    Some(t) => ps.push(t),
                    // 有一个看不懂（如只写了 mscoree.dll），整项都不报
                    None => {
                        ps.clear();
                        break;
                    }
                }
            }
            if ps.is_empty() {
                continue;
            }
            let mut c = Candidate::new(Group::BrokenRef, "COM", LeftoverKind::RegKey, format!(r"{root}\{guid}"), tr("COM 组件 → 文件不存在，系统相关，默认不选", "COM component → file missing; system-related, not selected by default"), paths(ps, *w));
            c.cap = Confidence::Low;
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{evaluate, paths::fake::FakeFs};
    use winreg::enums::HKEY_CURRENT_USER;

    /// 在 HKCU\Software\UninstallProTest 下造一个假的 Classes，只读扫描
    #[test]
    fn classes_reader() {
        let _g = crate::TEST_REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sub = format!(r"Software\UninstallProTest\Classes{}", std::process::id());
        let root = format!(r"HKCU\{sub}");
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let (r, _) = hk.create_subkey(&sub).unwrap();
        let set = |path: &str, name: &str, v: &str| {
            r.create_subkey(path).unwrap().0.set_value(name, &v.to_string()).unwrap();
        };
        set(r".upt\OpenWithProgids", "Gone.Doc", "");
        set(r".upt\OpenWithProgids", "UPT.Doc", "");
        set(r"UPT.Doc\shell\open\command", "", r#""C:\UPTestGone\upt.exe" "%1""#);
        set(r"Live.Doc\shell\open\command", "", r#""C:\Windows\notepad.exe" "%1""#);
        set(r"*\shell\UPTest\command", "", r#""C:\UPTestGone\upt.exe" "%1""#);
        set(r"Directory\shell\Ok\command", "", r#""C:\Windows\notepad.exe" "%1""#);

        let found = classes(&root);
        let fs = FakeFs { files: vec![r"C:\Windows\notepad.exe"] };
        let f = evaluate(found, &fs, &|p| p == "UPT.Doc" || p == "Live.Doc");
        let targets: Vec<String> = f.iter().map(|x| format!("{}|{}", x.item.target, x.item.value.clone().unwrap_or_default())).collect();
        assert_eq!(f.len(), 3, "{targets:#?}");
        assert!(targets.contains(&format!(r"{root}\.upt\OpenWithProgids|Gone.Doc")));
        assert!(targets.contains(&format!(r"{root}\UPT.Doc|")));
        assert!(targets.contains(&format!(r"{root}\*\shell\UPTest|")));

        let _ = hk.delete_subkey_all(&sub);
        let _ = hk.delete_subkey(r"Software\UninstallProTest");
    }
}
