//! 卸载历史：每次清理一个文件夹 %LOCALAPPDATA%\UninstallPro\history\<id>\，里面是 manifest.json 和备份文件。

use crate::i18n::tr;
use crate::leftovers::LeftoverKind;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// 已删除（文件进了回收站 / 注册表已备份后删除）
    Done,
    /// 没有删：禁删、备份失败、回收站放不下……
    Skipped,
    /// 删除失败（被占用等），东西还在
    Failed,
    /// 用户选择了重启后删除（不进回收站，不能还原）
    RebootPending,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub kind: LeftoverKind,
    pub target: String,
    pub value: Option<String>,
    pub name: Option<String>,
    pub bytes: Option<u64>,
    pub status: Status,
    /// 失败或跳过的原因
    pub detail: Option<String>,
    /// 备份文件名（在本次历史文件夹里）
    pub backup: Option<String>,
    /// 文件在回收站里的路径
    pub recycled: Option<String>,
    /// 用户选了永久删除：已经删掉，不能还原
    #[serde(default)]
    pub purged: bool,
    /// 还原结果：None 未还原；Some(Ok) 已还原；Some(Err) 还原失败原因
    pub restored: Option<Result<(), String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    pub id: String,
    pub program: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    /// Unix 毫秒
    pub created: i64,
    /// 是否运行了程序自己的卸载程序（false = 强制删除）
    pub ran_uninstaller: bool,
    pub restore_point: Option<String>,
    pub items: Vec<Entry>,
    pub restored_at: Option<i64>,
    /// 卸载的是商店应用：应用包本身已移除，不能还原（残留照常可以还原）
    #[serde(default)]
    pub appx: bool,
    /// 这次清理从哪里发起：None = 卸载流程；Some("registry") = 注册表页；Some("space") = 空间页
    #[serde(default)]
    pub source: Option<String>,
    /// 批量卸载：同一批的记录共用这个编号
    #[serde(default)]
    pub batch: Option<String>,
    /// 用到了哪条安装追踪记录
    #[serde(default)]
    pub trace: Option<String>,
}

/// 同一毫秒里建了多条记录（批量卸载）时往后错开，保证文件夹不重名
fn unique_id(created: i64) -> String {
    use std::sync::Mutex;
    static LAST: Mutex<i64> = Mutex::new(0);
    let mut last = LAST.lock().unwrap();
    let mut id = created.max(*last + 1);
    if let Some(r) = root() {
        while r.join(id.to_string()).exists() {
            id += 1;
        }
    }
    *last = id;
    id.to_string()
}

pub fn root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("UninstallPro").join("history"))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Journal {
    pub fn new(program: String, publisher: Option<String>, version: Option<String>) -> Journal {
        let created = now_ms();
        Journal {
            id: unique_id(created),
            program,
            publisher,
            version,
            created,
            ran_uninstaller: true,
            restore_point: None,
            items: Vec::new(),
            restored_at: None,
            appx: false,
            source: None,
            batch: None,
            trace: None,
        }
    }

    pub fn dir(&self) -> Result<PathBuf, String> {
        dir_of(&self.id)
    }

    /// 每处理完一项就写一次，程序中途崩溃也不丢记录
    pub fn save(&self) -> Result<(), String> {
        let d = self.dir()?;
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let tmp = d.join("manifest.json.tmp");
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, d.join("manifest.json")).map_err(|e| e.to_string())
    }

    pub fn load(id: &str) -> Result<Journal, String> {
        let f = dir_of(id)?.join("manifest.json");
        let b = std::fs::read(&f).map_err(|e| tf!("读不到历史记录：{e}", "Can't read the history record: {e}"))?;
        serde_json::from_slice(&b).map_err(|e| tf!("历史记录损坏：{e}", "History record is corrupt: {e}"))
    }
}

fn dir_of(id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(tr("无效的历史记录编号", "Invalid history ID").into());
    }
    Ok(root().ok_or(tr("找不到 LOCALAPPDATA", "LOCALAPPDATA not found"))?.join(id))
}

/// 所有历史，最新的在前
pub fn list() -> Vec<Journal> {
    let Some(r) = root() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&r) else { return Vec::new() };
    let mut v: Vec<Journal> = rd
        .flatten()
        .filter_map(|e| Journal::load(&e.file_name().to_string_lossy()).ok())
        .collect();
    v.sort_by(|a, b| b.created.cmp(&a.created));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_ids() {
        assert!(dir_of("..\\x").is_err());
        assert!(dir_of("").is_err());
        assert!(dir_of("1762412345678").is_ok());
    }

    #[test]
    fn ids_are_unique_within_one_millisecond() {
        let a = Journal::new("A".into(), None, None);
        let b = Journal::new("B".into(), None, None);
        assert_ne!(a.id, b.id);
        assert!(b.id.parse::<i64>().unwrap() > a.id.parse::<i64>().unwrap());
    }

    #[test]
    fn old_records_without_batch_still_load() {
        let s = r#"{"id":"1","program":"X","publisher":null,"version":null,"created":1,"ranUninstaller":true,
                   "restorePoint":null,"items":[],"restoredAt":null}"#;
        let j: Journal = serde_json::from_str(s).unwrap();
        assert!(j.batch.is_none());
    }

    #[test]
    fn json_roundtrip() {
        let mut j = Journal::new("X".into(), None, None);
        j.items.push(Entry {
            kind: LeftoverKind::RegValue,
            target: r"HKCU\Software\Run".into(),
            value: Some("X".into()),
            name: None,
            bytes: None,
            status: Status::Done,
            detail: None,
            backup: Some("0.reg".into()),
            recycled: None,
            purged: false,
            restored: Some(Err("x".into())),
        });
        let s = serde_json::to_string(&j).unwrap();
        let back: Journal = serde_json::from_str(&s).unwrap();
        assert_eq!(back.items[0].kind, LeftoverKind::RegValue);
        assert_eq!(back.items[0].restored, Some(Err("x".into())));
    }
}
