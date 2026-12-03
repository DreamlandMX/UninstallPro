//! 强制卸载：从一个 exe / 快捷方式 / 文件夹 / 正在运行的进程出发，找出它的安装文件夹，
//! 当成一个「没有卸载程序的程序」走残留清理。
//!
//! 如果它其实属于某个已安装的程序，就不强制，交给那个程序的正常卸载。

use crate::i18n::tr;
use crate::inventory::model::{Category, IconSource, Kind, Scope};
use crate::inventory::{parse, Program};
use crate::safety;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// 界面给的三种来源
#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ForceInput {
    /// exe 或 .lnk（或安装文件夹里的任意文件）
    File { path: String },
    Folder { path: String },
    Process { pid: u32 },
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Matched {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ForcedTarget {
    /// 要清理的安装文件夹
    pub dir: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    /// 用来认名字的 exe
    pub exe: Option<String>,
    /// 其实属于这个已安装的程序：改走它的正常卸载
    pub matched: Option<Matched>,
    /// 这个文件夹里正在运行的程序（清理前要结束）
    pub running: Vec<ProcInfo>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcInfo {
    pub pids: Vec<u32>,
    /// 文件说明或文件名
    pub name: String,
    pub path: String,
    pub icon: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct KillResult {
    pub killed: Vec<String>,
    pub failed: Vec<String>,
}

// ───────────── 判断：属于谁、能不能清理 ─────────────

fn key(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

fn under(child: &str, parent: &str) -> bool {
    child == parent || child.starts_with(&format!("{parent}\\"))
}

/// 已安装程序的安装目录（用来判断归属）
pub struct Owner {
    pub dir_key: String,
    pub id: String,
    pub name: String,
    pub is_self: bool,
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    /// 属于已安装的程序
    Matched { id: String, name: String },
    /// 可以强制清理的文件夹
    Dir(PathBuf),
}

/// 纯判断，不碰文件系统（除了路径字符串）。
/// `target`：选中的文件或文件夹；`is_dir`：选的是文件夹；`self_dir`：UninstallPro 自己所在的文件夹。
pub fn decide(target: &Path, is_dir: bool, owners: &[Owner], self_dir: &str, protected: &[PathBuf]) -> Result<Decision, String> {
    let t = key(&target.to_string_lossy());
    if t.len() <= 3 {
        return Err(tr("不能选整个磁盘", "A whole drive can't be chosen").into());
    }
    if safety::is_under_windows(target) {
        return Err(tr("这是 Windows 系统里的文件，不能强制卸载", "This is a Windows system file and can't be force-removed").into());
    }
    // 属于某个已安装的程序：取最深的那个
    if let Some(o) = owners.iter().filter(|o| under(&t, &o.dir_key)).max_by_key(|o| o.dir_key.len()) {
        if o.is_self {
            return Err(tr("这是 UninstallPro 自己的文件", "This is UninstallPro's own file").into());
        }
        return Ok(Decision::Matched { id: o.id.clone(), name: o.name.clone() });
    }
    let dir = if is_dir {
        target.to_path_buf()
    } else {
        parse::guess_dir_from_exe(target).ok_or(tr("认不出它的安装文件夹（它在系统目录或安装包缓存里）", "Its install folder can't be identified (it's in a system folder or installer cache)"))?
    };
    let d = key(&dir.to_string_lossy());
    if safety::is_protected_with(&dir, protected) || safety::is_under_windows(&dir) {
        return Err(tf!("{} 是系统或公共文件夹，不能整个清理。请选程序自己的文件夹或 exe", "{} is a system or shared folder and can't be cleaned as a whole. Choose the program's own folder or exe", dir.display()));
    }
    let me = key(self_dir);
    if !me.is_empty() && (under(&d, &me) || under(&me, &d)) {
        return Err(tr("这里面有 UninstallPro 自己，不能清理", "This contains UninstallPro itself and can't be cleaned").into());
    }
    // 文件夹里装着别的已安装程序：清理会连带删掉它
    if let Some(o) = owners.iter().find(|o| under(&o.dir_key, &d)) {
        return Err(tf!("这个文件夹里装着「{}」，请在程序列表里卸载它，或选更具体的文件夹", "\"{}\" is installed in this folder; uninstall it from the program list, or choose a more specific folder", o.name));
    }
    Ok(Decision::Dir(dir))
}

pub fn owners(programs: &[Program]) -> Vec<Owner> {
    programs
        .iter()
        .filter_map(|p| {
            crate::links::owned_dir(p).map(|d| Owner { dir_key: key(&d), id: p.id.clone(), name: p.name.clone(), is_self: p.is_self })
        })
        .collect()
}

fn self_dir() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

// ───────────── 解析 ─────────────

/// 把界面的输入变成要清理的目标
pub fn resolve(input: &ForceInput, programs: &[Program]) -> Result<ForcedTarget, String> {
    let (target, is_dir) = match input {
        ForceInput::Folder { path } => {
            let p = PathBuf::from(path);
            if !p.is_dir() {
                return Err(tf!("找不到文件夹 {path}", "Folder not found: {path}"));
            }
            (p, true)
        }
        ForceInput::File { path } => {
            let mut p = PathBuf::from(path);
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                let t = crate::links::startup::resolve_lnk(&p).ok_or(tr("读不出这个快捷方式指向哪里", "Can't read where this shortcut points"))?;
                p = PathBuf::from(t);
            }
            if !p.is_file() {
                return Err(tf!("找不到文件 {}", "File not found: {}", p.display()));
            }
            (p, false)
        }
        ForceInput::Process { pid } => {
            if *pid <= 4 || *pid == std::process::id() {
                return Err(tr("不能选这个进程", "This process can't be chosen").into());
            }
            let p = process_path(*pid).ok_or(tr("读不到这个进程的文件位置（可能已经退出，或者是系统进程）", "Can't read this process's file location (it may have exited, or it's a system process)"))?;
            (PathBuf::from(p), false)
        }
    };
    let dec = decide(&target, is_dir, &owners(programs), &self_dir(), &safety::protected_roots())?;
    let dir = match dec {
        Decision::Matched { id, name } => {
            return Ok(ForcedTarget {
                dir: target.to_string_lossy().into_owned(),
                name: name.clone(),
                publisher: None,
                version: None,
                exe: None,
                matched: Some(Matched { id, name }),
                running: Vec::new(),
            });
        }
        Decision::Dir(d) => d,
    };
    // 名字按文件夹里的主程序认：选中的可能是附带的小工具（比如自带的 ping、更新程序）
    let exe = main_exe(&dir).or((!is_dir).then(|| target.clone()));
    let v = exe.as_deref().map(version_info).unwrap_or_default();
    let folder_name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = v.product.clone().or(v.description.clone()).unwrap_or(folder_name);
    Ok(ForcedTarget {
        dir: dir.to_string_lossy().into_owned(),
        name,
        publisher: v.company,
        version: v.version,
        exe: exe.map(|e| e.to_string_lossy().into_owned()),
        matched: None,
        running: running_under(&dir),
    })
}

/// 文件夹最上层里最像主程序的 exe：名字和文件夹一样的，否则最大的（跳过卸载程序）
fn main_exe(dir: &Path) -> Option<PathBuf> {
    let folder = dir.file_name()?.to_string_lossy().to_ascii_lowercase();
    let mut best: Option<(bool, u64, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
            continue;
        }
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if stem.contains("unins") || stem.contains("update") || stem.contains("crash") {
            continue;
        }
        let len = e.metadata().map(|m| m.len()).unwrap_or(0);
        let cand = (stem == folder, len, p);
        if best.as_ref().is_none_or(|b| (cand.0, cand.1) > (b.0, b.1)) {
            best = Some(cand);
        }
    }
    best.map(|b| b.2)
}

/// 合成的「程序」：没有卸载命令，安装位置就是这个文件夹
pub fn synthetic_program(t: &ForcedTarget) -> Program {
    let scope = match std::env::var("USERPROFILE") {
        Ok(up) if under(&key(&t.dir), &key(&up)) => Scope::User,
        _ => Scope::Machine,
    };
    Program {
        id: format!("forced:{}", key(&t.dir)),
        name: t.name.clone(),
        publisher: t.publisher.clone(),
        version: t.version.clone(),
        category: Category::Program,
        kind: Kind::Win32,
        scope,
        arch: None,
        install_date: None,
        install_location: Some(t.dir.clone()),
        location_guessed: false,
        declared_size: None,
        uninstall_cmd: None,
        quiet_uninstall_cmd: None,
        reg_key: None,
        family_name: None,
        is_self: false,
        icon_source: t.exe.as_ref().map(|e| IconSource::Resource { path: PathBuf::from(e), index: 0 }),
    }
}

// ───────────── exe 的版本信息 ─────────────

#[derive(Default, Debug)]
pub struct VerInfo {
    pub product: Option<String>,
    pub company: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
}

pub fn version_info(exe: &Path) -> VerInfo {
    let mut out = VerInfo::default();
    let name = HSTRING::from(exe.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(name.as_ptr()), None);
        if size == 0 {
            return out;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(name.as_ptr()), None, size, buf.as_mut_ptr() as *mut _).is_err() {
            return out;
        }
        let query = |sub: &str| -> Option<(*const u8, u32)> {
            let s = HSTRING::from(sub);
            let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let ok = VerQueryValueW(buf.as_ptr() as *const _, PCWSTR(s.as_ptr()), &mut p, &mut len).as_bool();
            (ok && !p.is_null() && len > 0).then_some((p as *const u8, len))
        };
        // 语言/代码页：先用文件自己声明的，再试常见的
        let mut langs: Vec<String> = Vec::new();
        if let Some((p, len)) = query(r"\VarFileInfo\Translation") {
            let n = len as usize / 4;
            let pairs = std::slice::from_raw_parts(p as *const u16, n * 2);
            for c in pairs.chunks(2) {
                langs.push(format!("{:04x}{:04x}", c[0], c[1]));
            }
        }
        langs.extend(["040904b0", "040904e4", "080404b0", "000004b0"].map(String::from));
        let text = |field: &str| -> Option<String> {
            for l in &langs {
                if let Some((p, len)) = query(&format!(r"\StringFileInfo\{l}\{field}")) {
                    let w = std::slice::from_raw_parts(p as *const u16, len as usize);
                    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
                    let s = String::from_utf16_lossy(&w[..n]).trim().to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
            None
        };
        out.product = text("ProductName");
        out.company = text("CompanyName");
        out.version = text("ProductVersion").or_else(|| text("FileVersion"));
        out.description = text("FileDescription");
    }
    out
}

// ───────────── 进程 ─────────────

fn image_path(h: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; MAX_PATH as usize * 4];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let p = image_path(h);
        let _ = CloseHandle(h);
        p
    }
}

/// 所有能读到路径的进程：(pid, exe 路径)
fn all_processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if e.th32ProcessID > 4 {
                if let Some(p) = process_path(e.th32ProcessID) {
                    out.push((e.th32ProcessID, p));
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// 按 exe 合并的进程列表；`filter` 决定要哪些路径
fn grouped(filter: impl Fn(&str) -> bool, icons: bool) -> Vec<ProcInfo> {
    let me = std::process::id();
    let mut map: std::collections::BTreeMap<String, ProcInfo> = Default::default();
    for (pid, path) in all_processes() {
        if pid == me || !filter(&path) {
            continue;
        }
        let k = key(&path);
        map.entry(k)
            .or_insert_with(|| ProcInfo { pids: Vec::new(), name: String::new(), path: path.clone(), icon: None })
            .pids
            .push(pid);
    }
    let mut v: Vec<ProcInfo> = map.into_values().collect();
    for p in &mut v {
        let exe = Path::new(&p.path);
        p.name = version_info(exe)
            .description
            .unwrap_or_else(|| exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        if icons {
            p.icon = crate::inventory::icons::load(&IconSource::Resource { path: exe.to_path_buf(), index: 0 });
        }
    }
    v.sort_by_key(|p| p.name.to_lowercase());
    v
}

/// 强制卸载对话框里的「正在运行的程序」：不含 Windows 目录里的系统进程和自己
pub fn list_processes() -> Vec<ProcInfo> {
    let me = key(&self_dir());
    grouped(|p| !safety::is_under_windows(Path::new(p)) && (me.is_empty() || !under(&key(p), &me)), true)
}

/// dir 下面正在运行的程序
pub fn running_under(dir: &Path) -> Vec<ProcInfo> {
    let d = key(&dir.to_string_lossy());
    grouped(|p| key(p).starts_with(&format!("{d}\\")), true)
}

/// 结束 dir 下面所有正在运行的程序，每个最多等 5 秒
pub fn kill_under(dir: &Path) -> KillResult {
    let d = key(&dir.to_string_lossy());
    let me = std::process::id();
    let mut r = KillResult::default();
    for (pid, path) in all_processes() {
        if pid == me || !key(&path).starts_with(&format!("{d}\\")) {
            continue;
        }
        let ok = unsafe {
            match OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                Ok(h) => {
                    let done = TerminateProcess(h, 1).is_ok() && WaitForSingleObject(h, 5000).0 == 0;
                    let _ = CloseHandle(h);
                    done
                }
                Err(_) => false,
            }
        };
        let label = format!("{path}（{pid}）");
        if ok { r.killed.push(label) } else { r.failed.push(label) }
    }
    r
}

// ───────────── 选文件 / 文件夹 ─────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// 程序的安装文件夹
    Folder,
    /// 程序的 exe 或快捷方式
    Program,
    /// 安装包（.exe / .msi）
    Installer,
}

/// Windows 自带的「打开」对话框。取消返回 None。`owner`：主窗口句柄，让对话框盖在它上面。
pub fn pick_path(folder: bool, owner: Option<isize>) -> Result<Option<String>, String> {
    pick(if folder { Pick::Folder } else { Pick::Program }, owner)
}

pub fn pick(kind: Pick, owner: Option<isize>) -> Result<Option<String>, String> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, PCWSTR, w};
    let h = |zh: &'static str, en: &'static str| HSTRING::from(tr(zh, en));
    let (installers, all_files, programs) = (h("安装包", "Installers"), h("所有文件", "All files"), h("程序和快捷方式", "Programs and shortcuts"));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let mut opts = d.GetOptions().map_err(|e| e.to_string())? | FOS_FORCEFILESYSTEM;
        if kind == Pick::Folder {
            opts |= FOS_PICKFOLDERS;
            let _ = d.SetTitle(&h("选择程序的安装文件夹", "Choose the program's install folder"));
        } else if kind == Pick::Installer {
            let _ = d.SetTitle(&h("选择要安装的安装包", "Choose an installer to run"));
            let specs = [
                COMDLG_FILTERSPEC { pszName: PCWSTR(installers.as_ptr()), pszSpec: w!("*.exe;*.msi") },
                COMDLG_FILTERSPEC { pszName: PCWSTR(all_files.as_ptr()), pszSpec: w!("*.*") },
            ];
            let _ = d.SetFileTypes(&specs);
        } else {
            // 选快捷方式时拿到 .lnk 本身，由我们自己解析
            opts |= FOS_NODEREFERENCELINKS;
            let _ = d.SetTitle(&h("选择程序的 exe 或快捷方式", "Choose the program's exe or shortcut"));
            let specs = [
                COMDLG_FILTERSPEC { pszName: PCWSTR(programs.as_ptr()), pszSpec: w!("*.exe;*.lnk") },
                COMDLG_FILTERSPEC { pszName: PCWSTR(all_files.as_ptr()), pszSpec: w!("*.*") },
            ];
            let _ = d.SetFileTypes(&specs);
        }
        d.SetOptions(opts).map_err(|e| e.to_string())?;
        if let Err(e) = d.Show(owner.map(|h| HWND(h as *mut _))) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(e.to_string());
        }
        let item = d.GetResult().map_err(|e| e.to_string())?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| e.to_string())?;
        let s = p.to_string().map_err(|e| e.to_string());
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(dir: &str, name: &str) -> Owner {
        Owner { dir_key: key(dir), id: format!("id-{name}"), name: name.into(), is_self: false }
    }
    fn prot() -> Vec<PathBuf> {
        [r"C:\", r"C:\Program Files", r"C:\Program Files (x86)", r"C:\Users", r"C:\Users\me", r"C:\Users\me\AppData\Roaming", r"C:\ProgramData"]
            .map(PathBuf::from)
            .to_vec()
    }
    fn run(t: &str, is_dir: bool, owners: &[Owner]) -> Result<Decision, String> {
        decide(Path::new(t), is_dir, owners, r"D:\Tools\UninstallPro", &prot())
    }

    #[test]
    fn exe_of_installed_program_is_matched() {
        let o = [owner(r"C:\Program Files\Foo", "Foo"), owner(r"C:\Program Files\Foo\Plugins\Bar", "Bar")];
        assert_eq!(run(r"C:\Program Files\Foo\foo.exe", false, &o), Ok(Decision::Matched { id: "id-Foo".into(), name: "Foo".into() }));
        // 取最深的那个
        assert_eq!(run(r"C:\Program Files\Foo\Plugins\Bar\bar.exe", false, &o).unwrap(), Decision::Matched { id: "id-Bar".into(), name: "Bar".into() });
        // 大小写、斜杠不同也认
        assert!(matches!(run(r"c:/program files/foo/", true, &o), Ok(Decision::Matched { .. })));
        // 名字前缀相同但不是子目录
        assert_eq!(run(r"C:\Program Files\Foobar\x.exe", false, &o), Ok(Decision::Dir(PathBuf::from(r"C:\Program Files\Foobar"))));
    }

    #[test]
    fn orphan_exe_uses_its_folder() {
        assert_eq!(run(r"D:\Apps\Gone\gone.exe", false, &[]), Ok(Decision::Dir(PathBuf::from(r"D:\Apps\Gone"))));
        // 卸载程序在子目录里：取上一级
        assert_eq!(run(r"D:\Apps\Gone\uninst\u.exe", false, &[]), Ok(Decision::Dir(PathBuf::from(r"D:\Apps\Gone"))));
        assert_eq!(run(r"C:\Users\me\AppData\Roaming\Tool", true, &[]), Ok(Decision::Dir(PathBuf::from(r"C:\Users\me\AppData\Roaming\Tool"))));
    }

    #[test]
    fn protected_places_are_rejected() {
        let win = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
        assert!(run(&format!(r"{win}\System32\notepad.exe"), false, &[]).is_err());
        assert!(run(&win, true, &[]).is_err());
        assert!(run(r"C:\", true, &[]).is_err());
        assert!(run(r"D:\", true, &[]).is_err());
        // exe 直接放在 Program Files 根目录：文件夹就是 Program Files
        assert!(run(r"C:\Program Files\loose.exe", false, &[]).is_err());
        assert!(run(r"C:\Program Files", true, &[]).is_err());
        assert!(run(r"C:\Users\me", true, &[]).is_err());
        assert!(run(r"C:\Users\me\AppData\Roaming\x.exe", false, &[]).is_err());
        // 安装包缓存
        assert!(run(r"C:\ProgramData\Package Cache\{abc}\setup.exe", false, &[]).is_err());
    }

    #[test]
    fn self_and_containers_are_rejected() {
        assert!(run(r"D:\Tools\UninstallPro\uninstallpro.exe", false, &[]).is_err());
        assert!(run(r"D:\Tools", true, &[]).is_err());
        let me = Owner { is_self: true, ..owner(r"E:\UP", "UninstallPro") };
        assert!(run(r"E:\UP\x.exe", false, &[me]).unwrap_err().contains("自己"));
        // 文件夹里装着别的程序
        let o = [owner(r"D:\Games\GameHub", "GameHub")];
        assert!(run(r"D:\Games", true, &o).unwrap_err().contains("GameHub"));
    }

    #[test]
    fn reads_own_version_info_and_processes() {
        // 测试程序自己没有版本资源，用系统的 notepad 验证能读出来
        let win = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
        let v = version_info(&Path::new(&win).join(r"System32\notepad.exe"));
        assert!(v.company.as_deref().unwrap_or("").contains("Microsoft"), "{v:?}");
        assert!(v.product.is_some());
        let none = version_info(Path::new(r"C:\definitely\not\here.exe"));
        assert!(none.product.is_none());
        // 自己这个进程不出现在列表里
        let me = std::env::current_exe().unwrap();
        let dir = me.parent().unwrap();
        assert!(running_under(dir).iter().all(|p| !p.pids.contains(&std::process::id())));
    }

    /// 本机只读冒烟：列进程、识别几个真实路径。不结束进程、不删任何东西。
    #[test]
    #[ignore]
    fn forced_host_smoke() {
        let t = std::time::Instant::now();
        let procs = list_processes();
        println!("进程 {} 个（按 exe 合并），{} ms，有图标 {}", procs.len(), t.elapsed().as_millis(), procs.iter().filter(|p| p.icon.is_some()).count());
        for p in procs.iter().take(8) {
            println!("  {} | {} | {:?}", p.name, p.path, p.pids);
        }
        let programs = crate::inventory::list_all();
        // 每个有安装目录的程序取一个 exe，应该都认成「已安装」
        let mut n = 0;
        for p in programs.iter().filter(|p| crate::links::owned_dir(p).is_some()).take(15) {
            let d = crate::links::owned_dir(p).unwrap();
            let Some(exe) = std::fs::read_dir(&d).ok().and_then(|it| it.flatten().map(|e| e.path()).find(|x| x.extension().is_some_and(|e| e == "exe"))) else { continue };
            let r = resolve(&ForceInput::File { path: exe.to_string_lossy().into_owned() }, &programs);
            println!("  {} → {:?}", exe.display(), r.as_ref().map(|t| t.matched.as_ref().map(|m| &m.name)));
            assert!(r.is_ok_and(|t| t.matched.is_some()));
            n += 1;
        }
        println!("{n} 个已安装程序的 exe 都认出来了");
        let win = std::env::var("SystemRoot").unwrap();
        assert!(resolve(&ForceInput::File { path: format!(r"{win}\notepad.exe") }, &programs).is_err());
        assert!(resolve(&ForceInput::Folder { path: std::env::var("ProgramFiles").unwrap() }, &programs).is_err());
    }

    #[test]
    fn synthetic_program_shape() {
        let t = ForcedTarget {
            dir: r"D:\Apps\Gone".into(),
            name: "Gone".into(),
            publisher: Some("Acme".into()),
            version: None,
            exe: Some(r"D:\Apps\Gone\gone.exe".into()),
            matched: None,
            running: vec![],
        };
        let p = synthetic_program(&t);
        assert_eq!(p.id, r"forced:d:\apps\gone");
        assert_eq!(p.install_location.as_deref(), Some(r"D:\Apps\Gone"));
        assert!(p.uninstall_cmd.is_none() && p.reg_key.is_none() && !p.is_self);
    }
}
