//! 真实占用：安装目录 + AppData / ProgramData 里属于这个程序的文件夹。

pub mod caches;
pub mod locate;
pub mod size;

use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    Install,
    Roaming,
    Local,
    LocalLow,
    ProgramData,
    /// 商店应用的 %LOCALAPPDATA%\Packages\<家族名>
    Package,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub kind: PartKind,
    pub path: String,
    pub bytes: u64,
    /// 其中缓存 / 日志 / 临时文件的字节数（可清理）
    pub cache_bytes: u64,
    pub files: u64,
    /// 同一个文件夹被多个程序认领（例如共用的发布者目录）
    pub shared: bool,
    /// 其中的缓存文件夹（最外层）
    pub caches: Vec<CacheDir>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CacheDir {
    pub path: String,
    pub bytes: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Footprint {
    pub id: String,
    pub total: u64,
    pub parts: Vec<Part>,
    /// 有文件夹读不了（权限不足），结果偏小
    pub partial: bool,
}
