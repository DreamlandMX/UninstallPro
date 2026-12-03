//! 界面可以调用的所有命令都集中在这里。

use crate::i18n::tr;
use serde::Serialize;

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    elevated: bool,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        elevated: crate::elevation::is_elevated(),
    }
}

/// 前端把每个失败的命令转过来记日志（api.ts 里统一处理）
#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    if level == "error" {
        crate::applog::error(&message);
    } else {
        crate::applog::info(&message);
    }
}

/// 前端告诉后端当前界面语言（zh / en），后端生成的说明文字跟着变
#[tauri::command]
pub fn set_language(lang: String) {
    if let Some(en) = crate::i18n::parse(&lang) {
        crate::i18n::set_en(en);
    }
}

/// 今天的日志文件路径，「打开日志文件夹」用它在资源管理器里选中
#[tauri::command]
pub fn log_file() -> Result<String, String> {
    crate::applog::today_file().map(|p| p.to_string_lossy().to_string()).ok_or_else(|| tr("找不到日志文件夹", "Log folder not found").to_string())
}

use crate::inventory::{self, Program};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// 最近一次读到的程序列表，图标和最近使用时间都基于它计算
#[derive(Default)]
pub struct State {
    programs: Mutex<Arc<Vec<Program>>>,
    icons: Mutex<HashMap<String, Option<String>>>,
}

fn snapshot(state: &State) -> Arc<Vec<Program>> {
    state.programs.lock().unwrap().clone()
}

/// 读取程序列表（注册表 + 商店应用）。每次调用都会重新读取。
#[tauri::command]
pub async fn list_programs(state: tauri::State<'_, State>) -> Result<Vec<Program>, String> {
    let list = tauri::async_runtime::spawn_blocking(inventory::list_all)
        .await
        .map_err(|e| e.to_string())?;
    *state.programs.lock().unwrap() = Arc::new(list.clone());
    Ok(list)
}

/// 按 id 取图标（PNG data URL）；取不到的 id 不出现在结果里。结果会缓存。
#[tauri::command]
pub async fn load_icons(state: tauri::State<'_, State>, ids: Vec<String>) -> Result<HashMap<String, String>, String> {
    let programs = snapshot(&state);
    let mut out = HashMap::new();
    let mut todo = Vec::new();
    {
        let cache = state.icons.lock().unwrap();
        for id in ids {
            match cache.get(&id) {
                Some(Some(url)) => {
                    out.insert(id, url.clone());
                }
                Some(None) => {}
                None => {
                    if let Some(src) = programs.iter().find(|p| p.id == id).and_then(|p| p.icon_source.clone()) {
                        todo.push((id, src));
                    }
                }
            }
        }
    }
    let loaded = tauri::async_runtime::spawn_blocking(move || {
        todo.into_iter().map(|(id, src)| (id, inventory::icons::load(&src))).collect::<Vec<_>>()
    })
    .await
    .map_err(|e| e.to_string())?;
    let mut cache = state.icons.lock().unwrap();
    for (id, url) in loaded {
        if let Some(u) = &url {
            out.insert(id.clone(), u.clone());
        }
        cache.insert(id, url);
    }
    Ok(out)
}

/// 程序 id → 最近运行时间（Unix 毫秒）
#[tauri::command]
pub async fn load_last_used(state: tauri::State<'_, State>) -> Result<HashMap<String, i64>, String> {
    let programs = snapshot(&state);
    tauri::async_runtime::spawn_blocking(move || inventory::usage::last_used(&programs))
        .await
        .map_err(|e| e.to_string())
}

// ───────────── 阶段 2：真实占用、关联项、注册表键 ─────────────

use crate::footprint::{self, Footprint, Part, PartKind};
use crate::links::{self, Index, LinkCounts, LinkItem, regkeys};
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::Emitter;

#[derive(Default)]
pub struct Stage2 {
    /// 每次重新扫描加一；旧的扫描发现编号变了就停下
    generation: AtomicU64,
    footprints: Mutex<HashMap<String, Footprint>>,
    index: Mutex<Option<Arc<(Index, regkeys::SoftwareRoots)>>>,
}

/// 在后台计算所有程序的真实占用。每算完一个发 `footprint` 事件，全部完成发 `footprint-done`。
#[tauri::command]
pub fn scan_footprints(app: tauri::AppHandle, state: tauri::State<'_, State>, s2: tauri::State<'_, Stage2>) {
    let programs = snapshot(&state);
    let gen_now = s2.generation.fetch_add(1, Ordering::SeqCst) + 1;
    s2.footprints.lock().unwrap().clear();
    std::thread::spawn(move || {
        use tauri::Manager;
        let s2 = app.state::<Stage2>();
        let cancelled = || s2.generation.load(Ordering::SeqCst) != gen_now;
        let (cands, claims) = footprint::locate::locate_all(&programs);
        let nested = footprint::locate::nested_claims(&cands);
        programs.par_iter().zip(cands.par_iter()).for_each(|(p, cs)| {
            if cancelled() {
                return;
            }
            let mut parts = Vec::new();
            let mut partial = false;
            for c in cs {
                let with_cache = c.kind != PartKind::Install;
                let key = footprint::locate::path_key(&c.path);
                let skip = nested.get(&key).cloned().unwrap_or_default();
                let m = footprint::size::measure_excluding(&c.path, with_cache, skip, &cancelled);
                partial |= m.denied;
                parts.push(Part {
                    kind: c.kind,
                    path: c.path.to_string_lossy().into_owned(),
                    bytes: m.bytes,
                    cache_bytes: m.cache_bytes,
                    files: m.files,
                    shared: claims.get(&footprint::locate::path_key(&c.path)).copied().unwrap_or(0) > 1,
                    caches: m
                        .caches
                        .iter()
                        .map(|(p, b)| footprint::CacheDir { path: p.to_string_lossy().into_owned(), bytes: *b })
                        .collect(),
                });
            }
            if cancelled() {
                return;
            }
            let fp = Footprint { id: p.id.clone(), total: parts.iter().map(|x| x.bytes).sum(), parts, partial };
            s2.footprints.lock().unwrap().insert(fp.id.clone(), fp.clone());
            let _ = app.emit("footprint", fp);
        });
        if !cancelled() {
            let _ = app.emit("footprint-done", ());
        }
    });
}

/// 已经算好的占用（界面重新加载时用）
#[tauri::command]
pub fn get_footprints(s2: tauri::State<'_, Stage2>) -> Vec<Footprint> {
    s2.footprints.lock().unwrap().values().cloned().collect()
}

fn index(s2: &Stage2) -> Arc<(Index, regkeys::SoftwareRoots)> {
    if let Some(i) = s2.index.lock().unwrap().clone() {
        return i;
    }
    let built = Arc::new((Index::build(), regkeys::SoftwareRoots::scan()));
    *s2.index.lock().unwrap() = Some(built.clone());
    built
}

/// 程序 id → 关联项数量（服务、计划任务、开机自启、右键菜单、文件关联）
#[tauri::command]
pub async fn load_link_summary(
    app: tauri::AppHandle,
    state: tauri::State<'_, State>,
) -> Result<HashMap<String, LinkCounts>, String> {
    let programs = snapshot(&state);
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s2 = app.state::<Stage2>();
        // 刷新列表后重新读一遍系统里的关联项
        *s2.index.lock().unwrap() = None;
        let idx = index(&s2);
        programs
            .iter()
            .map(|p| (p.id.clone(), links::counts(&idx.0.for_program(p))))
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    links: Vec<LinkItem>,
    registry: Vec<regkeys::RegKeyItem>,
}

/// 一个程序的全部关联项和注册表键
#[tauri::command]
pub async fn get_details(app: tauri::AppHandle, state: tauri::State<'_, State>, id: String) -> Result<Details, String> {
    let programs = snapshot(&state);
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let p = programs.iter().find(|p| p.id == id).ok_or(tr("找不到这个程序，请刷新列表", "Program not found; refresh the list"))?;
        let s2 = app.state::<Stage2>();
        let idx = index(&s2);
        let items = idx.0.for_program(p);
        let registry = regkeys::for_program(p, &idx.1, &items);
        Ok(Details { links: items.into_iter().cloned().collect(), registry })
    })
    .await
    .map_err(|e| e.to_string())?
}

// ───────────── 阶段 3：卸载、残留、清理、历史 ─────────────

use crate::cleanup::{self, journal::Journal};
use crate::leftovers::{Leftover, scan, snapshot as snap};
use crate::uninstall::{command::Launch, restore, runner};

struct Session {
    program: Program,
    snapshot: snap::Snapshot,
    launch: Option<Launch>,
    restore_point: Option<String>,
    leftovers: Vec<Leftover>,
    other_dirs: Vec<String>,
    /// 已经删掉的残留编号
    cleaned: std::collections::HashSet<usize>,
}

#[derive(Default)]
pub struct Stage3 {
    session: Mutex<Option<Session>>,
    /// 用户点了「不再等待」
    stop: std::sync::atomic::AtomicBool,
    /// 卸载程序正在运行
    running: std::sync::atomic::AtomicBool,
    /// 批量卸载（和单个卸载互斥）
    batch: Mutex<Option<Batch>>,
    /// 批量卸载：用户点了「停止全部」
    abort: std::sync::atomic::AtomicBool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginInfo {
    pub(crate) name: String,
    pub(crate) command_line: Option<String>,
    pub(crate) force: bool,
}

fn with_session<T>(s3: &Stage3, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
    let mut g = s3.session.lock().unwrap();
    let s = g.as_mut().ok_or(tr("没有进行中的卸载", "No uninstall in progress"))?;
    f(s)
}

/// 开始卸载：检查卸载命令，并在卸载前记下这个程序的所有东西。`force` = 不运行卸载程序，直接清理残留。
#[tauri::command]
pub async fn begin_uninstall(app: tauri::AppHandle, state: tauri::State<'_, State>, id: String, force: bool) -> Result<BeginInfo, String> {
    let programs = snapshot(&state);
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
        let p = programs.iter().find(|p| p.id == id).ok_or(tr("找不到这个程序，请刷新列表", "Program not found; refresh the list"))?.clone();
        if p.is_self {
            return Err(tr("这是正在运行的 UninstallPro 自己，请关闭它后在「设置 → 应用」里卸载", "This is the running UninstallPro itself; close it and uninstall it from Settings → Apps").into());
        }
        let launch = if force { None } else { Some(crate::uninstall::command::prepare(&p)?) };
        let s2 = app.state::<Stage2>();
        let idx = index(&s2);
        let snapshot = snap::build(&p, &programs, &idx);
        let info = BeginInfo { name: p.name.clone(), command_line: launch.as_ref().map(|l| l.command_line()), force };
        let mut g = s3.session.lock().unwrap();
        if g.is_some() {
            return Err(tr("已经有一个卸载在进行", "Another uninstall is in progress").into());
        }
        *g = Some(Session { program: p, snapshot, launch, restore_point: None, leftovers: Vec::new(), other_dirs: Vec::new(), cleaned: Default::default() });
        Ok(info)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("开始卸载", "Start uninstall"), &r, |b: &BeginInfo| tf!("{}，强制删除 {}，命令 {}", "{}, forced {}, command {}", b.name, b.force, b.command_line.as_deref().unwrap_or(tr("无", "none"))));
    r
}

#[tauri::command]
pub async fn create_restore_point(app: tauri::AppHandle) -> Result<restore::RpResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let name = with_session(&s3, |s| Ok(s.program.name.clone()))?;
        let r = restore::create(&tf!("UninstallPro：卸载 {name}", "UninstallPro: uninstall {name}"));
        if matches!(r, restore::RpResult::Created { .. }) {
            with_session(&s3, |s| {
                s.restore_point = Some(tf!("卸载 {name} 之前", "Before uninstalling {name}"));
                Ok(())
            })?;
        }
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    /// finished：进程都结束且卸载项已消失；stillRegistered：进程结束但卸载项还在（多半是取消或失败）；
    /// stopped：用户不再等待
    outcome: &'static str,
    exit_code: Option<u32>,
}

const LONG_WAIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// 运行卸载程序并等待。超过 10 分钟发一次 `uninstall-long` 事件，界面问用户要不要继续等。
#[tauri::command]
pub async fn run_uninstaller(app: tauri::AppHandle) -> Result<RunResult, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let launch = with_session(&s3, |s| s.launch.clone().ok_or(tr("这次是强制删除，不运行卸载程序", "This is a forced removal; the uninstaller isn't run").into()))?;
        let reg_key = with_session(&s3, |s| Ok(s.program.reg_key.clone()))?;
        if s3.running.swap(true, Ordering::SeqCst) {
            return Err(tr("卸载程序已经在运行", "The uninstaller is already running").into());
        }
        // 商店应用：移除应用包，失败时把系统的错误原样交给界面，不扫描残留
        if let Some(full) = &launch.appx {
            let r = crate::uninstall::appx::remove(full);
            s3.running.store(false, Ordering::SeqCst);
            r?;
            let still = crate::uninstall::appx::installed(full);
            return Ok(RunResult { outcome: if still { "stillRegistered" } else { "finished" }, exit_code: None });
        }
        let r = wait_uninstaller(&s3, &launch, || {
            let _ = app.emit("uninstall-long", ());
        })
        .map(|w| match w {
            Waited::Stopped => RunResult { outcome: "stopped", exit_code: None },
            Waited::Exited(code) => {
                let still = reg_key.as_deref().is_some_and(cleanup::reg::key_exists);
                RunResult { outcome: if still { "stillRegistered" } else { "finished" }, exit_code: code }
            }
        });
        s3.running.store(false, Ordering::SeqCst);
        r
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("卸载程序结束", "Uninstaller finished"), &r, |x: &RunResult| tf!("{}，返回 {:?}", "{}, returned {:?}", x.outcome, x.exit_code));
    r
}

enum Waited {
    /// 用户点了「不再等待」（卸载程序可能还在运行）
    Stopped,
    /// 卸载程序和它派生的进程都结束了
    Exited(Option<u32>),
}

/// 运行卸载程序并等它（连同子进程）全部结束。超过 10 分钟调用一次 `on_long`。
fn wait_uninstaller(s3: &Stage3, launch: &Launch, mut on_long: impl FnMut()) -> Result<Waited, String> {
    s3.stop.store(false, Ordering::SeqCst);
    let run = runner::Running::start(launch)?;
    let t = std::time::Instant::now();
    let mut warned = false;
    while run.active() > 0 {
        if s3.stop.load(Ordering::SeqCst) {
            return Ok(Waited::Stopped);
        }
        if !warned && t.elapsed() > LONG_WAIT {
            warned = true;
            on_long();
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    // 有的卸载程序在进程退出前后才删卸载项，稍等一下
    std::thread::sleep(std::time::Duration::from_millis(1500));
    Ok(Waited::Exited(run.exit_code()))
}

#[tauri::command]
pub fn stop_waiting(s3: tauri::State<'_, Stage3>) {
    s3.stop.store(true, Ordering::SeqCst);
}

/// 程序还在注册表里吗（「再检查一次」）
#[tauri::command]
pub fn still_registered(s3: tauri::State<'_, Stage3>) -> Result<bool, String> {
    with_session(&s3, |s| {
        if let Some(full) = s.launch.as_ref().and_then(|l| l.appx.as_deref()) {
            return Ok(crate::uninstall::appx::installed(full));
        }
        Ok(s.program.reg_key.as_deref().is_some_and(cleanup::reg::key_exists))
    })
}

#[tauri::command]
pub async fn scan_leftovers(app: tauri::AppHandle) -> Result<Vec<Leftover>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let (snapshot, id) = with_session(&s3, |s| Ok((s.snapshot.clone(), s.program.id.clone())))?;
        let now = inventory::list_all();
        let others = scan::Others::from(&now, &id);
        let items = scan::scan(&snapshot, &others);
        with_session(&s3, |s| {
            s.leftovers = items.clone();
            s.other_dirs = others.dirs.clone();
            Ok(())
        })?;
        Ok(items)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 清理选中的残留，返回这次的历史记录
#[tauri::command]
pub async fn clean_leftovers(app: tauri::AppHandle, ids: Vec<usize>, mode: Option<cleanup::DeleteMode>) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let (items, others, mut j) = with_session(&s3, |s| {
            let items: Vec<Leftover> =
                s.leftovers.iter().filter(|l| ids.contains(&l.id) && l.blocked.is_none()).cloned().collect();
            let mut j = Journal::new(s.program.name.clone(), s.program.publisher.clone(), s.program.version.clone());
            j.ran_uninstaller = s.launch.is_some();
            j.appx = s.launch.as_ref().is_some_and(|l| l.appx.is_some());
            j.restore_point = s.restore_point.clone();
            j.trace = s.snapshot.trace.as_ref().map(|t| t.id.clone());
            Ok((items, s.other_dirs.clone(), j))
        })?;
        if items.is_empty() {
            return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
        }
        let r = cleanup::clean(&items, &mut j, &others, mode.unwrap_or_default());
        trace_used(&j);
        // 记下删掉了哪些，关闭流程时把没删的注册表残留留给注册表页
        let done: Vec<usize> = items
            .iter()
            .filter(|l| {
                j.items.iter().any(|e| {
                    e.status == cleanup::journal::Status::Done
                        && e.kind == l.kind
                        && e.target.eq_ignore_ascii_case(&l.target)
                        && e.value == l.value
                })
            })
            .map(|l| l.id)
            .collect();
        with_session(&s3, |s| {
            s.cleaned.extend(done);
            Ok(())
        })?;
        r?;
        Ok(j)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("清理残留", "Clean leftovers"), &r);
    r
}

/// 关闭卸载流程（任何阶段都可以；卸载程序在运行时不行）
#[tauri::command]
pub fn end_uninstall(s3: tauri::State<'_, Stage3>) -> Result<(), String> {
    if s3.running.load(Ordering::SeqCst) {
        return Err(tr("卸载程序还在运行", "The uninstaller is still running").into());
    }
    if let Some(s) = s3.session.lock().unwrap().take() {
        let rec = crate::registry::remaining::record_of(
            &s.program.name,
            s.program.publisher.as_deref(),
            cleanup::journal::now_ms(),
            &s.leftovers,
            &s.cleaned,
        );
        if let Some(rec) = rec {
            if let Err(e) = crate::registry::remaining::add(rec) {
                eprintln!("{}", tf!("记录未清理的注册表残留失败: {e}", "Recording uncleaned registry leftovers failed: {e}"));
            }
        }
    }
    Ok(())
}

// ───────────── 批量卸载 ─────────────

use crate::uninstall::batch::{self, ItemState};

struct BatchItem {
    program: Program,
    /// 开始前就不能卸载的项没有快照
    snapshot: Option<snap::Snapshot>,
    launch: Option<Launch>,
    /// 不弹界面的卸载命令（有的话）
    quiet: Option<Launch>,
    state: ItemState,
    exit_code: Option<u32>,
    error: Option<String>,
    /// 这次运行用的是静默命令
    ran_quiet: bool,
    other_dirs: Vec<String>,
}

struct Batch {
    id: String,
    items: Vec<BatchItem>,
    restore_point: Option<String>,
    /// 合并去重后的残留：(第几个程序, 残留)，残留编号整批唯一
    leftovers: Vec<(usize, Vec<Leftover>)>,
    cleaned: std::collections::HashSet<usize>,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemInfo {
    id: String,
    name: String,
    state: ItemState,
    error: Option<String>,
    exit_code: Option<u32>,
    /// 有不弹界面的卸载方式（商店应用本来就不弹界面，也算）
    can_quiet: bool,
    ran_quiet: bool,
    appx: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchGroup {
    /// 在批次里的位置
    item: usize,
    id: String,
    name: String,
    leftovers: Vec<Leftover>,
}

fn batch_infos(b: &Batch) -> Vec<BatchItemInfo> {
    b.items
        .iter()
        .map(|it| {
            let appx = it.launch.as_ref().is_some_and(|l| l.appx.is_some());
            BatchItemInfo {
                id: it.program.id.clone(),
                name: it.program.name.clone(),
                state: it.state,
                error: it.error.clone(),
                exit_code: it.exit_code,
                can_quiet: appx || it.quiet.is_some(),
                ran_quiet: it.ran_quiet,
                appx,
            }
        })
        .collect()
}

fn with_batch<T>(s3: &Stage3, f: impl FnOnce(&mut Batch) -> Result<T, String>) -> Result<T, String> {
    let mut g = s3.batch.lock().unwrap();
    let b = g.as_mut().ok_or(tr("没有进行中的批量卸载", "No batch uninstall in progress"))?;
    f(b)
}

/// 开始批量卸载：检查每个程序的卸载命令，并在卸载前记下它们的所有东西。不能卸载的项标为失败并说明原因。
#[tauri::command]
pub async fn begin_batch(app: tauri::AppHandle, state: tauri::State<'_, State>, ids: Vec<String>) -> Result<Vec<BatchItemInfo>, String> {
    let programs = snapshot(&state);
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        if crate::xlock::cli_busy() {
            return Err(crate::xlock::cli_busy_msg());
        }
        if ids.is_empty() {
            return Err(tr("没有选择程序", "No programs selected").into());
        }
        if s3.session.lock().unwrap().is_some() || s3.batch.lock().unwrap().is_some() {
            return Err(tr("已经有一个卸载在进行，请先完成或关闭它", "Another uninstall is in progress; finish or close it first").into());
        }
        if tracing(&app) {
            return Err(trace_busy());
        }
        let s2 = app.state::<Stage2>();
        let idx = index(&s2);
        let mut items = Vec::new();
        for id in &ids {
            let Some(p) = programs.iter().find(|p| &p.id == id) else { continue };
            let (launch, error) = match crate::uninstall::command::prepare(p) {
                Ok(l) => (Some(l), None),
                Err(e) => (None, Some(e)),
            };
            let ok = launch.is_some();
            items.push(BatchItem {
                program: p.clone(),
                snapshot: ok.then(|| snap::build(p, &programs, &idx)),
                quiet: if ok { crate::uninstall::command::prepare_quiet(p) } else { None },
                launch,
                state: if ok { ItemState::Waiting } else { ItemState::Failed },
                exit_code: None,
                error,
                ran_quiet: false,
                other_dirs: Vec::new(),
            });
        }
        if items.is_empty() {
            return Err(tr("找不到所选的程序，请刷新列表", "Selected programs not found; refresh the list").into());
        }
        let b = Batch {
            id: cleanup::journal::now_ms().to_string(),
            items,
            restore_point: None,
            leftovers: Vec::new(),
            cleaned: Default::default(),
        };
        let infos = batch_infos(&b);
        let mut g = s3.batch.lock().unwrap();
        if g.is_some() || s3.session.lock().unwrap().is_some() {
            return Err(tr("已经有一个卸载在进行", "Another uninstall is in progress").into());
        }
        *g = Some(b);
        Ok(infos)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("开始批量卸载", "Start batch uninstall"), &r, |v: &Vec<BatchItemInfo>| v.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(tr("、", ", ")));
    r
}

/// 整批只建一个还原点
#[tauri::command]
pub async fn batch_restore_point(app: tauri::AppHandle) -> Result<restore::RpResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let n = with_batch(&s3, |b| Ok(b.items.iter().filter(|i| i.state == ItemState::Waiting).count()))?;
        let r = restore::create(&tf!("UninstallPro：批量卸载 {n} 个程序", "UninstallPro: batch uninstall of {n} programs"));
        if matches!(r, restore::RpResult::Created { .. }) {
            with_batch(&s3, |b| {
                b.restore_point = Some(tf!("批量卸载 {n} 个程序之前", "Before batch uninstall of {n} programs"));
                Ok(())
            })?;
        }
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 一个接一个运行卸载程序。每项开始和结束都发 `batch-progress`（全部项的状态），
/// 某一项等了 10 分钟发 `batch-long`（它的位置）。`quiet`：有静默命令的用静默命令。
#[tauri::command]
pub async fn run_batch(app: tauri::AppHandle, quiet: bool) -> Result<Vec<BatchItemInfo>, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        with_batch(&s3, |_| Ok(()))?;
        if s3.running.swap(true, Ordering::SeqCst) {
            return Err(tr("卸载程序已经在运行", "The uninstaller is already running").into());
        }
        s3.abort.store(false, Ordering::SeqCst);
        let emit = |s3: &Stage3| {
            if let Ok(v) = with_batch(s3, |b| Ok(batch_infos(b))) {
                let _ = app.emit("batch-progress", v);
            }
        };
        let n = with_batch(&s3, |b| Ok(b.items.len())).unwrap_or(0);
        for i in 0..n {
            // 取出这一项要运行的命令，并标为正在运行
            let job = with_batch(&s3, |b| {
                let it = &mut b.items[i];
                if it.state != ItemState::Waiting {
                    return Ok(None);
                }
                if s3.abort.load(Ordering::SeqCst) {
                    it.state = ItemState::Skipped;
                    return Ok(None);
                }
                let use_quiet = quiet && it.quiet.is_some();
                let launch = if use_quiet { it.quiet.clone() } else { it.launch.clone() };
                it.state = ItemState::Running;
                it.ran_quiet = use_quiet;
                Ok(launch.map(|l| (l, it.program.reg_key.clone())))
            })
            .unwrap_or(None);
            let Some((launch, reg_key)) = job else {
                emit(&s3);
                continue;
            };
            emit(&s3);

            let (state, code, error) = if let Some(full) = &launch.appx {
                match crate::uninstall::appx::remove(full) {
                    Ok(()) if crate::uninstall::appx::installed(full) => (ItemState::StillRegistered, None, None),
                    Ok(()) => (ItemState::Finished, None, None),
                    Err(e) => (ItemState::Failed, None, Some(e)),
                }
            } else {
                match wait_uninstaller(&s3, &launch, || {
                    let _ = app.emit("batch-long", i);
                }) {
                    Ok(Waited::Stopped) => (ItemState::Skipped, None, Some(tr("已停止等待，它的卸载程序可能还在运行", "Stopped waiting; its uninstaller may still be running").to_string())),
                    Ok(Waited::Exited(code)) => {
                        let still = reg_key.as_deref().is_some_and(cleanup::reg::key_exists);
                        (if still { ItemState::StillRegistered } else { ItemState::Finished }, code, None)
                    }
                    Err(e) => (ItemState::Failed, None, Some(e)),
                }
            };
            let _ = with_batch(&s3, |b| {
                let it = &mut b.items[i];
                it.state = state;
                it.exit_code = code;
                it.error = error;
                Ok(())
            });
            emit(&s3);
        }
        s3.running.store(false, Ordering::SeqCst);
        with_batch(&s3, |b| Ok(batch_infos(b)))
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("批量卸载结束", "Batch uninstall finished"), &r, |v: &Vec<BatchItemInfo>| v.iter().map(|b| tf!("{} {:?} 返回 {:?} 静默 {}{}", "{} {:?} returned {:?} quiet {}{}", b.name, b.state, b.exit_code, b.ran_quiet, b.error.as_deref().map(|e| tf!(" 错误 {e}", " error {e}")).unwrap_or_default())).collect::<Vec<_>>().join(tr("；", "; ")));
    r
}

/// 「停止全部」：不再等当前的卸载程序，后面的都跳过
#[tauri::command]
pub fn stop_batch(s3: tauri::State<'_, Stage3>) {
    s3.abort.store(true, Ordering::SeqCst);
    s3.stop.store(true, Ordering::SeqCst);
}

/// 扫描所有确实卸掉了的程序的残留，合并去重
#[tauri::command]
pub async fn scan_batch_leftovers(app: tauri::AppHandle) -> Result<Vec<BatchGroup>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        let todo: Vec<(usize, String, snap::Snapshot)> = with_batch(&s3, |b| {
            Ok(b.items
                .iter()
                .enumerate()
                .filter(|(_, it)| it.state.scan_leftovers())
                .filter_map(|(i, it)| it.snapshot.clone().map(|s| (i, it.program.id.clone(), s)))
                .collect())
        })?;
        let now = inventory::list_all();
        let mut per_item = Vec::new();
        let mut dirs = Vec::new();
        for (i, id, snapshot) in todo {
            let others = scan::Others::from(&now, &id);
            per_item.push((i, scan::scan(&snapshot, &others)));
            dirs.push((i, others.dirs.clone()));
        }
        let merged = batch::merge(per_item);
        with_batch(&s3, |b| {
            for (i, d) in dirs {
                b.items[i].other_dirs = d;
            }
            b.leftovers = merged.clone();
            b.cleaned.clear();
            Ok(merged
                .into_iter()
                .map(|(i, leftovers)| BatchGroup {
                    item: i,
                    id: b.items[i].program.id.clone(),
                    name: b.items[i].program.name.clone(),
                    leftovers,
                })
                .collect())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 清理选中的残留（编号是整批的编号）。每个程序一条历史记录，共用同一个批次编号。
#[tauri::command]
pub async fn clean_batch(app: tauri::AppHandle, ids: Vec<usize>, mode: Option<cleanup::DeleteMode>) -> Result<Vec<Journal>, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s3 = app.state::<Stage3>();
        // 先把要做的事取出来，清理时不占着锁
        let work: Vec<(Vec<Leftover>, Vec<String>, Journal)> = with_batch(&s3, |b| {
            Ok(batch::pick(&b.leftovers, &ids)
                .into_iter()
                .map(|(i, ls)| {
                    let it = &b.items[i];
                    let p = &it.program;
                    let mut j = Journal::new(p.name.clone(), p.publisher.clone(), p.version.clone());
                    j.ran_uninstaller = true;
                    j.appx = it.launch.as_ref().is_some_and(|l| l.appx.is_some());
                    j.restore_point = b.restore_point.clone();
                    j.batch = Some(b.id.clone());
                    j.trace = it.snapshot.as_ref().and_then(|s| s.trace.as_ref()).map(|t| t.id.clone());
                    (ls.into_iter().cloned().collect(), it.other_dirs.clone(), j)
                })
                .collect())
        })?;
        if work.is_empty() {
            return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
        }
        let mut journals = Vec::new();
        let mut errors = Vec::new();
        let mut done = Vec::new();
        for (items, others, mut j) in work {
            if let Err(e) = cleanup::clean(&items, &mut j, &others, mode.unwrap_or_default()) {
                errors.push(format!("{}：{e}", j.program));
            }
            trace_used(&j);
            done.extend(items.iter().filter(|l| {
                j.items.iter().any(|e| {
                    e.status == cleanup::journal::Status::Done
                        && e.kind == l.kind
                        && e.target.eq_ignore_ascii_case(&l.target)
                        && e.value == l.value
                })
            })
            .map(|l| l.id));
            if !j.items.is_empty() {
                journals.push(j);
            }
        }
        with_batch(&s3, |b| {
            b.cleaned.extend(done);
            Ok(())
        })?;
        if journals.is_empty() && !errors.is_empty() {
            return Err(errors.join("；"));
        }
        Ok(journals)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journals(tr("批量清理残留", "Batch clean leftovers"), &r);
    r
}

/// 关闭批量卸载（卸载程序在运行时不行）。没清理的注册表残留留给注册表页。
#[tauri::command]
pub fn end_batch(s3: tauri::State<'_, Stage3>) -> Result<(), String> {
    if s3.running.load(Ordering::SeqCst) {
        return Err(tr("卸载程序还在运行", "The uninstaller is still running").into());
    }
    if let Some(b) = s3.batch.lock().unwrap().take() {
        let at = cleanup::journal::now_ms();
        for (i, ls) in &b.leftovers {
            let p = &b.items[*i].program;
            if let Some(rec) = crate::registry::remaining::record_of(&p.name, p.publisher.as_deref(), at, ls, &b.cleaned) {
                if let Err(e) = crate::registry::remaining::add(rec) {
                    eprintln!("{}", tf!("记录未清理的注册表残留失败: {e}", "Recording uncleaned registry leftovers failed: {e}"));
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn list_history() -> Result<Vec<Journal>, String> {
    tauri::async_runtime::spawn_blocking(cleanup::journal::list).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn undo_history(id: String) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        let mut j = Journal::load(&id)?;
        cleanup::undo(&mut j)?;
        Ok(j)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("从历史还原", "Restore from history"), &r);
    r
}

/// 对清理失败（被占用）的文件登记重启后删除
#[tauri::command]
pub async fn reboot_delete(state: tauri::State<'_, State>, id: String, targets: Vec<String>) -> Result<Journal, String> {
    let programs = snapshot(&state);
    let r = tauri::async_runtime::spawn_blocking(move || {
        let others: Vec<String> = programs.iter().filter_map(links::owned_dir).collect();
        let mut j = Journal::load(&id)?;
        cleanup::reboot_delete(&mut j, &targets, &others)?;
        Ok(j)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("登记重启后删除", "Schedule delete after restart"), &r);
    r
}

// ───────────── 阶段 4：注册表页 ─────────────

use crate::registry::{self, Finding};

#[derive(Default)]
pub struct Stage4 {
    findings: Mutex<Vec<Finding>>,
}

/// 扫描失效的注册表项（只读）
#[tauri::command]
pub async fn scan_registry(app: tauri::AppHandle) -> Result<Vec<Finding>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let programs = inventory::list_all();
        let f = registry::scan(&programs);
        *app.state::<Stage4>().findings.lock().unwrap() = f.clone();
        Ok(f)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn picked(s4: &Stage4, ids: &[usize]) -> Vec<Finding> {
    s4.findings.lock().unwrap().iter().filter(|f| ids.contains(&f.item.id) && f.item.blocked.is_none()).cloned().collect()
}

/// 清理选中的项：删除前再确认一次依据还成立，然后备份、删除、写历史
#[tauri::command]
pub async fn clean_registry(app: tauri::AppHandle, ids: Vec<usize>) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s4 = app.state::<Stage4>();
        let chosen = picked(&s4, &ids);
        if chosen.is_empty() {
            return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
        }
        let j = registry::clean_findings(chosen)?;
        s4.findings.lock().unwrap().clear();
        Ok(j)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("注册表清理", "Registry cleanup"), &r);
    r
}

fn documents_dir() -> std::path::PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Documents, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
            s
        })
    };
    known
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Documents"))
}

fn local_stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exported {
    path: String,
    count: usize,
}

/// 把选中的项导出成一个 .reg 文件，放在「文档\UninstallPro」，并在资源管理器里选中它
#[tauri::command]
pub async fn export_registry(app: tauri::AppHandle, ids: Vec<usize>) -> Result<Exported, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let chosen = picked(&app.state::<Stage4>(), &ids);
        if chosen.is_empty() {
            return Err(tr("没有选中的项", "Nothing selected").into());
        }
        let items: Vec<(String, Option<String>)> = chosen.into_iter().map(|f| (f.item.target, f.item.value)).collect();
        let file = documents_dir().join("UninstallPro").join(tf!("注册表备份-{}.reg", "registry-backup-{}.reg", local_stamp()));
        let count = cleanup::reg::export_many(&items, &file)?;
        let _ = tauri_plugin_opener::reveal_item_in_dir(&file);
        Ok(Exported { path: file.to_string_lossy().into_owned(), count })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegPreview {
    values: Vec<(String, String)>,
    total: usize,
    subkeys: usize,
}

/// 展开一行时看键里的值（`value` 给出时只看这一个值）
#[tauri::command]
pub async fn reg_preview(path: String, value: Option<String>) -> Result<RegPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (values, total, subkeys) = cleanup::reg::preview(&path, value.as_deref(), 40)?;
        Ok(RegPreview { values, total, subkeys })
    })
    .await
    .map_err(|e| e.to_string())?
}

// ======================= 阶段 5：空间页 =======================

use crate::space::{self, DriveUsage, SpaceItem};

#[derive(Default)]
pub struct Stage5 {
    items: Mutex<Vec<SpaceItem>>,
}

/// 系统盘已用 / 总容量
#[tauri::command]
pub fn space_summary() -> Result<DriveUsage, String> {
    space::system_drive()
}

/// 可清理的缓存（来自已算好的占用）+ 已卸载软件留下的文件夹
#[tauri::command]
pub async fn list_space_items(app: tauri::AppHandle) -> Result<Vec<SpaceItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let programs = snapshot(&app.state::<State>());
        let programs = if programs.is_empty() { Arc::new(inventory::list_all()) } else { programs };
        let s2 = app.state::<Stage2>();
        let fps = s2.footprints.lock().unwrap().clone();
        let refs: Vec<String> = index(&s2).0.items.iter().map(|i| i.target.clone()).collect();
        let v = space::list(&programs, &fps, &refs);
        *app.state::<Stage5>().items.lock().unwrap() = v.clone();
        Ok(v)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 清理选中的项。只接受最近一次 list_space_items 给出的编号。
#[tauri::command]
pub async fn clean_space(app: tauri::AppHandle, ids: Vec<usize>, mode: cleanup::DeleteMode) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s5 = app.state::<Stage5>();
        let chosen: Vec<SpaceItem> =
            s5.items.lock().unwrap().iter().filter(|x| ids.contains(&x.item.id) && x.item.blocked.is_none()).cloned().collect();
        if chosen.is_empty() {
            return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
        }
        let programs = inventory::list_all();
        let j = space::clean(chosen, &programs, mode)?;
        s5.items.lock().unwrap().clear();
        Ok(j)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("空间页清理", "Space page cleanup"), &r);
    r
}

// ======================= 阶段 6：启动项与服务、孤儿项 =======================

use crate::autoruns::{self, Autorun};

#[derive(Default)]
pub struct Stage6 {
    orphans: Mutex<Vec<Leftover>>,
}

fn programs_now(app: &tauri::AppHandle) -> Arc<Vec<Program>> {
    use tauri::Manager;
    let programs = snapshot(&app.state::<State>());
    if programs.is_empty() { Arc::new(inventory::list_all()) } else { programs }
}

/// 第三方的开机自启、服务、计划任务（也带上 Windows 自带的，界面决定显示不显示）
#[tauri::command]
pub async fn list_autoruns(app: tauri::AppHandle) -> Result<Vec<Autorun>, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(autoruns::list(&programs_now(&app), &Index::build())))
        .await
        .map_err(|e| e.to_string())?
}

/// 启用 / 禁用一项，返回改完后重新读到的这一项
#[tauri::command]
pub async fn set_autorun_enabled(app: tauri::AppHandle, id: String, enabled: bool) -> Result<Autorun, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        let programs = programs_now(&app);
        let find = |list: Vec<Autorun>| list.into_iter().find(|a| a.id == id).ok_or_else(|| tr("找不到这一项，请刷新", "Item not found; refresh").to_string());
        let a = find(autoruns::list(&programs, &Index::build()))?;
        autoruns::toggle::set_enabled(&a, enabled)?;
        find(autoruns::list(&programs, &Index::build()))
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::result(tr("切换启动项", "Toggle startup item"), &r, |a: &Autorun| tf!("{}（{}）启用 {}", "{} ({}) enabled {}", a.name, a.id, enabled));
    r
}

/// 指向的文件已经不存在的服务、驱动、计划任务、开机自启
#[tauri::command]
pub async fn scan_orphan_links(app: tauri::AppHandle) -> Result<Vec<Leftover>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let v = crate::leftovers::orphan_links::candidates(&Index::build(), &programs_now(&app));
        *app.state::<Stage6>().orphans.lock().unwrap() = v.clone();
        Ok(v)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 清理选中的孤儿项。只接受最近一次 scan_orphan_links 给出的编号。
#[tauri::command]
pub async fn clean_orphan_links(app: tauri::AppHandle, ids: Vec<usize>, mode: cleanup::DeleteMode) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let s6 = app.state::<Stage6>();
        let chosen: Vec<Leftover> =
            s6.orphans.lock().unwrap().iter().filter(|x| ids.contains(&x.id) && x.blocked.is_none()).cloned().collect();
        if chosen.is_empty() {
            return Err(tr("没有选中可以清理的项", "Nothing cleanable is selected").into());
        }
        let j = crate::leftovers::orphan_links::clean(chosen, &programs_now(&app), mode)?;
        s6.orphans.lock().unwrap().clear();
        // 关联项变了，下次重新建索引
        *app.state::<Stage2>().index.lock().unwrap() = None;
        Ok(j)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("孤儿项清理", "Orphan cleanup"), &r);
    r
}

// ======================= 垃圾清理 =======================

use crate::junk::{self, JunkItem};

#[derive(Default)]
pub struct StageJunk {
    scan: Mutex<Option<junk::Scan>>,
}

/// 扫描垃圾（只读）。软件缓存来自已算好的占用，界面应在占用算完后再调用。
#[tauri::command]
pub async fn scan_junk(app: tauri::AppHandle) -> Result<Vec<JunkItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let programs = programs_now(&app);
        let fps = app.state::<Stage2>().footprints.lock().unwrap().clone();
        let s = junk::scan(&programs, &fps);
        let items = s.items.clone();
        *app.state::<StageJunk>().scan.lock().unwrap() = Some(s);
        Ok(items)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 清理选中的行。只接受最近一次 scan_junk 给出的编号；清理时每一类都重新列一遍、重新检查。
#[tauri::command]
pub async fn clean_junk(app: tauri::AppHandle, ids: Vec<usize>, mode: cleanup::DeleteMode) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let st = app.state::<StageJunk>();
        let scan = st.scan.lock().unwrap().take().ok_or_else(|| tr("请先扫描", "Scan first").to_string())?;
        let programs = inventory::list_all();
        junk::clean(&scan, &ids, &programs, mode)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("垃圾清理", "Junk cleanup"), &r);
    r
}

/// 界面有卸载 / 批量卸载 / 强制删除 / 安装追踪在进行（命令行据此避让）
pub fn gui_busy(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    let s3 = app.state::<Stage3>();
    let busy = s3.session.lock().unwrap().is_some() || s3.batch.lock().unwrap().is_some();
    busy || tracing(app)
}

/// 命令行卸载过、还没提醒过的程序（「残留」页顶部提示）
#[tauri::command]
pub fn cli_hint() -> Option<crate::cli::CliHint> {
    crate::cli::cli_hint()
}

#[tauri::command]
pub fn dismiss_cli_hint(id: String) -> Result<(), String> {
    crate::cli::dismiss_cli_hint(&id)
}

include!("commands_disk.rs");
include!("commands_forced.rs");

include!("commands_winget.rs");
include!("commands_ext.rs");
include!("commands_trace.rs");
