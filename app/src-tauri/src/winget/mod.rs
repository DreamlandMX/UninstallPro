//! 调用系统自带的 winget：查更新、更新、列出已安装、导出。
//!
//! 不经 cmd，参数逐个传；包 id 先过 `valid_id`。不自动同意源协议：
//! 只有用户在界面上点了「同意并继续」后，调用方才会传 `accept = true`。

pub mod parse;

use crate::i18n::tr;
use crate::inventory::Program;
use parse::{Parsed, Row};
use serde::Serialize;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// 列表类命令（会联网刷新源）最长等多久
const LIST_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WingetError {
    /// 系统里没有 winget
    Missing,
    /// 第一次使用，需要用户同意软件源协议
    NeedAgreement { text: String, links: Vec<String> },
    /// 输出格式认不出来
    Unrecognized { tail: Vec<String> },
    /// winget 报错
    Failed { code: i32, tail: Vec<String> },
    Other { message: String },
}

impl WingetError {
    pub fn message(&self) -> String {
        match self {
            Self::Missing => tr("系统里没有 winget", "winget isn't installed").into(),
            Self::NeedAgreement { .. } => tr("需要先同意 winget 软件源协议", "The winget source agreement must be accepted first").into(),
            Self::Unrecognized { .. } => tr("winget 输出格式无法识别", "winget output wasn't recognized").into(),
            Self::Failed { code, .. } => tf!("winget 出错（{}）", "winget error ({})", hex(*code)),
            Self::Other { message } => message.clone(),
        }
    }
}

pub fn hex(code: i32) -> String {
    format!("0x{:08X}", code as u32)
}

/// winget.exe 的位置：优先用应用执行别名的完整路径（管理员进程的 PATH 里不一定有）
fn exe() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = Path::new(&local).join(r"Microsoft\WindowsApps\winget.exe");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("winget.exe")
}

fn command(args: &[&str]) -> Command {
    let mut c = Command::new(exe());
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    c
}

/// 跑一次 winget，收集全部输出（stdout + stderr），超时就结束它
fn run(args: &[&str], timeout: Duration) -> Result<(i32, String), WingetError> {
    let mut child = command(args).spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { WingetError::Missing } else { WingetError::Other { message: tf!("启动 winget 失败：{e}", "Starting winget failed: {e}") } }
    })?;
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| WingetError::Other { message: e.to_string() })? {
            break s;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(WingetError::Other { message: tr("winget 很久没有响应，已停止", "winget stopped responding and was stopped").into() });
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut bytes = t_out.join().unwrap_or_default();
    bytes.extend(t_err.join().unwrap_or_default());
    Ok((status.code().unwrap_or(-1), String::from_utf8_lossy(&bytes).into_owned()))
}

/// winget 的版本号（例如 v1.29.380）；没有 winget 时为 None
pub fn available() -> Option<String> {
    let (code, out) = run(&["--version"], Duration::from_secs(30)).ok()?;
    let v = out.trim().to_string();
    (code == 0 && v.starts_with('v')).then_some(v)
}

fn agree_args(accept: bool) -> &'static [&'static str] {
    if accept { &["--accept-source-agreements"] } else { &[] }
}

fn table(args: &[&str], accept: bool) -> Result<Vec<Row>, WingetError> {
    let mut all: Vec<&str> = args.to_vec();
    all.push("--disable-interactivity");
    all.extend_from_slice(agree_args(accept));
    let (code, out) = run(&all, LIST_TIMEOUT)?;
    match parse::parse(&out) {
        Parsed::Table(rows) => Ok(rows),
        Parsed::Empty => Ok(Vec::new()),
        Parsed::NeedAgreement { text, links } => Err(WingetError::NeedAgreement { text, links }),
        Parsed::Unrecognized if code != 0 => Err(WingetError::Failed { code, tail: parse::tail(&out, 8) }),
        Parsed::Unrecognized => Err(WingetError::Unrecognized { tail: parse::tail(&out, 8) }),
    }
}

/// 有更新的包（含版本号未知的）
pub fn list_upgrades(accept: bool) -> Result<Vec<Row>, WingetError> {
    Ok(table(&["upgrade", "--include-unknown"], accept)?.into_iter().filter(|r| r.available.is_some()).collect())
}

/// 已安装的包（winget 能认出来源的才有 source）
pub fn list_installed(accept: bool) -> Result<Vec<Row>, WingetError> {
    table(&["list"], accept)
}

/// `winget export`：生成能在新电脑上 `winget import` 的 JSON
pub fn export(file: &Path, accept: bool) -> Result<(), WingetError> {
    let f = file.to_string_lossy().into_owned();
    let mut args = vec!["export", "-o", f.as_str(), "--disable-interactivity"];
    args.extend_from_slice(agree_args(accept));
    let (code, out) = run(&args, LIST_TIMEOUT)?;
    if file.exists() {
        return Ok(());
    }
    match parse::parse(&out) {
        Parsed::NeedAgreement { text, links } => Err(WingetError::NeedAgreement { text, links }),
        _ => Err(WingetError::Failed { code, tail: parse::tail(&out, 8) }),
    }
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeResult {
    pub code: i32,
    pub code_hex: String,
    pub tail: Vec<String>,
}

/// 更新一个包。`on_line` 收到每一行输出（进度条的刷新最多每 200 ms 一次）。
/// `accept` 同时同意源协议和这个软件自己的许可协议（用户在界面上点过「同意」）。
/// `source` 是检查更新表格里的「源」列：同一个 id 在 winget 和 msstore 里都有时，不指定源会去两边都查，
/// msstore 出错（比如 0x8A15003B）就会让整个更新失败。
pub fn upgrade(id: &str, source: Option<&str>, accept: bool, on_line: impl Fn(&str)) -> Result<UpgradeResult, String> {
    if !parse::valid_id(id) {
        return Err(tf!("包 id 不合法：{id}", "Invalid package id: {id}"));
    }
    let mut args = vec!["upgrade", "--id", id, "--exact", "--silent", "--disable-interactivity"];
    if let Some(s) = source {
        if !parse::valid_id(s) {
            return Err(tf!("源名称不合法：{s}", "Invalid source name: {s}"));
        }
        args.extend_from_slice(&["--source", s]);
    }
    if accept {
        args.extend_from_slice(&["--accept-source-agreements", "--accept-package-agreements"]);
    }
    let mut cmd = command(&args);
    cmd.stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| tf!("启动 winget 失败：{e}", "Starting winget failed: {e}"))?;
    let mut out = child.stdout.take().unwrap();
    let mut all = Vec::new();
    let mut cur = Vec::new();
    let mut buf = [0u8; 4096];
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    loop {
        let n = out.read(&mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        all.extend_from_slice(&buf[..n]);
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                let line = String::from_utf8_lossy(&cur).trim().to_string();
                cur.clear();
                let force = b == b'\n';
                if !line.is_empty() && (force || last_emit.elapsed() >= Duration::from_millis(200)) {
                    on_line(&line);
                    last_emit = Instant::now();
                }
            } else {
                cur.push(b);
            }
        }
    }
    let code = child.wait().map_err(|e| e.to_string())?.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&all);
    Ok(UpgradeResult { code, code_hex: hex(code), tail: parse::tail(&text, 6) })
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn norm_ver(v: &str) -> &str {
    v.trim().trim_start_matches(['<', '>']).trim()
}

fn unknown(v: &str) -> bool {
    let v = norm_ver(v);
    v.is_empty() || v.eq_ignore_ascii_case("unknown") || v == "未知"
}

/// winget 的行和程序列表对上：名称相同（winget 截断的名称按前缀），版本也相同。
/// winget 不知道版本时，同名的程序只有一个才算对上。每个程序最多对上一行。
/// 返回 (行下标, 程序下标)
pub fn match_rows(rows: &[Row], programs: &[Program]) -> Vec<(usize, usize)> {
    match_rows_with(rows, programs, false)
}

/// 导出用的宽松匹配：同名的程序只有一个时，版本不同也算（winget list 显示的版本常和注册表不一样）；
/// 同名有多个时仍按版本区分
pub fn match_rows_loose(rows: &[Row], programs: &[Program]) -> Vec<(usize, usize)> {
    match_rows_with(rows, programs, true)
}

fn match_rows_with(rows: &[Row], programs: &[Program], loose: bool) -> Vec<(usize, usize)> {
    let names: Vec<String> = programs.iter().map(|p| norm(&p.name)).collect();
    let mut used = vec![false; programs.len()];
    let mut out = Vec::new();
    for (ri, r) in rows.iter().enumerate() {
        let rn = norm(&r.name);
        let (prefix, truncated) = match rn.strip_suffix('…') {
            Some(p) => (p.trim_end().to_string(), true),
            None => (rn.clone(), false),
        };
        if prefix.is_empty() {
            continue;
        }
        let cands: Vec<usize> = (0..programs.len())
            .filter(|&i| !used[i] && !programs[i].is_self)
            .filter(|&i| if truncated { names[i].starts_with(&prefix) } else { names[i] == prefix })
            .collect();
        let pick = if unknown(&r.version) || (loose && cands.len() == 1) {
            (cands.len() == 1).then(|| cands[0])
        } else {
            let same: Vec<usize> = cands
                .iter()
                .copied()
                .filter(|&i| programs[i].version.as_deref().map(|v| norm_ver(v).eq_ignore_ascii_case(norm_ver(&r.version))).unwrap_or(false))
                .collect();
            (same.len() == 1).then(|| same[0])
        };
        if let Some(i) = pick {
            used[i] = true;
            out.push((ri, i));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::model::{Category, Kind, Scope};

    fn prog(id: &str, name: &str, version: Option<&str>) -> Program {
        Program {
            id: id.into(),
            name: name.into(),
            publisher: None,
            version: version.map(Into::into),
            category: Category::Program,
            kind: Kind::Win32,
            scope: Scope::Machine,
            arch: None,
            install_date: None,
            install_location: None,
            location_guessed: false,
            declared_size: None,
            uninstall_cmd: None,
            quiet_uninstall_cmd: None,
            reg_key: None,
            family_name: None,
            is_self: false,
            icon_source: None,
        }
    }

    fn row(name: &str, version: &str) -> Row {
        Row { name: name.into(), id: format!("X.{}", name.len()), version: version.into(), available: Some("9".into()), source: Some("winget".into()) }
    }

    #[test]
    fn matching_rules() {
        let ps = vec![
            prog("git", "Git", Some("2.45.2.1")),
            prog("vc64", "Microsoft Visual C++ v14 Redistributable (x64) - 14.40.33810", Some("14.40.33810.0")),
            prog("node-a", "Node.js", Some("22.1.0")),
            prog("node-b", "Node.js", Some("20.11.0")),
            prog("scaler", "Wingtip Scaler", None),
            prog("dup1", "Twin", Some("1.0")),
            prog("dup2", "Twin", Some("2.0")),
            prog("bt", "Visual Studio Build Tools 2022", Some("17.9.6")),
        ];
        let rows = vec![
            row("Git", "2.45.2.1"),          // 0 → git
            row("git", "2.40"),              // 1 版本不同 → 不对
            row("Node.js", "20.11.0"),       // 2 → node-b
            row("Wingtip Scaler", "Unknown"),// 3 → scaler（同名只有一个）
            row("Twin", "Unknown"),          // 4 同名两个 → 不猜
            row("Visual Studio Build T…", "17.9.6"), // 5 截断 → bt
            row("Microsoft Visual C++ v14 Redistributable (x64) - 14.40.33810", "< 14.40.33810.0"), // 6 → vc64
            row("Nothing", "1.0"),           // 7
        ];
        let m = match_rows(&rows, &ps);
        let ids: Vec<(usize, &str)> = m.iter().map(|&(r, p)| (r, ps[p].id.as_str())).collect();
        assert_eq!(ids, vec![(0, "git"), (2, "node-b"), (3, "scaler"), (5, "bt"), (6, "vc64")]);
        // 宽松：版本不同的 Git 也算（但每个程序只对一次，第 0 行先占了）
        let loose = match_rows_loose(&[row("git", "2.40"), row("Twin", "3.0")], &ps);
        assert_eq!(loose.iter().map(|&(r, p)| (r, ps[p].id.as_str())).collect::<Vec<_>>(), vec![(0, "git")]);
    }

    #[test]
    fn self_is_never_matched() {
        let mut me = prog("me", "UninstallPro", Some("1.0.0"));
        me.is_self = true;
        assert!(match_rows(&[row("UninstallPro", "1.0.0")], &[me]).is_empty());
    }

    /// 本机只读：查一次 winget 版本、可更新列表和已安装列表，看解析和匹配的结果
    #[test]
    #[ignore]
    fn winget_host_smoke() {
        let v = available();
        println!("winget: {v:?}");
        let Some(_) = v else { return };
        let programs = crate::inventory::list_all();
        let t = Instant::now();
        let ups = list_upgrades(false);
        println!("upgrade: {:?} in {:?}", ups.as_ref().map(|v| v.len()), t.elapsed());
        if let Ok(ups) = &ups {
            let m = match_rows(ups, &programs);
            println!("matched {}/{}", m.len(), ups.len());
            let matched: Vec<usize> = m.iter().map(|x| x.0).collect();
            for (i, r) in ups.iter().enumerate() {
                println!("{} {:<40} {:<36} {:<16} → {:<16} {}", if matched.contains(&i) { "✓" } else { " " }, r.name, r.id, r.version, r.available.as_deref().unwrap_or(""), r.source.as_deref().unwrap_or(""));
            }
        }
        let t = Instant::now();
        let list = list_installed(false);
        if let Ok(list) = &list {
            let with_src: Vec<Row> = list.iter().filter(|r| r.source.is_some()).cloned().collect();
            let m = match_rows(&with_src, &programs);
            let ml = match_rows_loose(&with_src, &programs);
            println!("list: {} rows, {} with source, {} matched, {} loose, in {:?}", list.len(), with_src.len(), m.len(), ml.len(), t.elapsed());
            let got: Vec<usize> = ml.iter().map(|x| x.0).collect();
            for (i, r) in with_src.iter().enumerate().filter(|(i, _)| !got.contains(i)) {
                let _ = i;
                println!("  未对上：{} | {} | {}", r.name, r.id, r.version);
            }
            let zh: Vec<&str> = list.iter().filter(|r| r.name.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))).map(|r| r.name.as_str()).collect();
            println!("中文名称 {} 个：{:?}", zh.len(), zh);
        } else {
            println!("list: {list:?}");
        }
    }
}
