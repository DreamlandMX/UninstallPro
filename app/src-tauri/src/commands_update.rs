//! UninstallPro 自己的更新（tauri-plugin-updater）。
//! 只有用户点「现在检查」或在设置里打开「启动时检查」时才会访问 GitHub（tauri.conf.json 里的 endpoints）。
//! 下载的安装包必须用我们的更新密钥签过名（公钥在 tauri.conf.json），校验不过不安装。
//! 单文件版没法替换正在运行的自己：只告诉界面有新版本，由用户去发布页下载。

use crate::i18n::tr;
use tauri::Emitter;
use tauri_plugin_updater::UpdaterExt;

pub const RELEASE_PAGE: &str = "https://github.com/DreamlandMX/UninstallPro/releases/latest";

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    version: String,
    notes: Option<String>,
    portable: bool,
    page: &'static str,
}

#[derive(serde::Serialize, Clone)]
struct Progress {
    done: u64,
    total: Option<u64>,
}

/// 是安装版吗：NSIS 安装包会在安装目录里放 uninstall.exe
pub fn is_installed() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("uninstall.exe").is_file())).unwrap_or(false)
}

fn updater(app: &tauri::AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    app.updater_builder().build().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn app_update_check(app: tauri::AppHandle) -> Result<Option<AppUpdate>, String> {
    let r = updater(&app)?.check().await.map_err(|e| e.to_string());
    let r = r.map(|u| {
        u.map(|u| AppUpdate { version: u.version.clone(), notes: u.body.clone().filter(|b| !b.trim().is_empty()), portable: !is_installed(), page: RELEASE_PAGE })
    });
    crate::applog::result(tr("检查 UninstallPro 新版本", "Check for UninstallPro update"), &r, |u| match u {
        Some(u) => tf!("有新版本 {}（{}）", "New version {} ({})", u.version, if u.portable { tr("单文件版", "portable") } else { tr("安装版", "installed") }),
        None => tr("已是最新", "Up to date").into(),
    });
    r
}

/// 下载、校验签名、运行安装包。成功时安装包接手，本进程退出，这个函数不会返回。
#[tauri::command]
pub async fn app_update_install(app: tauri::AppHandle) -> Result<(), String> {
    if !is_installed() {
        return Err(tr("单文件版不能自动更新，请到发布页下载新版本", "The portable version can't update itself; download the new version from the releases page").into());
    }
    if crate::commands::gui_busy(&app) || crate::xlock::cli_busy() {
        return Err(tr("正在卸载或追踪安装，结束后再更新", "An uninstall or traced install is running; update after it finishes").into());
    }
    let u = updater(&app)?.check().await.map_err(|e| e.to_string())?.ok_or(tr("已经是最新版本", "Already up to date"))?;
    crate::applog::info(&tf!("开始更新到 {}", "Updating to {}", u.version));
    let mut done = 0u64;
    let r = u
        .download_and_install(
            |chunk, total| {
                done += chunk as u64;
                let _ = app.emit("app-update-progress", Progress { done, total });
            },
            || crate::applog::info(tr("新版本下载完成，签名校验通过，运行安装包", "Update downloaded and signature verified; running installer")),
        )
        .await
        .map_err(|e| e.to_string());
    if let Err(e) = &r {
        crate::applog::error(&tf!("更新失败：{e}", "Update failed: {e}"));
    }
    r
}
