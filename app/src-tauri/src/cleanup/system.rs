//! 服务和计划任务：备份、删除、还原。

use crate::i18n::tr;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::Win32::System::Services::*;
use windows::core::{HSTRING, PCWSTR};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DELETE: u32 = 0x0001_0000;

/// 先停止，再删除服务。服务的注册表键要在调用前导出备份。
pub fn stop_and_delete_service(name: &str) -> Result<(), String> {
    unsafe {
        let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map_err(|e| e.message())?;
        let svc = match OpenServiceW(scm, &HSTRING::from(name), SERVICE_STOP | SERVICE_QUERY_STATUS | DELETE) {
            Ok(s) => s,
            Err(e) => {
                let _ = CloseServiceHandle(scm);
                return Err(e.message());
            }
        };
        let mut st = SERVICE_STATUS::default();
        if QueryServiceStatus(svc, &mut st).is_ok() && st.dwCurrentState != SERVICE_STOPPED {
            let _ = ControlService(svc, SERVICE_CONTROL_STOP, &mut st);
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if QueryServiceStatus(svc, &mut st).is_err() || st.dwCurrentState == SERVICE_STOPPED {
                    break;
                }
            }
        }
        let r = DeleteService(svc);
        let _ = CloseServiceHandle(svc);
        let _ = CloseServiceHandle(scm);
        match r {
            Ok(()) => Ok(()),
            // 已经标记删除：等重启后系统自己删掉
            Err(e) if e.code() == windows::Win32::Foundation::ERROR_SERVICE_MARKED_FOR_DELETE.to_hresult() => Ok(()),
            Err(e) => Err(e.message()),
        }
    }
}

/// 服务在服务管理器里的配置。只导回注册表键不会让服务管理器重新登记服务（要重启才生效），
/// 所以删除前把配置记下来，还原时先用它重新创建服务，再导回注册表补上 Parameters 等子键。
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServiceConfig {
    pub service_type: u32,
    pub start_type: u32,
    pub error_control: u32,
    pub binary_path: String,
    pub load_order_group: Option<String>,
    pub dependencies: Vec<String>,
    pub account: Option<String>,
    pub display_name: String,
}

unsafe fn pwstr(p: windows::core::PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { p.to_string() }.ok()?;
    if s.is_empty() { None } else { Some(s) }
}

/// 双零结尾的字符串列表
unsafe fn multi_sz(p: windows::core::PWSTR) -> Vec<String> {
    let mut out = Vec::new();
    if p.is_null() {
        return out;
    }
    let mut cur = p.0 as *const u16;
    loop {
        let mut len = 0;
        while unsafe { *cur.add(len) } != 0 {
            len += 1;
        }
        if len == 0 {
            break;
        }
        out.push(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(cur, len) }));
        cur = unsafe { cur.add(len + 1) };
    }
    out
}

pub fn query_service_config(name: &str) -> Result<ServiceConfig, String> {
    unsafe {
        let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map_err(|e| e.message())?;
        let r = (|| {
            let svc = OpenServiceW(scm, &HSTRING::from(name), SERVICE_QUERY_CONFIG).map_err(|e| e.message())?;
            let mut need = 0u32;
            let _ = QueryServiceConfigW(svc, None, 0, &mut need);
            // u64 对齐
            let mut buf = vec![0u64; (need as usize).div_ceil(8).max(1)];
            let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
            let q = QueryServiceConfigW(svc, Some(cfg), (buf.len() * 8) as u32, &mut need);
            let _ = CloseServiceHandle(svc);
            q.map_err(|e| e.message())?;
            let c = &*cfg;
            Ok(ServiceConfig {
                service_type: c.dwServiceType.0,
                start_type: c.dwStartType.0,
                error_control: c.dwErrorControl.0,
                binary_path: pwstr(c.lpBinaryPathName).ok_or(tr("服务没有程序路径", "Service has no program path"))?,
                load_order_group: pwstr(c.lpLoadOrderGroup),
                dependencies: multi_sz(c.lpDependencies),
                account: pwstr(c.lpServiceStartName),
                display_name: pwstr(c.lpDisplayName).unwrap_or_else(|| name.to_string()),
            })
        })();
        let _ = CloseServiceHandle(scm);
        r
    }
}

pub fn service_registered(name: &str) -> bool {
    unsafe {
        let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else { return false };
        let ok = match OpenServiceW(scm, &HSTRING::from(name), SERVICE_QUERY_STATUS) {
            Ok(s) => {
                let _ = CloseServiceHandle(s);
                true
            }
            Err(_) => false,
        };
        let _ = CloseServiceHandle(scm);
        ok
    }
}

/// 按记下的配置重新创建服务（服务已存在时什么也不做）
pub fn recreate_service(name: &str, c: &ServiceConfig) -> Result<(), String> {
    if service_registered(name) {
        return Ok(());
    }
    let opt = |s: &Option<String>| s.as_deref().map(HSTRING::from);
    let group = opt(&c.load_order_group);
    let account = opt(&c.account);
    let deps: Option<Vec<u16>> = (!c.dependencies.is_empty()).then(|| {
        let mut v: Vec<u16> = c.dependencies.iter().flat_map(|d| d.encode_utf16().chain([0])).collect();
        v.push(0);
        v
    });
    let p = |h: &Option<HSTRING>| h.as_ref().map(|h| PCWSTR(h.as_ptr())).unwrap_or(PCWSTR::null());
    unsafe {
        let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CREATE_SERVICE).map_err(|e| e.message())?;
        let r = CreateServiceW(
            scm,
            &HSTRING::from(name),
            &HSTRING::from(c.display_name.as_str()),
            SERVICE_QUERY_STATUS,
            ENUM_SERVICE_TYPE(c.service_type),
            SERVICE_START_TYPE(c.start_type),
            SERVICE_ERROR(c.error_control),
            &HSTRING::from(c.binary_path.as_str()),
            p(&group),
            None,
            deps.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null()),
            p(&account),
            PCWSTR::null(),
        );
        let _ = CloseServiceHandle(scm);
        match r {
            Ok(h) => {
                let _ = CloseServiceHandle(h);
                Ok(())
            }
            Err(e) if e.code() == windows::Win32::Foundation::ERROR_SERVICE_MARKED_FOR_DELETE.to_hresult() => {
                Err(tr("服务删除还没完成（它当时在运行），重启电脑后再还原", "Service deletion isn't finished (it was running); restart the PC, then restore").into())
            }
            Err(e) => Err(e.message()),
        }
    }
}

/// 改服务的启动类型（2 自动、3 手动、4 禁用），其他配置不动
pub fn set_service_start(name: &str, start: u32) -> Result<(), String> {
    unsafe {
        let scm = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map_err(|e| e.message())?;
        let r = (|| {
            let svc = OpenServiceW(scm, &HSTRING::from(name), SERVICE_CHANGE_CONFIG).map_err(|e| e.message())?;
            let r = ChangeServiceConfigW(
                svc,
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                SERVICE_START_TYPE(start),
                SERVICE_ERROR(SERVICE_NO_CHANGE),
                PCWSTR::null(),
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR::null(),
            );
            let _ = CloseServiceHandle(svc);
            r.map_err(|e| e.message())
        })();
        let _ = CloseServiceHandle(scm);
        r
    }
}

/// 启用 / 禁用计划任务
pub fn set_task_enabled(name: &str, on: bool) -> Result<(), String> {
    let flag = if on { "/ENABLE" } else { "/DISABLE" };
    schtasks(&["/Change".as_ref(), "/TN".as_ref(), name.as_ref(), flag.as_ref()])
}

fn tasks_root() -> std::path::PathBuf {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Path::new(&windir).join("System32").join("Tasks")
}

/// 计划任务路径（如 "\Vendor\Updater"）对应的 XML 文件
pub fn task_file(name: &str) -> Option<std::path::PathBuf> {
    let rel = name.trim_start_matches('\\');
    if rel.is_empty() || rel.contains("..") {
        return None;
    }
    Some(tasks_root().join(rel))
}

pub fn task_exists(name: &str) -> bool {
    task_file(name).is_some_and(|f| f.is_file())
}

pub fn backup_task(name: &str, dest: &Path) -> Result<(), String> {
    let src = task_file(name).ok_or(tr("无效的任务名", "Invalid task name"))?;
    std::fs::copy(&src, dest).map_err(|e| e.to_string())?;
    Ok(())
}

fn schtasks(args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let out = Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn delete_task(name: &str) -> Result<(), String> {
    schtasks(&["/Delete".as_ref(), "/TN".as_ref(), name.as_ref(), "/F".as_ref()])
}

pub fn restore_task(name: &str, xml: &Path) -> Result<(), String> {
    schtasks(&["/Create".as_ref(), "/TN".as_ref(), name.as_ref(), "/XML".as_ref(), xml.as_os_str(), "/F".as_ref()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_names() {
        assert!(task_file(r"\Vendor\Up").unwrap().ends_with(r"Tasks\Vendor\Up"));
        assert!(task_file(r"\..\x").is_none());
        assert!(task_file(r"\").is_none());
    }
}
