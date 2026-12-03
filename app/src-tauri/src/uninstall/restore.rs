//! 系统还原点。

use crate::i18n::tr;
use serde::Serialize;
use std::os::windows::process::CommandExt;
use windows::Win32::System::Restore::*;

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum RpResult {
    Created { note: Option<String> },
    /// 系统关闭了还原功能
    Disabled { message: String },
    /// 24 小时内已经建过，系统这次没有新建
    Skipped { message: String },
    Failed { message: String },
}

/// 最新还原点的序号（读不到为 None）
fn latest_sequence() -> Option<i64> {
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-ComputerRestorePoint | Sort-Object SequenceNumber | Select-Object -Last 1).SequenceNumber",
        ])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

pub fn create(description: &str) -> RpResult {
    let before = latest_sequence();
    let mut info = RESTOREPOINTINFOW {
        dwEventType: BEGIN_SYSTEM_CHANGE,
        dwRestorePtType: APPLICATION_UNINSTALL,
        llSequenceNumber: 0,
        szDescription: [0; 256],
    };
    for (i, u) in description.encode_utf16().take(255).enumerate() {
        info.szDescription[i] = u;
    }
    let mut st = STATEMGRSTATUS::default();
    let ok = unsafe { SRSetRestorePointW(&info, &mut st) }.as_bool();
    if !ok {
        return match st.nStatus.0 {
            1058 => RpResult::Disabled { message: tr("系统还原已关闭（可以在「系统属性 → 系统保护」里打开）", "System Restore is off (turn it on in System Properties → System Protection)").into() },
            1460 => RpResult::Failed { message: tr("系统正在创建另一个还原点，请稍后再试", "Windows is creating another restore point; try again later").into() },
            c => RpResult::Failed { message: tf!("创建失败（错误 {c}）", "Creation failed (error {c})") },
        };
    }
    let end = RESTOREPOINTINFOW {
        dwEventType: END_SYSTEM_CHANGE,
        dwRestorePtType: APPLICATION_UNINSTALL,
        llSequenceNumber: st.llSequenceNumber,
        szDescription: [0; 256],
    };
    let mut st2 = STATEMGRSTATUS::default();
    unsafe {
        let _ = SRSetRestorePointW(&end, &mut st2);
    }
    let after = latest_sequence();
    match (before, after) {
        (Some(b), Some(a)) if a == b => RpResult::Skipped {
            message: tr("系统 24 小时内已经创建过还原点，这次没有新建", "A restore point was already created in the last 24 hours, so no new one was made").into(),
        },
        (_, Some(_)) => RpResult::Created { note: None },
        _ => RpResult::Created { note: Some(tr("已请求创建，但无法确认是否成功", "Requested, but success couldn't be confirmed").into()) },
    }
}
