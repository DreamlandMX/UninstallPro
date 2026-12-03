//! 启用 / 禁用：
//! - 开机自启：和任务管理器一样写 Explorer\StartupApproved（02 启用、03 禁用），不删 Run 值
//! - 服务：启动类型改成「禁用」，原来的类型记下来，启用时还原（不停止正在运行的服务，重启后生效）
//! - 计划任务：schtasks /Change /DISABLE、/ENABLE

use crate::i18n::tr;
use super::{Autorun, AutorunKind};
use crate::cleanup::{reg, system};
use std::collections::HashMap;
use std::path::PathBuf;
use winreg::RegKey;
use winreg::enums::{KEY_READ, KEY_WRITE};

const APPROVED: &str = r"Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// 开机自启项在 StartupApproved 里对应的（键, 值名）。RunOnce 没有对应项，返回 None。
pub fn approved_slot(location: &str) -> Option<(String, String)> {
    approved_slot_with(location, std::env::var("APPDATA").ok().as_deref(), std::env::var("ProgramData").ok().as_deref())
}

pub fn approved_slot_with(location: &str, appdata: Option<&str>, programdata: Option<&str>) -> Option<(String, String)> {
    let runs = [
        (r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run\", r"HKLM\SOFTWARE", "Run32"),
        (r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\", r"HKLM\SOFTWARE", "Run"),
        (r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\", r"HKCU\Software", "Run"),
    ];
    for (prefix, root, sub) in runs {
        if starts_with_ci(location, prefix) {
            let name = &location[prefix.len()..];
            return (!name.is_empty()).then(|| (format!(r"{root}\{APPROVED}\{sub}"), name.to_string()));
        }
    }
    if location.starts_with("HK") {
        return None; // RunOnce
    }
    let file = location.rsplit('\\').next()?.to_string();
    let under = |base: Option<&str>| base.is_some_and(|b| starts_with_ci(location, &format!("{}\\", b.trim_end_matches('\\'))));
    if under(appdata) {
        Some((format!(r"HKCU\Software\{APPROVED}\StartupFolder"), file))
    } else if under(programdata) {
        Some((format!(r"HKLM\SOFTWARE\{APPROVED}\StartupFolder"), file))
    } else {
        None
    }
}

/// 第一个字节是偶数（02、06）= 启用，奇数（03、07）= 禁用；没有这个值 = 启用
pub fn approved_enabled(data: &[u8]) -> bool {
    data.first().is_none_or(|b| b & 1 == 0)
}

/// 任务管理器写的格式：12 字节，禁用时后 8 字节是禁用的时间（FILETIME）
pub fn approved_bytes(enabled: bool, filetime: u64) -> Vec<u8> {
    let mut v = vec![if enabled { 2 } else { 3 }, 0, 0, 0];
    v.extend_from_slice(&if enabled { 0 } else { filetime }.to_le_bytes());
    v
}

pub fn read_approved(key: &str, value: &str) -> bool {
    reg::open(key, KEY_READ)
        .ok()
        .and_then(|k| k.get_raw_value(value).ok())
        .map(|v| approved_enabled(&v.bytes))
        .unwrap_or(true)
}

fn filetime_now() -> u64 {
    // 1601-01-01 到 1970-01-01 的 100ns 数
    (crate::cleanup::journal::now_ms().max(0) as u64) * 10_000 + 116_444_736_000_000_000
}

pub fn write_approved(key: &str, value: &str, enabled: bool) -> Result<(), String> {
    let (hive, _, rest) = reg::split(key).ok_or(tr("无效的注册表路径", "Invalid registry path"))?;
    let (k, _) = RegKey::predef(hive).create_subkey_with_flags(rest, KEY_READ | KEY_WRITE).map_err(|e| e.to_string())?;
    let data = winreg::RegValue { bytes: approved_bytes(enabled, filetime_now()).into(), vtype: winreg::enums::RegType::REG_BINARY };
    k.set_raw_value(value, &data).map_err(|e| e.to_string())
}

// ---------- 服务原来的启动类型 ----------

fn starts_file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("UninstallPro").join("service-start.json"))
}

fn load_starts() -> HashMap<String, u32> {
    starts_file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_starts(m: &HashMap<String, u32>) -> Result<(), String> {
    let f = starts_file().ok_or(tr("找不到 LOCALAPPDATA", "LOCALAPPDATA not found"))?;
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(f, serde_json::to_vec_pretty(m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn service_name(location: &str) -> Result<&str, String> {
    location.rsplit('\\').next().filter(|s| !s.is_empty()).ok_or_else(|| tr("无效的服务", "Invalid service").into())
}

pub fn set_enabled(a: &Autorun, on: bool) -> Result<(), String> {
    if let Some(why) = &a.locked {
        return Err(why.clone());
    }
    if a.enabled == on {
        return Ok(());
    }
    match a.kind {
        AutorunKind::Startup => {
            let (k, v) = approved_slot(&a.location).ok_or(tr("这一项不能禁用", "This item can't be disabled"))?;
            write_approved(&k, &v, on)
        }
        AutorunKind::Task => system::set_task_enabled(&a.name, on),
        AutorunKind::Service => {
            let name = service_name(&a.location)?;
            let key = name.to_ascii_lowercase();
            let mut m = load_starts();
            if on {
                // 没记下来（比如是别的工具禁用的）就改成「手动」
                let start = m.get(&key).copied().filter(|s| (2..=3).contains(s)).unwrap_or(3);
                system::set_service_start(name, start)?;
                m.remove(&key);
                let _ = save_starts(&m);
                Ok(())
            } else {
                let cur = system::query_service_config(name)?.start_type;
                m.insert(key, cur);
                // 先记下再改：记不下来就不改，免得以后还原不了
                save_starts(&m)?;
                system::set_service_start(name, 4)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AD: &str = r"C:\Users\u\AppData\Roaming";
    const PD: &str = r"C:\ProgramData";

    #[test]
    fn slots() {
        let s = |l: &str| approved_slot_with(l, Some(AD), Some(PD));
        assert_eq!(
            s(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\Foo"),
            Some((format!(r"HKLM\SOFTWARE\{APPROVED}\Run"), "Foo".into()))
        );
        assert_eq!(
            s(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run\Bar"),
            Some((format!(r"HKLM\SOFTWARE\{APPROVED}\Run32"), "Bar".into()))
        );
        assert_eq!(
            s(r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run\A\B"),
            Some((format!(r"HKCU\Software\{APPROVED}\Run"), r"A\B".into()))
        );
        assert_eq!(s(r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce\X"), None);
        assert_eq!(
            s(&format!(r"{AD}\Microsoft\Windows\Start Menu\Programs\Startup\App.lnk")),
            Some((format!(r"HKCU\Software\{APPROVED}\StartupFolder"), "App.lnk".into()))
        );
        assert_eq!(
            s(&format!(r"{PD}\Microsoft\Windows\Start Menu\Programs\Startup\All.lnk")),
            Some((format!(r"HKLM\SOFTWARE\{APPROVED}\StartupFolder"), "All.lnk".into()))
        );
        assert_eq!(s(r"D:\Elsewhere\x.lnk"), None);
    }

    #[test]
    fn bytes() {
        assert!(approved_enabled(&[]));
        assert!(approved_enabled(&[2, 0, 0, 0]));
        assert!(approved_enabled(&[6, 0, 0, 0]));
        assert!(!approved_enabled(&[3, 0, 0, 0]));
        assert!(!approved_enabled(&[7]));
        let off = approved_bytes(false, 0x0102030405060708);
        assert_eq!(off.len(), 12);
        assert_eq!(&off[..4], &[3, 0, 0, 0]);
        assert_eq!(&off[4..], &0x0102030405060708u64.to_le_bytes());
        assert_eq!(approved_bytes(true, 99), vec![2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    /// 只在 HKCU\Software\UninstallProTest 下读写
    #[test]
    fn read_write() {
        let key = r"HKCU\Software\UninstallProTest\StartupApproved";
        let _ = RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(r"Software\UninstallProTest\StartupApproved");
        assert!(read_approved(key, "Foo"), "没有值时算启用");
        write_approved(key, "Foo", false).unwrap();
        assert!(!read_approved(key, "Foo"));
        let raw = reg::open(key, KEY_READ).unwrap().get_raw_value("Foo").unwrap();
        assert_eq!(raw.vtype, winreg::enums::RegType::REG_BINARY);
        assert_eq!(raw.bytes.len(), 12);
        assert!(u64::from_le_bytes(raw.bytes[4..].try_into().unwrap()) > 116_444_736_000_000_000);
        write_approved(key, "Foo", true).unwrap();
        assert!(read_approved(key, "Foo"));
        RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(r"Software\UninstallProTest\StartupApproved").unwrap();
    }
}
