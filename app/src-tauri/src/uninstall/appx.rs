//! 商店应用：只为当前用户移除应用包（不为所有用户取消预配）。

use windows::Management::Deployment::{DeploymentResult, PackageManager};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::HSTRING;

fn manager() -> Result<PackageManager, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    PackageManager::new().map_err(|e| e.message())
}

/// 当前用户还装着这个包吗
pub fn installed(full_name: &str) -> bool {
    let Ok(pm) = manager() else { return false };
    pm.FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), &HSTRING::from(full_name)).is_ok_and(|p| p.Id().is_ok())
}

/// 移除应用包，等它完成。失败时返回系统给的错误说明。
pub fn remove(full_name: &str) -> Result<(), String> {
    let pm = manager()?;
    let op = pm.RemovePackageAsync(&HSTRING::from(full_name)).map_err(|e| e.message())?;
    let res: windows::core::Result<DeploymentResult> = op.get();
    match res {
        Ok(r) => {
            let code = r.ExtendedErrorCode().map(|c| c.0).unwrap_or(0);
            if code == 0 {
                Ok(())
            } else {
                let text = r.ErrorText().map(|t| t.to_string()).unwrap_or_default();
                Err(if text.trim().is_empty() { tf!("移除失败（0x{code:08X}）", "Removal failed (0x{code:08X})") } else { tf!("{}（0x{code:08X}）", "{} (0x{code:08X})", text.trim()) })
            }
        }
        Err(e) => Err(format!("{}（0x{:08X}）", e.message().trim(), e.code().0)),
    }
}
