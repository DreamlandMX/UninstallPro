//! 残留：卸载前记下程序的东西（快照），卸载后看哪些还在，并按把握分级。

pub mod confidence;
pub mod orphan_files;
pub mod orphan_links;
pub mod scan;
pub mod snapshot;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum LeftoverKind {
    File,
    Dir,
    RegKey,
    /// 注册表里的单个值（target 是键，value 是值名），如开机自启项
    RegValue,
    /// target 是服务的注册表键，name 是服务名
    Service,
    /// target 是计划任务路径（如 \Vendor\Updater）
    Task,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Leftover {
    pub id: usize,
    pub kind: LeftoverKind,
    pub target: String,
    pub value: Option<String>,
    /// 显示名（服务名、任务名、开机自启项名）
    pub name: Option<String>,
    pub bytes: Option<u64>,
    pub confidence: Confidence,
    /// 显示给用户的「为什么认为它是残留」
    pub reason: String,
    /// 默认是否勾选
    pub checked: bool,
    /// 禁删名单拒绝了它：界面上不能勾选，并显示原因
    pub blocked: Option<String>,
    /// 孤儿项里的驱动（服务种类里区分出来显示）
    pub driver: bool,
}
