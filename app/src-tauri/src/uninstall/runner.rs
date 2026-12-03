//! 运行卸载程序，并等它真正结束。
//!
//! 很多卸载程序会把自己复制到临时目录、换个名字再运行，然后原进程马上退出。所以把卸载程序放进一个
//! Job 对象：它派生的所有子进程都在里面，等到 Job 里一个进程都不剩才算结束。

use super::command::Launch;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::core::{HSTRING, PWSTR};

pub struct Running {
    job: HANDLE,
    process: HANDLE,
}

unsafe impl Send for Running {}

impl Drop for Running {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.process);
            let _ = CloseHandle(self.job);
        }
    }
}

impl Running {
    /// 先挂起创建进程，放进 Job 后再让它运行，保证它的子进程一个不漏
    pub fn start(l: &Launch) -> Result<Running, String> {
        unsafe {
            let job = CreateJobObjectW(None, &HSTRING::new()).map_err(|e| e.message())?;
            let mut cmd: Vec<u16> = l.command_line().encode_utf16().chain(std::iter::once(0)).collect();
            let dir = l.exe.parent().map(|d| HSTRING::from(d.as_os_str())).unwrap_or_default();
            let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
            let mut pi = PROCESS_INFORMATION::default();
            let created = CreateProcessW(
                None,
                Some(PWSTR(cmd.as_mut_ptr())),
                None,
                None,
                false,
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                None,
                &dir,
                &si,
                &mut pi,
            );
            if let Err(e) = created {
                let _ = CloseHandle(job);
                return Err(tf!("无法启动卸载程序：{}", "Can't start the uninstaller: {}", e.message()));
            }
            if let Err(e) = AssignProcessToJobObject(job, pi.hProcess) {
                // 放不进 Job（极少见）：照样运行，但只能等主进程
                eprintln!("AssignProcessToJobObject: {e}");
            }
            ResumeThread(pi.hThread);
            let _ = CloseHandle(pi.hThread);
            Ok(Running { job, process: pi.hProcess })
        }
    }

    /// Job 里还在运行的进程数（主进程没放进 Job 时退化为看主进程）
    pub fn active(&self) -> u32 {
        unsafe {
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            let ok = QueryInformationJobObject(
                Some(self.job),
                JobObjectBasicAccountingInformation,
                &mut info as *mut _ as *mut _,
                std::mem::size_of_val(&info) as u32,
                None,
            );
            if ok.is_ok() && info.TotalProcesses > 0 {
                return info.ActiveProcesses;
            }
            u32::from(WaitForSingleObject(self.process, 0) != windows::Win32::Foundation::WAIT_OBJECT_0)
        }
    }

    pub fn exit_code(&self) -> Option<u32> {
        let mut c = 0u32;
        unsafe { GetExitCodeProcess(self.process, &mut c).ok().map(|_| c) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 用 cmd 起一个会再派生子进程的命令：主进程很快退出，但子进程还在跑，Job 要能看到
    #[test]
    fn waits_for_child_processes() {
        let win = std::env::var("SystemRoot").unwrap();
        let l = Launch {
            exe: PathBuf::from(format!(r"{win}\System32\cmd.exe")),
            args: r#" /c start "" /b ping -n 3 127.0.0.1 >nul"#.into(),
            msi: false,
            appx: None,
        };
        let r = Running::start(&l).unwrap();
        let t = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(r.active() >= 1);
        while r.active() > 0 {
            assert!(t.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // ping -n 3 大约 2 秒
        assert!(t.elapsed().as_millis() >= 1500, "{:?}", t.elapsed());
        assert_eq!(r.exit_code(), Some(0));
    }
}
