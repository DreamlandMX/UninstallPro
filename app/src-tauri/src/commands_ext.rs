// ───────────── 浏览器扩展 + 「值得留意」标记（由 commands.rs 末尾 include!） ─────────────

use crate::browser_ext::{self, Extension};
use crate::inventory::suspect::{self, SuspectInfo};

/// 所有浏览器的扩展（只读）
#[tauri::command]
pub async fn list_extensions() -> Result<Vec<Extension>, String> {
    tauri::async_runtime::spawn_blocking(browser_ext::list).await.map_err(|e| e.to_string())
}

/// 用对应浏览器（普通权限）打开这个扩展的管理页
#[tauri::command]
pub async fn open_extension_page(uid: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let all = browser_ext::list();
        let e = all.iter().find(|e| e.uid == uid).ok_or(tr("找不到这个扩展，请刷新列表", "Extension not found; refresh the list"))?;
        browser_ext::open_manage(e)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 删除一条强制安装策略（有 .reg 备份，可撤销）
#[tauri::command]
pub async fn remove_ext_policy(key: String, value: String) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || browser_ext::remove_policy(&key, &value)).await.map_err(|e| e.to_string())?;
    crate::applog::journal(tr("删除扩展策略", "Remove extension policy"), &r);
    r
}

/// 「值得留意」检查：程序列表加载后在后台跑（要查数字签名，几秒到几十秒）
#[tauri::command]
pub async fn scan_suspects(app: tauri::AppHandle) -> Result<Vec<SuspectInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || suspect::scan(&programs_now(&app))).await.map_err(|e| e.to_string())
}

/// 以普通权限用默认浏览器打开 https 网址
#[tauri::command]
pub async fn open_url_as_user(url: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::shell_launch::open_url_as_user(&url)).await.map_err(|e| e.to_string())?
}
