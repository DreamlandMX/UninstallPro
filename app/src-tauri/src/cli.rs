//! 命令行版（UninstallPro-cli.exe 调用 `cli_main`）。
//!
//! ```text
//! UninstallPro-cli --list [--json]
//! UninstallPro-cli --export <csv|winget> [路径]
//! UninstallPro-cli --uninstall "<名称或 id>" [--quiet] [--yes]
//! UninstallPro-cli --help
//! ```
//! 退出码见 `EXIT_*`。错误信息写到 stderr，正常结果写到 stdout。

use crate::inventory::{self, Program};
use crate::inventory::model::Kind;
use std::collections::HashMap;
use std::io::{BufRead, IsTerminal, Write};

pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_AMBIGUOUS: i32 = 2;
pub const EXIT_STILL_PRESENT: i32 = 3;
pub const EXIT_CANCELLED: i32 = 4;
pub const EXIT_NEED_ADMIN: i32 = 5;

/// 卸载程序最多等多久
const MAX_WAIT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

#[derive(Debug, PartialEq)]
pub enum Cmd {
    Help,
    List { json: bool },
    Export { format: String, path: Option<String> },
    Uninstall { query: String, quiet: bool, yes: bool },
}

const HELP: &str = "\
UninstallPro 命令行

用法：
  UninstallPro-cli --list [--json]
      列出已安装的程序（包括商店应用和系统组件）。--json 输出 JSON 数组。
  UninstallPro-cli --export <csv|winget> [路径]
      导出程序列表。不给路径时放在「文档\\UninstallPro」。
      winget 格式另外在旁边写一份「需要手动安装」名单。
  UninstallPro-cli --uninstall \"<名称或 id>\" [--quiet] [--yes]
      运行程序自己的卸载程序，等它结束后确认程序已经不在。需要管理员权限。
      --quiet  不弹卸载界面（只有程序提供了静默卸载方式时才行）
      --yes    不询问，直接卸载
      先按 id 精确匹配，再按名称精确匹配（不区分大小写）。
      不会清理残留：卸载后打开 UninstallPro，在「孤儿项」「注册表」页扫描。
  UninstallPro-cli --help
      显示这段说明。

退出码：
  0 成功    1 出错    2 匹配到多个程序    3 卸载程序失败或程序仍然存在
  4 已取消  5 需要管理员权限
";

fn usage_err(msg: &str) -> String {
    format!("{msg}\n运行 UninstallPro-cli --help 查看用法")
}

pub fn parse(args: &[String]) -> Result<Cmd, String> {
    let Some(first) = args.first() else { return Ok(Cmd::Help) };
    let rest = &args[1..];
    match first.to_ascii_lowercase().as_str() {
        "--help" | "-h" | "/?" | "help" => Ok(Cmd::Help),
        "--list" => {
            let mut json = false;
            for a in rest {
                match a.as_str() {
                    "--json" => json = true,
                    _ => return Err(usage_err(&format!("--list 不认识的参数：{a}"))),
                }
            }
            Ok(Cmd::List { json })
        }
        "--export" => {
            let format = rest.first().map(|f| f.to_ascii_lowercase()).ok_or_else(|| usage_err("--export 后面要写 csv 或 winget"))?;
            if format != "csv" && format != "winget" {
                return Err(usage_err(&format!("不支持的导出格式：{format}（只能是 csv 或 winget）")));
            }
            if rest.len() > 2 {
                return Err(usage_err(&format!("--export 多余的参数：{}", rest[2])));
            }
            Ok(Cmd::Export { format, path: rest.get(1).cloned() })
        }
        "--uninstall" => {
            let mut query = None;
            let (mut quiet, mut yes) = (false, false);
            for a in rest {
                match a.as_str() {
                    "--quiet" => quiet = true,
                    "--yes" | "-y" => yes = true,
                    s if s.starts_with("--") => return Err(usage_err(&format!("--uninstall 不认识的参数：{s}"))),
                    s if query.is_none() => query = Some(s.to_string()),
                    s => return Err(usage_err(&format!("只能写一个程序名；多余的：{s}（名称有空格请加引号）"))),
                }
            }
            let query = query.filter(|q| !q.trim().is_empty()).ok_or_else(|| usage_err("--uninstall 后面要写程序名称或 id"))?;
            Ok(Cmd::Uninstall { query: query.trim().to_string(), quiet, yes })
        }
        other => Err(usage_err(&format!("不认识的命令：{other}"))),
    }
}

#[derive(Debug)]
pub enum Match<'a> {
    One(&'a Program),
    Many(Vec<&'a Program>),
    /// 没有精确匹配；附上名称里包含这个词的程序
    None(Vec<&'a Program>),
}

/// 先按 id 精确匹配，再按名称精确匹配，都不区分大小写
pub fn find<'a>(programs: &'a [Program], query: &str) -> Match<'a> {
    let q = query.trim().to_lowercase();
    let by_id: Vec<&Program> = programs.iter().filter(|p| p.id.to_lowercase() == q).collect();
    let hits = if by_id.is_empty() { programs.iter().filter(|p| p.name.trim().to_lowercase() == q).collect() } else { by_id };
    match hits.len() {
        1 => Match::One(hits[0]),
        0 => {
            let mut s: Vec<&Program> = programs.iter().filter(|p| !q.is_empty() && p.name.to_lowercase().contains(&q)).collect();
            s.sort_by_key(|p| p.name.to_lowercase());
            s.truncate(10);
            Match::None(s)
        }
        _ => Match::Many(hits),
    }
}

/// 确认卸载：返回 Ok(()) 继续，Err(退出码) 停下
pub fn confirm(name: &str, yes: bool, interactive: bool, read: impl FnOnce() -> Option<String>) -> Result<(), i32> {
    if yes {
        return Ok(());
    }
    if !interactive {
        eprintln!("没有加 --yes，又没法询问（输入不是终端），已取消。要直接卸载请加 --yes");
        return Err(EXIT_CANCELLED);
    }
    eprint!("确定要卸载 {name} 吗？[y/N] ");
    let _ = std::io::stderr().flush();
    match read().map(|s| s.trim().to_lowercase()) {
        Some(a) if a == "y" || a == "yes" || a == "是" => Ok(()),
        _ => {
            eprintln!("已取消");
            Err(EXIT_CANCELLED)
        }
    }
}

/// 终端里的显示宽度：中日韩字符和全角符号占两格
fn width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let u = c as u32;
            let wide = matches!(u,
                0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF |
                0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD);
            if wide { 2 } else { 1 }
        })
        .sum()
}

/// 截到 `max` 格以内（超出时末尾加 …），再补空格到 `max` 格
fn cell(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut w = 0;
    if width(s) > max {
        for c in s.chars() {
            let cw = width(c.encode_utf8(&mut [0; 4]));
            if w + cw > max - 1 {
                break;
            }
            out.push(c);
            w += cw;
        }
        out.push('…');
        w += 1;
    } else {
        out.push_str(s);
        w = width(s);
    }
    out.push_str(&" ".repeat(max.saturating_sub(w)));
    out
}

pub fn table(programs: &[Program]) -> String {
    // 程序 → 商店应用 → 系统组件，各自按名称排；本程序自己放最后
    let mut list = crate::export::sorted(programs);
    list.extend(programs.iter().filter(|p| p.is_self));
    let mut s = String::new();
    s.push_str(&format!("{} {} {} {} {}\n", cell("名称", 40), cell("版本", 16), cell("发布者", 24), cell("类型", 12), "id"));
    for p in list {
        let kind = if p.is_self { "（本程序）" } else { crate::export::kind_label(p) };
        s.push_str(&format!(
            "{} {} {} {} {}\n",
            cell(&p.name, 40),
            cell(p.version.as_deref().unwrap_or(""), 16),
            cell(p.publisher.as_deref().unwrap_or(""), 24),
            cell(kind, 12),
            p.id
        ));
    }
    s.push_str(&format!("共 {} 个\n", programs.len()));
    s
}

fn print_candidates(list: &[&Program]) {
    for p in list {
        eprintln!("  {}  {}  id: {}", p.name, p.version.as_deref().unwrap_or(""), p.id);
    }
}

pub fn cli_main(args: Vec<String>) -> i32 {
    let cmd = match parse(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return EXIT_ERROR;
        }
    };
    match cmd {
        Cmd::Help => {
            print!("{HELP}");
            EXIT_OK
        }
        Cmd::List { json } => {
            let programs = inventory::list_all();
            if json {
                match serde_json::to_string_pretty(&programs) {
                    Ok(s) => println!("{s}"),
                    Err(e) => {
                        eprintln!("{e}");
                        return EXIT_ERROR;
                    }
                }
            } else {
                print!("{}", table(&programs));
            }
            EXIT_OK
        }
        Cmd::Export { format, path } => export(&format, path),
        Cmd::Uninstall { query, quiet, yes } => uninstall(&query, quiet, yes),
    }
}

fn export(format: &str, path: Option<String>) -> i32 {
    let programs = inventory::list_all();
    let dest = path.map(|p| {
        let p = std::path::PathBuf::from(p);
        if p.is_absolute() { p } else { std::env::current_dir().unwrap_or_default().join(p) }
    });
    if let Some(parent) = dest.as_ref().and_then(|d| d.parent()) {
        if !parent.as_os_str().is_empty() && !parent.is_dir() {
            eprintln!("文件夹不存在：{}", parent.display());
            return EXIT_ERROR;
        }
    }
    match crate::commands::write_export(&programs, format, dest, &HashMap::new(), false) {
        Ok(out) => {
            if let Some(n) = &out.note {
                eprintln!("提示：{n}");
            }
            println!("已导出 {} 个程序：{}", out.count, out.path);
            if let Some(x) = &out.extra {
                println!("另有 {} 个程序 winget 装不了，名单：{}", out.extra_count, x);
            }
            EXIT_OK
        }
        Err(crate::winget::WingetError::NeedAgreement { .. }) => {
            eprintln!("winget 需要先同意软件源协议。请在终端里运行一次 winget list 并同意，或在 UninstallPro 界面里导出");
            EXIT_ERROR
        }
        Err(e) => {
            eprintln!("导出失败：{}", e.message());
            EXIT_ERROR
        }
    }
}

unsafe extern "system" fn on_ctrl(_kind: u32) -> windows::core::BOOL {
    eprintln!("\n已取消。如果卸载程序已经开始运行，它不会被停止");
    std::process::exit(EXIT_CANCELLED)
}

fn uninstall(query: &str, quiet: bool, yes: bool) -> i32 {
    crate::applog::init("cli");
    unsafe {
        let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(Some(on_ctrl), true);
    }
    let programs = inventory::list_all();
    let p = match find(&programs, query) {
        Match::One(p) => p.clone(),
        Match::Many(list) => {
            eprintln!("有 {} 个程序都叫「{query}」，请改用 id 指定：", list.len());
            print_candidates(&list);
            return EXIT_AMBIGUOUS;
        }
        Match::None(similar) => {
            eprintln!("找不到名称或 id 是「{query}」的程序（要完全一致，不区分大小写）");
            if !similar.is_empty() {
                eprintln!("名称里包含这个词的：");
                print_candidates(&similar);
            }
            return EXIT_ERROR;
        }
    };
    if !crate::elevation::is_elevated() {
        eprintln!("卸载需要管理员权限：请在「以管理员身份运行」的终端里再执行一次");
        return EXIT_NEED_ADMIN;
    }
    let launch = match crate::uninstall::command::prepare(&p) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("不能卸载 {}：{e}", p.name);
            return EXIT_ERROR;
        }
    };
    // 商店应用的移除本来就没有界面，--quiet 照常进行
    let launch = if quiet && p.kind != Kind::Appx {
        match crate::uninstall::command::prepare_quiet(&p) {
            Some(l) => l,
            None => {
                eprintln!("{} 没有提供静默卸载方式，去掉 --quiet 再试（会弹出它自己的卸载界面）", p.name);
                return EXIT_ERROR;
            }
        }
    } else {
        launch
    };
    if crate::xlock::gui_busy() {
        eprintln!("UninstallPro 窗口里正在卸载或追踪安装，请等它结束再试");
        return EXIT_ERROR;
    }
    if let Err(code) = confirm(&p.name, yes, std::io::stdin().is_terminal(), || {
        let mut s = String::new();
        std::io::stdin().lock().read_line(&mut s).ok().map(|_| s)
    }) {
        return code;
    }
    // 询问期间窗口可能开始了卸载，拿锁前再看一次
    if crate::xlock::gui_busy() {
        eprintln!("UninstallPro 窗口里正在卸载或追踪安装，请等它结束再试");
        return EXIT_ERROR;
    }
    let Some(_lock) = crate::xlock::hold_cli() else {
        eprintln!("另一个命令行正在卸载程序，请等它结束再试");
        return EXIT_ERROR;
    };

    eprintln!("正在卸载 {} …", p.name);
    crate::applog::info(&format!("命令行卸载 {}（{}），静默 {quiet}，命令 {}", p.name, p.id, launch.command_line()));
    let mut exit_code = None;
    if let Some(full) = &launch.appx {
        if let Err(e) = crate::uninstall::appx::remove(full) {
            eprintln!("移除应用包失败：{e}");
            crate::applog::error(&format!("命令行卸载 {}：移除应用包失败：{e}", p.name));
            return EXIT_STILL_PRESENT;
        }
    } else {
        eprintln!("运行：{}", launch.command_line());
        let run = match crate::uninstall::runner::Running::start(&launch) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{e}");
                crate::applog::error(&format!("命令行卸载 {}：启动卸载程序失败：{e}", p.name));
                return EXIT_ERROR;
            }
        };
        let t = std::time::Instant::now();
        while run.active() > 0 {
            if t.elapsed() > MAX_WAIT {
                eprintln!("卸载程序 30 分钟还没结束，不再等待（它可能还在运行或在等你操作）");
                crate::applog::error(&format!("命令行卸载 {}：30 分钟没结束，不再等待", p.name));
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        // 有的卸载程序在进程退出前后才删卸载项，稍等一下
        std::thread::sleep(std::time::Duration::from_millis(1500));
        exit_code = run.exit_code().filter(|_| run.active() == 0);
    }

    let still = inventory::list_all().iter().any(|q| q.id == p.id);
    if still {
        crate::applog::error(&format!("命令行卸载 {}：卸载程序返回 {exit_code:?}，程序仍然存在", p.name));
        match exit_code {
            Some(c) if c != 0 => eprintln!("卸载程序返回 {c}，{} 仍然存在（可能是失败或被取消）", p.name),
            _ => eprintln!("卸载程序已经结束，但 {} 仍然存在（可能是被取消，或需要重启后才完成）", p.name),
        }
        return EXIT_STILL_PRESENT;
    }
    let mut j = crate::cleanup::journal::Journal::new(p.name.clone(), p.publisher.clone(), p.version.clone());
    j.source = Some("cli".into());
    j.appx = launch.appx.is_some();
    if let Err(e) = j.save() {
        eprintln!("提示：写历史记录失败：{e}");
    }
    crate::applog::info(&format!("命令行卸载 {}：完成，卸载程序返回 {exit_code:?}，历史 {}", p.name, j.id));
    println!("已卸载 {}。", p.name);
    println!("残留没有清理：打开 UninstallPro，在「孤儿项」「注册表」页扫描它留下的服务、计划任务和注册表项。");
    EXIT_OK
}

// ───────────── 给界面用：命令行卸载后的提醒 ─────────────

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CliHint {
    /// 最近一次命令行卸载的历史记录编号
    pub id: String,
    /// 自上次「知道了」以来，命令行卸载了哪些程序（最新的在前）
    pub programs: Vec<String>,
}

fn ack_file() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| std::path::PathBuf::from(l).join("UninstallPro").join("cli-hint-ack.txt"))
}

fn hint_from(journals: &[crate::cleanup::journal::Journal], ack: i64) -> Option<CliHint> {
    let mut v: Vec<&crate::cleanup::journal::Journal> =
        journals.iter().filter(|j| j.source.as_deref() == Some("cli") && j.created > ack).collect();
    v.sort_by(|a, b| b.created.cmp(&a.created));
    let first = v.first()?;
    Some(CliHint { id: first.id.clone(), programs: v.iter().map(|j| j.program.clone()).collect() })
}

fn read_ack() -> i64 {
    ack_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

pub fn cli_hint() -> Option<CliHint> {
    hint_from(&crate::cleanup::journal::list(), read_ack())
}

/// 「知道了」：记下看到的最新一条，之后不再提醒它和更早的
pub fn dismiss_cli_hint(id: &str) -> Result<(), String> {
    let j = crate::cleanup::journal::Journal::load(id)?;
    let f = ack_file().ok_or("找不到 LOCALAPPDATA")?;
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(f, j.created.max(read_ack()).to_string()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::model::{Category, Scope};

    fn a(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn prog(id: &str, name: &str) -> Program {
        Program {
            id: id.into(),
            name: name.into(),
            publisher: None,
            version: Some("1.0".into()),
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
            reg_key: Some(id.into()),
            family_name: None,
            is_self: false,
            icon_source: None,
        }
    }

    #[test]
    fn parse_commands() {
        assert_eq!(parse(&[]), Ok(Cmd::Help));
        assert_eq!(parse(&a(&["--help"])), Ok(Cmd::Help));
        assert_eq!(parse(&a(&["/?"])), Ok(Cmd::Help));
        assert_eq!(parse(&a(&["--list"])), Ok(Cmd::List { json: false }));
        assert_eq!(parse(&a(&["--LIST", "--json"])), Ok(Cmd::List { json: true }));
        assert!(parse(&a(&["--list", "--xml"])).is_err());
        assert_eq!(parse(&a(&["--export", "CSV"])), Ok(Cmd::Export { format: "csv".into(), path: None }));
        assert_eq!(
            parse(&a(&["--export", "winget", r"D:\a.json"])),
            Ok(Cmd::Export { format: "winget".into(), path: Some(r"D:\a.json".into()) })
        );
        assert!(parse(&a(&["--export"])).is_err());
        assert!(parse(&a(&["--export", "xml"])).is_err());
        assert!(parse(&a(&["--export", "csv", "a", "b"])).is_err());
        assert_eq!(
            parse(&a(&["--uninstall", " Foo Bar ", "--yes", "--quiet"])),
            Ok(Cmd::Uninstall { query: "Foo Bar".into(), quiet: true, yes: true })
        );
        assert_eq!(parse(&a(&["--uninstall", "-y", "x"])), Ok(Cmd::Uninstall { query: "x".into(), quiet: false, yes: true }));
        assert!(parse(&a(&["--uninstall"])).is_err());
        assert!(parse(&a(&["--uninstall", "  "])).is_err());
        assert!(parse(&a(&["--uninstall", "Foo", "Bar"])).is_err(), "没加引号的多个词");
        assert!(parse(&a(&["--uninstall", "Foo", "--force"])).is_err());
        assert!(parse(&a(&["--remove"])).is_err());
    }

    #[test]
    fn find_matches() {
        let ps = vec![
            prog(r"HKLM\X\Foo", "Foo Reader"),
            prog(r"HKLM\X\Bar1", "Bar"),
            prog(r"HKCU\X\Bar2", "bar"),
            prog(r"HKLM\X\Baz", "Bazooka"),
        ];
        let ids = |m: Match| -> (&'static str, Vec<String>) {
            match m {
                Match::One(p) => ("one", vec![p.id.clone()]),
                Match::Many(v) => ("many", v.iter().map(|p| p.id.clone()).collect()),
                Match::None(v) => ("none", v.iter().map(|p| p.id.clone()).collect()),
            }
        };
        let id = |i: &[usize]| -> Vec<String> { i.iter().map(|&i| ps[i].id.clone()).collect() };
        assert_eq!(ids(find(&ps, "foo reader")), ("one", id(&[0])));
        assert_eq!(ids(find(&ps, r"hklm\x\bar1")), ("one", id(&[1])), "id 优先，不会因为重名变成多个");
        assert_eq!(ids(find(&ps, "BAR")), ("many", id(&[1, 2])));
        assert_eq!(ids(find(&ps, "ba")), ("none", id(&[1, 2, 3])));
        assert_eq!(ids(find(&ps, "Foo")), ("none", id(&[0])), "名称要完全一致");
        assert_eq!(ids(find(&ps, "nothing")), ("none", id(&[])));
    }

    #[test]
    fn confirm_logic() {
        assert_eq!(confirm("X", true, false, || panic!("不该询问")), Ok(()));
        assert_eq!(confirm("X", false, false, || panic!("不该询问")), Err(EXIT_CANCELLED));
        assert_eq!(confirm("X", false, true, || Some("y\r\n".into())), Ok(()));
        assert_eq!(confirm("X", false, true, || Some("YES\n".into())), Ok(()));
        assert_eq!(confirm("X", false, true, || Some("\n".into())), Err(EXIT_CANCELLED));
        assert_eq!(confirm("X", false, true, || Some("n".into())), Err(EXIT_CANCELLED));
        assert_eq!(confirm("X", false, true, || None), Err(EXIT_CANCELLED));
    }

    #[test]
    fn exit_codes_are_stable() {
        assert_eq!(
            [EXIT_OK, EXIT_ERROR, EXIT_AMBIGUOUS, EXIT_STILL_PRESENT, EXIT_CANCELLED, EXIT_NEED_ADMIN],
            [0, 1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn table_widths() {
        assert_eq!(width("abc"), 3);
        assert_eq!(width("中文"), 4);
        assert_eq!(width(&cell("中文", 6)), 6);
        let c = cell("一二三四五六", 7);
        assert!(c.ends_with('…'), "{c}");
        assert!(width(&c) <= 7);
        let mut ps = vec![prog("b", "Beta"), prog("a", "阿尔法")];
        ps[1].publisher = Some("某公司".into());
        let t = table(&ps);
        assert!(t.lines().next().unwrap().starts_with("名称"));
        assert!(t.contains("阿尔法") && t.contains("某公司"));
        assert!(t.trim_end().ends_with("共 2 个"));
    }

    fn jn(id: &str, created: i64, source: Option<&str>, name: &str) -> crate::cleanup::journal::Journal {
        let mut j = crate::cleanup::journal::Journal::new(name.into(), None, None);
        j.id = id.into();
        j.created = created;
        j.source = source.map(String::from);
        j
    }

    #[test]
    fn hint_only_new_cli_records() {
        let js = vec![jn("1", 100, Some("cli"), "A"), jn("2", 200, None, "B"), jn("3", 300, Some("cli"), "C")];
        assert_eq!(hint_from(&js, 0), Some(CliHint { id: "3".into(), programs: vec!["C".into(), "A".into()] }));
        assert_eq!(hint_from(&js, 100), Some(CliHint { id: "3".into(), programs: vec!["C".into()] }));
        assert_eq!(hint_from(&js, 300), None);
    }
}
