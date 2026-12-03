//! 永久删除（用户在页面上选了「永久删除」时才用）。
//! 遇到符号链接 / 目录联接只删链接本身，绝不跟进去；被占用的文件跳过，其余照删。

use crate::i18n::tr;
use crate::footprint::caches::is_link;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

fn remove_file(p: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            // 只读文件：去掉只读属性再删
            let m = std::fs::symlink_metadata(p)?;
            if m.file_attributes() & FILE_ATTRIBUTE_READONLY == 0 {
                return Err(e);
            }
            let mut perm = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            std::fs::set_permissions(p, perm)?;
            std::fs::remove_file(p)
        }
        r => r,
    }
}

/// 删除链接本身（目录联接 / 目录符号链接用 remove_dir，文件符号链接用 remove_file）
fn remove_link(p: &Path) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(p)?;
    if m.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
        std::fs::remove_dir(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// 返回没删掉的文件数
fn walk(dir: &Path) -> u64 {
    let mut failed = 0;
    let Ok(rd) = std::fs::read_dir(dir) else { return 1 };
    for e in rd.flatten() {
        let p = e.path();
        if is_link(&p) {
            failed += remove_link(&p).is_err() as u64;
        } else if p.is_dir() {
            failed += walk(&p);
            if std::fs::remove_dir(&p).is_err() && failed == 0 {
                failed += 1;
            }
        } else {
            failed += remove_file(&p).is_err() as u64;
        }
    }
    failed
}

/// 永久删除一个文件或文件夹
pub fn delete(p: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(p).is_err() {
        return Err(tr("已经不存在", "No longer exists").into());
    }
    if is_link(p) {
        return remove_link(p).map_err(|e| e.to_string());
    }
    if !p.is_dir() {
        return remove_file(p).map_err(|e| match e.raw_os_error() {
            Some(32) | Some(33) => tr("文件被其他程序占用", "File is in use by another program").into(),
            Some(5) => tr("没有权限", "Access denied").into(),
            _ => e.to_string(),
        });
    }
    let failed = walk(p);
    if failed == 0 && std::fs::remove_dir(p).is_ok() {
        return Ok(());
    }
    Err(if failed > 0 { tf!("{failed} 个文件被占用或没有权限，其余已删除", "{failed} files in use or access denied; the rest were deleted") } else { tr("文件夹删不掉", "Folder can't be deleted").into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn deletes_without_following_links() {
        let root = std::env::temp_dir().join(format!("uninstallpro-purge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(r"victim\deep")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join(r"victim\deep\a.txt"), b"a").unwrap();
        fs::write(root.join(r"victim\ro.txt"), b"r").unwrap();
        let mut perm = fs::metadata(root.join(r"victim\ro.txt")).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(root.join(r"victim\ro.txt"), perm).unwrap();
        fs::write(root.join(r"outside\keep.txt"), b"keep").unwrap();
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(root.join(r"victim\link"))
            .arg(root.join("outside"))
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(ok);

        assert_eq!(delete(&root.join("victim")), Ok(()));
        assert!(!root.join("victim").exists());
        assert!(root.join(r"outside\keep.txt").exists(), "不能跟着联接删到外面");

        // 被占用的文件：其余照删，报告失败
        fs::create_dir_all(root.join("busy")).unwrap();
        fs::write(root.join(r"busy\free.txt"), b"f").unwrap();
        let held = root.join(r"busy\held.txt");
        fs::write(&held, b"h").unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let f = fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
        let r = delete(&root.join("busy"));
        assert!(r.is_err(), "{r:?}");
        assert!(!root.join(r"busy\free.txt").exists());
        assert!(held.exists());
        drop(f);

        // 单个文件
        assert_eq!(delete(&held), Ok(()));
        assert!(delete(&held).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
