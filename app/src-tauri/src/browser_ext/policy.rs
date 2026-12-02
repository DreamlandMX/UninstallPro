//! 策略强制安装的扩展：HKLM / HKCU\SOFTWARE\Policies\<浏览器>\ExtensionInstallForcelist。
//! 也读「外部扩展」登记（HKLM/HKCU\SOFTWARE\(WOW6432Node\)<浏览器>\Extensions\<id>），它们指向的文件用来判断是哪个程序塞进来的。

use super::{Browser, PolicyEntry};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

fn vendor(b: Browser) -> &'static str {
    match b {
        Browser::Chrome => r"Google\Chrome",
        Browser::Edge => r"Microsoft\Edge",
        Browser::Brave => r"BraveSoftware\Brave",
        Browser::Firefox => r"Mozilla\Firefox",
    }
}

/// 「扩展 id;更新地址」里的 id
pub fn ext_id_of(data: &str) -> String {
    data.split(';').next().unwrap_or("").trim().to_string()
}

/// 本机所有强制安装策略项
pub fn list() -> Vec<PolicyEntry> {
    let mut out = Vec::new();
    for b in super::CHROMIUM {
        for (hive, name) in [(HKEY_LOCAL_MACHINE, "HKLM"), (HKEY_CURRENT_USER, "HKCU")] {
            let sub = format!(r"SOFTWARE\Policies\{}\ExtensionInstallForcelist", vendor(b));
            let Ok(k) = RegKey::predef(hive).open_subkey_with_flags(&sub, KEY_READ | KEY_WOW64_64KEY) else { continue };
            for (value, _) in k.enum_values().flatten() {
                let Ok(data) = k.get_value::<String, _>(&value) else { continue };
                let ext_id = ext_id_of(&data);
                if ext_id.is_empty() {
                    continue;
                }
                out.push(PolicyEntry { browser: b, ext_id, key: format!(r"{name}\{sub}"), value, data });
            }
        }
    }
    out
}

/// 把扩展塞进浏览器的文件：策略里的 file:/// 更新地址、外部扩展登记的 path / 更新清单
#[derive(Debug, Clone)]
pub struct Injected {
    pub browser: Browser,
    pub ext_id: String,
    /// 本机文件路径
    pub file: String,
    pub forced: bool,
}

/// file:///C:/Program%20Files/Foo/update.xml → C:\Program Files\Foo\update.xml
pub fn file_url_path(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("file:///").or_else(|| url.trim().strip_prefix("file://"))?;
    let mut out = Vec::new();
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    Some(String::from_utf8_lossy(&out).replace('/', "\\"))
}

pub fn injected(policies: &[PolicyEntry]) -> Vec<Injected> {
    let mut out: Vec<Injected> = policies
        .iter()
        .filter_map(|p| {
            let url = p.data.split_once(';')?.1;
            Some(Injected { browser: p.browser, ext_id: p.ext_id.clone(), file: file_url_path(url)?, forced: true })
        })
        .collect();
    for b in super::CHROMIUM {
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for flags in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
                let sub = format!(r"SOFTWARE\{}\Extensions", vendor(b));
                let Ok(k) = RegKey::predef(hive).open_subkey_with_flags(&sub, KEY_READ | flags) else { continue };
                for id in k.enum_keys().flatten() {
                    let Ok(e) = k.open_subkey_with_flags(&id, KEY_READ | flags) else { continue };
                    let file = e
                        .get_value::<String, _>("path")
                        .ok()
                        .or_else(|| e.get_value::<String, _>("update_url").ok().and_then(|u| file_url_path(&u)));
                    if let Some(file) = file.filter(|f| !f.trim().is_empty()) {
                        if !out.iter().any(|x| x.browser == b && x.ext_id == id && x.file.eq_ignore_ascii_case(&file)) {
                            out.push(Injected { browser: b, ext_id: id.clone(), file, forced: false });
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entries() {
        assert_eq!(ext_id_of("abc;https://clients2.google.com/service/update2/crx"), "abc");
        assert_eq!(ext_id_of(" abc "), "abc");
        assert_eq!(file_url_path("file:///C:/Program%20Files/Foo/update.xml").as_deref(), Some(r"C:\Program Files\Foo\update.xml"));
        assert_eq!(file_url_path("https://x/y"), None);
        let p = PolicyEntry {
            browser: Browser::Chrome,
            ext_id: "a".into(),
            key: "k".into(),
            value: "1".into(),
            data: "a;file:///D:/Bad/ext.xml".into(),
        };
        let inj = injected(std::slice::from_ref(&p));
        assert!(inj.iter().any(|i| i.forced && i.file == r"D:\Bad\ext.xml"));
    }
}
