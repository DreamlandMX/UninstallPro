//! 清理：先过禁删名单，再备份，再删除；每一步都记进卸载历史。可以从历史一键还原。

pub mod guard;
pub mod journal;
pub mod purge;
pub mod recycle;
pub mod reg;
pub mod system;

use crate::i18n::tr;
use crate::leftovers::{Leftover, LeftoverKind};
use journal::{Entry, Journal, Status};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// 文件怎么删：用户在页面上选，注册表不受影响（总是先导出 .reg 再删）
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DeleteMode {
    #[default]
    Recycle,
    Permanent,
}

pub(crate) fn entry(l: &Leftover, status: Status, detail: Option<String>) -> Entry {
    Entry {
        kind: l.kind,
        target: l.target.clone(),
        value: l.value.clone(),
        name: l.name.clone(),
        bytes: l.bytes,
        status,
        detail,
        backup: None,
        recycled: None,
        purged: false,
        restored: None,
    }
}

/// 处理顺序：先停服务（释放文件占用）→ 计划任务 → 注册表值 → 注册表键（子键在前）→ 文件
fn order(k: LeftoverKind) -> u8 {
    match k {
        LeftoverKind::Service => 0,
        LeftoverKind::Task => 1,
        LeftoverKind::RegValue => 2,
        LeftoverKind::RegKey => 3,
        LeftoverKind::File | LeftoverKind::Dir => 4,
    }
}

/// 清理选中的残留，结果逐项写进 journal（每项处理完都落盘）。
/// `other_install_dirs`：其他仍然安装着的程序的目录，包含它们的文件夹一律不删。
pub fn clean(items: &[Leftover], j: &mut Journal, other_install_dirs: &[String], mode: DeleteMode) -> Result<(), String> {
    let dir = j.dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut sorted: Vec<&Leftover> = items.iter().collect();
    sorted.sort_by(|a, b| order(a.kind).cmp(&order(b.kind)).then(b.target.len().cmp(&a.target.len())));

    let mut files: Vec<&Leftover> = Vec::new();
    for l in sorted {
        let n = j.items.len();
        let e = match l.kind {
            LeftoverKind::File | LeftoverKind::Dir => {
                files.push(l);
                continue;
            }
            LeftoverKind::RegKey => {
                if let Err(why) = guard::check_reg(&l.target, false) {
                    entry(l, Status::Skipped, Some(tf!("禁止删除：{why}", "Protected: {why}")))
                } else if !reg::key_exists(&l.target) {
                    entry(l, Status::Skipped, Some(tr("已经不存在", "No longer exists").into()))
                } else {
                    let f = format!("{n}.reg");
                    backup_then(l, &f, reg::export_key(&l.target, &dir.join(&f)), || reg::delete_key(&l.target))
                }
            }
            LeftoverKind::RegValue => {
                let v = l.value.as_deref().unwrap_or("");
                if let Err(why) = guard::check_reg_value(&l.target, v) {
                    entry(l, Status::Skipped, Some(tf!("禁止删除：{why}", "Protected: {why}")))
                } else if !reg::value_exists(&l.target, v) {
                    entry(l, Status::Skipped, Some(tr("已经不存在", "No longer exists").into()))
                } else {
                    let f = format!("{n}.reg");
                    backup_then(l, &f, reg::export_value(&l.target, v, &dir.join(&f)), || reg::delete_value(&l.target, v))
                }
            }
            LeftoverKind::Service => {
                let name = l.name.clone().unwrap_or_default();
                if let Err(why) = guard::check_reg(&l.target, true) {
                    entry(l, Status::Skipped, Some(tf!("禁止删除：{why}", "Protected: {why}")))
                } else if !reg::key_exists(&l.target) {
                    entry(l, Status::Skipped, Some(tr("已经不存在", "No longer exists").into()))
                } else {
                    let f = format!("{n}.reg");
                    // 注册表键 + 服务配置都备份好才删除
                    let backup = reg::export_key(&l.target, &dir.join(&f)).and_then(|()| {
                        let cfg = system::query_service_config(&name)?;
                        let json = serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?;
                        std::fs::write(dir.join(service_config_file(&f)), json).map_err(|e| tf!("保存服务配置失败：{e}", "Saving the service configuration failed: {e}"))
                    });
                    backup_then(l, &f, backup, || system::stop_and_delete_service(&name))
                }
            }
            LeftoverKind::Task => {
                if !system::task_exists(&l.target) {
                    entry(l, Status::Skipped, Some(tr("已经不存在", "No longer exists").into()))
                } else {
                    let f = format!("{n}.xml");
                    backup_then(l, &f, system::backup_task(&l.target, &dir.join(&f)), || system::delete_task(&l.target))
                }
            }
        };
        j.items.push(e);
        j.save()?;
    }

    delete_files(&files, j, mode, &|p| guard::check_path(p, other_install_dirs))
}

/// 删除文件 / 文件夹：先逐个过 `check`（禁删检查），能删的按 `mode` 永久删除或一次性交给回收站。
/// 垃圾清理用自己的白名单检查调用它，其余清理一律用 `guard::check_path`。
pub fn delete_files(files: &[&Leftover], j: &mut Journal, mode: DeleteMode, check: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    let mut to_recycle: Vec<(&Leftover, PathBuf)> = Vec::new();
    for &l in files {
        let p = PathBuf::from(&l.target);
        if let Err(why) = check(&p) {
            j.items.push(entry(l, Status::Skipped, Some(tf!("禁止删除：{why}", "Protected: {why}"))));
        } else if std::fs::symlink_metadata(&p).is_err() {
            j.items.push(entry(l, Status::Skipped, Some(tr("已经不存在", "No longer exists").into())));
        } else {
            to_recycle.push((l, p));
        }
    }
    if mode == DeleteMode::Permanent {
        for (l, p) in to_recycle {
            let e = match purge::delete(&p) {
                Ok(()) => {
                    let mut e = entry(l, Status::Done, None);
                    e.purged = true;
                    e
                }
                Err(why) => entry(l, Status::Failed, Some(why)),
            };
            j.items.push(e);
            // 缓存清理可能有几千项：每 100 项落一次盘
            if j.items.len() % 100 == 0 {
                j.save()?;
            }
        }
        return j.save();
    }
    let outcomes = recycle::recycle(to_recycle.iter().map(|x| x.1.clone()).collect());
    for ((l, _), o) in to_recycle.into_iter().zip(outcomes) {
        let e = match o {
            recycle::Outcome::Recycled(r) => {
                let mut e = entry(l, Status::Done, None);
                if r.is_none() {
                    e.detail = Some(tr("已进回收站，但没拿到回收站里的位置，只能手动还原", "Moved to the Recycle Bin, but its location there is unknown; restore it manually").into());
                }
                e.recycled = r;
                e
            }
            recycle::Outcome::NotRecyclable => {
                entry(l, Status::Skipped, Some(tr("回收站放不下或这个盘没有回收站，没有删（不会永久删除）", "Too big for the Recycle Bin, or this drive has none; not deleted (never deleted permanently)").into()))
            }
            recycle::Outcome::Failed(why) => entry(l, Status::Failed, Some(why)),
        };
        j.items.push(e);
    }
    j.save()
}

/// 备份成功才删除
fn backup_then(l: &Leftover, file: &str, backup: Result<(), String>, delete: impl FnOnce() -> Result<(), String>) -> Entry {
    if let Err(e) = backup {
        return entry(l, Status::Skipped, Some(tf!("备份失败，没有删除：{e}", "Backup failed; not deleted: {e}")));
    }
    match delete() {
        Ok(()) => {
            let mut e = entry(l, Status::Done, None);
            e.backup = Some(file.to_string());
            e
        }
        Err(why) => {
            let mut e = entry(l, Status::Failed, Some(why));
            e.backup = Some(file.to_string());
            e
        }
    }
}

/// 服务配置文件名：0.reg → 0.svc.json
fn service_config_file(reg_backup: &str) -> String {
    format!("{}.svc.json", reg_backup.trim_end_matches(".reg"))
}

/// 先按记下的配置重新创建服务，再导回注册表键（补上描述、Parameters 等）
fn restore_service(name: &str, dir: &Path, reg_backup: &str) -> Result<(), String> {
    let cfg_file = dir.join(service_config_file(reg_backup));
    let cfg: Option<system::ServiceConfig> =
        std::fs::read(&cfg_file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let created = match (&cfg, name.is_empty()) {
        (Some(c), false) => system::recreate_service(name, c),
        _ => Err(tr("没有服务配置备份，只还原了注册表，重启电脑后生效", "No service configuration backup; only the registry was restored, effective after a restart").into()),
    };
    reg::import(&dir.join(reg_backup))?;
    created
}

/// 从历史还原：倒序处理每一项已删除的东西
pub fn undo(j: &mut Journal) -> Result<(), String> {
    let dir = j.dir()?;
    for e in j.items.iter_mut().rev() {
        if e.status != Status::Done || e.purged || matches!(e.restored, Some(Ok(()))) {
            continue;
        }
        let r = match e.kind {
            LeftoverKind::File | LeftoverKind::Dir => match &e.recycled {
                Some(r) => recycle::restore(Path::new(r), Path::new(&e.target)),
                None => Err(tr("没有记录回收站里的位置，请到回收站手动还原", "Its Recycle Bin location wasn't recorded; restore it from the Recycle Bin manually").into()),
            },
            LeftoverKind::RegKey | LeftoverKind::RegValue => match &e.backup {
                Some(b) => reg::import(&dir.join(b)),
                None => Err(tr("没有备份", "No backup").into()),
            },
            LeftoverKind::Service => match &e.backup {
                Some(b) => restore_service(e.name.as_deref().unwrap_or_default(), &dir, b),
                None => Err(tr("没有备份", "No backup").into()),
            },
            LeftoverKind::Task => match &e.backup {
                Some(b) => system::restore_task(&e.target, &dir.join(b)),
                None => Err(tr("没有备份", "No backup").into()),
            },
        };
        e.restored = Some(r);
    }
    j.restored_at = Some(journal::now_ms());
    j.save()
}

/// 对清理失败（被占用）的文件登记重启后删除
pub fn reboot_delete(j: &mut Journal, targets: &[String], other_install_dirs: &[String]) -> Result<(), String> {
    for e in j.items.iter_mut() {
        if e.status != Status::Failed || !matches!(e.kind, LeftoverKind::File | LeftoverKind::Dir) {
            continue;
        }
        if !targets.iter().any(|t| t.eq_ignore_ascii_case(&e.target)) {
            continue;
        }
        let p = PathBuf::from(&e.target);
        if let Err(why) = guard::check_path(&p, other_install_dirs) {
            e.detail = Some(tf!("禁止删除：{why}", "Protected: {why}"));
            continue;
        }
        match recycle::delete_on_reboot(&p) {
            Ok(()) => {
                e.status = Status::RebootPending;
                e.detail = Some(tr("重启后删除", "Deleted after restart").into());
            }
            Err(why) => e.detail = Some(tf!("登记重启删除失败：{why}", "Scheduling delete-on-restart failed: {why}")),
        }
    }
    j.save()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leftovers::Confidence;

    fn lo(kind: LeftoverKind, target: &str, value: Option<&str>) -> Leftover {
        Leftover {
            id: 0,
            kind,
            target: target.into(),
            value: value.map(str::to_string),
            name: None,
            bytes: None,
            confidence: Confidence::High,
            reason: String::new(),
            checked: true,
            blocked: None,
            driver: false,
        }
    }

    /// 完整走一遍：临时文件 + HKCU\Software\UninstallProTest → 清理 → 历史 → 还原
    #[test]
    fn clean_then_undo_roundtrip() {
        let _g = crate::TEST_REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let pid = std::process::id();
        let tmp = std::env::temp_dir().join(format!("uninstallpro-clean-{pid}"));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("Data")).unwrap();
        std::fs::write(tmp.join("Data/settings.ini"), b"a=1").unwrap();
        std::fs::write(tmp.join("log.txt"), b"x").unwrap();
        let sub = format!(r"Software\UninstallProTest\Clean{pid}");
        let key = format!(r"HKCU\{sub}");
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&sub).unwrap();
        k.set_value("Keep", &"v".to_string()).unwrap();
        k.set_value("RunMe", &r"C:\X\x.exe".to_string()).unwrap();
        k.create_subkey("Child").unwrap();

        let items = vec![
            lo(LeftoverKind::Dir, &tmp.join("Data").to_string_lossy(), None),
            lo(LeftoverKind::File, &tmp.join("log.txt").to_string_lossy(), None),
            lo(LeftoverKind::RegValue, &key, Some("RunMe")),
            lo(LeftoverKind::RegKey, &format!(r"{key}\Child"), None),
            lo(LeftoverKind::RegKey, r"HKLM\SOFTWARE\Microsoft", None), // 禁删
            lo(LeftoverKind::Dir, r"C:\Windows\Temp", None),           // 禁删
        ];
        let mut j = Journal::new(format!("Test {pid}"), None, None);
        j.id = format!("{}{}", j.created, pid % 1000);
        clean(&items, &mut j, &[], DeleteMode::Recycle).unwrap();

        let st = |t: &str| j.items.iter().find(|e| e.target.ends_with(t)).map(|e| e.status);
        assert_eq!(st("Data"), Some(Status::Done), "{:#?}", j.items);
        assert_eq!(st("log.txt"), Some(Status::Done));
        assert_eq!(st("Child"), Some(Status::Done));
        assert_eq!(st(r"SOFTWARE\Microsoft"), Some(Status::Skipped));
        assert_eq!(st(r"Windows\Temp"), Some(Status::Skipped));
        assert!(!tmp.join("Data").exists() && !tmp.join("log.txt").exists());
        assert!(!reg::key_exists(&format!(r"{key}\Child")));
        assert!(!reg::value_exists(&key, "RunMe"));
        assert!(reg::value_exists(&key, "Keep"));

        // 从磁盘重新读出来再还原
        let mut back = Journal::load(&j.id).unwrap();
        undo(&mut back).unwrap();
        for e in back.items.iter().filter(|e| e.status == Status::Done) {
            assert_eq!(e.restored, Some(Ok(())), "{e:?}");
        }
        assert_eq!(std::fs::read(tmp.join("Data/settings.ini")).unwrap(), b"a=1");
        assert!(tmp.join("log.txt").exists());
        assert!(reg::key_exists(&format!(r"{key}\Child")));
        assert!(reg::value_exists(&key, "RunMe"));

        reg::delete_key(&key).unwrap();
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(r"Software\UninstallProTest");
        std::fs::remove_dir_all(&tmp).unwrap();
        std::fs::remove_dir_all(back.dir().unwrap()).unwrap();
    }
}
