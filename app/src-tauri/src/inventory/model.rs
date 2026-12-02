use serde::Serialize;
use std::path::PathBuf;

/// 侧边栏三个分类
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Program,
    Store,
    System,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Win32,
    Msi,
    Appx,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Machine,
    User,
}

/// 图标从哪里取；不发给界面
#[derive(Clone, Debug)]
pub enum IconSource {
    /// exe / dll / ico 中的图标资源，index 可以是负数（资源 ID）
    Resource { path: PathBuf, index: i32 },
    /// 现成的图片文件（商店应用的 Logo）
    Image(PathBuf),
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    /// 唯一标识：注册表键的完整路径，或商店应用的包全名
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub category: Category,
    pub kind: Kind,
    pub scope: Scope,
    /// "x64" / "x86"；HKCU 和商店应用不区分时为 None
    pub arch: Option<&'static str>,
    /// YYYY-MM-DD
    pub install_date: Option<String>,
    pub install_location: Option<String>,
    /// 安装位置不是注册表直接给的，而是从卸载命令/图标路径推测的
    pub location_guessed: bool,
    /// 注册表 EstimatedSize（字节）；经常不准，只作参考
    pub declared_size: Option<u64>,
    pub uninstall_cmd: Option<String>,
    pub quiet_uninstall_cmd: Option<String>,
    /// 注册表卸载项的完整路径（商店应用为 None）
    pub reg_key: Option<String>,
    /// 商店应用的 PackageFamilyName
    pub family_name: Option<String>,
    /// 就是正在运行的 UninstallPro 自己（装过安装包时）：不能在这里卸载
    pub is_self: bool,
    #[serde(skip)]
    pub icon_source: Option<IconSource>,
}
