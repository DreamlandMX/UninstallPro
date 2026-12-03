//! 界面和命令行之间的互斥：用两个有名字的系统对象表示「谁在卸载」。
//! - 界面有卸载、批量卸载或安装追踪在进行时，持有 `GUI_BUSY`（后台线程每 300 毫秒同步一次）；
//! - 命令行 `--uninstall` 运行卸载程序期间持有 `CLI_BUSY`。
//! 对象只要还有句柄开着就存在，所以「存在」就等于「对方正忙」；进程退出时系统自动关掉句柄。

use crate::i18n::tr;
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::core::HSTRING;

const GUI_BUSY: &str = r"Local\UninstallPro.GuiBusy";
const CLI_BUSY: &str = r"Local\UninstallPro.CliUninstall";

/// 一个开着的句柄；丢掉时关闭
pub struct Held(isize);

impl Drop for Held {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as _));
        }
    }
}

fn exists(name: &str) -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

/// 建立对象；已经有别人建了返回 None
fn create(name: &str) -> Option<Held> {
    unsafe {
        let h = CreateMutexW(None, false, &HSTRING::from(name)).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return None;
        }
        Some(Held(h.0 as isize))
    }
}

/// 命令行正在卸载
pub fn cli_busy() -> bool {
    exists(CLI_BUSY)
}

/// 界面正在卸载 / 批量卸载 / 追踪安装
pub fn gui_busy() -> bool {
    exists(GUI_BUSY)
}

/// 命令行开始卸载：已经有另一个命令行在卸载时返回 None
pub fn hold_cli() -> Option<Held> {
    create(CLI_BUSY)
}

static GUI: Mutex<Option<Held>> = Mutex::new(None);

/// 界面同步自己的忙碌状态
pub fn set_gui_busy(busy: bool) {
    let mut g = GUI.lock().unwrap();
    if busy && g.is_none() {
        // 理论上不会已经存在（单实例）；万一存在也照样当作忙
        *g = create(GUI_BUSY).or_else(|| Some(Held(0)));
    } else if !busy {
        *g = None;
    }
}

pub fn cli_busy_msg() -> String {
    tr("命令行正在卸载一个程序，请等它结束", "The command line is uninstalling a program; wait for it to finish").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_and_release() {
        assert!(!cli_busy());
        let h = hold_cli().expect("第一次能拿到");
        assert!(cli_busy());
        assert!(hold_cli().is_none(), "第二个命令行拿不到");
        drop(h);
        assert!(!cli_busy());
        assert!(!gui_busy());
        set_gui_busy(true);
        assert!(gui_busy());
        set_gui_busy(true);
        assert!(gui_busy());
        set_gui_busy(false);
        assert!(!gui_busy());
    }
}
