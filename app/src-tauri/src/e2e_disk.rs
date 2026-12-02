// 第二期 B：整盘扫描 + 空间页「删除…」（放进回收站、记历史、从历史还原、受保护的位置删不掉）
// 由 e2e.rs 末尾 include!；只在 Windows Sandbox 里运行

/// 空间页 · 整盘扫描：在 C:\UPDiskE2E 造一棵树扫描、核对大小；放进回收站再还原；保护规则；整个 C 盘扫一遍；取消
#[test]
#[ignore]
fn disk_e2e() {
    use crate::commands::recycle_one;
    use crate::diskscan::{self, classify};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    let in_sandbox = std::env::var("USERNAME").as_deref() == Ok("WDAGUtilityAccount")
        && std::env::var("UP_SANDBOX").as_deref() == Ok("1");
    assert!(in_sandbox, "只能在 Windows Sandbox 里运行");
    let out = PathBuf::from(std::env::var("UP_OUT").expect("UP_OUT"));
    let mut r = Report { text: String::new(), fails: 0 };

    const MB: u64 = 1024 * 1024;
    let root = PathBuf::from(r"C:\UPDiskE2E");
    let _ = fs::remove_dir_all(&root);
    let put = |rel: &str, bytes: u64| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, vec![3u8; bytes as usize]).unwrap();
    };
    put(r"big\movie.mkv", 30 * MB);
    put(r"big\setup.exe", 5 * MB);
    put(r"docs\x.txt", MB);
    put(r"docs\a\x.txt", MB);
    put(r"docs\a\b\x.txt", MB);
    put(r"App\app.exe", 2 * MB);
    for i in 0..2000 {
        put(&format!(r"many\d{}\f{i}.dat", i % 40), 1024);
    }
    let expected = 30 * MB + 5 * MB + 3 * MB + 2 * MB + 2000 * 1024;
    // 指回自己的目录联接：不能跟进去（否则大小翻倍或死循环）
    let junction = root.join("loop");
    let mk = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J", &junction.to_string_lossy(), &root.to_string_lossy()])
        .output();
    r.check(mk.map(|o| o.status.success()).unwrap_or(false) && junction.exists(), "建了一个指回自己的目录联接");

    // ---------- 扫描这棵树 ----------
    let cancel = AtomicBool::new(false);
    let progress = diskscan::Progress::default();
    let mut res = diskscan::scan(&root, &cancel, &progress);
    r.line(format!(
        "扫描 {}：{} 字节，{} 个文件，{} 个文件夹，{} ms",
        root.display(), res.dirs[0].size, res.files, res.dirs.len(), res.elapsed_ms
    ));
    r.check(!res.cancelled, "没有被取消");
    r.check(res.dirs[0].size == expected, format!("总大小对得上（{} = {}），联接没有算进去", res.dirs[0].size, expected));
    r.check(res.files == 2006, format!("文件数 2006（实际 {}）", res.files));
    r.check(res.top_files.first().map(|f| f.path.ends_with("movie.mkv")).unwrap_or(false), "最大的文件是 movie.mkv");
    r.check(res.by_ext.get(".mkv").map(|e| e.bytes) == Some(30 * MB), ".mkv 一共 30 MB");
    r.check(res.by_ext.get(".dat").map(|e| e.files) == Some(2000), ".dat 2000 个");
    let docs = res.find(&root.join("docs"));
    r.check(docs.map(|i| res.dirs[i as usize].size) == Some(3 * MB), "docs 文件夹 3 MB（含子文件夹）");
    r.check(res.find(&root.join("loop")).is_none(), "联接没有出现在树里");
    r.check(progress.files.load(Ordering::Relaxed) == 2006, "进度里的文件数对得上");

    // ---------- 保护规则 ----------
    let k = classify::Known::new(
        "C:",
        vec![(root.join("App").to_string_lossy().into_owned(), "fake-app".into(), "UPDisk App".into())],
        vec![],
        crate::uninstall::procs::running_exes(),
    );
    let blocked = |p: &str, is_file: bool| classify::block(Path::new(p), is_file, &k);
    let app_block = blocked(&root.join("App").to_string_lossy(), false);
    r.check(app_block.as_deref().map(|s| s.contains("UPDisk App")).unwrap_or(false), format!("已安装程序的目录不能删：{app_block:?}"));
    for (p, f) in [(r"C:\", false), (r"C:\Windows", false), (r"C:\Windows\System32", false), (r"C:\pagefile.sys", true), (r"C:\Program Files", false), (r"C:\Users", false)] {
        let b = blocked(p, f);
        r.check(b.is_some(), format!("{p} 不能删：{b:?}"));
    }
    r.check(blocked(&root.join(r"big\movie.mkv").to_string_lossy(), true).is_none(), "普通文件可以删");
    let e = recycle_one(&root.join("App"), &k, Some(&mut res));
    r.check(e.is_err() && root.join(r"App\app.exe").exists(), format!("删安装目录被拒绝，文件还在：{:?}", e.err()));

    // ---------- 删一个文件，再还原 ----------
    let movie = root.join(r"big\movie.mkv");
    match recycle_one(&movie, &k, Some(&mut res)) {
        Ok(mut j) => {
            let done = j.items.iter().any(|e| e.status == Status::Done && e.recycled.is_some());
            r.check(done && !movie.exists(), "movie.mkv 放进了回收站");
            r.check(j.source.as_deref() == Some("space") && !j.ran_uninstaller, "历史记录来源是「空间」");
            r.check(Journal::load(&j.id).is_ok(), "历史记录写到了磁盘");
            r.check(res.dirs[0].size == expected - 30 * MB, "扫描结果里减掉了 30 MB");
            r.check(!res.top_files.iter().any(|f| f.path.ends_with("movie.mkv")), "最大的文件里没有它了");
            let u = cleanup::undo(&mut j);
            r.check(u.is_ok() && movie.exists() && fs::metadata(&movie).map(|m| m.len()).unwrap_or(0) == 30 * MB, format!("从历史还原 movie.mkv：{u:?}"));
        }
        Err(e) => r.check(false, format!("删除 movie.mkv 失败：{e}")),
    }

    // ---------- 删一个文件夹，再还原 ----------
    let docs_dir = root.join("docs");
    let before = res.dirs[0].size;
    match recycle_one(&docs_dir, &k, Some(&mut res)) {
        Ok(mut j) => {
            r.check(!docs_dir.exists(), "docs 文件夹放进了回收站");
            r.check(j.items.first().and_then(|e| e.bytes) == Some(3 * MB), "历史里记了文件夹大小 3 MB");
            r.check(res.dirs[0].size == before - 3 * MB && res.find(&docs_dir).is_none(), "扫描结果里去掉了 docs");
            let u = cleanup::undo(&mut j);
            r.check(u.is_ok() && docs_dir.join(r"a\b\x.txt").exists(), format!("从历史还原 docs：{u:?}"));
        }
        Err(e) => r.check(false, format!("删除 docs 失败：{e}")),
    }
    let gone = recycle_one(&root.join("nope.bin"), &k, Some(&mut res));
    r.check(gone.is_err(), format!("不存在的路径报错：{:?}", gone.err()));

    // ---------- 取消 ----------
    let cancel = AtomicBool::new(false);
    let progress = diskscan::Progress::default();
    let t = Instant::now();
    let c = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            cancel.store(true, Ordering::Relaxed);
        });
        diskscan::scan(Path::new(r"C:\"), &cancel, &progress)
    });
    r.check(c.cancelled && t.elapsed() < Duration::from_secs(10), format!("扫描 C 盘 0.3 秒后取消，{} ms 内返回", t.elapsed().as_millis()));

    // ---------- 整个 C 盘 ----------
    let cancel = AtomicBool::new(false);
    let progress = diskscan::Progress::default();
    let full = diskscan::scan(Path::new(r"C:\"), &cancel, &progress);
    r.line(format!(
        "整个 C 盘：{:.1} 秒，{} 个文件，{} 个文件夹，{:.1} GB，读不了 {} 个",
        full.elapsed_ms as f64 / 1000.0, full.files, full.dirs.len(), full.dirs[0].size as f64 / 1e9, full.unreadable
    ));
    r.check(!full.cancelled && full.files > 10_000, "C 盘扫完了，文件数正常");
    r.check(full.find(Path::new(r"C:\Windows")).is_some() && full.find(Path::new(r"C:\UPDiskE2E")).is_some(), "Windows 和测试文件夹都在树里");
    mft_vs_walk(&mut r, &full);

    let ok_drives = diskscan::drives();
    r.check(ok_drives.iter().any(|d| d.drive == "C:" && d.system && d.total > 0), "列出了系统盘 C:");

    let _ = fs::remove_dir(&junction);
    let _ = fs::remove_dir_all(&root);
    r.line(format!("=== {} 项失败 ===", r.fails));
    std::fs::write(out.join("report-disk.txt"), &r.text).unwrap();
    assert_eq!(r.fails, 0, "有检查没通过，见 report-disk.txt");
}

/// 读主文件表的扫描和逐个文件夹的扫描对比：特意造了硬链接（含 300 个名字、会用到扩展记录的）、符号链接、
/// 目录联接、备用数据流、中文名，要求这个文件夹完全一致；整个 C 盘的文件数和大小要接近。
fn mft_vs_walk(r: &mut Report, walk_full: &crate::diskscan::ScanResult) {
    use crate::diskscan::{self, ScanResult};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    let root = PathBuf::from(r"C:\UPMftE2E");
    let _ = fs::remove_dir_all(&root);
    let put = |rel: &str, bytes: usize| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, vec![5u8; bytes]).unwrap();
    };
    put(r"a\small.txt", 10); // 常驻在记录里的小文件
    put(r"a\big.bin", 3 * 1024 * 1024);
    put(r"a\b\c\deep.log", 4096);
    put(r"中文 文件夹\报告.docx", 12345);
    put(r"a very long folder name that has no short 8.3 alias for sure\x.dat", 777);
    put(r"empty-dir\.keep", 0);
    fs::create_dir_all(root.join("really-empty")).unwrap();
    // 备用数据流：不算进文件大小
    let _ = fs::write(root.join(r"a\small.txt:zone"), vec![1u8; 5000]);
    // 硬链接：同一个文件夹里 300 个名字，NTFS 会把多出来的名字放进扩展记录
    put(r"links\orig.bin", 2048);
    for i in 0..300 {
        let _ = fs::hard_link(root.join(r"links\orig.bin"), root.join(format!(r"links\link{i:03}.bin")));
    }
    // 另一个文件夹里也有一个名字
    let _ = fs::hard_link(root.join(r"links\orig.bin"), root.join(r"a\also-orig.bin"));
    // 符号链接和目录联接：都不算
    let _ = std::process::Command::new("cmd").args(["/c", "mklink", &root.join("sym.bin").to_string_lossy(), &root.join(r"a\big.bin").to_string_lossy()]).output();
    let _ = std::process::Command::new("cmd").args(["/c", "mklink", "/J", &root.join("junc").to_string_lossy(), r"C:\Windows"]).output();
    r.check(root.join("sym.bin").exists() && root.join("junc").exists(), "建了符号链接和目录联接");

    let walk = diskscan::scan(&root, &AtomicBool::new(false), &diskscan::Progress::default());
    let progress = diskscan::Progress::default();
    let mft = match diskscan::mft::scan(Path::new(r"C:\"), &AtomicBool::new(false), &progress) {
        Ok(m) => m,
        Err(e) => {
            r.check(false, format!("读主文件表失败：{e}"));
            return;
        }
    };
    r.line(format!(
        "主文件表：{:.1} 秒，{} 个文件，{} 个文件夹，{:.1} GB；逐个文件夹：{:.1} 秒，{} 个文件，{:.1} GB",
        mft.elapsed_ms as f64 / 1000.0, mft.files, mft.dirs.len(), mft.dirs[0].size as f64 / 1e9,
        walk_full.elapsed_ms as f64 / 1000.0, walk_full.files, walk_full.dirs[0].size as f64 / 1e9
    ));

    // 这个文件夹：逐项一致
    fn subtree(s: &ScanResult, id: u32, prefix: &str, out: &mut Vec<String>) {
        let d = &s.dirs[id as usize];
        out.push(format!("{prefix} size={} files={} own={}/{}", d.size, d.files, d.own_size, d.own_files));
        let mut kids: Vec<u32> = d.children.clone();
        kids.sort_by_key(|&c| s.dirs[c as usize].name.to_lowercase());
        for c in kids {
            subtree(s, c, &format!("{prefix}\\{}", s.dirs[c as usize].name), out);
        }
    }
    let mut a = Vec::new();
    subtree(&walk, 0, "", &mut a);
    let mut b = Vec::new();
    match mft.find(&root) {
        Some(id) => subtree(&mft, id, "", &mut b),
        None => r.check(false, r"主文件表的结果里找不到 C:\UPMftE2E"),
    }
    r.check(walk.files == 308, format!("逐个文件夹：308 个文件（实际 {}）", walk.files));
    if a == b {
        r.check(true, format!(r"C:\UPMftE2E 两种方式逐个文件夹完全一致（{} 个文件夹）", a.len()));
    } else {
        r.check(false, r"C:\UPMftE2E 两种方式不一致：");
        for l in &a {
            if !b.contains(l) {
                r.line(format!("    逐个文件夹有、主文件表没有：{l}"));
            }
        }
        for l in &b {
            if !a.contains(l) {
                r.line(format!("    主文件表有、逐个文件夹没有：{l}"));
            }
        }
    }
    let big = mft.top_files.iter().find(|f| f.path.eq_ignore_ascii_case(r"C:\UPMftE2E\a\big.bin"));
    r.check(big.is_some_and(|f| f.size == 3 * 1024 * 1024 && f.modified > 0), "最大文件里有 big.bin，大小和时间都对");
    r.check(!mft.top_files.iter().any(|f| f.path.contains('$')), "最大文件里没有 NTFS 元文件");
    r.check(mft.find(&root.join("junc")).is_none() && mft.find(Path::new(r"C:\$Extend")).is_none(), "目录联接和 $Extend 不在树里");

    // 整个盘只记录不判定：沙盒的 C:\Windows 等是映射主机文件的占位记录（WCI 重解析点），主文件表里大小是 0。
    // 真实电脑上的整盘对比用 perf.rs 里的 mft_host_compare（管理员终端里手动运行）。
    r.line("整盘对比（沙盒里只记录，不判定）：");
    for &c in &mft.dirs[0].children {
        let m = &mft.dirs[c as usize];
        let w = walk_full.find(&PathBuf::from(format!(r"C:\{}", m.name))).map(|i| &walk_full.dirs[i as usize]);
        let (wf, ws) = w.map(|w| (w.files, w.size)).unwrap_or((0, 0));
        if m.files != wf || m.size != ws {
            r.line(format!("    {:<28} 主文件表 {} 个 / {} 字节，逐个文件夹 {} 个 / {} 字节", m.name, m.files, m.size, wf, ws));
        }
    }
    r.check(mft.find(Path::new(r"C:\Windows")).is_some(), r"C:\Windows 在树里");
    r.check(mft.elapsed_ms < walk_full.elapsed_ms, "主文件表比逐个文件夹快");

    // 取消
    let cancel = AtomicBool::new(true);
    let c = diskscan::mft::scan(Path::new(r"C:\"), &cancel, &diskscan::Progress::default());
    r.check(c.is_ok_and(|c| c.cancelled), "取消后马上返回");
    // 不是盘根：报错（调用方会退回逐个文件夹）
    r.check(diskscan::mft::scan(&root, &AtomicBool::new(false), &diskscan::Progress::default()).is_err(), "不是整个盘时报错");
    // scan_drive 在管理员下用主文件表
    let (_, how) = diskscan::scan_drive("C:", &AtomicBool::new(false), &diskscan::Progress::default());
    r.check(how == "主文件表", format!("整盘扫描用的是：{how}"));

    let _ = fs::remove_dir(root.join("junc"));
    let _ = fs::remove_file(root.join("sym.bin"));
    let _ = fs::remove_dir_all(&root);
}
