//! 可清理的缓存：程序数据目录（AppData / ProgramData / 商店应用的 Packages）里名字是已知缓存的文件夹。
//! 只清理文件夹里面的东西，文件夹本身留着，免得程序因为找不到它而出错。

use crate::i18n::tr;
use super::size::is_cache_dir;
use crate::safety;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// 程序数据目录的根：只有这些下面的缓存才允许清理
pub fn data_roots() -> Vec<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let locallow = local.as_ref().and_then(|l| l.parent()).map(|a| a.join("LocalLow"));
    [std::env::var_os("APPDATA").map(PathBuf::from), local, locallow, std::env::var_os("ProgramData").map(PathBuf::from)]
        .into_iter()
        .flatten()
        .collect()
}

/// 是符号链接、目录联接等重解析点
pub fn is_link(p: &Path) -> bool {
    match std::fs::symlink_metadata(p) {
        Ok(m) => m.file_type().is_symlink() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0,
        Err(_) => false,
    }
}

fn lower(p: &Path) -> String {
    p.to_string_lossy().to_ascii_lowercase().replace('/', "\\").trim_end_matches('\\').to_string()
}

/// 删除前的检查：名字是已知缓存、在数据目录下面、不在禁删名单里、路径上没有链接
pub fn check_with(path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !is_cache_dir(&name) {
        return Err(tr("不是已知的缓存文件夹", "Not a known cache folder").into());
    }
    let pl = lower(path);
    let Some(root) = roots.iter().find(|r| pl.starts_with(&format!("{}\\", lower(r)))) else {
        return Err(tr("不在程序数据目录里", "Not inside a program data folder").into());
    };
    if safety::is_protected(path) {
        return Err(tr("受保护的位置", "Protected location").into());
    }
    // 从数据目录往下每一级都不能是链接，否则可能删到别处
    let rel = &path.to_string_lossy()[root.to_string_lossy().trim_end_matches(['\\', '/']).len() + 1..];
    let mut cur = root.clone();
    for part in rel.split(['\\', '/']).filter(|s| !s.is_empty()) {
        cur.push(part);
        if is_link(&cur) {
            return Err(tr("路径里有符号链接或目录联接", "Path contains a symbolic link or junction").into());
        }
    }
    if !path.is_dir() {
        return Err(tr("已经不存在", "No longer exists").into());
    }
    Ok(())
}

/// 要删除的东西：缓存文件夹里的第一层（链接跳过，不跟进去）
pub fn children(path: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(path) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| !is_link(p)).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn checks_and_children() {
        let root = std::env::temp_dir().join(format!("uninstallpro-caches-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let data = root.join("AppData");
        let outside = root.join("Elsewhere");
        fs::create_dir_all(data.join(r"Vendor\App\Cache\sub")).unwrap();
        fs::create_dir_all(data.join(r"Vendor\App\Settings")).unwrap();
        fs::create_dir_all(outside.join("Cache")).unwrap();
        fs::create_dir_all(outside.join("Real")).unwrap();
        fs::write(data.join(r"Vendor\App\Cache\a.bin"), b"a").unwrap();
        fs::write(outside.join(r"Real\keep.txt"), b"keep").unwrap();
        let roots = vec![data.clone()];

        assert_eq!(check_with(&data.join(r"Vendor\App\Cache"), &roots), Ok(()));
        assert!(check_with(&data.join(r"Vendor\App\Settings"), &roots).is_err()); // 名字不是缓存
        assert!(check_with(&outside.join("Cache"), &roots).is_err()); // 不在数据目录
        assert!(check_with(&data.join(r"Vendor\Gone\Cache"), &roots).is_err()); // 不存在

        // 目录联接：AppData\Linked → Elsewhere；AppData\Linked\Cache 不能清理
        let link = data.join("Linked");
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(ok, "mklink /J 失败");
        assert!(check_with(&link.join("Cache"), &roots).is_err());

        // 缓存里放一个指向别处的联接：列出要删的东西时跳过它
        let inner = data.join(r"Vendor\App\Cache\real-link");
        std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&inner).arg(outside.join("Real")).output().unwrap();
        let c = children(&data.join(r"Vendor\App\Cache"));
        let names: Vec<_> = c.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["a.bin", "sub"]);

        let _ = fs::remove_dir(&inner);
        let _ = fs::remove_dir(&link);
        fs::remove_dir_all(&root).unwrap();
    }
}
