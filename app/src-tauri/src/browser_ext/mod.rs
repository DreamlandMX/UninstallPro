//! 浏览器扩展：Chrome / Edge / Brave（Preferences + Secure Preferences）、Firefox（extensions.json），
//! 以及注册表里「策略强制安装」的扩展。全部只读；唯一的修改是删除策略项（走 cleanup::clean，先备份）。

pub mod chromium;
pub mod firefox;
pub mod policy;

use crate::i18n::tr;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Browser {
    Chrome,
    Edge,
    Brave,
    Firefox,
}

impl Browser {
    pub fn label(self) -> &'static str {
        match self {
            Browser::Chrome => "Chrome",
            Browser::Edge => "Edge",
            Browser::Brave => "Brave",
            Browser::Firefox => "Firefox",
        }
    }
    fn exe(self) -> &'static str {
        match self {
            Browser::Chrome => "chrome.exe",
            Browser::Edge => "msedge.exe",
            Browser::Brave => "brave.exe",
            Browser::Firefox => "firefox.exe",
        }
    }
    /// Chromium 系浏览器的 User Data（相对 %LOCALAPPDATA%）
    fn user_data(self) -> Option<&'static str> {
        match self {
            Browser::Chrome => Some(r"Google\Chrome\User Data"),
            Browser::Edge => Some(r"Microsoft\Edge\User Data"),
            Browser::Brave => Some(r"BraveSoftware\Brave-Browser\User Data"),
            Browser::Firefox => None,
        }
    }
    fn scheme(self) -> &'static str {
        match self {
            Browser::Chrome => "chrome",
            Browser::Edge => "edge",
            Browser::Brave => "brave",
            Browser::Firefox => "about",
        }
    }
}

pub const CHROMIUM: [Browser; 3] = [Browser::Chrome, Browser::Edge, Browser::Brave];

/// 扩展从哪里来
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// 扩展商店
    Store,
    /// 开发者模式加载的本地文件夹
    Local,
    /// 组策略强制安装
    Policy,
    /// 别的程序通过注册表或安装目录塞进来的
    External,
    Other,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PolicyEntry {
    pub browser: Browser,
    pub ext_id: String,
    /// 注册表键（显示写法，HKLM\SOFTWARE\Policies\…\ExtensionInstallForcelist）
    pub key: String,
    /// 值名（通常是 "1"、"2"…）
    pub value: String,
    /// 值数据："扩展 id;更新地址"
    pub data: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    /// 唯一标识：浏览器|配置文件|扩展 id
    pub uid: String,
    pub ext_id: String,
    pub browser: Browser,
    /// 配置文件的显示名；只在策略里登记、还没装上的为 None
    pub profile: Option<String>,
    /// Chromium：配置文件文件夹名（Default、Profile 1）；Firefox：配置文件路径
    pub profile_dir: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub enabled: bool,
    /// false = 策略里有，但这个浏览器里还没有装上
    pub installed: bool,
    pub source: Source,
    pub permissions: Vec<String>,
    /// 能读取和修改所有网站的数据
    pub all_sites: bool,
    /// YYYY-MM-DD
    pub install_date: Option<String>,
    pub path: Option<String>,
    pub policies: Vec<PolicyEntry>,
}

/// 能访问所有网站的权限写法
pub fn is_all_sites(p: &str) -> bool {
    matches!(p, "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*" | "*://*/" | "http://*/" | "https://*/")
}

pub fn local_appdata() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// 读本机所有浏览器的扩展，加上策略强制安装的项
pub fn list() -> Vec<Extension> {
    let mut out = Vec::new();
    if let Some(local) = local_appdata() {
        for b in CHROMIUM {
            let ud = local.join(b.user_data().unwrap_or_default());
            if ud.is_dir() {
                out.extend(chromium::read_browser(b, &ud));
            }
        }
    }
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        out.extend(firefox::read_all(&roaming.join(r"Mozilla\Firefox")));
    }
    attach_policies(&mut out, policy::list());
    out.sort_by(|a, b| {
        (!a.policies.is_empty())
            .cmp(&!b.policies.is_empty())
            .reverse()
            .then(a.browser.label().cmp(b.browser.label()))
            .then(a.name.as_deref().unwrap_or("").to_lowercase().cmp(&b.name.as_deref().unwrap_or("").to_lowercase()))
    });
    out
}

/// 把策略项挂到对应的扩展上；浏览器里还没装上的单独成一行
pub fn attach_policies(exts: &mut Vec<Extension>, policies: Vec<PolicyEntry>) {
    for p in policies {
        let mut hit = false;
        for e in exts.iter_mut().filter(|e| e.browser == p.browser && e.ext_id.eq_ignore_ascii_case(&p.ext_id)) {
            if !e.policies.contains(&p) {
                e.policies.push(p.clone());
            }
            hit = true;
        }
        if hit {
            continue;
        }
        let uid = format!("{}|policy|{}", p.browser.label(), p.ext_id);
        if let Some(e) = exts.iter_mut().find(|e| e.uid == uid) {
            e.policies.push(p);
            continue;
        }
        exts.push(Extension {
            uid,
            ext_id: p.ext_id.clone(),
            browser: p.browser,
            profile: None,
            profile_dir: None,
            name: None,
            version: None,
            description: None,
            enabled: true,
            installed: false,
            source: Source::Policy,
            permissions: Vec::new(),
            all_sites: false,
            install_date: None,
            path: None,
            policies: vec![p],
        });
    }
}

/// 浏览器 exe 的位置：App Paths 登记，或默认安装位置
pub fn browser_exe(b: Browser) -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let sub = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", b.exe());
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Ok(k) = RegKey::predef(hive).open_subkey(&sub) {
            if let Ok(p) = k.get_value::<String, _>("") {
                let p = PathBuf::from(p.trim().trim_matches('"'));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    let defaults: &[&str] = match b {
        Browser::Chrome => &[r"%ProgramFiles%\Google\Chrome\Application\chrome.exe", r"%LOCALAPPDATA%\Google\Chrome\Application\chrome.exe"],
        Browser::Edge => &[r"%ProgramFiles(x86)%\Microsoft\Edge\Application\msedge.exe", r"%ProgramFiles%\Microsoft\Edge\Application\msedge.exe"],
        Browser::Brave => &[r"%ProgramFiles%\BraveSoftware\Brave-Browser\Application\brave.exe", r"%LOCALAPPDATA%\BraveSoftware\Brave-Browser\Application\brave.exe"],
        Browser::Firefox => &[r"%ProgramFiles%\Mozilla Firefox\firefox.exe", r"%ProgramFiles(x86)%\Mozilla Firefox\firefox.exe"],
    };
    defaults.iter().map(|d| PathBuf::from(crate::inventory::parse::expand_env(d))).find(|p| p.is_file())
}

/// 打开浏览器自己的扩展管理页需要的参数
pub fn manage_args(e: &Extension) -> Vec<String> {
    let mut args = Vec::new();
    match e.browser {
        Browser::Firefox => args.push("about:addons".to_string()),
        b => {
            if let Some(d) = e.profile_dir.as_deref().filter(|d| valid_profile_dir(d)) {
                args.push(format!("--profile-directory={d}"));
            }
            let id = if valid_ext_id(&e.ext_id) { format!("?id={}", e.ext_id) } else { String::new() };
            args.push(format!("{}://extensions/{id}", b.scheme()));
        }
    }
    args
}

/// Chromium 扩展 id：32 个 a-p 字母
pub fn valid_ext_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c))
}

/// 配置文件夹名只允许字母数字、空格、下划线、横线（Default、Profile 1、Guest Profile）
fn valid_profile_dir(d: &str) -> bool {
    !d.is_empty() && d.len() <= 64 && d.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
}

/// 用浏览器打开它的扩展管理页（以当前登录用户的普通权限启动，不继承本程序的管理员权限）
pub fn open_manage(e: &Extension) -> Result<(), String> {
    let exe = browser_exe(e.browser).ok_or_else(|| tf!("没有找到 {} 浏览器", "{} browser not found", e.browser.label()))?;
    let args = manage_args(e);
    let line = args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ");
    crate::shell_launch::open_as_user(&exe.to_string_lossy(), &line)
}

/// FILETIME 微秒（Chromium 的 install_time）或 Unix 毫秒 → YYYY-MM-DD
pub fn date_from_unix_ms(ms: i64) -> Option<String> {
    (ms > 0).then(|| crate::inventory::parse::unix_ms_to_date(ms))
}

/// 路径 a 是否在目录 dir 下（不区分大小写）
pub fn under(a: &Path, dir: &Path) -> bool {
    crate::inventory::parse::path_under(&a.to_string_lossy(), &dir.to_string_lossy())
}

/// 删除一条强制安装策略：只接受当前确实存在的策略项，走清理流程（先导出 .reg 备份，可以在历史记录里撤销）
pub fn remove_policy(key: &str, value: &str) -> Result<crate::cleanup::journal::Journal, String> {
    use crate::leftovers::{Confidence, Leftover, LeftoverKind};
    let fresh = policy::list();
    let p = fresh
        .iter()
        .find(|p| p.key.eq_ignore_ascii_case(key) && p.value == value)
        .ok_or(tr("这条策略已经不在了，请刷新列表", "This policy is gone; refresh the list"))?;
    let item = Leftover {
        id: 0,
        kind: LeftoverKind::RegValue,
        target: p.key.clone(),
        value: Some(p.value.clone()),
        name: Some(tf!("{} 扩展 {}", "{} extension {}", p.browser.label(), p.ext_id)),
        bytes: None,
        confidence: Confidence::High,
        reason: tr("浏览器强制安装扩展的策略", "Browser policy that force-installs an extension").into(),
        checked: true,
        blocked: None,
        driver: false,
    };
    let mut j = crate::cleanup::journal::Journal::new(tr("浏览器扩展策略", "Browser extension policy").into(), None, None);
    j.ran_uninstaller = false;
    j.source = Some("extensions".into());
    crate::cleanup::clean(std::slice::from_ref(&item), &mut j, &[], crate::cleanup::DeleteMode::Recycle)?;
    j.save()?;
    Ok(j)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 本机只读：列出扩展和策略（不启动浏览器）
    #[test]
    #[ignore]
    fn real_machine() {
        let all = list();
        println!("扩展 {} 个", all.len());
        for e in &all {
            println!(
                "{:?} [{}] {} {} v{} enabled={} installed={} src={:?} all_sites={} perms={} date={:?} policies={}",
                e.browser,
                e.profile.as_deref().unwrap_or("-"),
                e.ext_id,
                e.name.as_deref().unwrap_or("?"),
                e.version.as_deref().unwrap_or("?"),
                e.enabled,
                e.installed,
                e.source,
                e.all_sites,
                e.permissions.len(),
                e.install_date,
                e.policies.len()
            );
            let args = manage_args(e);
            assert!(args.iter().all(|a| !a.contains('"')), "{args:?}");
        }
        println!("策略 {:?}", policy::list());
        println!("注入 {:?}", policy::injected(&policy::list()));
        for b in [Browser::Chrome, Browser::Edge, Browser::Brave, Browser::Firefox] {
            println!("{:?} exe = {:?}", b, browser_exe(b));
        }
    }
}
