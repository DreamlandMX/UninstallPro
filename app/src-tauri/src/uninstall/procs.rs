//! 正在运行的程序：清理缓存 / 残留文件夹前用来避开正在使用的东西。

use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

/// 所有能读到路径的进程的 exe 完整路径（小写、反斜杠），去重
pub fn running_exes() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if e.th32ProcessID > 4 {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                    let mut buf = vec![0u16; MAX_PATH as usize * 4];
                    let mut len = buf.len() as u32;
                    if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                        out.push(String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase().replace('/', "\\"));
                    }
                    let _ = CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out.sort();
    out.dedup();
    out
}

/// dir 下面（任意深度）有正在运行的 exe
pub fn runs_under(dir_key: &str, running: &[String]) -> bool {
    let prefix = format!("{}\\", dir_key.trim_end_matches('\\'));
    running.iter().any(|r| r.starts_with(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_self() {
        let me = std::env::current_exe().unwrap().to_string_lossy().to_ascii_lowercase();
        let all = running_exes();
        assert!(all.iter().any(|p| *p == me), "{me} 不在 {} 个进程里", all.len());
        let dir = me.rsplit_once('\\').unwrap().0;
        assert!(runs_under(dir, &all));
        assert!(!runs_under(&format!("{dir}x"), &all));
    }
}
