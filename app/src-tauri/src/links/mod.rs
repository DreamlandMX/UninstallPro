//! 关联项：服务、计划任务、开机自启、右键菜单、文件关联、App Paths。
//!
//! 先把系统里所有这类条目读一遍做成索引（只读一次），每个条目都带着它启动的程序路径；
//! 路径落在某个程序的安装目录下，就算这个程序的关联项。只按路径判断，不按名字猜。

pub mod fileassoc;
pub mod regkeys;
pub mod services;
pub mod shellext;
pub mod startup;
pub mod tasks;

use crate::inventory::Program;
use crate::inventory::parse;
use crate::safety;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    Service,
    Driver,
    Task,
    Startup,
    ContextMenu,
    FileAssoc,
    AppPath,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LinkItem {
    pub kind: LinkKind,
    /// 显示名
    pub name: String,
    /// 它会运行 / 加载的文件
    pub target: String,
    /// 登记在哪里：注册表键、计划任务路径或快捷方式文件
    pub location: String,
    /// 补充说明（服务启动类型、文件关联的扩展名…）
    pub note: Option<String>,
}

pub struct Index {
    pub items: Vec<LinkItem>,
}

impl Index {
    pub fn build() -> Index {
        let mut items = Vec::new();
        items.extend(services::list());
        items.extend(tasks::list());
        items.extend(startup::list());
        items.extend(shellext::list());
        items.extend(fileassoc::list());
        items.extend(fileassoc::app_paths());
        Index { items }
    }

    /// 属于这个程序的条目：目标文件在安装目录下
    pub fn for_program<'a>(&'a self, p: &Program) -> Vec<&'a LinkItem> {
        let Some(dir) = owned_dir(p) else { return Vec::new() };
        self.items.iter().filter(|i| parse::path_under(&i.target, &dir)).collect()
    }
}

/// 能用来判断归属的安装目录（系统目录、Program Files 根目录这类不算）
pub fn owned_dir(p: &Program) -> Option<String> {
    let loc = p.install_location.as_deref()?;
    let path = Path::new(loc);
    if safety::is_protected(path) || safety::is_under_windows(path) {
        return None;
    }
    Some(loc.trim_end_matches('\\').to_string())
}

#[derive(Serialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LinkCounts {
    pub services: usize,
    pub tasks: usize,
    pub startup: usize,
    pub context_menu: usize,
    pub file_assoc: usize,
}

pub fn counts(items: &[&LinkItem]) -> LinkCounts {
    let mut c = LinkCounts::default();
    for i in items {
        match i.kind {
            LinkKind::Service | LinkKind::Driver => c.services += 1,
            LinkKind::Task => c.tasks += 1,
            LinkKind::Startup => c.startup += 1,
            LinkKind::ContextMenu => c.context_menu += 1,
            LinkKind::FileAssoc => c.file_assoc += 1,
            LinkKind::AppPath => {}
        }
    }
    c
}

/// 命令行开头的文件路径：带引号取引号内；不带引号时取到第一个已知扩展名为止（路径可能含空格）
fn first_path(c: &str) -> Option<String> {
    let c = c.trim();
    if let Some(rest) = c.strip_prefix('"') {
        return rest.find('"').map(|e| rest[..e].to_string());
    }
    // 开头是不带路径的程序名（rundll32、msiexec）：就取这个词
    let tok = c.split_whitespace().next()?;
    if !tok.contains(['\\', '/', ':']) {
        return Some(tok.to_string());
    }
    let lower = c.to_ascii_lowercase();
    let mut best: Option<usize> = None;
    for ext in [".exe", ".sys", ".dll", ".com", ".bat", ".cmd", ".ocx", ".cpl"] {
        let mut from = 0;
        while let Some(i) = lower[from..].find(ext) {
            let end = from + i + ext.len();
            let next = lower[end..].chars().next();
            if next.is_none_or(|ch| ch.is_whitespace() || ch == ',' || ch == '"') {
                best = Some(best.map_or(end, |b| b.min(end)));
                break;
            }
            from = end;
        }
    }
    match best {
        Some(end) => Some(c[..end].to_string()),
        None => c.split_whitespace().next().map(str::to_string),
    }
}

/// 命令行 / 注册表里的路径 →可比较的完整路径（展开环境变量，去掉 \??\ 前缀和参数）
pub fn target_of(command: &str) -> Option<String> {
    let expanded = parse::expand_env(command.trim());
    let c = expanded.strip_prefix(r"\??\").unwrap_or(&expanded);
    let s = first_path(c)?;
    let name = Path::new(&s).file_name()?.to_string_lossy().to_ascii_lowercase();
    // rundll32 代为运行时，真正的目标在参数里
    if name == "rundll32.exe" || name == "rundll32" {
        let skip = if c.starts_with('"') { s.len() + 2 } else { s.len() };
        return first_path(c.get(skip..)?.trim_start());
    }
    // 相对路径（如 "system32\drivers\x.sys"）相对于 Windows 目录
    if !s.contains(':') {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        if s.to_ascii_lowercase().starts_with("system32") || s.to_ascii_lowercase().starts_with("syswow64") {
            return Some(PathBuf::from(win).join(s).to_string_lossy().into_owned());
        }
        return None;
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(target_of(r#""C:\Program Files\A\svc.exe" -k run"#).as_deref(), Some(r"C:\Program Files\A\svc.exe"));
        assert_eq!(target_of(r"\??\C:\Program Files\A\drv.sys").as_deref(), Some(r"C:\Program Files\A\drv.sys"));
        assert_eq!(
            target_of(r#"rundll32.exe "C:\Program Files\A\x.dll",Start"#).as_deref(),
            Some(r"C:\Program Files\A\x.dll")
        );
        assert_eq!(target_of(r"rundll32 C:\A\y.dll,Entry").as_deref(), Some(r"C:\A\y.dll"));
        assert!(target_of(r"system32\drivers\foo.sys").unwrap().to_ascii_lowercase().ends_with(r"\system32\drivers\foo.sys"));
        assert_eq!(target_of("svchost.exe"), None);
    }
}
