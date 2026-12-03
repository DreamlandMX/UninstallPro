//! 注册表：备份成 .reg、删除、从 .reg 还原。
//!
//! 键用系统自带的 `reg export` 导出（格式与双击导入完全兼容）；单个值（如开机自启项）自己写 .reg。
//! 路径一律是显示用的写法：HKLM\…、HKCU\…、HKCR\…；HKLM\SOFTWARE\WOW6432Node\… 直接按字面访问。

use crate::i18n::tr;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use winreg::RegKey;
use winreg::enums::*;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hive(name: &str) -> Option<(winreg::HKEY, &'static str)> {
    Some(match name.to_ascii_uppercase().as_str() {
        "HKLM" => (HKEY_LOCAL_MACHINE, "HKEY_LOCAL_MACHINE"),
        "HKCU" => (HKEY_CURRENT_USER, "HKEY_CURRENT_USER"),
        "HKCR" => (HKEY_CLASSES_ROOT, "HKEY_CLASSES_ROOT"),
        _ => return None,
    })
}

pub(crate) fn split(path: &str) -> Option<(winreg::HKEY, &'static str, &str)> {
    let (h, rest) = path.split_once('\\')?;
    let (k, long) = hive(h)?;
    Some((k, long, rest))
}

pub fn open(path: &str, access: u32) -> std::io::Result<RegKey> {
    let (h, _, sub) = split(path).ok_or_else(|| std::io::Error::other(tr("无效的注册表路径", "Invalid registry path")))?;
    RegKey::predef(h).open_subkey_with_flags(sub, access | KEY_WOW64_64KEY)
}

pub fn key_exists(path: &str) -> bool {
    open(path, KEY_READ).is_ok()
}

pub fn value_exists(key: &str, value: &str) -> bool {
    open(key, KEY_READ).map(|k| k.get_raw_value(value).is_ok()).unwrap_or(false)
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.creation_flags(CREATE_NO_WINDOW).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr);
        Err(format!("{} ({})", msg.trim(), out.status.code().unwrap_or(-1)))
    }
}

/// `reg export`，覆盖已有文件
pub fn export_key(path: &str, file: &Path) -> Result<(), String> {
    run(Command::new("reg.exe").arg("export").arg(path).arg(file).arg("/y").arg("/reg:64"))?;
    let len = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    if len < 10 {
        return Err(tr("备份文件是空的", "Backup file is empty").into());
    }
    Ok(())
}

pub fn import(file: &Path) -> Result<(), String> {
    run(Command::new("reg.exe").arg("import").arg(file).arg("/reg:64"))
}

/// 把一个值写成 .reg（UTF-16 LE 带 BOM，和 regedit 导出的一样）
pub fn export_value(key: &str, value: &str, file: &Path) -> Result<(), String> {
    let (_, long, sub) = split(key).ok_or(tr("无效的注册表路径", "Invalid registry path"))?;
    let k = open(key, KEY_READ).map_err(|e| e.to_string())?;
    let v = k.get_raw_value(value).map_err(|e| e.to_string())?;
    let text = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[{long}\\{sub}]\r\n{}\r\n",
        value_line(value, v.vtype as u32, &v.bytes)
    );
    let mut bytes = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(file, bytes).map_err(|e| e.to_string())
}

/// 把多个键 / 值导出合并成一个 .reg 文件（UTF-16 LE 带 BOM）。返回导出了几项。
pub fn export_many(items: &[(String, Option<String>)], file: &Path) -> Result<usize, String> {
    let tmp = std::env::temp_dir().join(format!("uninstallpro-export-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let mut text = String::from("Windows Registry Editor Version 5.00\r\n");
    let mut n = 0;
    for (i, (key, value)) in items.iter().enumerate() {
        let f = tmp.join(format!("{i}.reg"));
        let r = match value {
            Some(v) => export_value(key, v, &f),
            None => export_key(key, &f),
        };
        if r.is_err() {
            continue;
        }
        let Ok(b) = std::fs::read(&f) else { continue };
        let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let s = String::from_utf16_lossy(&u);
        let s = s.trim_start_matches('\u{feff}');
        // 去掉第一行的文件头
        let body = s.split_once('\n').map(|x| x.1).unwrap_or("");
        text.push_str("\r\n");
        text.push_str(body.trim_matches(['\r', '\n']));
        text.push_str("\r\n");
        n += 1;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    if n == 0 {
        return Err(tr("没有能导出的项", "Nothing to export").into());
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let mut bytes = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(file, bytes).map_err(|e| e.to_string())?;
    Ok(n)
}

/// 预览一个键里的值：(值名, 内容)，最多 `limit` 个；以及子键数量
pub fn preview(key: &str, only: Option<&str>, limit: usize) -> Result<(Vec<(String, String)>, usize, usize), String> {
    let k = open(key, KEY_READ).map_err(|e| e.to_string())?;
    let mut vals = Vec::new();
    let mut total = 0;
    for (name, v) in k.enum_values().flatten() {
        if only.is_some_and(|o| !o.eq_ignore_ascii_case(&name)) {
            continue;
        }
        total += 1;
        if vals.len() >= limit {
            continue;
        }
        let data = match v.vtype as u32 {
            1 | 2 | 7 => {
                let u: Vec<u16> = v.bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&u).trim_end_matches('\0').replace('\0', " · ")
            }
            4 if v.bytes.len() == 4 => {
                let d = u32::from_le_bytes([v.bytes[0], v.bytes[1], v.bytes[2], v.bytes[3]]);
                format!("0x{d:08x} ({d})")
            }
            _ => {
                let h = hex(&v.bytes[..v.bytes.len().min(32)]);
                if v.bytes.len() > 32 { format!("{h}…") } else { h }
            }
        };
        let data: String = if data.chars().count() > 300 { data.chars().take(300).chain(['…']).collect() } else { data };
        vals.push((if name.is_empty() { tr("(默认)", "(Default)").into() } else { name }, data));
    }
    let subkeys = if only.is_some() { 0 } else { k.enum_keys().count() };
    Ok((vals, total, subkeys))
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// .reg 里的一行：REG_SZ 和 REG_DWORD 用可读写法，其他类型用 hex(n)
pub fn value_line(name: &str, vtype: u32, data: &[u8]) -> String {
    let n = format!("\"{}\"", esc(name));
    match vtype {
        1 => {
            let u: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let s = String::from_utf16_lossy(&u);
            let s = s.trim_end_matches('\0');
            if s.contains(['\r', '\n']) {
                format!("{n}=hex(1):{}", hex(data))
            } else {
                format!("{n}=\"{}\"", esc(s))
            }
        }
        4 if data.len() == 4 => format!("{n}=dword:{:08x}", u32::from_le_bytes([data[0], data[1], data[2], data[3]])),
        3 => format!("{n}=hex:{}", hex(data)),
        t => format!("{n}=hex({t:x}):{}", hex(data)),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(",")
}

/// 删除整个键（含子键）。HKCR 是 HKLM 和 HKCU 的合并视图，两边都有时要删两次。
pub fn delete_key(path: &str) -> Result<(), String> {
    let (h, _, sub) = split(path).ok_or(tr("无效的注册表路径", "Invalid registry path"))?;
    let (parent, name) = match sub.rsplit_once('\\') {
        Some((p, n)) => (Some(p), n),
        None => (None, sub),
    };
    for _ in 0..2 {
        let base = RegKey::predef(h);
        let p = match parent {
            Some(p) => base.open_subkey_with_flags(p, KEY_ALL_ACCESS | KEY_WOW64_64KEY).map_err(|e| e.to_string())?,
            None => base,
        };
        p.delete_subkey_all(name).map_err(|e| e.to_string())?;
        if !key_exists(path) {
            return Ok(());
        }
    }
    Err(tr("删除后仍然存在", "Still exists after deletion").into())
}

pub fn delete_value(key: &str, value: &str) -> Result<(), String> {
    let k = open(key, KEY_SET_VALUE | KEY_READ).map_err(|e| e.to_string())?;
    k.delete_value(value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_lines() {
        let sz: Vec<u8> = "C:\\A \"b\"\0".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(value_line("Run", 1, &sz), r#""Run"="C:\\A \"b\"""#);
        assert_eq!(value_line("D", 4, &[1, 0, 0, 0]), r#""D"=dword:00000001"#);
        assert_eq!(value_line("B", 3, &[0xab, 0x01]), r#""B"=hex:ab,01"#);
        assert_eq!(value_line("E", 2, &[0x41, 0]), r#""E"=hex(2):41,00"#);
    }

    /// 在 HKCU\Software\UninstallProTest 下完整走一遍：备份 → 删除 → 还原
    #[test]
    fn backup_delete_restore_roundtrip() {
        let _g = crate::TEST_REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = r"HKCU\Software\UninstallProTest";
        let key = format!(r"{root}\RoundTrip{}", std::process::id());
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(&key["HKCU\\".len()..])
            .unwrap();
        k.set_value("Path", &r"C:\Program Files\X\x.exe".to_string()).unwrap();
        k.set_value("Count", &7u32).unwrap();
        k.create_subkey("Sub").unwrap().0.set_value("Name", &"中文 \"q\"".to_string()).unwrap();

        let dir = std::env::temp_dir().join(format!("uninstallpro-reg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // 整个键
        let f = dir.join("key.reg");
        export_key(&key, &f).unwrap();
        delete_key(&key).unwrap();
        assert!(!key_exists(&key));
        import(&f).unwrap();
        let k = open(&key, KEY_READ).unwrap();
        assert_eq!(k.get_value::<u32, _>("Count").unwrap(), 7);
        let s: String = open(&format!(r"{key}\Sub"), KEY_READ).unwrap().get_value("Name").unwrap();
        assert_eq!(s, "中文 \"q\"");

        // 单个值
        let f = dir.join("value.reg");
        export_value(&key, "Path", &f).unwrap();
        delete_value(&key, "Path").unwrap();
        assert!(!value_exists(&key, "Path"));
        import(&f).unwrap();
        let s: String = open(&key, KEY_READ).unwrap().get_value("Path").unwrap();
        assert_eq!(s, r"C:\Program Files\X\x.exe");

        delete_key(&key).unwrap();
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(&root["HKCU\\".len()..]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
