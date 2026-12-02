//! 解析 winget 的表格输出（`winget upgrade` / `winget list` 没有 JSON 输出）。
//!
//! 表格是按「显示宽度」对齐的：中文等宽字符占两列。所以先找 `-----` 分隔线，
//! 用它上一行（表头）里每列的起始列号切每一行。表头的文字随系统语言变，不按文字认列，
//! 只按顺序：名称、ID、版本、可用版本、来源。

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub name: String,
    pub id: String,
    pub version: String,
    /// 可用的新版本；`winget list` 里没有更新的行为 None
    pub available: Option<String>,
    /// 来源（winget / msstore）；本机才有、源里没有的行为 None
    pub source: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Table(Vec<Row>),
    /// winget 明确说没有结果
    Empty,
    /// 需要先同意软件源协议
    NeedAgreement { text: String, links: Vec<String> },
    /// 认不出来的输出，不猜
    Unrecognized,
}

/// 显示宽度：东亚宽字符和全角字符占两列（与 winget 的列宽计算一致）
fn width(c: char) -> usize {
    let u = c as u32;
    let wide = matches!(u,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD);
    if wide { 2 } else { 1 }
}

/// 去掉进度动画：同一行里 `\r` 之前的内容都被覆盖掉了
pub fn clean_lines(raw: &str) -> Vec<String> {
    raw.split('\n')
        .map(|l| {
            let l = l.trim_end_matches('\r');
            let last = l.rsplit('\r').next().unwrap_or("");
            last.trim_end().to_string()
        })
        .filter(|l| !is_spinner(l))
        .collect()
}

fn is_spinner(l: &str) -> bool {
    let t = l.trim();
    !t.is_empty() && t.len() <= 2 && t.chars().all(|c| matches!(c, '-' | '\\' | '|' | '/'))
}

fn is_separator(l: &str) -> bool {
    let t = l.trim();
    t.len() >= 10 && t.chars().all(|c| c == '-')
}

/// 表头里每列的起始显示列号
fn column_starts(header: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut col = 0;
    let mut prev_space = true;
    for c in header.chars() {
        let sp = c.is_whitespace();
        if !sp && prev_space {
            starts.push(col);
        }
        prev_space = sp;
        col += width(c);
    }
    starts
}

/// 按列切一行。个别字符的宽度算得和 winget 不一样时，边界附近 ±2 列找真正的空格分界
fn slice(line: &str, starts: &[usize]) -> Vec<String> {
    let chars: Vec<(usize, char)> = {
        let mut col = 0;
        line.chars()
            .map(|c| {
                let at = col;
                col += width(c);
                (at, c)
            })
            .collect()
    };
    let is_boundary = |j: usize| j < chars.len() && j > 0 && chars[j - 1].1 == ' ' && chars[j].1 != ' ';
    let mut cuts = vec![0usize];
    for &s in &starts[1..] {
        let Some(j) = chars.iter().position(|&(c, _)| c >= s) else {
            cuts.push(chars.len());
            continue;
        };
        let mut best = j;
        if !is_boundary(j) && chars[j].1 != ' ' {
            let near = (1..=2).flat_map(|d| [j.checked_sub(d), Some(j + d)]).flatten().find(|&k| is_boundary(k));
            if let Some(k) = near {
                best = k;
            }
        }
        cuts.push(best.max(*cuts.last().unwrap()));
    }
    cuts.push(chars.len());
    cuts.windows(2).map(|w| chars[w[0]..w[1]].iter().map(|&(_, c)| c).collect::<String>().trim().to_string()).collect()
}

fn opt(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

/// 找出所有表格（upgrade 可能有第二张「需要明确指定才能升级」的表）。没有表格返回 None
pub fn parse_tables(raw: &str) -> Option<Vec<Row>> {
    let lines = clean_lines(raw);
    let mut rows = Vec::new();
    let mut found = false;
    let mut i = 1;
    while i < lines.len() {
        if !is_separator(&lines[i]) || lines[i - 1].trim().is_empty() {
            i += 1;
            continue;
        }
        let starts = column_starts(&lines[i - 1]);
        if starts.len() < 4 {
            i += 1;
            continue;
        }
        found = true;
        i += 1;
        while i < lines.len() && !lines[i].trim().is_empty() && !is_separator(&lines[i]) {
            let cells = slice(&lines[i], &starts);
            let get = |k: usize| cells.get(k).map(String::as_str).unwrap_or("");
            // 名称、ID、版本都要有；表格后面的「N 个升级可用」这类说明行会在这里停下
            if get(0).is_empty() || get(1).is_empty() || get(2).is_empty() || get(1).contains(' ') && !get(1).contains('\\') {
                break;
            }
            let (available, source) = if starts.len() >= 5 { (opt(get(3)), opt(get(4))) } else { (opt(get(3)), None) };
            rows.push(Row { name: get(0).into(), id: get(1).into(), version: get(2).into(), available, source });
            i += 1;
        }
    }
    found.then_some(rows)
}

const EMPTY_HINTS: [&str; 6] = [
    "No installed package found",
    "No applicable upgrade",
    "No available upgrade",
    "找不到与输入条件匹配的已安装",
    "没有可用的升级",
    "找不到适用的升级",
];

/// 整段输出 → 结果
pub fn parse(raw: &str) -> Parsed {
    if let Some(rows) = parse_tables(raw) {
        return Parsed::Table(rows);
    }
    if EMPTY_HINTS.iter().any(|h| raw.contains(h)) {
        return Parsed::Empty;
    }
    let lower = raw.to_lowercase();
    if lower.contains("agreement") || raw.contains("协议") {
        let text = clean_lines(raw).into_iter().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\n");
        return Parsed::NeedAgreement { links: links(raw), text };
    }
    Parsed::Unrecognized
}

/// 输出里的网址（协议链接）
pub fn links(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, _) in raw.match_indices("https://") {
        let url: String = raw[i..].chars().take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ')' | '）' | '>' | ',' | '，')).collect();
        let url = url.trim_end_matches(['.', '。']).to_string();
        if !out.contains(&url) {
            out.push(url);
        }
    }
    out
}

/// 能放进命令行的包 id：只允许字母数字和 `. - _ +`，防止参数注入
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

/// 输出的最后几行（失败时给用户看）
pub fn tail(raw: &str, n: usize) -> Vec<String> {
    let lines: Vec<String> = clean_lines(raw).into_iter().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "\r   - \r   \\ \r                                                                                                                        \r\
Name                                                         Id                                Version        Available       Source
------------------------------------------------------------------------------------------------------------------------------------
Fabrikam Recorder                                            Fabrikam.Recorder                 7.2.0.2467     27.0.7.2687     winget
Wingtip Scaler                                               Wingtip.Scaler                    Unknown        0.6.12          winget
Microsoft Visual C++ v14 Redistributable (x64) - 14.40.33810 Microsoft.VCRedist.2015+.x64      14.40.33810.0  14.42.34433.0   winget
Contoso Meeting                                              Contoso.Meeting                   7.1.9 (48550)  7.2.5 (51704)   winget
示例网盘                                                     Example.NetDisk                   8.3.8          8.10.5          winget
示例云音乐                                                   Example.MusicBoxes                3.1.30.205130  3.1.44.205670   winget
6 upgrades available.

The following packages have an upgrade available, but require explicit targeting for upgrade:
Name    Id              Version Available Source
------------------------------------------------
Tailwnd Tailwnd.Tailwnd 1.0.9   1.0.9200  winget
";

    /// 按显示宽度补空格拼一行（测试里不手数空格）
    fn line(cells: &[(&str, usize)]) -> String {
        let mut s = String::new();
        for (t, w) in cells {
            let used: usize = t.chars().map(width).sum();
            s.push_str(t);
            s.push_str(&" ".repeat(w.saturating_sub(used)));
        }
        s.trim_end().to_string() + "\n"
    }

    #[test]
    fn english_table_with_wide_names() {
        let Parsed::Table(rows) = parse(EN) else { panic!("not a table") };
        assert_eq!(rows.len(), 7, "{rows:#?}");
        assert_eq!(rows[0], Row { name: "Fabrikam Recorder".into(), id: "Fabrikam.Recorder".into(), version: "7.2.0.2467".into(), available: Some("27.0.7.2687".into()), source: Some("winget".into()) });
        assert_eq!(rows[1].version, "Unknown");
        assert_eq!(rows[2].id, "Microsoft.VCRedist.2015+.x64");
        assert_eq!(rows[3].version, "7.1.9 (48550)");
        assert_eq!(rows[3].available.as_deref(), Some("7.2.5 (51704)"));
        assert_eq!(rows[4].name, "示例网盘");
        assert_eq!(rows[4].id, "Example.NetDisk");
        assert_eq!(rows[5].name, "示例云音乐");
        assert_eq!(rows[5].available.as_deref(), Some("3.1.44.205670"));
        // 第二张表
        assert_eq!(rows[6].id, "Tailwnd.Tailwnd");
    }

    #[test]
    fn chinese_headers_and_truncated_name() {
        let w = |a, b, c, d, e| line(&[(a, 23), (b, 24), (c, 10), (d, 10), (e, 0)]);
        let raw = w("名称", "ID", "版本", "可用", "源")
            + &"-".repeat(70) + "\n"
            + &w("示例聊天", "Example.Chat.NT", "9.9.15", "9.9.16", "winget")
            + &w("Visual Studio Build T…", "Microsoft.VisualStudio…", "17.1", "17.12", "winget")
            + "4 个升级可用。\n";
        let raw = raw.as_str();
        let Parsed::Table(rows) = parse(raw) else { panic!() };
        assert_eq!(rows.len(), 2, "{rows:#?}");
        assert_eq!(rows[0].name, "示例聊天");
        assert_eq!(rows[0].id, "Example.Chat.NT");
        assert_eq!(rows[1].name, "Visual Studio Build T…");
        assert!(!valid_id(&rows[1].id), "截断的 id 不能拿去升级");
    }

    #[test]
    fn list_rows_without_source() {
        let w = |a, b, c, d, e| line(&[(a, 14), (b, 47), (c, 8), (d, 10), (e, 0)]);
        let raw = w("Name", "Id", "Version", "Available", "Source")
            + &"-".repeat(85) + "\n"
            + &w("001demomenu", "MSIX\\demomenu1_1.0.0.3_neutral__abcdefgh12345", "1.0.0.3", "", "")
            + &w("Some App", "ARP\\Machine\\X64\\Some App 1.2", "1.2", "", "")
            + &w("Git", "Git.Git", "2.53.0", "2.56.1", "winget");
        let Parsed::Table(rows) = parse(&raw) else { panic!() };
        assert_eq!(rows.len(), 3, "{rows:#?}");
        assert_eq!(rows[0].source, None);
        assert_eq!(rows[0].available, None);
        assert_eq!(rows[1].id, "ARP\\Machine\\X64\\Some App 1.2");
        assert_eq!(rows[2].source.as_deref(), Some("winget"));
    }

    #[test]
    fn empty_and_agreement_and_garbage() {
        assert_eq!(parse("No installed package found matching input criteria.\r\n"), Parsed::Empty);
        assert_eq!(parse("找不到与输入条件匹配的已安装程序包。"), Parsed::Empty);
        let ag = "The `msstore` source requires that you view the following agreements before using.\n\
Terms of Transaction: https://aka.ms/microsoft-store-terms-of-transaction\n\
Do you agree to all the source agreements terms?\n";
        let Parsed::NeedAgreement { links, text } = parse(ag) else { panic!() };
        assert_eq!(links, vec!["https://aka.ms/microsoft-store-terms-of-transaction".to_string()]);
        assert!(text.contains("Terms of Transaction"));
        let zh = "“msstore”源要求在使用前查看以下协议。\n交易条款: https://aka.ms/microsoft-store-terms-of-transaction。\n";
        assert!(matches!(parse(zh), Parsed::NeedAgreement { .. }));
        assert_eq!(parse("Something went wrong 0x80070005"), Parsed::Unrecognized);
        assert_eq!(parse(""), Parsed::Unrecognized);
    }

    #[test]
    fn id_validation() {
        assert!(valid_id("Git.Git"));
        assert!(valid_id("Microsoft.VCRedist.2015+.x64"));
        assert!(valid_id("astral-sh.uv"));
        assert!(valid_id("9NBLGGH4NNS1"));
        for bad in ["", "--source", "a b", "a;b", "a\"b", "MSIX\\x", "Foo.Bar…", "a&b"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn tail_skips_blank_and_progress() {
        let raw = "a\r\n\r\n  ██████ 10%\r  ██████████ 100%\r\nInstaller failed with exit code: 1603\r\n";
        assert_eq!(tail(raw, 2), vec!["  ██████████ 100%".to_string(), "Installer failed with exit code: 1603".to_string()]);
    }
}
