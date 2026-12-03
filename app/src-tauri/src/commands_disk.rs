// 第二期 B：空间页 · 整盘扫描。是 commands.rs 的一部分（include!），共用它的 use 和状态。

use crate::diskscan::{self, DriveInfo, ScanResult, classify};

#[derive(Default)]
pub struct StageDisk {
    scan: Mutex<Option<ScanResult>>,
    cancel: Mutex<Arc<std::sync::atomic::AtomicBool>>,
    /// 每次开始扫描加一；旧扫描的结果不再写回
    generation: AtomicU64,
}

/// 本机的固定盘和可移动盘
#[tauri::command]
pub fn list_drives() -> Vec<DriveInfo> {
    diskscan::drives()
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DiskProgress {
    drive: String,
    files: u64,
    bytes: u64,
    dirs: u64,
    current: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DiskDone {
    drive: String,
    cancelled: bool,
}

/// 开始扫描一个盘（如 "C:"）。每 250 毫秒发 `disk-scan-progress`，结束发 `disk-scan-done`。
#[tauri::command]
pub fn start_disk_scan(app: tauri::AppHandle, sd: tauri::State<'_, StageDisk>, drive: String) -> Result<(), String> {
    let drive = drive.trim_end_matches('\\').to_ascii_uppercase();
    if !diskscan::drives().iter().any(|d| d.drive == drive) {
        return Err(tf!("找不到 {drive}", "{drive} not found"));
    }
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut c = sd.cancel.lock().unwrap();
        c.store(true, Ordering::SeqCst);
        *c = cancel.clone();
    }
    let gen_now = sd.generation.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        use tauri::Manager;
        let progress = Arc::new(diskscan::Progress::default());
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ticker = {
            let (app, progress, done, drive) = (app.clone(), progress.clone(), done.clone(), drive.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    let _ = app.emit(
                        "disk-scan-progress",
                        DiskProgress {
                            drive: drive.clone(),
                            files: progress.files.load(Ordering::Relaxed),
                            bytes: progress.bytes.load(Ordering::Relaxed),
                            dirs: progress.dirs.load(Ordering::Relaxed),
                            current: progress.current.lock().map(|c| c.clone()).unwrap_or_default(),
                        },
                    );
                }
            })
        };
        let (r, how) = diskscan::scan_drive(&drive, &cancel, &progress);
        crate::applog::info(&tf!(
            "扫描 {drive}（{how}）：{:.1} 秒，{} 个文件{}",
            "Scanned {drive} ({how}): {:.1} s, {} files{}",
            r.elapsed_ms as f64 / 1000.0,
            r.files,
            if r.cancelled { tr("，已取消", ", cancelled") } else { "" }
        ));
        done.store(true, Ordering::SeqCst);
        let _ = ticker.join();
        let sd = app.state::<StageDisk>();
        let cancelled = r.cancelled;
        if !cancelled && sd.generation.load(Ordering::SeqCst) == gen_now {
            *sd.scan.lock().unwrap() = Some(r);
        }
        let _ = app.emit("disk-scan-done", DiskDone { drive, cancelled });
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_disk_scan(sd: tauri::State<'_, StageDisk>) {
    sd.cancel.lock().unwrap().store(true, Ordering::SeqCst);
}

/// 盘符，如 "C:"
fn drive_of(r: &ScanResult) -> String {
    r.root.to_string_lossy().trim_end_matches('\\').to_string()
}

/// 空间页「可以清理」的项：用最近一次的列表，没有就现算一次
fn space_items(app: &tauri::AppHandle) -> Vec<SpaceItem> {
    use tauri::Manager;
    let cur = app.state::<Stage5>().items.lock().unwrap().clone();
    if !cur.is_empty() {
        return cur;
    }
    let programs = snapshot(&app.state::<State>());
    let programs = if programs.is_empty() { Arc::new(inventory::list_all()) } else { programs };
    let s2 = app.state::<Stage2>();
    let fps = s2.footprints.lock().unwrap().clone();
    let refs: Vec<String> = index(&s2).0.items.iter().map(|i| i.target.clone()).collect();
    let v = space::list(&programs, &fps, &refs);
    *app.state::<Stage5>().items.lock().unwrap() = v.clone();
    v
}

fn on_drive(path: &str, drive: &str) -> bool {
    path.len() >= drive.len() && path.is_char_boundary(drive.len()) && path[..drive.len()].eq_ignore_ascii_case(drive)
}

fn known_for(app: &tauri::AppHandle, drive: &str, items: &[SpaceItem]) -> classify::Known {
    use tauri::Manager;
    let programs = snapshot(&app.state::<State>());
    let programs = if programs.is_empty() { Arc::new(inventory::list_all()) } else { programs };
    let installs = programs
        .iter()
        .filter(|p| !p.location_guessed)
        .filter_map(|p| p.install_location.clone().map(|l| (l, p.id.clone(), p.name.clone())))
        .collect();
    let cleanable = items
        .iter()
        .filter(|x| on_drive(&x.item.target, drive) && x.item.blocked.is_none())
        .map(|x| (x.item.target.clone(), x.item.id, x.group == space::SpaceGroup::Cache))
        .collect();
    classify::Known::new(drive, installs, cleanable, crate::uninstall::procs::running_exes())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskOverview {
    drive: String,
    total: u64,
    used: u64,
    free: u64,
    segments: Vec<classify::Segment>,
    /// 程序占用还没算完，「程序」是按 Program Files 等估的
    programs_estimated: bool,
    files: u64,
    dirs: usize,
    unreadable: u32,
    elapsed_ms: u64,
    finished_at: i64,
}

/// 最近一次扫描的整盘概况；还没扫过返回 None
#[tauri::command]
pub async fn disk_overview(app: tauri::AppHandle) -> Result<Option<DiskOverview>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let drive = match app.state::<StageDisk>().scan.lock().unwrap().as_ref() {
            Some(r) => drive_of(r),
            None => return Ok(None),
        };
        let info = diskscan::drives().into_iter().find(|d| d.drive.eq_ignore_ascii_case(&drive)).ok_or(tr("这个盘不见了", "This drive is gone"))?;
        let used = info.total.saturating_sub(info.free);
        // 程序占用：去重后的安装目录 + 数据，不含缓存（缓存算在「可以清理」）
        let fps = app.state::<Stage2>().footprints.lock().unwrap().clone();
        let programs = (!fps.is_empty()).then(|| {
            let mut seen = std::collections::HashSet::new();
            fps.values()
                .flat_map(|f| f.parts.iter())
                .filter(|p| on_drive(&p.path, &drive) && seen.insert(classify::key(&p.path)))
                .map(|p| p.bytes.saturating_sub(p.cache_bytes))
                .sum::<u64>()
        });
        let items = space_items(&app);
        let k = known_for(&app, &drive, &items);
        let cleanable: Vec<(String, u64)> = items
            .into_iter()
            .filter(|x| on_drive(&x.item.target, &drive) && x.item.blocked.is_none())
            .map(|x| (x.item.target, x.item.bytes.unwrap_or(0)))
            .collect();
        let sd = app.state::<StageDisk>();
        let g = sd.scan.lock().unwrap();
        let r = g.as_ref().ok_or(tr("还没有扫描", "Not scanned yet"))?;
        let (segments, programs_estimated) = classify::segments(r, used, programs, &cleanable, &k);
        Ok(Some(DiskOverview {
            drive,
            total: info.total,
            used,
            free: info.free,
            segments,
            programs_estimated,
            files: r.files,
            dirs: r.dirs.len(),
            unreadable: r.unreadable,
            elapsed_ms: r.elapsed_ms,
            finished_at: r.finished_at,
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DiskRow {
    /// 文件夹在扫描结果里的编号；文件和合并行没有
    id: Option<u32>,
    name: String,
    path: String,
    size: u64,
    files: u64,
    /// 子文件夹数
    dirs: u32,
    modified: i64,
    is_file: bool,
    /// 合并行（「其他 N 个文件」）合并了几项；普通行是 0
    rest: u32,
    denied: bool,
    #[serde(flatten)]
    explain: classify::Explain,
    /// 不能在这里删的原因
    block: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskChildren {
    /// 面包屑：从盘根到这个文件夹
    crumbs: Vec<(u32, String)>,
    me: DiskRow,
    rows: Vec<DiskRow>,
}

const MAX_DIR_ROWS: usize = 200;
const MAX_FILE_ROWS: usize = 50;

fn dir_row(r: &ScanResult, id: u32, k: &classify::Known) -> DiskRow {
    let n = &r.dirs[id as usize];
    let path = r.path_of(id);
    DiskRow {
        id: Some(id),
        name: n.name.clone(),
        path: path.to_string_lossy().into_owned(),
        size: n.size,
        files: n.files,
        dirs: n.children.len() as u32,
        modified: n.modified,
        is_file: false,
        rest: 0,
        denied: n.denied,
        explain: classify::explain(&path, false, k),
        block: classify::block(&path, false, k),
    }
}

fn file_row(path: &std::path::Path, size: u64, modified: i64, k: &classify::Known) -> DiskRow {
    DiskRow {
        id: None,
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        size,
        files: 1,
        dirs: 0,
        modified,
        is_file: true,
        rest: 0,
        denied: false,
        explain: classify::explain(path, true, k),
        block: classify::block(path, true, k),
    }
}

fn rest_row(name: String, size: u64, files: u64, count: u32) -> DiskRow {
    DiskRow {
        id: None,
        name,
        path: String::new(),
        size,
        files,
        dirs: 0,
        modified: 0,
        is_file: false,
        rest: count,
        denied: false,
        explain: classify::Explain::default(),
        block: None,
    }
}

/// 一个文件夹下面的东西：子文件夹来自扫描结果，文件现读（扫描时不记文件，省内存）
#[tauri::command]
pub async fn disk_children(app: tauri::AppHandle, dir: u32) -> Result<DiskChildren, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let drive = app.state::<StageDisk>().scan.lock().unwrap().as_ref().map(drive_of).ok_or(tr("还没有扫描", "Not scanned yet"))?;
        let items = space_items(&app);
        let k = known_for(&app, &drive, &items);
        let sd = app.state::<StageDisk>();
        let g = sd.scan.lock().unwrap();
        let r = g.as_ref().ok_or(tr("还没有扫描", "Not scanned yet"))?;
        let node = r.dirs.get(dir as usize).filter(|n| !n.removed).ok_or(tr("这个文件夹已经不在了", "This folder is gone"))?;
        let mut crumbs = Vec::new();
        let mut i = dir;
        while i != diskscan::NO_PARENT {
            crumbs.push((i, r.dirs[i as usize].name.clone()));
            i = r.dirs[i as usize].parent;
        }
        crumbs.reverse();
        let path = r.path_of(dir);

        let mut rows: Vec<DiskRow> = node.children.iter().take(MAX_DIR_ROWS).map(|&c| dir_row(r, c, &k)).collect();
        let mut rests = Vec::new();
        if node.children.len() > MAX_DIR_ROWS {
            let more = &node.children[MAX_DIR_ROWS..];
            let size = more.iter().map(|&c| r.dirs[c as usize].size).sum();
            let files = more.iter().map(|&c| r.dirs[c as usize].files).sum();
            rests.push(rest_row(tf!("其他 {} 个文件夹", "{} other folders", more.len()), size, files, more.len() as u32));
        }
        let mut files: Vec<(std::path::PathBuf, u64, i64)> = std::fs::read_dir(&path)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_type().map(|t| !t.is_dir() && !t.is_symlink()).unwrap_or(false))
                    .filter_map(|e| {
                        let m = e.metadata().ok()?;
                        let mt = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
                        Some((e.path(), m.len(), mt))
                    })
                    .collect()
            })
            .unwrap_or_default();
        files.sort_by(|a, b| b.1.cmp(&a.1));
        if files.len() > MAX_FILE_ROWS {
            let more = files.split_off(MAX_FILE_ROWS);
            let size = more.iter().map(|f| f.1).sum();
            rests.push(rest_row(tf!("其他 {} 个文件", "{} other files", more.len()), size, more.len() as u64, more.len() as u32));
        }
        rows.extend(files.iter().map(|f| file_row(&f.0, f.1, f.2, &k)));
        rows.sort_by(|a, b| b.size.cmp(&a.size));
        rows.extend(rests);
        Ok(DiskChildren { crumbs, me: dir_row(r, dir, &k), rows })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 最大的文件（最多 500 个）
#[tauri::command]
pub async fn disk_top_files(app: tauri::AppHandle) -> Result<Vec<DiskRow>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let sd = app.state::<StageDisk>();
        let (drive, top) = {
            let g = sd.scan.lock().unwrap();
            let r = g.as_ref().ok_or(tr("还没有扫描", "Not scanned yet"))?;
            (drive_of(r), r.top_files.clone())
        };
        let items = space_items(&app);
        let k = known_for(&app, &drive, &items);
        Ok::<_, String>(top.iter().map(|f| file_row(std::path::Path::new(&f.path), f.size, f.modified, &k)).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 按文件类型
#[tauri::command]
pub fn disk_by_type(sd: tauri::State<'_, StageDisk>) -> Result<classify::ByType, String> {
    let g = sd.scan.lock().unwrap();
    let r = g.as_ref().ok_or(tr("还没有扫描", "Not scanned yet"))?;
    Ok(classify::by_type(&r.by_ext, 60))
}

/// 把一个文件或文件夹放进回收站（只走回收站，不提供永久删除）。记进卸载历史，可以还原。
#[tauri::command]
pub async fn recycle_path(app: tauri::AppHandle, path: String) -> Result<Journal, String> {
    let r = tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let drive: String = path.chars().take(2).collect();
        let items = space_items(&app);
        let k = known_for(&app, &drive, &items);
        let sd = app.state::<StageDisk>();
        let mut scan = sd.scan.lock().unwrap();
        let j = recycle_one(std::path::Path::new(&path), &k, scan.as_mut())?;
        drop(scan);
        if j.items.iter().any(|e| e.status == cleanup::journal::Status::Done) {
            // 「可以清理」的列表也可能变了，下次重新算
            app.state::<Stage5>().items.lock().unwrap().clear();
        }
        Ok(j)
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::applog::journal(tr("空间页删除", "Delete from Space page"), &r);
    r
}

/// 把一个文件或文件夹放进回收站，记一条卸载历史（来源「空间」）；成功后从扫描结果里减掉
pub(crate) fn recycle_one(p: &std::path::Path, k: &classify::Known, scan: Option<&mut ScanResult>) -> Result<Journal, String> {
    let path = p.to_string_lossy().into_owned();
    let meta = std::fs::symlink_metadata(p).map_err(|_| tr("已经不存在了", "No longer exists").to_string())?;
    let is_file = !meta.is_dir();
    if let Some(why) = classify::block(p, is_file, k) {
        return Err(tf!("不能删除：{why}", "Can't delete: {why}"));
    }
    let bytes = if is_file { Some(meta.len()) } else { scan.as_ref().and_then(|r| r.find(p).map(|i| r.dirs[i as usize].size)) };
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
    let l = Leftover {
        id: 0,
        kind: if is_file { crate::leftovers::LeftoverKind::File } else { crate::leftovers::LeftoverKind::Dir },
        target: path.clone(),
        value: None,
        name: None,
        bytes,
        confidence: crate::leftovers::Confidence::High,
        reason: tr("在空间页手动删除", "Deleted manually on the Space page").into(),
        checked: true,
        blocked: None,
        driver: false,
    };
    let mut j = Journal::new(name, None, None);
    j.source = Some("space".into());
    j.ran_uninstaller = false;
    cleanup::delete_files(&[&l], &mut j, cleanup::DeleteMode::Recycle, &|q| cleanup::guard::check_path(q, &k.install_dirs))?;
    if j.items.iter().any(|e| e.status == cleanup::journal::Status::Done) {
        if let Some(r) = scan {
            r.forget(p);
        }
    }
    Ok(j)
}
