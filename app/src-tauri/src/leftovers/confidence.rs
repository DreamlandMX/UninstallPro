//! 残留的把握分级。
//!
//! - 高：卸载前记录过、卸载后还在，且没有别的程序在用
//! - 中：只是按名字匹配上的；或者关联项指向的文件还在（卸载程序可能有意保留）
//! - 低：被其他已安装程序共用 / 也可能属于其他程序；驱动
//!
//! 只有「高」默认勾选；COM 组件（CLSID）一律不默认勾选。

use super::{Confidence, LeftoverKind};
use crate::links::LinkKind;

/// 卸载前记录的文件夹
pub fn recorded_dir(shared_before: bool, used_by_other: bool) -> Confidence {
    if shared_before || used_by_other { Confidence::Low } else { Confidence::High }
}

/// 关联项（服务、任务、开机自启、右键菜单、文件关联…）：看它指向的文件还在不在
pub fn link(kind: LinkKind, target_exists: bool, used_by_other: bool) -> Confidence {
    if used_by_other {
        return Confidence::Low;
    }
    match (kind, target_exists) {
        (LinkKind::Driver, false) => Confidence::Medium,
        (LinkKind::Driver, true) => Confidence::Low,
        (_, false) => Confidence::High,
        (_, true) => Confidence::Medium,
    }
}

/// 卸载前记录的注册表键（卸载项、以程序名命名的键）
pub fn recorded_key(used_by_other: bool) -> Confidence {
    if used_by_other { Confidence::Low } else { Confidence::High }
}

/// 卸载后才按名字找到的
pub fn name_only(used_by_other: bool) -> Confidence {
    if used_by_other { Confidence::Low } else { Confidence::Medium }
}

pub fn default_checked(c: Confidence, kind: LeftoverKind, target: &str, blocked: bool) -> bool {
    if blocked || c != Confidence::High {
        return false;
    }
    let t = target.to_ascii_lowercase();
    let clsid = matches!(kind, LeftoverKind::RegKey) && (t.contains(r"\clsid\") || t.contains(r"\typelib\") || t.contains(r"\interface\"));
    !clsid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        assert_eq!(recorded_dir(false, false), Confidence::High);
        assert_eq!(recorded_dir(true, false), Confidence::Low);
        assert_eq!(recorded_dir(false, true), Confidence::Low);

        assert_eq!(link(LinkKind::Service, false, false), Confidence::High);
        assert_eq!(link(LinkKind::Service, true, false), Confidence::Medium);
        assert_eq!(link(LinkKind::Startup, false, true), Confidence::Low);
        assert_eq!(link(LinkKind::Driver, false, false), Confidence::Medium);
        assert_eq!(link(LinkKind::Driver, true, false), Confidence::Low);

        assert_eq!(name_only(false), Confidence::Medium);
        assert_eq!(name_only(true), Confidence::Low);
    }

    #[test]
    fn checked_by_default() {
        assert!(default_checked(Confidence::High, LeftoverKind::Dir, r"C:\Program Files\X", false));
        assert!(!default_checked(Confidence::Medium, LeftoverKind::Dir, r"C:\Program Files\X", false));
        assert!(!default_checked(Confidence::High, LeftoverKind::Dir, r"C:\Program Files\X", true));
        assert!(!default_checked(Confidence::High, LeftoverKind::RegKey, r"HKCR\CLSID\{1}", false));
        assert!(!default_checked(Confidence::High, LeftoverKind::RegKey, r"HKLM\SOFTWARE\Classes\CLSID\{1}", false));
        assert!(default_checked(Confidence::High, LeftoverKind::RegKey, r"HKCU\Software\X", false));
    }
}
