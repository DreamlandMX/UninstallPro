// ───────────── 更新检查（winget）+ 导出清单（由 commands.rs 末尾 include!） ─────────────

use crate::winget::{self, parse::Row, UpgradeResult, WingetError};

/// 同一时间只更新一个包
#[derive(Default)]
pub struct StageWinget {
    busy: Mutex<bool>,
}

/// winget 的版本；没有 winget 时为 null（界面隐藏更新功能并说明原因）
#[tauri::command]
pub async fn winget_info() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(winget::available).await.map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Upgradable {
    /// 对上了程序列表里的哪一个；对不上的列在「其他可更新」
    program_id: Option<String>,
    #[serde(flatten)]
    row: Row,
}

/// 检查更新。`accept`：用户已经同意过 winget 软件源协议
#[tauri::command]
pub async fn check_updates(state: tauri::State<'_, State>, accept: bool) -> Result<Vec<Upgradable>, WingetError> {
    let programs = programs_or_load(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let rows = winget::list_upgrades(accept)?;
        let matched: HashMap<usize, usize> = winget::match_rows(&rows, &programs).into_iter().collect();
        Ok(rows
            .into_iter()
            .enumerate()
            .map(|(i, row)| Upgradable { program_id: matched.get(&i).map(|&p| programs[p].id.clone()), row })
            .collect())
    })
    .await
    .map_err(|e| WingetError::Other { message: e.to_string() })?
}

#[derive(Clone, serde::Serialize)]
struct WingetLine<'a> {
    id: &'a str,
    line: &'a str,
}

/// 更新一个包：每行输出发 `winget-line` 事件；返回 winget 的退出码和最后几行输出
#[tauri::command]
pub async fn upgrade_package(app: tauri::AppHandle, id: String, source: Option<String>, accept: bool) -> Result<UpgradeResult, String> {
    let log_id = id.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let st = app.state::<StageWinget>();
        {
            let mut b = st.busy.lock().unwrap();
            if *b {
                return Err(tr("已经有一个更新在进行", "Another update is in progress").to_string());
            }
            *b = true;
        }
        let r = winget::upgrade(&id, source.as_deref(), accept, |line| {
            let _ = app.emit("winget-line", WingetLine { id: &id, line });
        });
        *st.busy.lock().unwrap() = false;
        r
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("winget 更新", "winget upgrade"), &r, |u: &crate::winget::UpgradeResult| tf!("{log_id}：返回 {}（{}）", "{log_id}: returned {} ({})", u.code, u.code_hex));
    r
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedList {
    pub(crate) path: String,
    pub(crate) count: usize,
    /// winget 格式时另附的「需要手动安装」名单
    pub(crate) extra: Option<String>,
    pub(crate) extra_count: usize,
    /// 部分信息没拿到时的说明（例如 winget 不可用，winget id 一栏留空）
    pub(crate) note: Option<String>,
}

/// 程序 id → winget 包 id（只算 winget 认得来源的）
fn winget_ids(programs: &[Program], accept: bool) -> Result<HashMap<String, String>, WingetError> {
    let rows: Vec<Row> = winget::list_installed(accept)?.into_iter().filter(|r| r.source.is_some() && winget::parse::valid_id(&r.id)).collect();
    Ok(winget::match_rows_loose(&rows, programs).into_iter().map(|(r, p)| (programs[p].id.clone(), rows[r].id.clone())).collect())
}

/// 导出已安装程序：`csv` 或 `winget`（能 `winget import` 的 JSON + 需要手动安装的名单）。
/// 文件放在「文档\UninstallPro」，并在资源管理器里选中
#[tauri::command]
pub async fn export_programs(app: tauri::AppHandle, state: tauri::State<'_, State>, format: String, accept: bool) -> Result<ExportedList, WingetError> {
    let programs = programs_or_load(&state);
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let sizes: HashMap<String, u64> =
            app.state::<Stage2>().footprints.lock().unwrap().iter().map(|(k, f)| (k.clone(), f.total)).collect();
        let out = write_export(&programs, &format, None, &sizes, accept)?;
        let _ = tauri_plugin_opener::reveal_item_in_dir(&out.path);
        Ok(out)
    })
    .await
    .map_err(|e| WingetError::Other { message: e.to_string() })?
}

/// 写导出文件（界面和命令行共用）。`dest` 为空时放在「文档\UninstallPro」，文件名带时间；
/// winget 格式的「需要手动安装」名单放在 JSON 旁边。`sizes`：算出来的实际占用，没有的用注册表声明的大小
pub(crate) fn write_export(
    programs: &[Program],
    format: &str,
    dest: Option<std::path::PathBuf>,
    sizes: &HashMap<String, u64>,
    accept: bool,
) -> Result<ExportedList, WingetError> {
    let other = |e: std::io::Error| WingetError::Other { message: e.to_string() };
    let stamp = local_stamp();
    let default_dir = || -> Result<std::path::PathBuf, WingetError> {
        let dir = documents_dir().join("UninstallPro");
        std::fs::create_dir_all(&dir).map_err(other)?;
        Ok(dir)
    };
    if format == "csv" {
        let (ids, note) = match winget_ids(programs, accept) {
            Ok(m) => (m, None),
            Err(WingetError::NeedAgreement { .. }) => (HashMap::new(), Some(tr("没有同意 winget 软件源协议，winget id 一栏留空", "winget source agreement not accepted; winget id column left empty").to_string())),
            Err(e) => (HashMap::new(), Some(tf!("{}，winget id 一栏留空", "{}; winget id column left empty", e.message()))),
        };
        let (text, count) = crate::export::csv(programs, sizes, &ids);
        let file = match dest {
            Some(f) => f,
            None => default_dir()?.join(tf!("程序列表-{stamp}.csv", "programs-{stamp}.csv")),
        };
        std::fs::write(&file, text).map_err(other)?;
        Ok(ExportedList { path: file.to_string_lossy().into_owned(), count, extra: None, extra_count: 0, note })
    } else if format == "winget" {
        let (file, txt) = match dest {
            Some(f) => {
                let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| tr("程序列表", "programs").into());
                let txt = f.with_file_name(tf!("{stem}-需要手动安装.txt", "{stem}-install-manually.txt"));
                (f, txt)
            }
            None => {
                let dir = default_dir()?;
                (dir.join(tf!("程序列表-{stamp}.winget.json", "programs-{stamp}.winget.json")), dir.join(tf!("程序列表-{stamp}-需要手动安装.txt", "programs-{stamp}-install-manually.txt")))
            }
        };
        winget::export(&file, accept)?;
        let json: serde_json::Value = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let count = json["Sources"].as_array().map(|s| s.iter().map(|x| x["Packages"].as_array().map_or(0, |p| p.len())).sum()).unwrap_or(0);
        let ids = winget_ids(programs, accept)?;
        let (text, extra_count) = crate::export::unmatched_txt(programs, &ids);
        std::fs::write(&txt, text).map_err(other)?;
        Ok(ExportedList { path: file.to_string_lossy().into_owned(), count, extra: Some(txt.to_string_lossy().into_owned()), extra_count, note: None })
    } else {
        Err(WingetError::Other { message: tf!("不支持的格式：{format}", "Unsupported format: {format}") })
    }
}
