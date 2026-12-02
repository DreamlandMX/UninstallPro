//! 最近使用时间：Prefetch（需要管理员）+ UserAssist（当前用户），取两者中较晚的。

use super::model::{Kind, Program};
use super::parse;
use std::collections::HashMap;
use std::path::Path;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

/// 每个程序最多看多少个文件 / 几层目录，防止 InstallLocation 指向巨大目录时卡住
const MAX_ENTRIES: usize = 400;
const MAX_DEPTH: usize = 2;

struct Run {
    /// UserAssist 里展开后的完整路径（大写），Prefetch 没有
    path: Option<String>,
    ms: i64,
}

/// 返回 程序 id → 最近运行（Unix 毫秒）
pub fn last_used(programs: &[Program]) -> HashMap<String, i64> {
    // exe 名（大写）→ 运行记录
    let mut runs: HashMap<String, Vec<Run>> = HashMap::new();
    // 商店应用：AppUserModelID 前缀（family!）→ 时间
    let mut aumid: HashMap<String, i64> = HashMap::new();
    read_prefetch(&mut runs);
    read_userassist(&mut runs, &mut aumid);

    // 每个程序拥有的 exe 名；同一个 exe 名属于多个程序时无法区分，丢弃
    let owned: Vec<(usize, Vec<String>)> = programs
        .iter()
        .enumerate()
        .filter(|(_, p)| p.kind != Kind::Appx)
        .map(|(i, p)| (i, exe_names(p)))
        .collect();
    let mut owners: HashMap<&str, usize> = HashMap::new();
    for (_, names) in &owned {
        for n in names {
            *owners.entry(n.as_str()).or_default() += 1;
        }
    }

    let mut out = HashMap::new();
    for (i, names) in &owned {
        let p = &programs[*i];
        let loc = p.install_location.as_deref();
        let mut best: Option<i64> = None;
        for n in names {
            let Some(rs) = runs.get(n) else { continue };
            let unique = owners.get(n.as_str()) == Some(&1);
            for r in rs {
                // 有完整路径时必须在安装目录下；只有名字时要求这个名字只属于一个程序
                let ok = match (&r.path, loc) {
                    (Some(path), Some(l)) => parse::path_under(path, l),
                    _ => unique,
                };
                if ok {
                    best = Some(best.map_or(r.ms, |b| b.max(r.ms)));
                }
            }
        }
        if let Some(ms) = best {
            out.insert(p.id.clone(), ms);
        }
    }

    for p in programs.iter().filter(|p| p.kind == Kind::Appx) {
        let Some(fam) = &p.family_name else { continue };
        if let Some(&ms) = aumid.get(&fam.to_ascii_uppercase()) {
            out.insert(p.id.clone(), ms);
        }
    }
    out
}

/// 程序的候选 exe 名：DisplayIcon 指向的 exe + 安装目录下两层内的 exe
fn exe_names(p: &Program) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(super::model::IconSource::Resource { path, .. }) = &p.icon_source {
        if let Some(n) = exe_file_name(path) {
            names.push(n);
        }
    }
    if let Some(loc) = &p.install_location {
        let mut budget = MAX_ENTRIES;
        collect_exes(Path::new(loc), 0, &mut budget, &mut names);
    }
    names.retain(|n| !parse::is_background_exe(n));
    names.sort();
    names.dedup();
    names
}

fn exe_file_name(p: &Path) -> Option<String> {
    let n = p.file_name()?.to_string_lossy().to_ascii_uppercase();
    n.ends_with(".EXE").then_some(n)
}

fn collect_exes(dir: &Path, depth: usize, budget: &mut usize, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && !ft.is_symlink() {
            subdirs.push(e.path());
        } else if ft.is_file() {
            if let Some(n) = exe_file_name(&e.path()) {
                out.push(n);
            }
        }
    }
    if depth < MAX_DEPTH {
        for d in subdirs {
            collect_exes(&d, depth + 1, budget, out);
        }
    }
}

fn read_prefetch(runs: &mut HashMap<String, Vec<Run>>) {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    // 未提权时会因权限不足读不到，直接跳过
    let Ok(rd) = std::fs::read_dir(Path::new(&windir).join("Prefetch")) else { return };
    for e in rd.flatten() {
        let fname = e.file_name().to_string_lossy().into_owned();
        let Some(exe) = parse::prefetch_exe_name(&fname) else { continue };
        let Some(ms) = e
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
        else {
            continue;
        };
        runs.entry(exe).or_default().push(Run { path: None, ms });
    }
}

fn read_userassist(runs: &mut HashMap<String, Vec<Run>>, aumid: &mut HashMap<String, i64>) {
    const UA: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UA) else { return };
    let env = |k: &str| std::env::var(k).ok();
    for guid in root.enum_keys().flatten() {
        let Ok(count) = root.open_subkey(format!(r"{guid}\Count")) else { continue };
        for (name, value) in count.enum_values().flatten() {
            let Some(ms) = parse::userassist_last_run(&value.bytes) else { continue };
            let decoded = parse::rot13(&name);
            if let Some((fam, _app)) = decoded.split_once('!') {
                // 商店应用：PackageFamilyName!AppId
                if !fam.contains('\\') {
                    let e = aumid.entry(fam.to_ascii_uppercase()).or_insert(ms);
                    *e = (*e).max(ms);
                    continue;
                }
            }
            let full = parse::expand_known_folder(&decoded, env);
            let Some(exe) = exe_file_name(Path::new(&full)) else { continue };
            runs.entry(exe).or_default().push(Run { path: Some(full), ms });
        }
    }
}
