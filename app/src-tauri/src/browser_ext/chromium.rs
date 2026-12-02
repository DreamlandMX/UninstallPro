//! Chrome / Edge / Brave：每个配置文件的 Preferences 和 Secure Preferences（新版本把扩展设置放在后者）里
//! `extensions.settings.<id>`；名称、版本、权限从扩展目录的 manifest.json 读（`__MSG_x__` 按语言文件解析）。只读。

use super::{Browser, Extension, Source, is_all_sites};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Profile {
    pub dir: PathBuf,
    pub dir_name: String,
    pub display: String,
}

pub fn read_json(p: &Path) -> Option<Value> {
    let bytes = std::fs::read(p).ok()?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    serde_json::from_slice(bytes).ok()
}

/// User Data 下的配置文件：有 Preferences 的子文件夹；显示名来自 Local State
pub fn profiles(user_data: &Path) -> Vec<Profile> {
    let names: HashMap<String, String> = read_json(&user_data.join("Local State"))
        .and_then(|v| {
            v.pointer("/profile/info_cache").and_then(Value::as_object).map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.get("name").and_then(Value::as_str).map(|n| (k.clone(), n.to_string())))
                    .collect()
            })
        })
        .unwrap_or_default();
    let Ok(rd) = std::fs::read_dir(user_data) else { return Vec::new() };
    let mut out: Vec<Profile> = rd
        .flatten()
        .filter(|e| e.path().join("Preferences").is_file())
        .map(|e| {
            let dir_name = e.file_name().to_string_lossy().into_owned();
            let display = names.get(&dir_name).cloned().unwrap_or_else(|| dir_name.clone());
            Profile { dir: e.path(), dir_name, display }
        })
        .filter(|p| !matches!(p.dir_name.as_str(), "System Profile" | "Guest Profile"))
        .collect();
    out.sort_by(|a, b| (a.dir_name != "Default").cmp(&(b.dir_name != "Default")).then(a.dir_name.cmp(&b.dir_name)));
    out
}

pub fn read_browser(b: Browser, user_data: &Path) -> Vec<Extension> {
    profiles(user_data).iter().flat_map(|p| read_profile(b, p)).collect()
}

/// 合并两个文件里的 extensions.settings；同一个键以 Secure Preferences 为准
pub fn merged_settings(profile_dir: &Path) -> Map<String, Value> {
    let mut out: Map<String, Value> = Map::new();
    for f in ["Secure Preferences", "Preferences"] {
        let Some(v) = read_json(&profile_dir.join(f)) else { continue };
        let Some(m) = v.pointer("/extensions/settings").and_then(Value::as_object) else { continue };
        for (id, s) in m {
            let Some(s) = s.as_object() else { continue };
            let slot = out.entry(id.clone()).or_insert_with(|| Value::Object(Map::new()));
            if let Some(slot) = slot.as_object_mut() {
                for (k, v) in s {
                    slot.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
    }
    out
}

pub fn read_profile(b: Browser, p: &Profile) -> Vec<Extension> {
    let ext_dir = p.dir.join("Extensions");
    let mut out: Vec<Extension> = merged_settings(&p.dir)
        .iter()
        .filter_map(|(id, s)| parse_entry(b, p, &ext_dir, id, s))
        .collect();
    out.sort_by(|a, b| a.ext_id.cmp(&b.ext_id));
    out
}

/// Chromium 的 location 值（extensions/common/mojom/manifest.mojom）
fn source_of(location: i64) -> Option<Source> {
    Some(match location {
        1 => Source::Store,
        4 | 8 => Source::Local,
        7 | 9 => Source::Policy,
        2 | 3 | 6 => Source::External,
        // 5 / 10：浏览器自带的组件（PDF 阅读器等），不列出
        5 | 10 => return None,
        _ => Source::Other,
    })
}

fn disabled(s: &Value) -> bool {
    let reasons = match s.get("disable_reasons") {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(Value::Array(a)) => !a.is_empty(),
        _ => false,
    };
    reasons || s.get("state").and_then(Value::as_i64) == Some(0)
}

/// Chromium 时间戳：1601 年起的微秒数（字符串）
fn chromium_time(s: &Value) -> Option<String> {
    let raw = ["first_install_time", "install_time"].iter().find_map(|k| s.get(*k)).and_then(|v| match v {
        Value::String(s) => s.parse::<i64>().ok(),
        Value::Number(n) => n.as_i64(),
        _ => None,
    })?;
    const EPOCH_DIFF_US: i64 = 11_644_473_600_000_000;
    super::date_from_unix_ms((raw - EPOCH_DIFF_US) / 1000)
}

fn parse_entry(b: Browser, p: &Profile, ext_dir: &Path, id: &str, s: &Value) -> Option<Extension> {
    let source = source_of(s.get("location").and_then(Value::as_i64).unwrap_or(0))?;
    let path = s.get("path").and_then(Value::as_str).map(|x| {
        let x = PathBuf::from(x);
        if x.is_absolute() { x } else { ext_dir.join(x) }
    });
    let manifest = s
        .get("manifest")
        .filter(|m| m.is_object())
        .cloned()
        .or_else(|| path.as_ref().and_then(|d| read_json(&d.join("manifest.json"))));
    // 只有一些零散设置、既没有 manifest 也没有路径的，是已经卸载的扩展留下的
    let manifest = manifest?;
    if manifest.get("theme").is_some() {
        return None;
    }
    let default_locale = manifest.get("default_locale").and_then(Value::as_str);
    let text = |k: &str| {
        manifest
            .get(k)
            .and_then(Value::as_str)
            .map(|v| localize(v, path.as_deref(), default_locale))
            .filter(|v| !v.trim().is_empty())
    };
    let permissions = permissions(&manifest);
    Some(Extension {
        uid: format!("{}|{}|{}", b.label(), p.dir_name, id),
        ext_id: id.to_string(),
        browser: b,
        profile: Some(p.display.clone()),
        profile_dir: Some(p.dir_name.clone()),
        name: text("name").or_else(|| text("short_name")),
        version: manifest.get("version").and_then(Value::as_str).map(String::from),
        description: text("description"),
        enabled: !disabled(s),
        installed: true,
        source,
        all_sites: permissions.iter().any(|x| is_all_sites(x)),
        permissions,
        install_date: chromium_time(s),
        path: path.map(|x| x.to_string_lossy().into_owned()),
        policies: Vec::new(),
    })
}

/// manifest 里的 permissions + host_permissions + content_scripts 的 matches（只取字符串）
pub fn permissions(m: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |v: &Value| {
        if let Some(a) = v.as_array() {
            for x in a.iter().filter_map(Value::as_str) {
                if !out.iter().any(|y| y == x) {
                    out.push(x.to_string());
                }
            }
        }
    };
    for k in ["permissions", "host_permissions"] {
        if let Some(v) = m.get(k) {
            push(v);
        }
    }
    if let Some(cs) = m.get("content_scripts").and_then(Value::as_array) {
        for c in cs {
            if let Some(v) = c.get("matches") {
                push(v);
            }
        }
    }
    out
}

/// `__MSG_appName__` → _locales/<语言>/messages.json 里的 appName（键不区分大小写）
pub fn localize(s: &str, dir: Option<&Path>, default_locale: Option<&str>) -> String {
    let Some(key) = s.strip_prefix("__MSG_").and_then(|r| r.strip_suffix("__")) else { return s.to_string() };
    let Some(dir) = dir else { return String::new() };
    let mut locales: Vec<String> = vec!["zh_CN".into(), "zh".into()];
    if let Some(d) = default_locale {
        locales.push(d.to_string());
    }
    locales.extend(["en".to_string(), "en_US".to_string()]);
    for loc in locales {
        let Some(v) = read_json(&dir.join("_locales").join(&loc).join("messages.json")) else { continue };
        let Some(m) = v.as_object() else { continue };
        if let Some(msg) = m
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .and_then(|(_, v)| v.get("message"))
            .and_then(Value::as_str)
        {
            return msg.to_string();
        }
    }
    String::new()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    pub fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("up-ext-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    pub fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    /// 伪造一个 User Data：Default 有三个扩展（商店、开发者模式、组件），Profile 1 有一个被禁用的
    pub fn fake_user_data() -> PathBuf {
        let ud = tmp("chromium");
        write(&ud.join("Local State"), r#"{"profile":{"info_cache":{"Default":{"name":"工作"},"Profile 1":{"name":"个人"}}}}"#);
        let def = ud.join("Default");
        let a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let c = "cccccccccccccccccccccccccccccccc";
        write(&def.join("Preferences"), &format!(r#"{{"extensions":{{"settings":{{
            "{a}":{{"location":1,"path":"{a}\\1.2.0_0","from_webstore":true,"state":1}},
            "mhjfbmdgcfjbbpaeojofohoefgiehjai":{{"location":5,"manifest":{{"name":"Chrome PDF Viewer","version":"1"}}}},
            "dddddddddddddddddddddddddddddddd":{{"content_settings":[]}}
        }}}}}}"#));
        // Secure Preferences：c 只在这里；a 的禁用原因也在这里（以它为准）
        write(&def.join("Secure Preferences"), &format!(r#"{{"extensions":{{"settings":{{
            "{a}":{{"disable_reasons":[],"first_install_time":"13350000000000000"}},
            "{c}":{{"location":4,"path":"{}","disable_reasons":0}}
        }}}}}}"#, ud.join("unpacked").to_string_lossy().replace('\\', "\\\\")));
        write(&def.join(format!(r"Extensions\{a}\1.2.0_0\manifest.json")), r#"{"name":"__MSG_extName__","version":"1.2.0","default_locale":"en",
            "permissions":["tabs","storage"],"host_permissions":["<all_urls>"],"description":"__MSG_desc__"}"#);
        write(&def.join(format!(r"Extensions\{a}\1.2.0_0\_locales\en\messages.json")), r#"{"extName":{"message":"Adblock X"},"desc":{"message":"blocks ads"}}"#);
        write(&def.join(format!(r"Extensions\{a}\1.2.0_0\_locales\zh_CN\messages.json")), "\u{feff}{\"EXTNAME\":{\"message\":\"广告拦截 X\"}}");
        write(&ud.join(r"unpacked\manifest.json"), r#"{"name":"My Dev Tool","version":"0.1","content_scripts":[{"matches":["https://example.com/*"]}]}"#);

        let p1 = ud.join("Profile 1");
        write(&p1.join("Preferences"), &format!(r#"{{"extensions":{{"settings":{{
            "{a}":{{"location":1,"path":"{a}\\1.2.0_0","disable_reasons":[1]}}
        }}}}}}"#));
        write(&p1.join(format!(r"Extensions\{a}\1.2.0_0\manifest.json")), r#"{"name":"Adblock X","version":"1.2.0"}"#);
        // 系统配置文件不列
        write(&ud.join(r"System Profile\Preferences"), "{}");
        ud
    }

    #[test]
    fn reads_profiles_and_extensions() {
        let ud = fake_user_data();
        let ps = profiles(&ud);
        assert_eq!(ps.iter().map(|p| (p.dir_name.as_str(), p.display.as_str())).collect::<Vec<_>>(), [("Default", "工作"), ("Profile 1", "个人")]);

        let v = read_browser(Browser::Chrome, &ud);
        assert_eq!(v.len(), 3, "{v:#?}");
        let a = &v[0];
        assert_eq!((a.name.as_deref(), a.description.as_deref()), (Some("广告拦截 X"), Some("blocks ads")));
        assert_eq!((a.source, a.enabled, a.all_sites, a.profile.as_deref()), (Source::Store, true, true, Some("工作")));
        assert_eq!(a.permissions, ["tabs", "storage", "<all_urls>"]);
        assert_eq!(a.version.as_deref(), Some("1.2.0"));
        assert!(a.install_date.is_some());
        let c = &v[1];
        assert_eq!((c.name.as_deref(), c.source, c.enabled, c.all_sites), (Some("My Dev Tool"), Source::Local, true, false));
        assert_eq!(c.permissions, ["https://example.com/*"]);
        let off = &v[2];
        assert_eq!((off.profile_dir.as_deref(), off.enabled), (Some("Profile 1"), false));
        assert_ne!(a.uid, off.uid);
        let _ = fs::remove_dir_all(ud);
    }

    #[test]
    fn localize_falls_back() {
        assert_eq!(localize("Plain", None, None), "Plain");
        assert_eq!(localize("__MSG_x__", None, None), "");
        let d = tmp("loc");
        write(&d.join(r"_locales\fr\messages.json"), r#"{"x":{"message":"Bonjour"}}"#);
        assert_eq!(localize("__MSG_x__", Some(&d), Some("fr")), "Bonjour");
        assert_eq!(localize("__MSG_y__", Some(&d), Some("fr")), "");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn location_mapping() {
        assert_eq!(source_of(1), Some(Source::Store));
        assert_eq!(source_of(4), Some(Source::Local));
        assert_eq!(source_of(9), Some(Source::Policy));
        assert_eq!(source_of(3), Some(Source::External));
        assert_eq!(source_of(5), None);
        assert!(disabled(&serde_json::json!({"state":0})));
        assert!(disabled(&serde_json::json!({"disable_reasons":8192})));
        assert!(!disabled(&serde_json::json!({"state":1,"disable_reasons":[]})));
    }
}
