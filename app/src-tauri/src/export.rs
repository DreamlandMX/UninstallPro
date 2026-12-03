//! 导出已安装程序清单：CSV（给表格软件看）和「没法用 winget 装回来」的名单。
//! winget 能导入的 JSON 由 `winget export` 自己生成，格式最准。

use crate::i18n::tr;
use crate::inventory::model::{Category, Kind};
use crate::inventory::Program;
use std::collections::HashMap;

/// CSV 单元格：有逗号、引号、换行就加引号；以 = + - @ 开头的加 ' 前缀，防止被表格软件当成公式
pub fn cell(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub(crate) fn kind_label(p: &Program) -> &'static str {
    match (p.category, p.kind) {
        (Category::System, _) => tr("系统组件", "System component"),
        (_, Kind::Appx) => tr("商店应用", "Store app"),
        (_, Kind::Msi) => tr("程序（MSI）", "Program (MSI)"),
        (_, Kind::Win32) => tr("程序", "Program"),
    }
}

pub(crate) fn sorted(programs: &[Program]) -> Vec<&Program> {
    let rank = |c: Category| match c {
        Category::Program => 0,
        Category::Store => 1,
        Category::System => 2,
    };
    let mut v: Vec<&Program> = programs.iter().filter(|p| !p.is_self).collect();
    v.sort_by(|a, b| rank(a.category).cmp(&rank(b.category)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

/// `sizes`：程序 id → 实际占用（字节），算出来的才有；没有时用注册表声明的大小。
/// `ids`：程序 id → winget 包 id。带 UTF-8 BOM，Excel 打开不乱码。
pub fn csv(programs: &[Program], sizes: &HashMap<String, u64>, ids: &HashMap<String, String>) -> (String, usize) {
    let mut s = String::from("\u{FEFF}") + tr("名称,版本,发布者,安装日期,大小(MB),类型,安装位置,winget id\r\n", "Name,Version,Publisher,Install date,Size (MB),Type,Install location,winget id\r\n");
    let list = sorted(programs);
    for p in &list {
        let bytes = sizes.get(&p.id).copied().or(p.declared_size);
        let mb = bytes.map(|b| format!("{:.1}", b as f64 / 1_048_576.0)).unwrap_or_default();
        let cols = [
            cell(&p.name),
            cell(p.version.as_deref().unwrap_or("")),
            cell(p.publisher.as_deref().unwrap_or("")),
            cell(p.install_date.as_deref().unwrap_or("")),
            mb,
            cell(kind_label(p)),
            cell(p.install_location.as_deref().unwrap_or("")),
            cell(ids.get(&p.id).map(String::as_str).unwrap_or("")),
        ];
        s.push_str(&cols.join(","));
        s.push_str("\r\n");
    }
    (s, list.len())
}

/// 没有 winget 包 id 的程序（系统组件不算），换电脑时要自己去下载
pub fn unmatched_txt(programs: &[Program], ids: &HashMap<String, String>) -> (String, usize) {
    let list: Vec<&Program> = sorted(programs).into_iter().filter(|p| p.category != Category::System && !ids.contains_key(&p.id)).collect();
    let mut s = String::from("\u{FEFF}") + tr("下面这些程序在 winget 里找不到，换电脑后需要自己下载安装：\r\n\r\n", "These programs aren't in winget; on a new PC you'll need to download and install them yourself:\r\n\r\n");
    for p in &list {
        s.push_str(&p.name);
        if let Some(v) = &p.version {
            s.push_str(&format!("  {v}"));
        }
        if let Some(pb) = &p.publisher {
            s.push_str(&format!("  （{pb}）"));
        }
        s.push_str("\r\n");
    }
    (s, list.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::model::Scope;

    fn prog(id: &str, name: &str, cat: Category, kind: Kind) -> Program {
        Program {
            id: id.into(),
            name: name.into(),
            publisher: Some("Pub, Inc.".into()),
            version: Some("1.0".into()),
            category: cat,
            kind,
            scope: Scope::Machine,
            arch: None,
            install_date: Some("2026-01-02".into()),
            install_location: Some(r"C:\Program Files\A".into()),
            location_guessed: false,
            declared_size: Some(2 * 1_048_576),
            uninstall_cmd: None,
            quiet_uninstall_cmd: None,
            reg_key: None,
            family_name: None,
            is_self: false,
            icon_source: None,
        }
    }

    #[test]
    fn cell_escaping() {
        assert_eq!(cell("plain"), "plain");
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(cell("line\nbreak"), "\"line\nbreak\"");
        assert_eq!(cell("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(cell("+1"), "'+1");
        assert_eq!(cell("-cmd"), "'-cmd");
        assert_eq!(cell("@SUM"), "'@SUM");
        assert_eq!(cell("中文"), "中文");
    }

    #[test]
    fn csv_rows_and_order() {
        let mut me = prog("me", "UninstallPro", Category::Program, Kind::Win32);
        me.is_self = true;
        let ps = vec![
            prog("vc", "VC++", Category::System, Kind::Msi),
            prog("z", "zed", Category::Program, Kind::Win32),
            prog("calc", "Calculator", Category::Store, Kind::Appx),
            prog("a", "Alpha", Category::Program, Kind::Msi),
            me,
        ];
        let sizes = HashMap::from([("a".to_string(), 5 * 1_048_576u64)]);
        let ids = HashMap::from([("a".to_string(), "Alpha.Alpha".to_string())]);
        let (s, n) = csv(&ps, &sizes, &ids);
        assert_eq!(n, 4);
        let lines: Vec<&str> = s.split("\r\n").collect();
        assert!(lines[0].starts_with('\u{FEFF}'));
        assert_eq!(lines[1], r#"Alpha,1.0,"Pub, Inc.",2026-01-02,5.0,程序（MSI）,C:\Program Files\A,Alpha.Alpha"#);
        assert!(lines[2].starts_with("zed,") && lines[2].contains(",2.0,程序,"));
        assert!(lines[3].starts_with("Calculator,") && lines[3].contains("商店应用"));
        assert!(lines[4].starts_with("VC++,") && lines[4].contains("系统组件"));
        assert!(!s.contains("UninstallPro"));

        let (t, n) = unmatched_txt(&ps, &ids);
        assert_eq!(n, 2, "{t}");
        assert!(t.contains("zed  1.0  （Pub, Inc.）") && t.contains("Calculator") && !t.contains("VC++") && !t.contains("Alpha"));
    }
}
