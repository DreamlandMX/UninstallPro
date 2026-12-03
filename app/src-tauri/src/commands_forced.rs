// ───────────── 强制卸载（由 commands.rs 末尾 include!） ─────────────

use crate::uninstall::forced::{self, ForceInput, ForcedTarget, KillResult, ProcInfo};

fn programs_or_load(state: &State) -> Arc<Vec<Program>> {
    let p = snapshot(state);
    if !p.is_empty() {
        return p;
    }
    let list = Arc::new(inventory::list_all());
    *state.programs.lock().unwrap() = list.clone();
    list
}

/// 正在运行的程序（强制卸载对话框的第三个来源）
#[tauri::command]
pub async fn list_processes() -> Result<Vec<ProcInfo>, String> {
    tauri::async_runtime::spawn_blocking(forced::list_processes).await.map_err(|e| e.to_string())
}

/// 看看选中的东西是什么：属于已安装的程序（matched），或者要清理的文件夹
#[tauri::command]
pub async fn resolve_forced(state: tauri::State<'_, State>, input: ForceInput) -> Result<ForcedTarget, String> {
    let programs = programs_or_load(&state);
    tauri::async_runtime::spawn_blocking(move || forced::resolve(&input, &programs))
        .await
        .map_err(|e| e.to_string())?
}

/// 开始强制卸载：重新解析一遍（不信界面传的文件夹），合成一个程序，记下快照
#[tauri::command]
pub async fn begin_forced(app: tauri::AppHandle, state: tauri::State<'_, State>, input: ForceInput) -> Result<BeginInfo, String> {
    let programs = programs_or_load(&state);
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        if crate::xlock::cli_busy() {
            return Err(crate::xlock::cli_busy_msg());
        }
        if s3.session.lock().unwrap().is_some() || s3.batch.lock().unwrap().is_some() {
            return Err(tr("已经有一个卸载在进行，请先完成或关闭它", "Another uninstall is in progress; finish or close it first").to_string());
        }
        if tracing(&app) {
            return Err(trace_busy());
        }
        let t = forced::resolve(&input, &programs)?;
        if let Some(m) = &t.matched {
            return Err(tf!("这是「{}」的文件，请用它的正常卸载", "These are {}'s files; use its normal uninstall", m.name));
        }
        let p = forced::synthetic_program(&t);
        // 快照按程序在列表里的位置找文件夹，所以把合成的程序接在列表后面
        let mut all: Vec<Program> = programs.iter().cloned().collect();
        all.push(p.clone());
        let idx = index(&app.state::<Stage2>());
        let snapshot = snap::build(&p, &all, &idx);
        let info = BeginInfo { name: p.name.clone(), command_line: None, force: true };
        let mut g = s3.session.lock().unwrap();
        if g.is_some() {
            return Err(tr("已经有一个卸载在进行", "Another uninstall is in progress").into());
        }
        *g = Some(Session { program: p, snapshot, launch: None, restore_point: None, leftovers: Vec::new(), other_dirs: Vec::new(), cleaned: Default::default() });
        Ok(info)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("开始强制卸载", "Start forced uninstall"), &r, |b: &crate::commands::BeginInfo| b.name.clone());
    r
}

/// 结束当前强制卸载的程序在安装文件夹里正在运行的进程（只在不运行卸载程序时允许）
#[tauri::command]
pub async fn stop_program_processes(app: tauri::AppHandle) -> Result<KillResult, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let dir = with_session(&s3, |s| {
            if s.launch.is_some() {
                return Err(tr("只有强制删除时才能这样结束进程", "Processes can only be ended this way during a forced removal").to_string());
            }
            crate::links::owned_dir(&s.program).ok_or_else(|| tr("这个程序没有可用的安装文件夹", "This program has no usable install folder").to_string())
        })?;
        Ok(forced::kill_under(std::path::Path::new(&dir)))
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("结束程序进程", "End program processes"), &r, |k: &KillResult| tf!("结束 {}，失败 {}", "ended {}, failed {}", k.killed.join(tr("、", ", ")), k.failed.join(tr("、", ", "))));
    r
}

/// 当前卸载的程序在安装文件夹里正在运行的进程
#[tauri::command]
pub async fn program_processes(app: tauri::AppHandle) -> Result<Vec<ProcInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let dir = with_session(&s3, |s| Ok(crate::links::owned_dir(&s.program)))?;
        Ok(dir.map(|d| forced::running_under(std::path::Path::new(&d))).unwrap_or_default())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 选 exe / 快捷方式（folder = false）或文件夹。取消返回 null
#[tauri::command]
pub async fn pick_path(app: tauri::AppHandle, folder: bool) -> Result<Option<String>, String> {
    use tauri::Manager;
    let owner = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
    // 对话框要在自己的 STA 线程里跑
    tauri::async_runtime::spawn_blocking(move || std::thread::spawn(move || forced::pick_path(folder, owner)).join())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| tr("打开选择对话框失败", "Couldn't open the picker").to_string())?
}
