//! 按名字把文件夹 / 注册表键对应到程序。
//!
//! 规则（宁可漏，不可错）：
//! - 只做「规范化后完全相等」的比较，不做包含 / 模糊匹配；
//! - 顶层名字（如 %APPDATA%\7-Zip）必须等于程序全名、去掉版本后的名字或安装目录名；
//! - 两层名字（如 %LOCALAPPDATA%\Google\Chrome）要求第一层等于发布者，第二层等于产品名；
//! - 太常见的词（Microsoft、Common、Temp…）不能单独作为匹配依据。

use crate::inventory::Program;
use std::path::Path;

/// 小写，只保留字母、数字和中日韩文字
pub fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

const GENERIC: &[&str] = &[
    "microsoft", "microsoftcorporation", "windows", "google", "googlellc", "intel", "intelcorporation",
    "nvidia", "nvidiacorporation", "amd", "asus", "apple", "appleinc", "adobe", "adobeinc", "oracle",
    "common", "commonfiles", "shared", "temp", "tmp", "cache", "caches", "packages", "programs", "program",
    "programfiles", "programdata", "data", "app", "apps", "application", "applications", "bin", "tools",
    "tool", "user", "users", "local", "locallow", "roaming", "default", "system", "system32", "update",
    "updater", "updates", "setup", "install", "installer", "uninstall", "crashdumps", "crashreports",
    "logs", "log", "config", "settings", "plugins", "x64", "x86", "64bit", "32bit", "client", "service",
    "services", "runtime", "driver", "drivers", "software", "classes", "policies", "wow6432node",
    "clients", "registeredapplications", "inc", "llc", "ltd", "corp", "corporation", "company", "co",
    "the", "team", "project", "foundation", "software", "games", "game", "studio", "media", "audio",
    "video", "network", "security", "documents", "desktop", "downloads", "pictures", "music", "videos",
    "d3dscache", "fontcache", "comms", "connecteddevicesplatform", "peernetworking", "publishers",
];

pub fn is_generic(key: &str) -> bool {
    key.chars().count() < 3 || GENERIC.contains(&key) || key.chars().all(|c| c.is_ascii_digit())
}

/// 去掉名字末尾的版本号、位数说明：「7-Zip 24.08 (x64)」→「7-Zip」
pub fn strip_version(name: &str) -> String {
    let mut s = name.trim().to_string();
    loop {
        let before = s.clone();
        // 去掉末尾括号部分
        if s.ends_with(')') {
            if let Some(i) = s.rfind('(') {
                s.truncate(i);
            }
        }
        s = s.trim_end_matches([' ', '-', '_', ',']).to_string();
        // 去掉末尾形如 24.08 / v1.2.3 / x64 / 64-bit 的词
        if let Some((head, last)) = s.rsplit_once(' ') {
            let l = last.to_ascii_lowercase();
            let is_ver = l.trim_start_matches('v').chars().next().is_some_and(|c| c.is_ascii_digit())
                && l.trim_start_matches('v').chars().all(|c| c.is_ascii_digit() || c == '.');
            let is_arch = matches!(l.as_str(), "x64" | "x86" | "x86_64" | "amd64" | "64-bit" | "32-bit" | "64bit" | "32bit");
            if (is_ver && l.contains('.')) || is_arch {
                s = head.to_string();
            }
        }
        if s == before {
            return s.trim().to_string();
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Keys {
    /// 可以单独匹配顶层名字
    pub top: Vec<String>,
    /// 发布者（用于两层匹配的第一层）
    pub publisher: Vec<String>,
    /// 产品名（用于两层匹配的第二层），包含去掉发布者前缀后的名字
    pub product: Vec<String>,
}

impl Keys {
    pub fn from_parts(name: &str, publisher: Option<&str>, install_dir: Option<&Path>) -> Keys {
        let mut k = Keys::default();
        let stripped = strip_version(name);
        let leaf = install_dir.and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned());

        for s in [Some(name.to_string()), Some(stripped.clone()), leaf.clone()].into_iter().flatten() {
            push(&mut k.top, norm(&s));
            push(&mut k.product, norm(&s));
        }
        if let Some(p) = publisher {
            push(&mut k.publisher, norm(p));
            if let Some(first) = p.split_whitespace().next() {
                push(&mut k.publisher, norm(first));
            }
        }
        // 「Google Chrome」→ 发布者「Google」+ 产品「Chrome」
        if let Some((first, rest)) = stripped.split_once(' ') {
            push(&mut k.publisher, norm(first));
            push(&mut k.product, norm(rest));
            // 去掉的第一个词正好是发布者时，「Chrome」这样的余下部分也可以在发布者目录里匹配
        }
        // 安装在 X:\...\Publisher\Product 时，上一层目录也可以当作发布者
        if let Some(parent) = install_dir.and_then(|d| d.parent()).and_then(|p| p.file_name()) {
            push(&mut k.publisher, norm(&parent.to_string_lossy()));
        }
        k.top.retain(|s| !is_generic(s));
        k.product.retain(|s| !is_generic(s));
        // 发布者可以是常见词（Microsoft、Google），因为两层匹配还要求产品名相符
        k.publisher.retain(|s| s.chars().count() >= 2);
        k
    }

    pub fn for_program(p: &Program) -> Keys {
        Keys::from_parts(&p.name, p.publisher.as_deref(), p.install_location.as_deref().map(Path::new))
    }

    pub fn matches_top(&self, name: &str) -> bool {
        let n = norm(name);
        !is_generic(&n) && self.top.contains(&n)
    }

    pub fn matches_publisher(&self, name: &str) -> bool {
        self.publisher.contains(&norm(name))
    }

    pub fn matches_product(&self, name: &str) -> bool {
        let n = norm(name);
        !is_generic(&n) && self.product.contains(&n)
    }

    pub fn is_empty(&self) -> bool {
        self.top.is_empty() && self.product.is_empty()
    }
}

fn push(v: &mut Vec<String>, s: String) {
    if !s.is_empty() && !v.contains(&s) {
        v.push(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize() {
        assert_eq!(norm("7-Zip"), "7zip");
        assert_eq!(norm("Notepad++"), "notepad");
        assert_eq!(norm("百度网盘"), "百度网盘");
        assert_eq!(norm("OBS Studio"), "obsstudio");
    }

    #[test]
    fn strip() {
        assert_eq!(strip_version("7-Zip 24.08 (x64)"), "7-Zip");
        assert_eq!(strip_version("Notepad++ (64-bit x64)"), "Notepad++");
        assert_eq!(strip_version("Git version 2.47.1"), "Git version");
        assert_eq!(strip_version("Python 3.12.4 (64-bit)"), "Python");
        assert_eq!(strip_version("Adobe Photoshop 2026"), "Adobe Photoshop 2026");
        assert_eq!(strip_version("VLC media player"), "VLC media player");
    }

    #[test]
    fn keys_and_matching() {
        let k = Keys::from_parts(
            "Google Chrome",
            Some("Google LLC"),
            Some(Path::new(r"C:\Program Files\Google\Chrome\Application")),
        );
        assert!(k.matches_top("Google Chrome"));
        assert!(!k.matches_top("Google")); // 太常见
        assert!(!k.matches_top("Application")); // 安装目录名太常见
        assert!(k.matches_publisher("Google"));
        assert!(k.matches_product("Chrome"));
        assert!(!k.matches_product("Drive"));

        let k = Keys::from_parts("7-Zip 24.08 (x64)", Some("Igor Pavlov"), Some(Path::new(r"C:\Program Files\7-Zip")));
        assert!(k.matches_top("7-Zip"));
        assert!(k.matches_top("7zip"));
        assert!(!k.matches_top("7-Zip-Zstandard"));
    }

    #[test]
    fn generic_words_never_match() {
        let k = Keys::from_parts("Update", Some("Microsoft Corporation"), None);
        assert!(k.is_empty());
        assert!(!k.matches_top("Update"));
    }
}
