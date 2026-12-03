//! 计划任务：读取 C:\Windows\System32\Tasks 下的任务 XML（需要管理员权限）。

use super::{LinkItem, LinkKind, target_of};
use crate::inventory::parse;
use std::path::Path;

pub fn list() -> Vec<LinkItem> {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let root = Path::new(&windir).join("System32").join("Tasks");
    let mut out = Vec::new();
    walk(&root, &root, &mut out, 0);
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<LinkItem>, depth: usize) {
    if depth > 8 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            walk(root, &p, out, depth + 1);
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let xml = decode_xml(&bytes);
        let rel = p.strip_prefix(root).map(|r| format!(r"\{}", r.display())).unwrap_or_default();
        for cmd in exec_commands(&xml) {
            let Some(target) = target_of(&quote_if_needed(&parse::expand_env(&cmd))) else { continue };
            out.push(LinkItem {
                kind: LinkKind::Task,
                name: rel.clone(),
                target,
                location: tf!(r"计划任务 {rel}", r"Scheduled task {rel}"),
                note: None,
            });
        }
    }
}

/// 任务 XML 一般是 UTF-16 LE（带 BOM），也可能是 UTF-8
pub fn decode_xml(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let u: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(b).into_owned()
}

/// 取出所有 <Exec><Command>…</Command> 的内容
pub fn exec_commands(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<Command>") {
        let after = &rest[i + "<Command>".len()..];
        let Some(j) = after.find("</Command>") else { break };
        let v = unescape(after[..j].trim());
        if !v.is_empty() {
            out.push(v);
        }
        rest = &after[j..];
    }
    out
}

pub fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Command 只是程序路径（参数在 <Arguments> 里），路径带空格时加引号以便解析
fn quote_if_needed(s: &str) -> String {
    if s.starts_with('"') { s.to_string() } else { format!("\"{s}\"") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_task() {
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task><Actions Context="Author"><Exec>
  <Command>"C:\Program Files\Foo &amp; Bar\up.exe"</Command><Arguments>/c</Arguments>
</Exec><Exec><Command>%ProgramFiles%\X\x.exe</Command></Exec></Actions></Task>"#;
        assert_eq!(
            exec_commands(xml),
            vec![r#""C:\Program Files\Foo & Bar\up.exe""#.to_string(), r"%ProgramFiles%\X\x.exe".to_string()]
        );
        assert!(exec_commands("<Task><Actions><ComHandler/></Actions></Task>").is_empty());
    }

    #[test]
    fn decode() {
        let s = "<Task>中</Task>";
        let mut b = vec![0xFF, 0xFE];
        for u in s.encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_xml(&b), s);
        assert_eq!(decode_xml(s.as_bytes()), s);
    }

    #[test]
    fn quoting() {
        assert_eq!(
            target_of(&quote_if_needed(r"C:\Program Files\A B\x.exe")).as_deref(),
            Some(r"C:\Program Files\A B\x.exe")
        );
    }
}
