//! 把注册表里的卸载命令整理成可以直接运行的形式。

use crate::i18n::tr;
use crate::inventory::model::{Category, Kind};
use crate::inventory::{Program, parse};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub exe: PathBuf,
    /// 参数原样保留（含开头的空格）
    pub args: String,
    pub msi: bool,
    /// 商店应用：要移除的包全名（不运行 exe）
    pub appx: Option<String>,
}

impl Launch {
    /// 交给 CreateProcess 的完整命令行；不经过 cmd，参数不会被当成命令执行
    pub fn command_line(&self) -> String {
        if let Some(f) = &self.appx {
            return tf!("移除应用包 {f}", "Remove app package {f}");
        }
        format!("\"{}\"{}", self.exe.display(), self.args)
    }
}

fn system32() -> PathBuf {
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Path::new(&win).join("System32")
}

/// MSI 卸载项的键名就是产品 GUID
fn guid_of(reg_key: &str) -> Option<&str> {
    let last = reg_key.rsplit('\\').next()?;
    (last.len() == 38 && last.starts_with('{') && last.ends_with('}')).then_some(last)
}

pub fn prepare(p: &Program) -> Result<Launch, String> {
    if p.is_self {
        return Err(tr("这是正在运行的 UninstallPro 自己，请关闭它后在「设置 → 应用」里卸载", "This is the running UninstallPro itself; close it and uninstall it from Settings → Apps").into());
    }
    if p.kind == Kind::Appx {
        if p.category == Category::System {
            return Err(tr("Windows 自带的应用，不能卸载", "Built-in Windows app; can't be uninstalled").into());
        }
        return Ok(Launch { exe: PathBuf::new(), args: String::new(), msi: false, appx: Some(p.id.clone()) });
    }
    let cmd = match (&p.uninstall_cmd, p.reg_key.as_deref().and_then(guid_of)) {
        (Some(c), _) if !c.trim().is_empty() => c.clone(),
        (_, Some(g)) if p.kind == Kind::Msi => format!("MsiExec.exe /X{g}"),
        _ => return Err(tr("注册表里没有卸载命令", "No uninstall command in the registry").into()),
    };
    parse_command(&cmd, &|p: &Path| p.is_file())
}

/// 不弹界面的卸载命令：有 QuietUninstallString 用它；MSI 加 /qn。其他程序没有可靠的静默方式，返回 None。
/// 商店应用的移除本来就没有界面，也返回 None（照常用 `prepare`）。
pub fn prepare_quiet(p: &Program) -> Option<Launch> {
    quiet_with(p, &|p: &Path| p.is_file())
}

fn quiet_with(p: &Program, exists: &dyn Fn(&Path) -> bool) -> Option<Launch> {
    if p.is_self || p.kind == Kind::Appx {
        return None;
    }
    let l = match p.quiet_uninstall_cmd.as_deref().filter(|c| !c.trim().is_empty()) {
        Some(c) => parse_command(c, exists).ok()?,
        None => {
            let l = match (&p.uninstall_cmd, p.reg_key.as_deref().and_then(guid_of)) {
                (Some(c), _) if !c.trim().is_empty() => parse_command(c, exists).ok()?,
                (_, Some(g)) if p.kind == Kind::Msi => parse_command(&format!("MsiExec.exe /X{g}"), exists).ok()?,
                _ => return None,
            };
            if !l.msi {
                return None;
            }
            l
        }
    };
    if l.msi {
        return Some(Launch { args: msi_quiet_args(&l.args), ..l });
    }
    Some(l)
}

/// MSI 命令补上 /qn /norestart（已经有 /q 系列参数时不重复加）
pub fn msi_quiet_args(args: &str) -> String {
    let lower = args.to_ascii_lowercase();
    let words: Vec<&str> = lower.split_whitespace().map(|w| w.trim_start_matches(['/', '-'])).collect();
    let mut out = args.trim_end().to_string();
    // /qn、/qb、/quiet 都算
    if !words.iter().any(|w| w.starts_with('q')) {
        out.push_str(" /qn");
    }
    if !words.iter().any(|w| w.ends_with("restart")) {
        out.push_str(" /norestart");
    }
    out
}

pub fn parse_command(cmd: &str, exists: &dyn Fn(&Path) -> bool) -> Result<Launch, String> {
    let cmd = parse::expand_env(cmd.trim());
    let (exe_s, rest) = if let Some(r) = cmd.strip_prefix('"') {
        let end = r.find('"').ok_or(tr("卸载命令的引号不完整", "The uninstall command has unbalanced quotes"))?;
        (r[..end].to_string(), r[end + 1..].to_string())
    } else {
        let exe = parse::exe_from_command(&cmd).ok_or(tr("卸载命令是空的", "The uninstall command is empty"))?;
        let s = exe.to_string_lossy().into_owned();
        let rest = cmd[s.len().min(cmd.len())..].to_string();
        (s, rest)
    };
    let mut exe = PathBuf::from(&exe_s);
    // 不带路径的（MsiExec.exe、rundll32.exe）到 System32 里找
    if exe.parent().is_none_or(|p| p.as_os_str().is_empty()) {
        let mut name = exe_s.clone();
        if !name.to_ascii_lowercase().ends_with(".exe") {
            name.push_str(".exe");
        }
        exe = system32().join(name);
    }
    let msi = exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("msiexec.exe"));
    let args = if msi { msi_uninstall_args(&rest) } else { rest };
    if !exists(&exe) {
        return Err(tf!("卸载程序不存在：{}", "Uninstaller not found: {}", exe.display()));
    }
    Ok(Launch { exe, args, msi, appx: None })
}

/// 很多 MSI 卸载项写的是 /I{GUID}（打开修改界面），改成 /X{GUID}（卸载）
pub fn msi_uninstall_args(args: &str) -> String {
    let lower = args.to_ascii_lowercase();
    let b = args.as_bytes();
    let mut out = String::with_capacity(args.len());
    let mut i = 0;
    while i < b.len() {
        if (b[i] == b'/' || b[i] == b'-') && lower[i + 1..].starts_with('i') {
            let after = lower[i + 2..].trim_start();
            if after.starts_with('{') {
                out.push(b[i] as char);
                out.push('X');
                i += 2;
                continue;
            }
        }
        out.push_str(&args[i..i + args[i..].chars().next().map_or(1, char::len_utf8)]);
        i += args[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yes(_: &Path) -> bool {
        true
    }

    #[test]
    fn msi_rewrite() {
        assert_eq!(msi_uninstall_args(" /I{AB-CD}"), " /X{AB-CD}");
        assert_eq!(msi_uninstall_args(" /i {AB-CD} /qn"), " /X {AB-CD} /qn");
        assert_eq!(msi_uninstall_args(" /X{AB}"), " /X{AB}");
        assert_eq!(msi_uninstall_args(" /package x.msi"), " /package x.msi");
        assert_eq!(msi_uninstall_args(" -I{AB} 中文"), " -X{AB} 中文");
    }

    #[test]
    fn parse_variants() {
        let l = parse_command(r#""C:\Program Files\7-Zip\Uninstall.exe""#, &yes).unwrap();
        assert_eq!(l.exe, PathBuf::from(r"C:\Program Files\7-Zip\Uninstall.exe"));
        assert_eq!(l.args, "");
        assert_eq!(l.command_line(), r#""C:\Program Files\7-Zip\Uninstall.exe""#);

        let l = parse_command(r"C:\Program Files\obs-studio\uninstall.exe /S", &yes).unwrap();
        assert_eq!(l.exe, PathBuf::from(r"C:\Program Files\obs-studio\uninstall.exe"));
        assert_eq!(l.args, " /S");

        let l = parse_command("MsiExec.exe /I{23170F69-40C1-2702-2408-000001000000}", &yes).unwrap();
        assert!(l.msi);
        assert!(l.exe.to_string_lossy().to_ascii_lowercase().ends_with(r"system32\msiexec.exe"));
        assert_eq!(l.args, " /X{23170F69-40C1-2702-2408-000001000000}");

        let l = parse_command(r#""C:\ProgramData\Package Cache\{x}\VC_redist.x64.exe" /uninstall"#, &yes).unwrap();
        assert_eq!(l.args, " /uninstall");

        // 参数里的 & 之类不会被解释：原样交给卸载程序
        let l = parse_command(r#""C:\A\u.exe" & calc"#, &yes).unwrap();
        assert_eq!(l.command_line(), r#""C:\A\u.exe" & calc"#);

        assert!(parse_command(r#""C:\Missing\u.exe""#, &|_| false).unwrap_err().contains("不存在"));
        assert!(parse_command(r#""C:\A\u.exe"#, &yes).is_err());
    }

    fn prog(cmd: Option<&str>, quiet: Option<&str>, kind: Kind, key: Option<&str>) -> Program {
        let mut p = crate::leftovers::orphan_files::tests::program("X", None, None);
        p.uninstall_cmd = cmd.map(str::to_string);
        p.quiet_uninstall_cmd = quiet.map(str::to_string);
        p.kind = kind;
        p.reg_key = key.map(str::to_string);
        p
    }

    #[test]
    fn msi_quiet() {
        assert_eq!(msi_quiet_args(" /X{AB}"), " /X{AB} /qn /norestart");
        assert_eq!(msi_quiet_args(" /X{AB} /qb"), " /X{AB} /qb /norestart");
        assert_eq!(msi_quiet_args(" /X{AB} /QN /norestart "), " /X{AB} /QN /norestart");
    }

    #[test]
    fn quiet_choice() {
        // 有 QuietUninstallString 就用它
        let p = prog(Some(r#""C:\A\u.exe""#), Some(r#""C:\A\u.exe" /S"#), Kind::Win32, None);
        assert_eq!(quiet_with(&p, &yes).unwrap().args, " /S");
        // MSI：把 /I 改成 /X 并补 /qn
        let p = prog(Some("MsiExec.exe /I{AB}"), None, Kind::Msi, None);
        assert_eq!(quiet_with(&p, &yes).unwrap().args, " /X{AB} /qn /norestart");
        // MSI 没写命令：用产品代码
        let key = r"HKLM\X\{23170F69-40C1-2702-2408-000001000000}";
        let p = prog(None, None, Kind::Msi, Some(key));
        assert_eq!(quiet_with(&p, &yes).unwrap().args, " /X{23170F69-40C1-2702-2408-000001000000} /qn /norestart");
        // 普通 exe 卸载程序没有可靠的静默方式
        let p = prog(Some(r#""C:\A\u.exe""#), None, Kind::Win32, None);
        assert!(quiet_with(&p, &yes).is_none());
        // 静默命令指向的文件不存在
        let p = prog(Some(r#""C:\A\u.exe""#), Some(r#""C:\A\u.exe" /S"#), Kind::Win32, None);
        assert!(quiet_with(&p, &|_| false).is_none());
        // 商店应用
        let p = prog(None, None, Kind::Appx, None);
        assert!(quiet_with(&p, &yes).is_none());
    }

    #[test]
    fn guid() {
        assert_eq!(guid_of(r"HKLM\X\{23170F69-40C1-2702-2408-000001000000}"), Some("{23170F69-40C1-2702-2408-000001000000}"));
        assert_eq!(guid_of(r"HKLM\X\7-Zip"), None);
    }
}
