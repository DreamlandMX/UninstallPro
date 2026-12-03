//! 别的工具卸载后留下的键：SOFTWARE\厂商 或 SOFTWARE\厂商\产品 下有安装路径类的值，
//! 这些路径全都不存在，而且名字和现在装着的任何程序都对不上。最高「中」，默认不选。

use crate::i18n::tr;
use super::{Candidate, Check, Group};
use crate::cleanup::reg;
use crate::inventory::parse::expand_env;
use crate::leftovers::{Confidence, LeftoverKind};
use crate::names::{Keys, norm};
use winreg::RegKey;
use winreg::enums::{KEY_READ, REG_EXPAND_SZ, REG_SZ};

pub const SOFTWARE_ROOTS: &[(&str, bool)] =
    &[(r"HKLM\SOFTWARE", false), (r"HKLM\SOFTWARE\WOW6432Node", true), (r"HKCU\Software", false)];

/// 这些顶层键里放的是系统和各种程序共用的东西
const SKIP: &[&str] = &["microsoft", "classes", "policies", "wow6432node", "clients", "registeredapplications", "odbc", "windows", "uninstallpro"];

const MAX_SUBKEYS: usize = 500;

/// 值名是不是「安装路径」一类
pub fn is_path_value(name: &str) -> bool {
    matches!(
        norm(name).as_str(),
        "installdir" | "installpath" | "installlocation" | "installfolder" | "installdirectory" | "installroot"
            | "installationdir" | "installationpath" | "installationdirectory" | "installationfolder"
            | "apppath" | "exepath" | "programpath" | "programdir"
    )
}

/// 键里安装路径类的值（展开环境变量后）
fn path_values(k: &RegKey) -> Vec<String> {
    let mut out = Vec::new();
    for (name, v) in k.enum_values().flatten() {
        if !is_path_value(&name) || !matches!(v.vtype, REG_SZ | REG_EXPAND_SZ) {
            continue;
        }
        let u: Vec<u16> = v.bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let s = String::from_utf16_lossy(&u);
        let s = expand_env(s.trim_end_matches('\0').trim().trim_matches('"'));
        if !s.is_empty() {
            out.push(s);
        }
    }
    out
}

fn installed_top(installed: &[Keys], n: &str) -> bool {
    installed.iter().any(|k| k.matches_top(n))
}

fn installed_pair(installed: &[Keys], publisher: &str, product: &str) -> bool {
    installed.iter().any(|k| k.matches_top(product) || (k.matches_publisher(publisher) && k.matches_product(product)))
}

fn cand(target: String, name: String, ps: Vec<String>, wow: bool) -> Candidate {
    let mut c = Candidate::new(Group::Orphan, tr("键", "Key"), LeftoverKind::RegKey, target, tr("安装目录已不存在，没有对应的已安装程序", "Install folder is gone and no installed program matches"), Check::Paths { paths: ps, wow });
    c.name = Some(name);
    c.cap = Confidence::Medium;
    c
}

pub fn candidates(roots: &[(&str, bool)], installed: &[Keys]) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (root, wow) in roots {
        let Ok(rk) = reg::open(root, KEY_READ) else { continue };
        for n in rk.enum_keys().flatten() {
            if SKIP.contains(&norm(&n).as_str()) || installed_top(installed, &n) {
                continue;
            }
            let Ok(nk) = rk.open_subkey(&n) else { continue };
            let subs: Vec<String> = nk.enum_keys().flatten().take(MAX_SUBKEYS).collect();
            // 下面有属于已安装程序的子键：整个厂商键不能算
            let any_installed = subs.iter().any(|m| installed_pair(installed, &n, m));
            let ps = path_values(&nk);
            if !ps.is_empty() {
                if !any_installed {
                    out.push(cand(format!(r"{root}\{n}"), n.clone(), ps, *wow));
                }
                continue;
            }
            for m in &subs {
                if installed_pair(installed, &n, m) {
                    continue;
                }
                let Ok(mk) = nk.open_subkey(m) else { continue };
                let ps = path_values(&mk);
                if !ps.is_empty() {
                    out.push(cand(format!(r"{root}\{n}\{m}"), format!(r"{n}\{m}"), ps, *wow));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{evaluate, paths::fake::FakeFs};
    use std::path::Path;
    use winreg::enums::HKEY_CURRENT_USER;

    #[test]
    fn path_value_names() {
        assert!(is_path_value("InstallDir"));
        assert!(is_path_value("Install_Dir"));
        assert!(is_path_value("InstallLocation"));
        assert!(!is_path_value("Path"));
        assert!(!is_path_value("LastOpenPath"));
        assert!(!is_path_value(""));
    }

    /// 在 HKCU\Software\UninstallProTest 下造一个假的 SOFTWARE，只读扫描
    #[test]
    fn orphan_reader() {
        let _g = crate::TEST_REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let sub = format!(r"Software\UninstallProTest\Soft{}", std::process::id());
        let root = format!(r"HKCU\{sub}");
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let (r, _) = hk.create_subkey(&sub).unwrap();
        let set = |path: &str, name: &str, v: &str| {
            r.create_subkey(path).unwrap().0.set_value(name, &v.to_string()).unwrap();
        };
        set("GoneApp", "InstallDir", r"C:\UPTestGone\GoneApp");
        set("LiveApp", "InstallDir", r"C:\Live\LiveApp");
        set("Installed App", "InstallDir", r"C:\UPTestGone\Installed"); // 名字对上已安装的程序
        set(r"Vendor\Old", "InstallPath", r"C:\UPTestGone\Old");
        set(r"Vendor\Current", "InstallPath", r"C:\UPTestGone\Current"); // 已安装
        set(r"Mixed", "InstallDir", r"C:\UPTestGone\Mixed");
        set(r"Mixed\Installed App", "X", "1"); // 下面有已安装程序的子键
        set("Usb", "InstallDir", r"Z:\Apps\Usb");
        set("NoPath", "Theme", "dark");

        let installed = vec![
            Keys::from_parts("Installed App", None, None),
            Keys::from_parts("Vendor Current", Some("Vendor"), Some(Path::new(r"C:\Program Files\Vendor\Current"))),
        ];
        let roots = [(root.as_str(), false)];
        let found = candidates(&roots, &installed);
        let fs = FakeFs { files: vec![r"C:\Live\LiveApp"] };
        let f = evaluate(found, &fs, &|_| false);
        let mut t: Vec<&str> = f.iter().map(|x| x.item.target.as_str()).collect();
        t.sort();
        assert_eq!(t, vec![format!(r"{root}\GoneApp"), format!(r"{root}\Vendor\Old")], "{f:#?}");
        assert!(f.iter().all(|x| x.item.confidence == Confidence::Medium && !x.item.checked));

        let _ = hk.delete_subkey_all(&sub);
        let _ = hk.delete_subkey(r"Software\UninstallProTest");
    }
}
