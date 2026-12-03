//! 「启动项与服务」页：第三方的开机自启、服务、计划任务，以及它们是否启用。
//!
//! Windows 自带的（目标在 Windows 目录下；计划任务在 \Microsoft\ 下）标为 builtin，只读。
//! 驱动不在这里列出。

pub mod toggle;

use crate::i18n::tr;
use crate::cleanup::reg;
use crate::inventory::Program;
use crate::inventory::parse::path_under;
use crate::links::{Index, LinkItem, LinkKind, owned_dir, services::start_name};
use crate::safety;
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;
use winreg::enums::KEY_READ;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AutorunKind {
    Startup,
    Service,
    Task,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Autorun {
    /// 稳定的标识：种类 + 登记位置
    pub id: String,
    pub kind: AutorunKind,
    pub name: String,
    /// 它会运行的文件
    pub target: String,
    /// 登记在哪里：注册表值、快捷方式文件、服务键或计划任务路径
    pub location: String,
    pub enabled: bool,
    /// 属于哪个程序（目标在它的安装目录下）
    pub owner: Option<String>,
    pub owner_id: Option<String>,
    /// Windows 自带的：只读
    pub builtin: bool,
    /// 补充：服务的启动类型、「启动文件夹」、「仅下次」
    pub note: Option<String>,
    /// 不能切换的原因；None = 可以切换
    pub locked: Option<String>,
    /// 只在下次开机运行一次（RunOnce）
    pub once: bool,
}

/// Windows 自带、但不在 Windows 目录下的组件（Defender、Media Player…）
const WINDOWS_COMPONENTS: &[(&str, &str)] = &[
    ("ProgramFiles", "Windows Defender"),
    ("ProgramFiles", "Windows Defender Advanced Threat Protection"),
    ("ProgramFiles", "Windows Media Player"),
    ("ProgramFiles", "Windows NT"),
    ("ProgramFiles", "Windows Mail"),
    ("ProgramFiles", "Windows Photo Viewer"),
    ("ProgramFiles", "Windows Security"),
    ("ProgramFiles(x86)", "Windows Defender"),
    ("ProgramFiles(x86)", "Windows Media Player"),
    ("ProgramFiles(x86)", "Windows NT"),
    ("ProgramData", r"Microsoft\Windows Defender"),
    ("ProgramData", r"Microsoft\Windows Defender Advanced Threat Protection"),
];

fn is_windows_component(target: &str) -> bool {
    WINDOWS_COMPONENTS
        .iter()
        .filter_map(|(var, sub)| std::env::var(var).ok().map(|b| format!(r"{}\{sub}", b.trim_end_matches('\\'))))
        .any(|d| path_under(target, &d))
}

fn is_builtin(kind: LinkKind, name: &str, target: &str) -> bool {
    match kind {
        LinkKind::Task => name.to_ascii_lowercase().starts_with(r"\microsoft\"),
        _ => safety::is_under_windows(Path::new(target)) || is_windows_component(target),
    }
}

/// 计划任务 XML 里 <Settings> 下的 <Enabled>；没写就是启用
pub fn task_enabled(xml: &str) -> bool {
    let Some(a) = xml.find("<Settings>") else { return true };
    let rest = &xml[a..];
    let settings = rest.find("</Settings>").map_or(rest, |b| &rest[..b]);
    // Settings 下面的 IdleSettings 等子节点没有 Enabled，第一个 Enabled 就是任务本身的
    !settings.contains("<Enabled>false</Enabled>")
}

fn service_start(location: &str) -> Option<u32> {
    reg::open(location, KEY_READ).ok()?.get_value::<u32, _>("Start").ok()
}

fn one(l: &LinkItem, dirs: &[(String, &Program)]) -> Option<Autorun> {
    let builtin = is_builtin(l.kind, &l.name, &l.target);
    let owner = dirs.iter().find(|(d, _)| path_under(&l.target, d)).map(|(_, p)| *p);
    let mut locked = builtin.then(|| tr("Windows 自带的，不能在这里修改", "Built into Windows; can't be changed here").to_string());
    let mut once = false;
    let (kind, enabled, note) = match l.kind {
        LinkKind::Service => {
            let start = service_start(&l.location)?;
            if start <= 1 && locked.is_none() {
                locked = Some(tr("开机时就加载的服务，不能在这里修改", "Loaded at boot; can't be changed here").into());
            }
            (AutorunKind::Service, start != 4, Some(start_name(start).to_string()))
        }
        LinkKind::Task => {
            let xml = crate::cleanup::system::task_file(&l.name).and_then(|f| std::fs::read(f).ok())?;
            (AutorunKind::Task, task_enabled(&crate::links::tasks::decode_xml(&xml)), None)
        }
        LinkKind::Startup => {
            let approved = toggle::approved_slot(&l.location);
            once = approved.is_none();
            if approved.is_none() && locked.is_none() {
                locked = Some(tr("只在下次开机运行一次，不能禁用", "Runs once at next startup; can't be disabled").into());
            }
            let enabled = approved.map(|(k, v)| toggle::read_approved(&k, &v)).unwrap_or(true);
            (AutorunKind::Startup, enabled, l.note.clone())
        }
        _ => return None,
    };
    Some(Autorun {
        id: format!("{kind:?}:{}", l.location).to_ascii_lowercase(),
        kind,
        name: l.name.clone(),
        target: l.target.clone(),
        location: l.location.clone(),
        enabled,
        owner: owner.map(|p| p.name.clone()),
        owner_id: owner.map(|p| p.id.clone()),
        builtin,
        note,
        locked,
        once,
    })
}

pub fn list(programs: &[Program], index: &Index) -> Vec<Autorun> {
    let dirs: Vec<(String, &Program)> = programs.iter().filter_map(|p| owned_dir(p).map(|d| (d, p))).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Autorun> = Vec::new();
    for l in &index.items {
        // 计划任务的多个操作只算一个
        if !matches!(l.kind, LinkKind::Service | LinkKind::Task | LinkKind::Startup) || !seen.insert(l.location.to_ascii_lowercase()) {
            continue;
        }
        if let Some(a) = one(l, &dirs) {
            out.push(a);
        }
    }
    out.sort_by(|a, b| a.builtin.cmp(&b.builtin).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_detection() {
        assert!(is_builtin(LinkKind::Task, r"\Microsoft\Windows\Defrag\ScheduledDefrag", r"C:\Program Files\x.exe"));
        assert!(!is_builtin(LinkKind::Task, r"\Vendor\Update", r"C:\Windows\System32\cmd.exe"));
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        assert!(is_builtin(LinkKind::Service, "x", &format!(r"{win}\System32\svchost.exe")));
        assert!(is_builtin(LinkKind::Startup, "x", &format!(r"{win}\System32\SecurityHealthSystray.exe")));
        assert!(!is_builtin(LinkKind::Service, "x", r"C:\Program Files\Vendor\svc.exe"));
        let pd = std::env::var("ProgramData").unwrap();
        assert!(is_builtin(LinkKind::Service, "x", &format!(r"{pd}\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe")));
        let pf = std::env::var("ProgramFiles").unwrap();
        assert!(is_builtin(LinkKind::Service, "x", &format!(r"{pf}\Windows Media Player\wmpnetwk.exe")));
        assert!(!is_builtin(LinkKind::Service, "x", &format!(r"{pf}\Windows Defender Extra\x.exe")));
    }

    #[test]
    fn task_state() {
        let on = "<Task><Settings><Enabled>true</Enabled><IdleSettings><StopOnIdleEnd>true</StopOnIdleEnd></IdleSettings></Settings></Task>";
        let off = "<Task><Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers><Settings><Enabled>false</Enabled></Settings></Task>";
        let unset = "<Task><Settings><Hidden>true</Hidden></Settings></Task>";
        // 触发器被禁用不等于任务被禁用
        let trig_off = "<Task><Triggers><LogonTrigger><Enabled>false</Enabled></LogonTrigger></Triggers><Settings></Settings></Task>";
        assert!(task_enabled(on));
        assert!(!task_enabled(off));
        assert!(task_enabled(unset));
        assert!(task_enabled(trig_off));
    }

    /// 本机只读：`cargo test --lib autoruns::tests::real_machine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_machine() {
        let t = std::time::Instant::now();
        let programs = crate::inventory::list_all();
        let all = list(&programs, &Index::build());
        println!("{} 项（第三方 {}），{:?}", all.len(), all.iter().filter(|a| !a.builtin).count(), t.elapsed());
        for a in all.iter().filter(|a| !a.builtin) {
            println!(
                "  {:?} [{}] {} | {} | {} | {}",
                a.kind,
                if a.enabled { "on " } else { "off" },
                a.name,
                a.owner.as_deref().unwrap_or("未知"),
                a.note.as_deref().unwrap_or(""),
                a.locked.as_deref().unwrap_or("")
            );
        }
    }
}
