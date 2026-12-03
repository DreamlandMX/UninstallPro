//! 读取已安装程序：注册表卸载项 + 商店应用，以及图标和最近运行时间。

pub mod appx;
pub mod icons;
pub mod model;
pub mod parse;
pub mod registry;
pub mod signature;
pub mod suspect;
pub mod usage;

pub use model::Program;

/// 读取完整程序列表。某一来源失败时只记录日志，不影响其它来源。
pub fn list_all() -> Vec<Program> {
    let mut out = registry::list();
    match appx::list() {
        Ok(apps) => out.extend(apps),
        Err(e) => eprintln!("{}", tf!("读取商店应用失败: {e}", "Reading Store apps failed: {e}")),
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.to_str().map(str::to_string)) {
        for p in &mut out {
            p.is_self = is_self(p, &exe);
        }
    }
    out
}

/// 卸载项指向的就是正在运行的这个 exe：安装位置包含它，或卸载命令在同一个文件夹里
pub fn is_self(p: &model::Program, exe: &str) -> bool {
    let Some(dir) = std::path::Path::new(exe).parent().and_then(|d| d.to_str()) else { return false };
    let loc = p.install_location.as_deref().is_some_and(|l| !l.trim().is_empty() && parse::path_under(exe, l.trim().trim_matches('"')));
    let cmd = p
        .uninstall_cmd
        .as_deref()
        .and_then(parse::exe_from_command)
        .and_then(|e| e.parent().and_then(|d| d.to_str()).map(|d| d.eq_ignore_ascii_case(dir)))
        .unwrap_or(false);
    loc || cmd
}

#[cfg(test)]
mod self_tests {
    use crate::leftovers::orphan_files::tests::program;
    use std::path::Path;

    #[test]
    fn detects_itself() {
        let exe = r"C:\Program Files\UninstallPro\UninstallPro.exe";
        let mut p = program("UninstallPro", Some("UninstallPro"), Some(Path::new(r"C:\Program Files\UninstallPro")));
        assert!(super::is_self(&p, exe));
        p.install_location = None;
        p.uninstall_cmd = Some(r#""C:\Program Files\UninstallPro\uninstall.exe""#.into());
        assert!(super::is_self(&p, exe));
        // 同名但在别处的不算；名字像的前缀目录也不算
        let other = program("UninstallPro", None, Some(Path::new(r"D:\Tools\UninstallPro")));
        assert!(!super::is_self(&other, exe));
        let prefix = program("X", None, Some(Path::new(r"C:\Program Files\Uninstall")));
        assert!(!super::is_self(&prefix, exe));
    }
}

#[cfg(test)]
mod smoke {
    /// 在本机实际读一次，打印统计；`cargo test --lib smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_machine() {
        let t = std::time::Instant::now();
        let all = super::list_all();
        let t_list = t.elapsed();
        let count = |c| all.iter().filter(|p| p.category == c).count();
        use super::model::Category::*;
        println!("list: {} programs in {:?} (program {}, store {}, system {})",
            all.len(), t_list, count(Program), count(Store), count(System));
        let t = std::time::Instant::now();
        let icons = all.iter().filter_map(|p| p.icon_source.as_ref()).filter_map(super::icons::load).count();
        println!("icons: {icons}/{} in {:?}", all.len(), t.elapsed());
        for p in all.iter().filter(|p| p.category != System) {
            if p.icon_source.as_ref().and_then(super::icons::load).is_none() {
                println!("  NO ICON [{:?}] {} | {}", p.category, p.name, p.install_location.as_deref().unwrap_or("-"));
            }
        }
        let t = std::time::Instant::now();
        let used = super::usage::last_used(&all);
        println!("last used: {}/{} in {:?}", used.len(), all.len(), t.elapsed());
        println!("no location: {}", all.iter().filter(|p| p.install_location.is_none()).count());
        for p in all.iter().take(400) {
            println!("  [{:?}] {} | {} | {} | {}", p.category, p.name,
                p.publisher.as_deref().unwrap_or("-"),
                p.install_location.as_deref().unwrap_or("-"),
                used.get(&p.id).map(|&ms| super::parse::unix_ms_to_date(ms)).unwrap_or_default());
        }
    }
}

#[cfg(test)]
mod smoke2 {
    use rayon::prelude::*;

    /// `cargo test --release --lib smoke2 -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn stage2_real_machine() {
        let all = super::list_all();
        let t = std::time::Instant::now();
        let (cands, claims) = crate::footprint::locate::locate_all(&all);
        let nested = crate::footprint::locate::nested_claims(&cands);
        println!("locate: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let mut sized: Vec<(u64, usize, Vec<(String, u64, u64, bool)>)> = all
            .par_iter()
            .zip(cands.par_iter())
            .enumerate()
            .map(|(i, (_, cs))| {
                let parts: Vec<_> = cs
                    .iter()
                    .map(|c| {
                        let skip = nested.get(&crate::footprint::locate::path_key(&c.path)).cloned().unwrap_or_default();
                        let m = crate::footprint::size::measure_excluding(&c.path, true, skip, &|| false);
                        let shared = claims.get(&crate::footprint::locate::path_key(&c.path)).copied().unwrap_or(0) > 1;
                        (format!("{:?} {}", c.kind, c.path.display()), m.bytes, m.cache_bytes, shared)
                    })
                    .collect();
                (parts.iter().map(|p| p.1).sum(), i, parts)
            })
            .collect();
        println!("size: {:?}", t.elapsed());
        sized.sort_by(|a, b| b.0.cmp(&a.0));
        for (total, i, parts) in sized.iter().take(25) {
            println!("{:>8.2} GB  {}", *total as f64 / 1e9, all[*i].name);
            for (p, b, c, s) in parts {
                println!("      {:>9.1} MB cache {:>7.1} MB {} {}", *b as f64 / 1e6, *c as f64 / 1e6, if *s { "[shared]" } else { "" }, p);
            }
        }
        let t = std::time::Instant::now();
        let idx = crate::links::Index::build();
        let roots = crate::links::regkeys::SoftwareRoots::scan();
        println!("link index: {} items in {:?}", idx.items.len(), t.elapsed());
        let mut kinds = std::collections::HashMap::new();
        for it in &idx.items { *kinds.entry(format!("{:?}", it.kind)).or_insert(0) += 1; }
        println!("kinds: {kinds:?}");
        let t = std::time::Instant::now();
        let mut shown = 0;
        for p in &all {
            let items = idx.for_program(p);
            let regs = crate::links::regkeys::for_program(p, &roots, &items);
            if items.is_empty() && regs.len() <= 1 { continue; }
            if shown < 30 {
                println!("== {} ({} links, {} reg)", p.name, items.len(), regs.len());
                for it in items.iter().take(6) { println!("   {:?} {} -> {}", it.kind, it.name, it.target); }
                for r in regs.iter().take(6) { println!("   REG {} [{}] {}", r.path, r.values, r.why); }
            }
            shown += 1;
        }
        println!("details for all: {:?}, programs with links/regs: {shown}", t.elapsed());
    }
}
