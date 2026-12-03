//! 安装追踪：安装前后各拍一次快照，对比出这次安装新增了什么，存成记录。
//! 以后卸载这个程序时，记录里还在的东西直接列进残留（「安装时记录」）。
//!
//! 记录在 %LOCALAPPDATA%\UninstallPro\traces\<id>.json，按卸载项的注册表路径对应到程序。

pub mod shot;

use crate::i18n::tr;
use crate::inventory::{Program, parse};
use crate::leftovers::LeftoverKind;
use serde::{Deserialize, Serialize};
use shot::{Names, Shot};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TraceItem {
    pub id: usize,
    pub kind: LeftoverKind,
    pub target: String,
    /// RegValue 的值名
    pub value: Option<String>,
    /// 服务名 / 任务名
    pub name: Option<String>,
    /// 服务其实是驱动
    #[serde(default)]
    pub driver: bool,
    /// 结果页用：它在这次一起装上的哪个程序的安装目录里（程序的 id）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Trace {
    pub id: String,
    /// 安装包路径
    pub installer: String,
    /// Unix 毫秒
    pub at: i64,
    /// 对应程序的卸载项路径（Program.id）
    pub program_key: String,
    pub program_name: String,
    /// 这次一起装上的其他程序（只记名字，提示用）
    #[serde(default)]
    pub also: Vec<String>,
    pub items: Vec<TraceItem>,
    /// 卸载并清理过：以后不再使用
    #[serde(default)]
    pub used_at: Option<i64>,
}

fn parent(lower: &str) -> &str {
    lower.rsplit_once('\\').map(|(p, _)| p).unwrap_or("")
}

/// 新增的、而且上一级不是新增的（上一级新增时只记上一级）
fn top_new<'a>(before: &Names, after: &'a Names) -> Vec<&'a String> {
    let new: HashSet<&String> = after.keys().filter(|k| !before.contains_key(*k)).collect();
    let ancestor_new = |k: &str| {
        let mut p = parent(k);
        while !p.is_empty() {
            if new.contains(&p.to_string()) {
                return true;
            }
            p = parent(p);
        }
        false
    };
    let mut out: Vec<&String> = new.iter().filter(|k| !ancestor_new(k)).map(|k| &after[*k]).collect();
    out.sort_by_key(|s| s.to_ascii_lowercase());
    out
}

pub fn diff(before: &Shot, after: &Shot) -> Vec<TraceItem> {
    let mut items = Vec::new();
    let mut add = |kind, target: String, value: Option<String>, name: Option<String>, driver: bool| {
        items.push(TraceItem { id: 0, kind, target, value, name, driver, owner: None });
    };
    let new_dirs = top_new(&before.dirs, &after.dirs);
    let new_dir_keys: HashSet<String> = after.dirs.keys().filter(|k| !before.dirs.contains_key(*k)).cloned().collect();
    for d in &new_dirs {
        add(LeftoverKind::Dir, (*d).clone(), None, None, false);
    }
    let mut files: Vec<&String> = after
        .files
        .iter()
        .filter(|(k, _)| !before.files.contains_key(*k) && !new_dir_keys.contains(parent(k)))
        .map(|(_, v)| v)
        .collect();
    files.sort_by_key(|s| s.to_ascii_lowercase());
    for f in files {
        add(LeftoverKind::File, f.clone(), None, None, false);
    }
    for k in top_new(&before.reg_keys, &after.reg_keys) {
        add(LeftoverKind::RegKey, k.clone(), None, None, false);
    }
    let mut runs: Vec<&(String, String)> = after.run_values.iter().filter(|(k, _)| !before.run_values.contains_key(*k)).map(|(_, v)| v).collect();
    runs.sort();
    for (key, value) in runs {
        add(LeftoverKind::RegValue, key.clone(), Some(value.clone()), Some(value.clone()), false);
    }
    let mut svcs: Vec<&(String, bool)> = after.services.iter().filter(|(k, _)| !before.services.contains_key(*k)).map(|(_, v)| v).collect();
    svcs.sort();
    for (name, driver) in svcs {
        add(LeftoverKind::Service, format!(r"{}\{name}", shot::SERVICES), None, Some(name.clone()), *driver);
    }
    let mut tasks: Vec<&String> = after.tasks.iter().filter(|(k, _)| !before.tasks.contains_key(*k)).map(|(_, v)| v).collect();
    tasks.sort();
    for t in tasks {
        add(LeftoverKind::Task, t.clone(), None, Some(t.clone()), false);
    }
    for (i, it) in items.iter_mut().enumerate() {
        it.id = i;
    }
    items
}

/// 安装后新出现的程序
pub fn new_programs(before: &Shot, after: &Shot) -> Vec<Program> {
    let old: HashSet<&str> = before.programs.iter().map(|p| p.id.as_str()).collect();
    after.programs.iter().filter(|p| !old.contains(p.id.as_str()) && !p.is_self).cloned().collect()
}

/// 文件、文件夹在哪个新程序的安装目录里（或者就是它的安装目录）
pub fn assign_owners(items: &mut [TraceItem], programs: &[Program]) {
    let dirs: Vec<(String, String)> = programs.iter().filter_map(|p| crate::links::owned_dir(p).map(|d| (p.id.clone(), d))).collect();
    for it in items.iter_mut() {
        if !matches!(it.kind, LeftoverKind::Dir | LeftoverKind::File) {
            continue;
        }
        it.owner = dirs
            .iter()
            .filter(|(_, d)| it.target.eq_ignore_ascii_case(d) || parse::path_under(&it.target, d))
            .max_by_key(|(_, d)| d.len())
            .map(|(id, _)| id.clone());
    }
}

/// 默认选哪个程序：安装目录里新增东西最多的，微软的运行库排后面
pub fn suggest(programs: &[Program], items: &[TraceItem]) -> Option<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for it in items {
        if let Some(o) = &it.owner {
            *count.entry(o.as_str()).or_default() += 1;
        }
    }
    programs
        .iter()
        .enumerate()
        .max_by_key(|(i, p)| {
            let ms = p.publisher.as_deref().is_some_and(|x| x.starts_with("Microsoft"));
            (!ms, count.get(p.id.as_str()).copied().unwrap_or(0), std::cmp::Reverse(*i))
        })
        .map(|(_, p)| p.id.clone())
}

/// 保存前：去掉属于其他新程序的、用户取消勾选的
pub fn finalize(items: &[TraceItem], chosen: &str, unchecked: &[usize]) -> Vec<TraceItem> {
    items
        .iter()
        .filter(|it| it.owner.as_deref().is_none_or(|o| o == chosen) && !unchecked.contains(&it.id))
        .map(|it| TraceItem { owner: None, ..it.clone() })
        .collect()
}

// ───────────── 存取 ─────────────

pub fn root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("UninstallPro").join("traces"))
}

fn file_of(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(tr("无效的追踪记录编号", "Invalid trace ID").into());
    }
    Ok(dir.join(format!("{id}.json")))
}

impl Trace {
    pub fn save_in(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let f = file_of(dir, &self.id)?;
        let tmp = f.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &f).map_err(|e| e.to_string())
    }
}

pub fn list_in(dir: &Path) -> Vec<Trace> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Trace> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|b| serde_json::from_slice(&b).ok())
        .collect();
    out.sort_by_key(|t: &Trace| std::cmp::Reverse(t.at));
    out
}

/// 这个程序最近一次、还没用过的追踪记录
pub fn for_program_in(dir: &Path, reg_key: &str) -> Option<Trace> {
    list_in(dir).into_iter().find(|t| t.used_at.is_none() && t.program_key.eq_ignore_ascii_case(reg_key))
}

pub fn for_program(reg_key: &str) -> Option<Trace> {
    for_program_in(&root()?, reg_key)
}

pub fn mark_used_in(dir: &Path, id: &str) -> Result<(), String> {
    let f = file_of(dir, id)?;
    let b = std::fs::read(&f).map_err(|e| e.to_string())?;
    let mut t: Trace = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
    if t.used_at.is_none() {
        t.used_at = Some(crate::cleanup::journal::now_ms());
        t.save_in(dir)?;
    }
    Ok(())
}

pub fn mark_used(id: &str) -> Result<(), String> {
    mark_used_in(&root().ok_or(tr("找不到 LOCALAPPDATA", "LOCALAPPDATA not found"))?, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Names {
        v.iter().map(|s| (s.to_ascii_lowercase(), s.to_string())).collect()
    }

    fn prog(id: &str, loc: Option<&str>, publisher: Option<&str>) -> Program {
        let mut p = crate::leftovers::orphan_files::tests::program(id, publisher, loc.map(Path::new));
        p.reg_key = Some(id.into());
        p
    }

    #[test]
    fn only_top_level_new_entries() {
        let before = Shot {
            dirs: names(&[r"C:\PF\Old", r"C:\PF\Vendor"]),
            reg_keys: names(&[r"HKLM\SOFTWARE\Vendor"]),
            files: names(&[r"C:\Users\u\Desktop\old.lnk"]),
            ..Default::default()
        };
        let after = Shot {
            dirs: names(&[r"C:\PF\Old", r"C:\PF\Vendor", r"C:\PF\Vendor\App", r"C:\PF\New", r"C:\PF\New\Sub"]),
            reg_keys: names(&[r"HKLM\SOFTWARE\Vendor", r"HKLM\SOFTWARE\Vendor\App", r"HKLM\SOFTWARE\Vendor\App\Settings", r"HKLM\SOFTWARE\Fresh", r"HKLM\SOFTWARE\Fresh\A\B"]),
            files: names(&[r"C:\Users\u\Desktop\old.lnk", r"C:\Users\u\Desktop\App.lnk", r"C:\PF\New\readme.txt"]),
            ..Default::default()
        };
        let d = diff(&before, &after);
        let t: Vec<(LeftoverKind, &str)> = d.iter().map(|i| (i.kind, i.target.as_str())).collect();
        assert_eq!(
            t,
            vec![
                (LeftoverKind::Dir, r"C:\PF\New"),
                (LeftoverKind::Dir, r"C:\PF\Vendor\App"),
                (LeftoverKind::File, r"C:\Users\u\Desktop\App.lnk"),
                (LeftoverKind::RegKey, r"HKLM\SOFTWARE\Fresh"),
                (LeftoverKind::RegKey, r"HKLM\SOFTWARE\Vendor\App"),
            ]
        );
        assert!(d.iter().enumerate().all(|(i, x)| x.id == i));
    }

    #[test]
    fn services_tasks_and_run_values() {
        let mut before = Shot::default();
        before.services.insert("old".into(), ("Old".into(), false));
        before.tasks = names(&[r"\Old"]);
        let mut after = before.clone();
        after.services.insert("newsvc".into(), ("NewSvc".into(), false));
        after.services.insert("newdrv".into(), ("NewDrv".into(), true));
        after.tasks = names(&[r"\Old", r"\Vendor\Update"]);
        after.run_values.insert("k\0v".into(), (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run".into(), "Vendor".into()));
        let d = diff(&before, &after);
        let svc: Vec<_> = d.iter().filter(|i| i.kind == LeftoverKind::Service).map(|i| (i.name.clone().unwrap(), i.driver, i.target.clone())).collect();
        assert_eq!(
            svc,
            vec![
                ("NewDrv".to_string(), true, r"HKLM\SYSTEM\CurrentControlSet\Services\NewDrv".to_string()),
                ("NewSvc".to_string(), false, r"HKLM\SYSTEM\CurrentControlSet\Services\NewSvc".to_string())
            ]
        );
        assert!(d.iter().any(|i| i.kind == LeftoverKind::Task && i.target == r"\Vendor\Update"));
        assert!(d.iter().any(|i| i.kind == LeftoverKind::RegValue && i.value.as_deref() == Some("Vendor")));
        assert_eq!(d.len(), 4);
    }

    #[test]
    fn bundled_programs_are_split_off() {
        let main = prog("HKLM\\U\\Main", Some(r"C:\PF\Main"), Some("Vendor"));
        let rt = prog("HKLM\\U\\Rt", Some(r"C:\PF\Runtime"), Some("Microsoft Corporation"));
        let extra = prog("HKLM\\U\\Toolbar", Some(r"C:\PF\Toolbar"), Some("Ads Inc"));
        let mut items = vec![
            TraceItem { id: 0, kind: LeftoverKind::Dir, target: r"C:\PF\Main".into(), value: None, name: None, driver: false, owner: None },
            TraceItem { id: 1, kind: LeftoverKind::Dir, target: r"C:\PF\Toolbar".into(), value: None, name: None, driver: false, owner: None },
            TraceItem { id: 2, kind: LeftoverKind::File, target: r"C:\PF\Main\x.dll".into(), value: None, name: None, driver: false, owner: None },
            TraceItem { id: 3, kind: LeftoverKind::RegKey, target: r"HKLM\SOFTWARE\Main".into(), value: None, name: None, driver: false, owner: None },
            TraceItem { id: 4, kind: LeftoverKind::Dir, target: r"C:\PF\Runtime".into(), value: None, name: None, driver: false, owner: None },
            TraceItem { id: 5, kind: LeftoverKind::Dir, target: r"C:\PF\Runtime2".into(), value: None, name: None, driver: false, owner: None },
        ];
        let progs = vec![rt.clone(), extra.clone(), main.clone()];
        assign_owners(&mut items, &progs);
        assert_eq!(items[0].owner.as_deref(), Some(main.id.as_str()));
        assert_eq!(items[1].owner.as_deref(), Some(extra.id.as_str()));
        assert_eq!(items[3].owner, None);
        assert_eq!(items[5].owner, None, "前缀相同但不是子目录");
        // 新增最多的是 Main（2 项），微软运行库排后面
        assert_eq!(suggest(&progs, &items).as_deref(), Some(main.id.as_str()));
        let kept = finalize(&items, &main.id, &[3]);
        let ids: Vec<usize> = kept.iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![0, 2, 5]);
        assert!(kept.iter().all(|i| i.owner.is_none()));
        // 只有微软的程序时也要给一个
        assert_eq!(suggest(&[rt.clone()], &items).as_deref(), Some(rt.id.as_str()));
        assert_eq!(suggest(&[], &items), None);
    }

    #[test]
    fn store_and_find() {
        let dir = std::env::temp_dir().join(format!("up-trace-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mk = |id: &str, at: i64, key: &str| Trace {
            id: id.into(),
            installer: r"C:\setup.exe".into(),
            at,
            program_key: key.into(),
            program_name: "App".into(),
            also: vec![],
            items: vec![],
            used_at: None,
        };
        mk("100", 100, r"HKLM\X\App").save_in(&dir).unwrap();
        mk("200", 200, r"HKLM\X\App").save_in(&dir).unwrap();
        mk("300", 300, r"HKLM\X\Other").save_in(&dir).unwrap();
        assert_eq!(for_program_in(&dir, r"hklm\x\app").unwrap().id, "200");
        mark_used_in(&dir, "200").unwrap();
        assert_eq!(for_program_in(&dir, r"HKLM\X\App").unwrap().id, "100");
        mark_used_in(&dir, "100").unwrap();
        assert!(for_program_in(&dir, r"HKLM\X\App").is_none());
        assert!(mark_used_in(&dir, "..\\x").is_err());
        // 旧格式（没有可选字段）也能读
        std::fs::write(dir.join("400.json"), r#"{"id":"400","installer":"a","at":400,"programKey":"K","programName":"N","items":[{"id":0,"kind":"dir","target":"C:\\A","value":null,"name":null}]}"#).unwrap();
        let t = for_program_in(&dir, "K").unwrap();
        assert_eq!(t.items[0].kind, LeftoverKind::Dir);
        assert!(!t.items[0].driver && t.also.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只读：本机拍两次快照，对比应该几乎为空。`cargo test --lib trace::tests::host_shot -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn host_shot() {
        let t = std::time::Instant::now();
        let a = shot::take();
        let ta = t.elapsed();
        let t = std::time::Instant::now();
        let b = shot::take();
        let tb = t.elapsed();
        println!(
            "快照：注册表键 {}，文件夹 {}，文件 {}，开机自启 {}，服务 {}，任务 {}，程序 {}；用时 {ta:?} / {tb:?}",
            a.reg_keys.len(),
            a.dirs.len(),
            a.files.len(),
            a.run_values.len(),
            a.services.len(),
            a.tasks.len(),
            a.programs.len()
        );
        let d = diff(&a, &b);
        println!("两次之间新增 {} 项：", d.len());
        for i in &d {
            println!("  {:?} {} {:?}", i.kind, i.target, i.value);
        }
        println!("新程序：{:?}", new_programs(&a, &b).iter().map(|p| &p.name).collect::<Vec<_>>());
    }
}
