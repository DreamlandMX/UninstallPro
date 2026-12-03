//! 「值得留意」标记：只在有明确依据时打标签，签名信息只作参考列在详情里。
//!
//! 打标签的依据（任一条）：
//! - 在内置名单里（公开资料里有捆绑安装 / 推广行为记录的软件）
//! - 往浏览器里用策略强制安装了扩展（策略的更新地址指向它的安装目录）
//! - 和名单里的程序在两分钟内先后装上、出版商又不同（捆绑安装的特征）
//!
//! 只列在详情里、不打标签：主程序和卸载程序都没有签名；签名者和登记的出版商对不上；
//! 通过注册表往浏览器里登记了扩展（正常软件也会这样做，比如密码管理器）。
//! 实测过：签名两条单独拿来打标签误报太多（Steam 游戏、显卡驱动、中英文名不同的公司）。

use crate::i18n::tr;
use super::model::{Category, IconSource, Program};
use super::signature::Sig;
use crate::browser_ext::policy::Injected;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reason {
    /// 内置名单
    #[serde(rename_all = "camelCase")]
    Known { why: String },
    /// 用浏览器策略强制安装了扩展
    #[serde(rename_all = "camelCase")]
    ForcedExtension { browser: String, ext_id: String, file: String },
    /// 和名单里的程序几乎同时装上
    #[serde(rename_all = "camelCase")]
    InstalledAlongside { other: String, other_id: String },
    /// 参考：通过注册表往浏览器里登记了扩展
    #[serde(rename_all = "camelCase")]
    AddsExtension { browser: String, ext_id: String, file: String },
    /// 参考：主程序（和卸载程序）都没有数字签名
    Unsigned,
    /// 参考：签名无效
    #[serde(rename_all = "camelCase")]
    InvalidSignature { file: String },
    /// 参考：签名者和登记的出版商对不上
    #[serde(rename_all = "camelCase")]
    SignerMismatch { signer: String, publisher: String },
}

impl Reason {
    /// 这一条是否足以打「值得留意」标签
    pub fn strong(&self) -> bool {
        matches!(self, Reason::Known { .. } | Reason::ForcedExtension { .. } | Reason::InstalledAlongside { .. })
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SuspectInfo {
    pub program_id: String,
    pub flagged: bool,
    pub reasons: Vec<Reason>,
    /// 主程序（没有时是卸载程序）的签名者
    pub signer: Option<String>,
}

/// 每个程序从系统里查到的事实（测试时直接构造）
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// 卸载项最后写入时间，Unix 分钟
    pub installed_minute: Option<i64>,
    pub main: Option<(PathBuf, Sig)>,
    pub uninstaller: Option<(PathBuf, Sig)>,
}

/// 名单匹配的字段
#[derive(Clone, Copy)]
enum On {
    Name,
    Publisher,
    Either,
}

/// 内置名单：(匹配字段, 小写子串, 为什么在名单里)。≤ 100 条，随版本更新。
const KNOWN: &[(On, &str, (&str, &str))] = &[
    (On::Either, "2345", ("2345 系列软件的安装包默认勾选捆绑其他软件，并有修改浏览器主页的记录", "2345 installers pre-select bundled software and have a history of changing the browser home page")),
    (On::Publisher, "二三四五", ("2345 系列软件的安装包默认勾选捆绑其他软件，并有修改浏览器主页的记录", "2345 installers pre-select bundled software and have a history of changing the browser home page")),
    (On::Either, "鲁大师", ("安装和运行过程中推广安装其他软件、弹出广告", "Promotes other software and shows ads while installing and running")),
    (On::Publisher, "奇鲁科技", ("鲁大师的出版商；安装和运行过程中推广安装其他软件", "Publisher of Ludashi; promotes other software while installing and running")),
    (On::Name, "驱动人生", ("安装驱动时默认捆绑推广其他软件", "Bundles promoted software by default when installing drivers")),
    (On::Publisher, "驱动人生", ("安装驱动时默认捆绑推广其他软件", "Bundles promoted software by default when installing drivers")),
    (On::Name, "驱动精灵", ("安装驱动时默认捆绑推广其他软件", "Bundles promoted software by default when installing drivers")),
    (On::Name, "小鸟壁纸", ("常随其他软件捆绑安装，并在桌面弹出推广内容", "Often bundled with other software; shows promotions on the desktop")),
    (On::Name, "高速下载器", ("「高速下载器」类安装器常把用户要下载的软件和其他推广软件打包在一起", "\"High-speed downloader\" installers often wrap the software you wanted with other promoted software")),
    (On::Name, "快压", ("安装包捆绑推广软件，有弹窗广告的记录", "Installer bundles promoted software; has a history of pop-up ads")),
    (On::Publisher, "重庆重橙", ("国内特供版 Flash 的出版商，「Flash 助手」会弹出推广窗口", "Publisher of the China-only Flash edition; its \"Flash Helper\" shows promotional pop-ups")),
    (On::Name, "flash助手", ("国内特供版 Flash 附带的组件，会弹出推广窗口", "Component of the China-only Flash edition that shows promotional pop-ups")),
    (On::Name, "flash helper", ("国内特供版 Flash 附带的组件，会弹出推广窗口", "Component of the China-only Flash edition that shows promotional pop-ups")),
    (On::Name, "金山毒霸", ("运行中频繁弹出推广和广告窗口，并推广安装其他软件", "Frequently shows promotional and ad pop-ups and promotes other software")),
    (On::Name, "桌面助手", ("常随其他软件捆绑安装的桌面推广组件", "Desktop promotion component often bundled with other software")),
    (On::Name, "hao123", ("常随其他软件捆绑安装，用于修改浏览器主页", "Often bundled with other software to change the browser home page")),
    (On::Either, "conduit", ("广告工具栏和搜索劫持（Conduit / Search Protect）", "Adware toolbar and search hijacker (Conduit / Search Protect)")),
    (On::Name, "search protect", ("阻止用户改回浏览器主页和搜索引擎", "Stops you from changing your browser home page and search engine back")),
    (On::Either, "babylon", ("Babylon 工具栏会修改浏览器主页和搜索引擎", "The Babylon toolbar changes the browser home page and search engine")),
    (On::Either, "opencandy", ("广告捆绑安装器", "Adware bundling installer")),
    (On::Either, "installcore", ("广告捆绑安装器", "Adware bundling installer")),
    (On::Name, "ask toolbar", ("广告工具栏，修改浏览器搜索引擎", "Adware toolbar that changes the browser search engine")),
    (On::Publisher, "ask.com", ("广告工具栏，修改浏览器搜索引擎", "Adware toolbar that changes the browser search engine")),
    (On::Publisher, "mindspark", ("MyWebSearch 等广告工具栏的出版商", "Publisher of adware toolbars such as MyWebSearch")),
    (On::Name, "mywebsearch", ("广告工具栏，修改浏览器搜索引擎", "Adware toolbar that changes the browser search engine")),
    (On::Either, "wajam", ("在网页搜索结果里插入广告", "Injects ads into web search results")),
    (On::Either, "crossrider", ("广告插件平台", "Adware plug-in platform")),
    (On::Either, "superfish", ("在网页里插入广告，并安装了不安全的根证书", "Injects ads into web pages and installed an insecure root certificate")),
    (On::Either, "sweetim", ("广告工具栏，修改浏览器主页", "Adware toolbar that changes the browser home page")),
    (On::Name, "delta toolbar", ("广告工具栏，修改浏览器主页", "Adware toolbar that changes the browser home page")),
    (On::Name, "delta search", ("修改浏览器主页和搜索引擎", "Changes the browser home page and search engine")),
    (On::Either, "yontoo", ("在网页里插入广告", "Injects ads into web pages")),
    (On::Name, "web companion", ("常随其他软件捆绑安装，修改浏览器设置", "Often bundled with other software; changes browser settings")),
    (On::Either, "segurazo", ("常随其他软件捆绑安装的「杀毒软件」，难以卸载", "\"Antivirus\" often bundled with other software; hard to uninstall")),
    (On::Name, "santivirus", ("常随其他软件捆绑安装的「杀毒软件」，难以卸载", "\"Antivirus\" often bundled with other software; hard to uninstall")),
    (On::Either, "bytefence", ("常随其他软件捆绑安装，修改浏览器设置", "Often bundled with other software; changes browser settings")),
    (On::Either, "reimage", ("夸大系统问题、引导付费的修复软件", "Repair software that exaggerates system problems to push payment")),
    (On::Either, "restoro", ("夸大系统问题、引导付费的修复软件", "Repair software that exaggerates system problems to push payment")),
    (On::Name, "pc accelerate", ("夸大系统问题、引导付费的优化软件", "Optimizer that exaggerates system problems to push payment")),
    (On::Name, "onesafe pc cleaner", ("夸大系统问题、引导付费的优化软件", "Optimizer that exaggerates system problems to push payment")),
    (On::Name, "mypc backup", ("常随其他软件捆绑安装，频繁弹窗", "Often bundled with other software; frequent pop-ups")),
];

fn lower(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 在名单里时返回原因
pub fn known(p: &Program) -> Option<&'static str> {
    let name = lower(&p.name);
    let publisher = p.publisher.as_deref().map(lower).unwrap_or_default();
    KNOWN.iter().find_map(|&(on, pat, why)| {
        let hit = match on {
            On::Name => name.contains(pat),
            On::Publisher => publisher.contains(pat),
            On::Either => name.contains(pat) || publisher.contains(pat),
        };
        hit.then(|| tr(why.0, why.1))
    })
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3040}'..='\u{30ff}').contains(&c) || ('\u{ac00}'..='\u{d7af}').contains(&c))
}

const STOP: &[&str] = &[
    "inc", "ltd", "llc", "gmbh", "corp", "corporation", "company", "co", "limited", "the", "com", "www", "technology",
    "technologies", "software", "network", "networks", "information", "science", "development", "community", "studio",
    "studios", "games", "game", "group", "holdings", "international", "systems", "solutions", "and", "of", "https", "http",
];

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 3 && !STOP.contains(t))
        .map(String::from)
        .collect()
}

fn squash(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// 签名者能对上出版商；不能比较时（一边是中文名、发行平台代签、微软代签驱动）也算对上
pub fn signer_matches(signer: &str, publisher: &str) -> bool {
    if has_cjk(signer) != has_cjk(publisher) {
        return true;
    }
    let s = signer.to_lowercase();
    if s.starts_with("microsoft windows") || s == ".net" || s.starts_with("valve") {
        return true;
    }
    let (ss, ps) = (squash(signer), squash(publisher));
    if ss.is_empty() || ps.is_empty() {
        return true;
    }
    let (st, pt) = (tokens(signer), tokens(publisher));
    if st.is_empty() || pt.is_empty() {
        return ss.contains(&ps) || ps.contains(&ss);
    }
    pt.iter().any(|t| ss.contains(t.as_str())) || st.iter().any(|t| ps.contains(t.as_str()))
}

fn same_vendor(a: &Program, b: &Program) -> bool {
    match (a.publisher.as_deref(), b.publisher.as_deref()) {
        (Some(x), Some(y)) => {
            let (tx, ty) = (tokens(x), tokens(y));
            squash(x) == squash(y) || tx.first().is_some_and(|t| ty.first() == Some(t))
        }
        _ => false,
    }
}

fn steam(p: &Program) -> bool {
    p.uninstall_cmd.as_deref().is_some_and(|c| c.to_ascii_lowercase().contains("steam://"))
}

/// 规则本身（纯函数）：`facts` 与 `programs` 一一对应
pub fn evaluate(programs: &[Program], facts: &[Facts], injected: &[Injected]) -> Vec<SuspectInfo> {
    const WINDOW_MIN: i64 = 2;
    let eligible = |p: &Program| p.category == Category::Program && !p.is_self;
    let known_idx: Vec<usize> = (0..programs.len()).filter(|&i| eligible(&programs[i]) && known(&programs[i]).is_some()).collect();

    let mut out = Vec::new();
    for (i, p) in programs.iter().enumerate() {
        if !eligible(p) {
            continue;
        }
        let f = facts.get(i).cloned().unwrap_or_default();
        let mut reasons = Vec::new();
        if let Some(why) = known(p) {
            reasons.push(Reason::Known { why: why.to_string() });
        }

        // 扩展：注入文件在它的安装目录下
        if let Some(dir) = p.install_location.as_deref().filter(|d| !d.trim().is_empty()) {
            let dir = Path::new(dir);
            if !crate::safety::is_protected(dir) {
                for inj in injected.iter().filter(|x| crate::browser_ext::under(Path::new(&x.file), dir)) {
                    let (browser, ext_id, file) = (inj.browser.label().to_string(), inj.ext_id.clone(), inj.file.clone());
                    let r = if inj.forced { Reason::ForcedExtension { browser, ext_id, file } } else { Reason::AddsExtension { browser, ext_id, file } };
                    if !reasons.contains(&r) {
                        reasons.push(r);
                    }
                }
            }
        }

        // 捆绑：和名单里另一个出版商的程序几乎同时装上
        if let Some(m) = f.installed_minute {
            for &k in &known_idx {
                if k == i || known(p).is_some() || same_vendor(p, &programs[k]) {
                    continue;
                }
                if let Some(mk) = facts.get(k).and_then(|x| x.installed_minute) {
                    if (m - mk).abs() <= WINDOW_MIN {
                        reasons.push(Reason::InstalledAlongside { other: programs[k].name.clone(), other_id: programs[k].id.clone() });
                        break;
                    }
                }
            }
        }

        // 签名（参考）
        let main_sig = f.main.as_ref().map(|x| &x.1);
        let un_sig = f.uninstaller.as_ref().map(|x| &x.1);
        if !steam(p) {
            if main_sig == Some(&Sig::Unsigned) && un_sig.is_none_or(|s| *s == Sig::Unsigned) {
                reasons.push(Reason::Unsigned);
            }
            for (path, s) in [&f.main, &f.uninstaller].into_iter().flatten() {
                if matches!(s, Sig::Invalid { .. }) {
                    reasons.push(Reason::InvalidSignature { file: path.to_string_lossy().into_owned() });
                    break;
                }
            }
        }
        let signer = main_sig.and_then(Sig::signer).or_else(|| un_sig.and_then(Sig::signer)).map(String::from);
        if let (Some(s), Some(publisher)) = (signer.as_deref(), p.publisher.as_deref()) {
            if !steam(p) && !signer_matches(s, publisher) {
                reasons.push(Reason::SignerMismatch { signer: s.to_string(), publisher: publisher.to_string() });
            }
        }

        if !reasons.is_empty() || signer.is_some() {
            out.push(SuspectInfo { program_id: p.id.clone(), flagged: reasons.iter().any(Reason::strong), reasons, signer });
        }
    }
    out
}

// ---------- 从系统收集事实 ----------

/// Windows 目录下的文件，和商店应用的「执行别名」（WindowsApps 下的 0 字节重解析点，读不出签名）
fn under_windows(p: &Path) -> bool {
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let s = p.to_string_lossy();
    crate::inventory::parse::path_under(&s, &win) || s.to_ascii_lowercase().contains(r"\microsoft\windowsapps\")
}

/// 卸载程序：卸载命令里的 exe（MSI 和 Windows 目录下的不查）
fn uninstaller_of(p: &Program) -> Option<PathBuf> {
    let cmd = p.uninstall_cmd.as_deref()?;
    if cmd.to_ascii_lowercase().contains("msiexec") {
        return None;
    }
    let exe = super::parse::exe_from_command(cmd)?;
    (exe.is_file() && !under_windows(&exe)).then_some(exe)
}

fn looks_like_uninstaller(p: &Path) -> bool {
    let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    n.starts_with("unins") || n.starts_with("uninst") || n.contains("uninstall") || n == "setup.exe" || n.starts_with("update")
}

/// 主程序：登记的图标 exe；指向卸载程序时，在安装目录里找
fn main_exe_of(p: &Program, uninstaller: Option<&Path>) -> Option<PathBuf> {
    let from_icon = match &p.icon_source {
        Some(IconSource::Resource { path, .. }) if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) => Some(path.clone()),
        _ => None,
    };
    let ok = |x: &PathBuf| x.is_file() && !under_windows(x) && !looks_like_uninstaller(x) && uninstaller.is_none_or(|u| !u.eq(x.as_path()));
    from_icon.filter(ok).or_else(|| {
        let dir = Path::new(p.install_location.as_deref()?);
        match super::registry::guess_icon(dir, &p.name)? {
            IconSource::Resource { path, .. } if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) => Some(path).filter(ok),
            _ => None,
        }
    })
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn installed_minute(p: &Program) -> Option<i64> {
    let key = crate::cleanup::reg::open(p.reg_key.as_deref()?, winreg::enums::KEY_READ).ok()?;
    let st = key.query_info().ok()?.get_last_write_time_system();
    if st.wYear < 1990 {
        return None;
    }
    Some(days_from_civil(st.wYear as i64, st.wMonth as i64, st.wDay as i64) * 1440 + st.wHour as i64 * 60 + st.wMinute as i64)
}

pub fn facts(p: &Program) -> Facts {
    if p.category != Category::Program || p.is_self {
        return Facts::default();
    }
    let installed_minute = installed_minute(p);
    if steam(p) {
        return Facts { installed_minute, ..Default::default() };
    }
    let un = uninstaller_of(p);
    let main = main_exe_of(p, un.as_deref());
    let sig = |x: Option<PathBuf>| x.and_then(|path| super::signature::check(&path).map(|s| (path, s)));
    Facts { installed_minute, main: sig(main), uninstaller: sig(un) }
}

/// 本机扫描：签名检查并行做（每个文件都要算哈希）
pub fn scan(programs: &[Program]) -> Vec<SuspectInfo> {
    use rayon::prelude::*;
    let facts: Vec<Facts> = programs.par_iter().map(facts).collect();
    let injected = crate::browser_ext::policy::injected(&crate::browser_ext::policy::list());
    evaluate(programs, &facts, &injected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_ext::Browser;
    use crate::leftovers::orphan_files::tests::program;

    fn prog(name: &str, publisher: Option<&str>, dir: Option<&str>) -> Program {
        let mut p = program(name, publisher, dir.map(Path::new));
        p.category = Category::Program;
        p
    }

    fn at(m: i64) -> Facts {
        Facts { installed_minute: Some(m), ..Default::default() }
    }

    fn signed(s: &str) -> Option<(PathBuf, Sig)> {
        Some((PathBuf::from(r"C:\x\a.exe"), Sig::Signed { signer: s.into() }))
    }

    #[test]
    fn known_list() {
        assert!(known(&prog("2345看图王", None, None)).is_some());
        assert!(known(&prog("好压", Some("上海二三四五网络科技有限公司"), None)).is_some());
        assert!(known(&prog("鲁大师", None, None)).is_some());
        assert!(known(&prog("Search Protect by Conduit", None, None)).is_some());
        // 版本号里的 2345 不算：名单匹配的是名称和出版商，不看版本
        let mut v = prog("Some Tool", Some("Vendor"), None);
        v.version = Some("1.2345".into());
        assert!(known(&v).is_none());
        assert!(known(&prog("7-Zip", Some("Igor Pavlov"), None)).is_none());
        assert!(known(&prog("Fabzip", Some("Fabsoft"), None)).is_none());
    }

    #[test]
    fn signer_comparison() {
        // 常见的误报都应当算对上
        assert!(signer_matches("Valve Corp.", "Some Game Studio Ltd."));
        assert!(signer_matches("Microsoft Windows", "NVIDIA Corporation"));
        assert!(signer_matches(".NET", "Microsoft Corporation"));
        assert!(signer_matches("Example Technology (Shenzhen) Company Limited", "示例科技(深圳)有限公司"));
        assert!(signer_matches("Fabrikam Company Corp.", "Fabrikam.com"));
        assert!(signer_matches("Contoso Technologies Inc.", "contoso inc"));
        assert!(signer_matches("Igor Pavlov", "Igor Pavlov"));
        // 真正对不上的
        assert!(!signer_matches("Northwind International Inc.", "999Mods"));
        assert!(!signer_matches("Tailspin Inc", "Wingtip"));
    }

    #[test]
    fn only_strong_reasons_flag() {
        let ps = vec![
            prog("2345看图王", Some("上海二三四五网络科技有限公司"), None),
            prog("Tiny Tool", Some("Indie Dev"), None),
            prog("Fabzip", Some("999Mods"), None),
            prog("Steam Game", Some("Studio X"), None),
            prog("Same Vendor Thing", Some("上海二三四五网络科技有限公司"), None),
            prog("Late App", Some("Other"), None),
        ];
        let mut facts = vec![at(1000), at(1001), at(5000), at(1000), at(1000), at(1003)];
        facts[1].main = Some((PathBuf::from(r"C:\t\tiny.exe"), Sig::Unsigned));
        facts[2].main = signed("Fabsoft International Inc.");
        let mut ps = ps;
        ps[3].uninstall_cmd = Some("steam://uninstall/123".into());
        facts[3].main = signed("Valve Corp.");
        let out = evaluate(&ps, &facts, &[]);
        let get = |name: &str| out.iter().find(|s| ps.iter().any(|p| p.name == name && p.id == s.program_id));

        let k = get("2345看图王").unwrap();
        assert!(k.flagged && matches!(k.reasons[0], Reason::Known { .. }));
        // 一分钟后装的、出版商不同 → 捆绑特征；同时也没签名（参考）
        let t = get("Tiny Tool").unwrap();
        assert!(t.flagged);
        assert!(t.reasons.iter().any(|r| matches!(r, Reason::InstalledAlongside { other, .. } if other == "2345看图王")));
        assert!(t.reasons.contains(&Reason::Unsigned));
        // 签名者对不上只是参考，不打标签
        let b = get("Fabzip").unwrap();
        assert!(!b.flagged && matches!(&b.reasons[..], [Reason::SignerMismatch { .. }]));
        assert_eq!(b.signer.as_deref(), Some("Fabsoft International Inc."));
        // Steam 游戏：同一分钟装的也算捆绑特征（出版商不同），但签名不比较
        let s = get("Steam Game").unwrap();
        assert!(s.reasons.iter().all(|r| !matches!(r, Reason::SignerMismatch { .. })));
        // 同一出版商的不算捆绑（它自己也在名单里）
        let v = get("Same Vendor Thing").unwrap();
        assert!(v.reasons.iter().all(|r| !matches!(r, Reason::InstalledAlongside { .. })));
        // 隔了三分钟的不算
        assert!(get("Late App").is_none());
    }

    #[test]
    fn unsigned_needs_main_exe() {
        let ps = vec![prog("A", Some("A"), None), prog("B", Some("B"), None)];
        let mut f = vec![Facts::default(), Facts::default()];
        // 只有卸载程序没签名（NSIS 常见）：不算
        f[0].uninstaller = Some((PathBuf::from(r"C:\a\uninst.exe"), Sig::Unsigned));
        f[0].main = signed("A");
        // 主程序没签名、没有卸载程序可查：算（参考）
        f[1].main = Some((PathBuf::from(r"C:\b\b.exe"), Sig::Unsigned));
        let out = evaluate(&ps, &f, &[]);
        assert!(out.iter().find(|s| s.program_id == ps[0].id).is_none_or(|s| !s.reasons.contains(&Reason::Unsigned)));
        let b = out.iter().find(|s| s.program_id == ps[1].id).unwrap();
        assert_eq!((b.flagged, &b.reasons[..]), (false, &[Reason::Unsigned][..]));
    }

    #[test]
    fn extensions_from_install_dir() {
        let ps = vec![prog("Shady", Some("S"), Some(r"D:\Apps\Shady")), prog("Vault", Some("V"), Some(r"D:\Apps\Vault"))];
        let inj = vec![
            Injected { browser: Browser::Chrome, ext_id: "a".into(), file: r"D:\Apps\Shady\ext\update.xml".into(), forced: true },
            Injected { browser: Browser::Edge, ext_id: "b".into(), file: r"D:\Apps\Vault\vault.crx".into(), forced: false },
            Injected { browser: Browser::Edge, ext_id: "c".into(), file: r"D:\Apps\Shadyish\x.crx".into(), forced: true },
        ];
        let out = evaluate(&ps, &[Facts::default(), Facts::default()], &inj);
        let s = out.iter().find(|x| x.program_id == ps[0].id).unwrap();
        assert!(s.flagged);
        assert_eq!(s.reasons.len(), 1, "{:?}", s.reasons);
        let v = out.iter().find(|x| x.program_id == ps[1].id).unwrap();
        assert!(!v.flagged && matches!(v.reasons[0], Reason::AddsExtension { .. }));
    }

    /// 本机只读：列出被标记和有参考信息的程序
    #[test]
    #[ignore]
    fn real_machine() {
        let programs = crate::inventory::list_all();
        let t = std::time::Instant::now();
        let out = scan(&programs);
        let name = |id: &str| programs.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
        println!("检查 {} 个程序，用时 {:?}，有结果 {} 个", programs.len(), t.elapsed(), out.len());
        for s in out.iter().filter(|s| s.flagged) {
            println!("[值得留意] {} {:?}", name(&s.program_id), s.reasons);
        }
        for s in out.iter().filter(|s| !s.flagged && !s.reasons.is_empty()) {
            println!("[参考] {} 签名者={:?} {:?}", name(&s.program_id), s.signer, s.reasons);
        }
        println!("有签名者的程序 {} 个", out.iter().filter(|s| s.signer.is_some()).count());
    }

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 11, 30), 20_787);
    }
}
