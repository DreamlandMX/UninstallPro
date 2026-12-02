//! Firefox：profiles.ini 列出配置文件，每个配置文件的 extensions.json 里是装好的附加组件。只读。

use super::chromium::read_json;
use super::{Browser, Extension, Source, is_all_sites};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct Profile {
    pub name: String,
    pub dir: PathBuf,
}

/// 解析 profiles.ini 的 [ProfileN] 段
pub fn profiles(root: &Path) -> Vec<Profile> {
    let Ok(text) = std::fs::read_to_string(root.join("profiles.ini")) else { return Vec::new() };
    let mut out = Vec::new();
    let mut cur: Option<(Option<String>, Option<String>, bool)> = None;
    let flush = |c: Option<(Option<String>, Option<String>, bool)>, out: &mut Vec<Profile>| {
        if let Some((name, Some(path), rel)) = c {
            let path = path.replace('/', "\\");
            let dir = if rel { root.join(&path) } else { PathBuf::from(&path) };
            let name = name.unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            out.push(Profile { name, dir });
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            flush(cur.take(), &mut out);
            if line.to_ascii_lowercase().starts_with("[profile") {
                cur = Some((None, None, true));
            }
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "Name" => c.0 = Some(v.trim().to_string()),
            "Path" => c.1 = Some(v.trim().to_string()),
            "IsRelative" => c.2 = v.trim() == "1",
            _ => {}
        }
    }
    flush(cur.take(), &mut out);
    out
}

pub fn read_all(root: &Path) -> Vec<Extension> {
    profiles(root).iter().flat_map(read_profile).collect()
}

pub fn read_profile(p: &Profile) -> Vec<Extension> {
    let Some(v) = read_json(&p.dir.join("extensions.json")) else { return Vec::new() };
    let Some(addons) = v.get("addons").and_then(Value::as_array) else { return Vec::new() };
    let profile_dir = p.dir.to_string_lossy().into_owned();
    addons.iter().filter_map(|a| parse_addon(a, p, &profile_dir)).collect()
}

fn parse_addon(a: &Value, p: &Profile, profile_dir: &str) -> Option<Extension> {
    if a.get("type").and_then(Value::as_str) != Some("extension") {
        return None;
    }
    let location = a.get("location").and_then(Value::as_str).unwrap_or("");
    let flag = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
    // 浏览器自带、系统附加组件不列出
    if location.starts_with("app-builtin") || location == "app-system-defaults" || location == "app-system-addons" || flag("isBuiltin") || flag("isSystem") {
        return None;
    }
    let id = a.get("id").and_then(Value::as_str)?.to_string();
    let source_uri = a.get("sourceURI").and_then(Value::as_str).unwrap_or("");
    let source = match location {
        "app-profile" if source_uri.starts_with("https://addons.mozilla.org/") => Source::Store,
        "app-profile" | "app-temporary" => Source::Local,
        l if l.starts_with("app-system") || l == "app-global" => Source::External,
        _ => Source::Other,
    };
    let loc = a.get("defaultLocale");
    let text = |k: &str| loc.and_then(|l| l.get(k)).and_then(Value::as_str).map(String::from).filter(|s| !s.trim().is_empty());
    let mut permissions = Vec::new();
    if let Some(up) = a.get("userPermissions") {
        for k in ["permissions", "origins"] {
            if let Some(arr) = up.get(k).and_then(Value::as_array) {
                permissions.extend(arr.iter().filter_map(Value::as_str).map(String::from));
            }
        }
    }
    Some(Extension {
        uid: format!("Firefox|{}|{}", p.name, id),
        ext_id: id,
        browser: Browser::Firefox,
        profile: Some(p.name.clone()),
        profile_dir: Some(profile_dir.to_string()),
        name: text("name"),
        version: a.get("version").and_then(Value::as_str).map(String::from),
        description: text("description"),
        enabled: a.get("active").and_then(Value::as_bool).unwrap_or(!flag("userDisabled")),
        installed: true,
        source,
        all_sites: permissions.iter().any(|x| is_all_sites(x)),
        permissions,
        install_date: a.get("installDate").and_then(Value::as_i64).and_then(super::date_from_unix_ms),
        path: a.get("path").and_then(Value::as_str).map(String::from),
        policies: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_ext::chromium::tests::{tmp, write};

    #[test]
    fn reads_profiles_and_addons() {
        let root = tmp("firefox");
        write(&root.join("profiles.ini"), "[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\nDefault=1\n\n[Install308046B0AF4A39CB]\nDefault=Profiles/abc.default-release\n\n[Profile1]\nName=old\nIsRelative=1\nPath=Profiles/old\n");
        write(&root.join(r"Profiles\abc.default-release\extensions.json"), r#"{"addons":[
            {"id":"ublock@raymondhill.net","type":"extension","location":"app-profile","active":true,
             "sourceURI":"https://addons.mozilla.org/firefox/downloads/file/1/ublock.xpi","version":"1.60",
             "defaultLocale":{"name":"uBlock Origin","description":"blocker"},"installDate":1700000000000,
             "userPermissions":{"permissions":["storage"],"origins":["<all_urls>"]}},
            {"id":"helper@vendor","type":"extension","location":"app-system-local","active":false,"userDisabled":true,
             "defaultLocale":{"name":"Vendor Helper"}},
            {"id":"formautofill@mozilla.org","type":"extension","location":"app-builtin","active":true,"defaultLocale":{"name":"x"}},
            {"id":"screenshots@mozilla.org","type":"extension","location":"app-system-defaults","active":true},
            {"id":"theme@x","type":"theme","location":"app-profile","active":true}
        ]}"#);
        let ps = profiles(&root);
        assert_eq!(ps.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["default-release", "old"]);
        assert!(ps[0].dir.ends_with(r"Profiles\abc.default-release"));
        let v = read_all(&root);
        assert_eq!(v.len(), 2, "{v:#?}");
        assert_eq!((v[0].name.as_deref(), v[0].source, v[0].enabled, v[0].all_sites), (Some("uBlock Origin"), Source::Store, true, true));
        assert_eq!(v[0].install_date.as_deref(), Some("2023-11-14"));
        assert_eq!((v[1].source, v[1].enabled), (Source::External, false));
        let _ = std::fs::remove_dir_all(root);
    }
}
