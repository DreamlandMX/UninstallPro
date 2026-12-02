//! 性能测量：只读，按界面打开各页时的顺序把后端的扫描跑一遍并计时。
//! 手动运行：cargo test --release --lib perf_report -- --ignored --nocapture
//! 结果写到 stdout，不改动电脑上的任何东西。

#[cfg(test)]
mod tests {
    use crate::footprint;
    use crate::inventory;
    use crate::links::Index;
    use rayon::prelude::*;
    use std::time::Instant;

    fn time<T>(what: &str, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let r = f();
        println!("{:<28} {:>8.2} s", what, t.elapsed().as_secs_f64());
        r
    }

    #[cfg(windows)]
    fn peak_mb() -> f64 {
        use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS::default();
        unsafe {
            let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        }
        c.PeakWorkingSetSize as f64 / 1024.0 / 1024.0
    }

    /// 只读，要管理员：同一个盘用读主文件表和逐个文件夹各扫一遍，对比文件数和大小，列出差别大的顶层文件夹。
    /// 在管理员终端里运行：cargo test --release --lib mft_host_compare -- --ignored --nocapture
    /// 可以用环境变量 UP_DRIVE 指定盘（默认系统盘）。
    #[test]
    #[ignore]
    fn mft_host_compare() {
        use crate::diskscan::{self, Progress};
        use std::path::{Path, PathBuf};
        use std::sync::atomic::AtomicBool;
        assert!(crate::elevation::is_elevated(), "要在「以管理员身份运行」的终端里运行");
        let drive = std::env::var("UP_DRIVE").or_else(|_| std::env::var("SystemDrive")).unwrap_or_else(|_| "C:".into());
        let root = PathBuf::from(format!("{drive}\\"));
        let m = time("读主文件表", || diskscan::mft::scan(&root, &AtomicBool::new(false), &Progress::default())).expect("读主文件表失败");
        let w = time("逐个文件夹", || diskscan::scan(&root, &AtomicBool::new(false), &Progress::default()));
        println!("主文件表：{} 个文件，{} 个文件夹，{:.2} GB", m.files, m.dirs.len(), m.dirs[0].size as f64 / 1e9);
        println!("逐个文件夹：{} 个文件，{} 个文件夹，{:.2} GB，读不了 {} 个文件夹", w.files, w.dirs.len(), w.dirs[0].size as f64 / 1e9, w.unreadable);
        // 往下钻两层，列出差别大于 1% 或 100 MB 的文件夹
        fn walk(m: &diskscan::ScanResult, w: &diskscan::ScanResult, id: u32, depth: usize) {
            for &c in &m.dirs[id as usize].children {
                let p = m.path_of(c);
                let a = &m.dirs[c as usize];
                let (wf, ws) = w.find(&p).map(|i| (w.dirs[i as usize].files, w.dirs[i as usize].size)).unwrap_or((0, 0));
                let big = a.size.abs_diff(ws) > 100 * 1024 * 1024 || a.files.abs_diff(wf) * 100 > wf.max(100);
                if big {
                    println!("  {:<70} 主文件表 {:>9} 个 {:>8.2} GB｜逐个文件夹 {:>9} 个 {:>8.2} GB", p.display(), a.files, a.size as f64 / 1e9, wf, ws as f64 / 1e9);
                    if depth < 2 {
                        walk(m, w, c, depth + 1);
                    }
                }
            }
        }
        walk(&m, &w, 0, 0);
        let fd = m.files.abs_diff(w.files) as f64 / w.files.max(1) as f64;
        let sd = m.dirs[0].size.abs_diff(w.dirs[0].size) as f64 / w.dirs[0].size.max(1) as f64;
        println!("差别：文件数 {:.2}%，大小 {:.2}%", fd * 100.0, sd * 100.0);
        assert!(m.find(Path::new(&format!(r"{drive}\Windows"))).is_some());
        assert!(fd < 0.03 && sd < 0.05, "差别太大");
    }

    #[test]
    #[ignore]
    fn perf_report() {
        println!("管理员：{}", crate::elevation::is_elevated());
        let programs = time("程序列表", inventory::list_all);
        println!("  {} 个程序", programs.len());
        let icons = time("全部图标", || {
            programs.par_iter().filter_map(|p| p.icon_source.as_ref()).filter_map(inventory::icons::load).count()
        });
        println!("  {icons} 个图标");
        time("最近使用时间", || inventory::usage::last_used(&programs));
        let idx = time("关联项索引", Index::build);
        time("每个程序的关联项", || programs.iter().map(|p| crate::links::counts(&idx.for_program(p))).count());
        time("真实占用（全部程序）", || {
            let (cands, _) = footprint::locate::locate_all(&programs);
            let nested = footprint::locate::nested_claims(&cands);
            cands
                .par_iter()
                .flatten()
                .map(|c| {
                    let skip = nested.get(&footprint::locate::path_key(&c.path)).cloned().unwrap_or_default();
                    footprint::size::measure_excluding(&c.path, true, skip, &|| false).bytes
                })
                .sum::<u64>()
        });
        time("注册表扫描", || crate::registry::scan(&programs).len());
        time("垃圾扫描", || crate::junk::scan(&programs, &Default::default()).items.len());
        time("启动项与服务", || crate::autoruns::list(&programs, &idx).len());
        time("孤儿项", || crate::leftovers::orphan_links::candidates(&idx, &programs).len());
        time("浏览器扩展", || crate::browser_ext::list().len());
        time("可疑标记（验证签名）", || crate::inventory::suspect::scan(&programs).len());
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let progress = crate::diskscan::Progress::default();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        time(&format!("整盘扫描 {drive}"), || {
            crate::diskscan::scan(std::path::Path::new(&format!("{drive}\\")), &cancel, &progress)
        });
        println!(
            "  {} 个文件，{} 个文件夹，{:.1} GB",
            progress.files.load(std::sync::atomic::Ordering::Relaxed),
            progress.dirs.load(std::sync::atomic::Ordering::Relaxed),
            progress.bytes.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e9
        );
        #[cfg(windows)]
        println!("峰值内存 {:.0} MB", peak_mb());
    }
}
