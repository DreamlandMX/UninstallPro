// ───────────── 安装追踪（由 commands.rs 末尾 include!） ─────────────
//
// 流程：trace_begin（选好安装包，记录安装前状态）→ trace_run（运行安装包并等它结束，
// 或用户点「已经装完了」）→ trace_finish（记录安装后状态并对比）→ trace_save / trace_cancel。

use crate::trace::{TraceItem, shot::Shot};

#[derive(Default)]
pub struct StageTrace {
    session: Mutex<Option<TraceSession>>,
    /// 安装包正在运行
    running: std::sync::atomic::AtomicBool,
    /// 用户点了「已经装完了」
    early: std::sync::atomic::AtomicBool,
    /// 用户点了「取消追踪」
    cancel: std::sync::atomic::AtomicBool,
}

struct TraceSession {
    installer: String,
    launch: Launch,
    before: Option<Shot>,
    items: Vec<TraceItem>,
    programs: Vec<Program>,
}

const TRACE_BUSY: &str = "正在追踪一个安装，请先完成或取消它";

fn tracing(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    app.state::<StageTrace>().session.lock().unwrap().is_some()
}

/// 清理用到了追踪记录：以后不再使用它
fn trace_used(j: &Journal) {
    if let Some(id) = &j.trace {
        if let Err(e) = crate::trace::mark_used(id) {
            eprintln!("mark_used {id}: {e}");
        }
    }
}

/// 安装包 → 怎么启动它
fn installer_launch(path: &str) -> Result<Launch, String> {
    let p = std::path::Path::new(path);
    if !p.is_absolute() || !p.is_file() {
        return Err("找不到这个安装包".into());
    }
    let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "exe" => Ok(Launch { exe: p.to_path_buf(), args: String::new(), msi: false, appx: None }),
        "msi" => {
            let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            Ok(Launch { exe: std::path::Path::new(&win).join(r"System32\msiexec.exe"), args: format!(" /i \"{path}\""), msi: true, appx: None })
        }
        _ => Err("只能追踪 .exe 或 .msi 安装包".into()),
    }
}

/// 选安装包。取消返回 null
#[tauri::command]
pub async fn pick_installer(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri::Manager;
    let owner = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
    tauri::async_runtime::spawn_blocking(move || std::thread::spawn(move || forced::pick(forced::Pick::Installer, owner)).join())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "打开选择对话框失败".to_string())?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceBegin {
    installer: String,
    command_line: String,
}

/// 开始追踪：检查安装包，记录安装前状态（几秒）
#[tauri::command]
pub async fn trace_begin(app: tauri::AppHandle, path: String) -> Result<TraceBegin, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        if crate::xlock::cli_busy() {
            return Err(crate::xlock::CLI_BUSY_MSG.to_string());
        }
        if s3.session.lock().unwrap().is_some() || s3.batch.lock().unwrap().is_some() {
            return Err("有一个卸载在进行，请先完成或关闭它".to_string());
        }
        let st = app.state::<StageTrace>();
        let launch = installer_launch(&path)?;
        let info = TraceBegin { installer: path.clone(), command_line: launch.command_line() };
        {
            let mut g = st.session.lock().unwrap();
            if g.is_some() {
                return Err(TRACE_BUSY.into());
            }
            *g = Some(TraceSession { installer: path, launch, before: None, items: Vec::new(), programs: Vec::new() });
        }
        st.cancel.store(false, Ordering::SeqCst);
        let before = crate::trace::shot::take();
        let mut g = st.session.lock().unwrap();
        let s = g.as_mut().ok_or("已经取消了追踪")?;
        s.before = Some(before);
        Ok(info)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result("开始追踪安装", &r, |t: &TraceBegin| t.command_line.clone());
    r
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceRun {
    /// exited：安装包和它派生的进程都结束了；early：用户点了「已经装完了」；cancelled：用户取消了追踪
    outcome: &'static str,
    exit_code: Option<u32>,
}

/// 运行安装包并等它结束。超过 10 分钟发一次 `trace-long` 事件。
#[tauri::command]
pub async fn trace_run(app: tauri::AppHandle) -> Result<TraceRun, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let st = app.state::<StageTrace>();
        let launch = {
            let g = st.session.lock().unwrap();
            let s = g.as_ref().ok_or("没有进行中的追踪")?;
            if s.before.is_none() {
                return Err("还没有记录安装前状态".to_string());
            }
            s.launch.clone()
        };
        if st.running.swap(true, Ordering::SeqCst) {
            return Err("安装包已经在运行".into());
        }
        st.early.store(false, Ordering::SeqCst);
        st.cancel.store(false, Ordering::SeqCst);
        let run = match runner::Running::start(&launch) {
            Ok(r) => r,
            Err(e) => {
                st.running.store(false, Ordering::SeqCst);
                *st.session.lock().unwrap() = None;
                return Err(e.replace("卸载程序", "安装包"));
            }
        };
        let t = std::time::Instant::now();
        let mut warned = false;
        let mut outcome = "exited";
        while run.active() > 0 {
            if st.cancel.load(Ordering::SeqCst) {
                outcome = "cancelled";
                break;
            }
            if st.early.load(Ordering::SeqCst) {
                outcome = "early";
                break;
            }
            if !warned && t.elapsed() > LONG_WAIT {
                warned = true;
                let _ = app.emit("trace-long", ());
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        if outcome == "exited" {
            // 有的安装包在退出前后才写卸载项，稍等一下
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        st.running.store(false, Ordering::SeqCst);
        if outcome == "cancelled" || st.cancel.load(Ordering::SeqCst) {
            *st.session.lock().unwrap() = None;
            return Ok(TraceRun { outcome: "cancelled", exit_code: None });
        }
        Ok(TraceRun { outcome, exit_code: if outcome == "exited" { run.exit_code() } else { None } })
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result("安装包结束", &r, |t: &TraceRun| format!("{}，返回 {:?}", t.outcome, t.exit_code));
    r
}

/// 「已经装完了」：不再等安装包的进程（比如它装完自动打开了软件）
#[tauri::command]
pub fn trace_done_early(st: tauri::State<'_, StageTrace>) {
    st.early.store(true, Ordering::SeqCst);
}

/// 取消追踪，丢弃这次记录（安装包不会被关掉）
#[tauri::command]
pub fn trace_cancel(st: tauri::State<'_, StageTrace>) {
    st.cancel.store(true, Ordering::SeqCst);
    if !st.running.load(Ordering::SeqCst) {
        *st.session.lock().unwrap() = None;
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceResult {
    items: Vec<TraceItem>,
    /// 安装后新出现的程序
    programs: Vec<Program>,
    /// 默认选哪个程序
    suggested: Option<String>,
}

/// 记录安装后状态，和安装前对比
#[tauri::command]
pub async fn trace_finish(app: tauri::AppHandle, state: tauri::State<'_, State>) -> Result<TraceResult, String> {
    let r = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            use tauri::Manager;
            let st = app.state::<StageTrace>();
            if st.running.load(Ordering::SeqCst) {
                return Err("安装包还在运行".to_string());
            }
            let before = {
                let g = st.session.lock().unwrap();
                g.as_ref().ok_or("没有进行中的追踪")?.before.clone().ok_or("还没有记录安装前状态")?
            };
            let after = crate::trace::shot::take();
            let mut items = crate::trace::diff(&before, &after);
            let programs = crate::trace::new_programs(&before, &after);
            crate::trace::assign_owners(&mut items, &programs);
            let suggested = crate::trace::suggest(&programs, &items);
            let mut g = st.session.lock().unwrap();
            let s = g.as_mut().ok_or("已经取消了追踪")?;
            s.items = items.clone();
            s.programs = programs.clone();
            Ok((TraceResult { items, programs, suggested }, after.programs))
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    // 程序列表也顺便更新
    *state.programs.lock().unwrap() = Arc::new(r.1);
    Ok(r.0)
}

/// 保存这次记录：属于 `program_id`，去掉 `unchecked` 里的项。返回记录编号
#[tauri::command]
pub async fn trace_save(app: tauri::AppHandle, program_id: String, unchecked: Vec<usize>) -> Result<String, String> {
    let log_pid = program_id.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let st = app.state::<StageTrace>();
        let mut g = st.session.lock().unwrap();
        let s = g.as_ref().ok_or("没有进行中的追踪")?;
        let p = s.programs.iter().find(|p| p.id == program_id).ok_or("这个程序不是这次安装新出现的")?;
        let items = crate::trace::finalize(&s.items, &p.id, &unchecked);
        let mut at = cleanup::journal::now_ms();
        let dir = crate::trace::root().ok_or("找不到 LOCALAPPDATA")?;
        while dir.join(format!("{at}.json")).exists() {
            at += 1;
        }
        let t = crate::trace::Trace {
            id: at.to_string(),
            installer: s.installer.clone(),
            at,
            program_key: p.reg_key.clone().unwrap_or_else(|| p.id.clone()),
            program_name: p.name.clone(),
            also: s.programs.iter().filter(|o| o.id != p.id).map(|o| o.name.clone()).collect(),
            items,
            used_at: None,
        };
        t.save_in(&dir)?;
        *g = None;
        Ok(t.id)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result("保存追踪记录", &r, |id: &String| format!("{id}，关联程序 {log_pid}"));
    r
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceSummary {
    program_key: String,
    at: i64,
    items: usize,
}

/// 还没用过的追踪记录（详情面板显示「安装记录」）
#[tauri::command]
pub async fn list_traces() -> Result<Vec<TraceSummary>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let Some(dir) = crate::trace::root() else { return Vec::new() };
        let mut seen = std::collections::HashSet::new();
        crate::trace::list_in(&dir)
            .into_iter()
            .filter(|t| t.used_at.is_none() && seen.insert(t.program_key.to_ascii_lowercase()))
            .map(|t| TraceSummary { program_key: t.program_key, at: t.at, items: t.items.len() })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}
