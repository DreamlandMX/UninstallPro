//! 运行日志：%LOCALAPPDATA%\UninstallPro\logs\yyyy-mm-dd.log，一天一个文件，保留 14 天，单个文件最多 5 MB。
//!
//! 记什么：界面里每个命令的错误（由前端统一转过来）、卸载 / 清理 / 还原这类会改动电脑的操作的结果、程序崩溃的位置。
//! 不记：注册表的值、文件内容、浏览器扩展的数据。路径和程序名会出现在日志里（只存在本机）。
//! 没有调用 `init`（单元测试、e2e）时什么都不写。

use crate::i18n::tr;
use crate::cleanup::journal::{Journal, Status};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KEEP_DAYS: u64 = 14;
const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// 单条日志最多这么多字符，免得一个超长错误把文件撑满
const MAX_LINE: usize = 4000;
/// 一次清理最多列出这么多条没删掉的项
const MAX_FAILED: usize = 20;

struct Logger {
    dir: PathBuf,
    /// gui / cli
    source: &'static str,
}

static LOGGER: Mutex<Option<Logger>> = Mutex::new(None);

pub fn dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("UninstallPro").join("logs"))
}

/// 程序启动时调用一次：建目录、删掉 14 天前的日志、接管崩溃输出
pub fn init(source: &'static str) {
    let Some(d) = dir() else { return };
    let _ = std::fs::create_dir_all(&d);
    prune(&d, std::time::SystemTime::now());
    *LOGGER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Logger { dir: d, source });
    install_panic_hook();
    info(&tf!("启动 UninstallPro {}（{}）", "Starting UninstallPro {} ({})", env!("CARGO_PKG_VERSION"), if crate::elevation::is_elevated() { tr("管理员", "admin") } else { tr("非管理员", "not admin") }));
}

pub fn info(msg: &str) {
    write("INFO", msg);
}

pub fn error(msg: &str) {
    write("ERROR", msg);
}

/// 今天的日志文件（「打开日志文件夹」用它在资源管理器里选中）；文件不存在时先建一个空的
pub fn today_file() -> Option<PathBuf> {
    let d = dir()?;
    std::fs::create_dir_all(&d).ok()?;
    let f = d.join(file_name(&now()));
    if !f.exists() {
        std::fs::File::create(&f).ok()?;
    }
    Some(f)
}

/// 记一次清理 / 还原的结果：成功、跳过、失败各多少，以及没删掉的前 20 项和原因
pub fn journal(op: &str, r: &Result<Journal, String>) {
    match r {
        Ok(j) => info(&journal_summary(op, j)),
        Err(e) => error(&tf!("{op}失败：{e}", "{op} failed: {e}")),
    }
}

/// 批量清理返回多条历史
pub fn journals(op: &str, r: &Result<Vec<Journal>, String>) {
    match r {
        Ok(list) => list.iter().for_each(|j| info(&journal_summary(op, j))),
        Err(e) => error(&tf!("{op}失败：{e}", "{op} failed: {e}")),
    }
}

/// 结果是成功还是失败都记一行：成功时用 `ok` 生成内容
pub fn result<T>(op: &str, r: &Result<T, String>, ok: impl FnOnce(&T) -> String) {
    match r {
        Ok(v) => info(&format!("{op}：{}", ok(v))),
        Err(e) => error(&tf!("{op}失败：{e}", "{op} failed: {e}")),
    }
}

fn journal_summary(op: &str, j: &Journal) -> String {
    let count = |s: Status| j.items.iter().filter(|e| e.status == s).count();
    let mut s = tf!(
        "{op}：{}，历史 {}，完成 {}，跳过 {}，失败 {}，重启后删除 {}",
        "{op}: {}, history {}, done {}, skipped {}, failed {}, delete after restart {}",
        j.program,
        j.id,
        count(Status::Done),
        count(Status::Skipped),
        count(Status::Failed),
        count(Status::RebootPending)
    );
    if let Some(src) = &j.source {
        s.push_str(&tf!("（来源 {src}）", " (source {src})"));
    }
    if j.restored_at.is_some() {
        let ok = j.items.iter().filter(|e| matches!(e.restored, Some(Ok(())))).count();
        let bad: Vec<String> = j
            .items
            .iter()
            .filter_map(|e| match &e.restored {
                Some(Err(why)) => Some(format!("{} — {why}", e.target)),
                _ => None,
            })
            .collect();
        s.push_str(&tf!("；已还原 {ok}，还原失败 {}", "; restored {ok}, restore failed {}", bad.len()));
        for b in bad.iter().take(MAX_FAILED) {
            s.push_str(&tf!("\n    还原失败 {b}", "\n    restore failed {b}"));
        }
    }
    let failed: Vec<_> = j.items.iter().filter(|e| e.status == Status::Failed).collect();
    for e in failed.iter().take(MAX_FAILED) {
        s.push_str(&tf!("\n    失败 {:?} {} — {}", "\n    failed {:?} {} — {}", e.kind, e.target, e.detail.as_deref().unwrap_or("")));
    }
    if failed.len() > MAX_FAILED {
        s.push_str(&tf!("\n    ……另外 {} 项失败", "\n    …{} more failed", failed.len() - MAX_FAILED));
    }
    s
}

struct Now {
    y: u16,
    mo: u16,
    d: u16,
    h: u16,
    mi: u16,
    s: u16,
    ms: u16,
}

#[cfg(windows)]
fn now() -> Now {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    Now { y: t.wYear, mo: t.wMonth, d: t.wDay, h: t.wHour, mi: t.wMinute, s: t.wSecond, ms: t.wMilliseconds }
}

#[cfg(not(windows))]
fn now() -> Now {
    Now { y: 1970, mo: 1, d: 1, h: 0, mi: 0, s: 0, ms: 0 }
}

fn file_name(t: &Now) -> String {
    format!("{:04}-{:02}-{:02}.log", t.y, t.mo, t.d)
}

fn format_line(t: &Now, level: &str, source: &str, msg: &str) -> String {
    let mut m: String = msg.trim_end().chars().take(MAX_LINE).collect();
    if msg.chars().count() > MAX_LINE {
        m.push_str(tr("……（已截断）", "…(truncated)"));
    }
    // 多行内容（崩溃信息、清理失败列表）后面几行缩进，一眼能看出属于同一条
    let m = m.replace("\r\n", "\n").replace('\n', "\n    ").replace("\n        ", "\n    ");
    format!("{:02}:{:02}:{:02}.{:03} {level:<5} [{source}] {m}\r\n", t.h, t.mi, t.s, t.ms)
}

fn write(level: &str, msg: &str) {
    let g = LOGGER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = g.as_ref() else { return };
    let t = now();
    let _ = append(&l.dir.join(file_name(&t)), &format_line(&t, level, l.source, msg));
}

const FULL_NOTE: &str = "今天的日志超过 5 MB，后面的内容不再记录 / Today's log exceeded 5 MB; nothing more is recorded\r\n";

/// 追加一行；放不下时只写一次「后面不再记录」，之后什么都不写（窗口版和命令行版可能同时写同一个文件）
fn append(file: &Path, line: &str) -> std::io::Result<()> {
    let len = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    // 快满了才去看结尾有没有提示，平时不多读一次
    if len + 1024 * 1024 > MAX_BYTES && ends_with_note(file, len) {
        return Ok(());
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    if len + line.len() as u64 > MAX_BYTES {
        return f.write_all(FULL_NOTE.as_bytes());
    }
    f.write_all(line.as_bytes())
}

fn ends_with_note(file: &Path, len: u64) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let n = FULL_NOTE.len() as u64;
    if len < n {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(file) else { return false };
    let mut buf = vec![0; n as usize];
    f.seek(SeekFrom::Start(len - n)).is_ok() && f.read_exact(&mut buf).is_ok() && buf == FULL_NOTE.as_bytes()
}

/// 删掉 14 天前的日志。只碰文件名是 yyyy-mm-dd.log 的文件，别的东西不动。
fn prune(dir: &Path, now: std::time::SystemTime) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let limit = std::time::Duration::from_secs(KEEP_DAYS * 24 * 3600);
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !is_log_name(&name) {
            continue;
        }
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age > limit);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn is_log_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 14
        && name.ends_with(".log")
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..10].iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        error(&tf!("程序出错（线程 {thread}，位置 {at}）：{msg}", "Crash (thread {thread}, at {at}): {msg}"));
        prev(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> Now {
        Now { y: 2026, mo: 3, d: 7, h: 9, mi: 5, s: 2, ms: 31 }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("uninstallpro-applog-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_and_lines() {
        assert_eq!(file_name(&t()), "2026-03-07.log");
        assert_eq!(format_line(&t(), "INFO", "gui", "开始卸载 A"), "09:05:02.031 INFO  [gui] 开始卸载 A\r\n");
        // 多行内容后面的行缩进，行尾空白去掉
        assert_eq!(format_line(&t(), "ERROR", "cli", "x\r\n    y\n"), "09:05:02.031 ERROR [cli] x\n    y\r\n");
        let long = "长".repeat(MAX_LINE + 10);
        let line = format_line(&t(), "INFO", "gui", &long);
        assert!(line.contains("（已截断）"));
        assert!(line.chars().count() < MAX_LINE + 60);
    }

    #[test]
    fn log_names() {
        assert!(is_log_name("2026-12-02.log"));
        for n in ["2026-12-02.txt", "notes.log", "2026-1-02.log", "2026-12-02.log.bak", "abcd-ef-gh.log"] {
            assert!(!is_log_name(n), "{n}");
        }
    }

    #[test]
    fn prune_keeps_recent_and_foreign_files() {
        let d = tmp("prune");
        for n in ["2026-01-01.log", "2026-12-01.log", "keep.txt"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        // 假装现在是 20 天后：三个文件都「很旧」，但只有日志名格式的会被删
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(20 * 24 * 3600);
        prune(&d, later);
        assert!(!d.join("2026-01-01.log").exists());
        assert!(!d.join("2026-12-01.log").exists());
        assert!(d.join("keep.txt").exists());
        // 现在：都是新的，不删
        std::fs::write(d.join("2026-12-02.log"), "x").unwrap();
        prune(&d, std::time::SystemTime::now());
        assert!(d.join("2026-12-02.log").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn size_cap() {
        let d = tmp("cap");
        let f = d.join("2026-12-02.log");
        std::fs::write(&f, vec![b'a'; (MAX_BYTES - 10) as usize]).unwrap();
        append(&f, "这一行放不下了，应该换成提示\r\n").unwrap();
        let s = std::fs::read(&f).unwrap();
        assert_eq!(s.len() as u64, (MAX_BYTES - 10) + FULL_NOTE.len() as u64);
        assert!(s.ends_with(FULL_NOTE.as_bytes()));
        // 之后不管多短都不再写
        append(&f, "x\r\n").unwrap();
        assert_eq!(std::fs::read(&f).unwrap().len(), s.len());
        // 没满的文件照常写
        let g = d.join("2026-12-03.log");
        append(&g, "a\r\n").unwrap();
        append(&g, "b\r\n").unwrap();
        assert_eq!(std::fs::read_to_string(&g).unwrap(), "a\r\nb\r\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn summary_lists_failures() {
        let mut j = Journal::new("Foo".into(), None, None);
        j.id = "123".into();
        let entry = |status, target: &str, detail: Option<&str>| crate::cleanup::journal::Entry {
            kind: crate::leftovers::LeftoverKind::Dir,
            target: target.into(),
            value: None,
            name: None,
            bytes: None,
            status,
            detail: detail.map(String::from),
            backup: None,
            recycled: None,
            purged: false,
            restored: None,
        };
        j.items.push(entry(Status::Done, r"C:\a", None));
        j.items.push(entry(Status::Failed, r"C:\b", Some("被占用")));
        j.items.push(entry(Status::Skipped, r"C:\c", Some("已经不存在")));
        let s = journal_summary("清理残留", &j);
        assert!(s.starts_with("清理残留：Foo，历史 123，完成 1，跳过 1，失败 1，重启后删除 0"), "{s}");
        assert!(s.contains(r"失败 Dir C:\b — 被占用"), "{s}");
        assert!(!s.contains(r"C:\c"), "跳过的不逐条列出：{s}");
    }
}
