//! 多线程统计文件夹大小，同时区分出缓存。

use jwalk::WalkDir;
use std::path::Path;

/// 这些名字的子文件夹视为缓存 / 日志 / 临时文件（可清理）
const CACHE_DIRS: &[&str] = &[
    "cache", "caches", "code cache", "gpucache", "shadercache", "dawncache", "dawngraphitecache",
    "dawnwebgpucache", "grshadercache", "graphitedawncache", "cachestorage", "cacheddata", "temp", "tmp",
    "logs", "crashdumps", "crashpad",
];

pub fn is_cache_dir(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    CACHE_DIRS.contains(&n.as_str())
}

#[derive(Default, Debug, Clone)]
pub struct DirSize {
    pub bytes: u64,
    pub cache_bytes: u64,
    pub files: u64,
    /// 有读不了的子目录
    pub denied: bool,
    /// 每个最外层的缓存文件夹和它的大小
    pub caches: Vec<(std::path::PathBuf, u64)>,
}

#[cfg(test)]
pub fn measure(dir: &Path, with_cache: bool, cancelled: &dyn Fn() -> bool) -> DirSize {
    measure_excluding(dir, with_cache, Vec::new(), cancelled)
}

/// 同 measure，但跳过 `exclude` 里的子目录（小写完整路径，不带结尾反斜杠），不进入也不计数
pub fn measure_excluding(dir: &Path, with_cache: bool, exclude: Vec<String>, cancelled: &dyn Fn() -> bool) -> DirSize {
    let mut s = DirSize::default();
    let base_depth = 0usize;
    // 记录哪些深度处于缓存目录中：jwalk 按目录顺序产出，用路径前缀判断更简单可靠
    let mut cache_prefix: Option<std::path::PathBuf> = None;
    let walker = WalkDir::new(dir)
        .skip_hidden(false)
        .follow_links(false)
        .sort(true)
        .parallelism(jwalk::Parallelism::Serial)
        .process_read_dir(move |_, _, _, children| {
            if exclude.is_empty() {
                return;
            }
            children.retain(|c| match c {
                Ok(e) if e.file_type().is_dir() => {
                    let k = e.path().to_string_lossy().to_ascii_lowercase();
                    !exclude.iter().any(|x| *x == k)
                }
                _ => true,
            });
        });
    for entry in walker {
        if cancelled() {
            break;
        }
        let e = match entry {
            Ok(e) => e,
            Err(_) => {
                s.denied = true;
                continue;
            }
        };
        if e.depth() == base_depth {
            continue;
        }
        let ft = e.file_type();
        let path = e.path();
        if let Some(cp) = &cache_prefix {
            if !path.starts_with(cp) {
                cache_prefix = None;
            }
        }
        if ft.is_dir() {
            if with_cache && cache_prefix.is_none() && is_cache_dir(&e.file_name().to_string_lossy()) {
                cache_prefix = Some(path.clone());
                s.caches.push((path.clone(), 0));
            }
            continue;
        }
        if !ft.is_file() {
            continue; // 符号链接 / 目录联接不跟随、不计
        }
        let Ok(m) = e.metadata() else { continue };
        let len = m.len();
        s.bytes += len;
        s.files += 1;
        if cache_prefix.is_some() {
            s.cache_bytes += len;
            if let Some(c) = s.caches.last_mut() {
                c.1 += len;
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn counts_files_and_cache() {
        let root = std::env::temp_dir().join(format!("uninstallpro-size-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/Cache/x")).unwrap();
        fs::create_dir_all(root.join("b")).unwrap();
        fs::write(root.join("a/one.bin"), vec![0u8; 100]).unwrap();
        fs::write(root.join("a/Cache/two.bin"), vec![0u8; 30]).unwrap();
        fs::write(root.join("a/Cache/x/three.bin"), vec![0u8; 20]).unwrap();
        fs::write(root.join("b/four.bin"), vec![0u8; 7]).unwrap();
        // 名字以 Cache 开头但不是缓存目录
        fs::create_dir_all(root.join("Cachet")).unwrap();
        fs::write(root.join("Cachet/five.bin"), vec![0u8; 3]).unwrap();

        let s = measure(&root, true, &|| false);
        assert_eq!(s.bytes, 160);
        assert_eq!(s.cache_bytes, 50);
        assert_eq!(s.files, 5);
        assert_eq!(s.caches, vec![(root.join("a").join("Cache"), 50)]);
        let s = measure(&root, false, &|| false);
        assert_eq!(s.cache_bytes, 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn skips_excluded_subdirs() {
        let root = std::env::temp_dir().join(format!("uninstallpro-excl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("apps/Game")).unwrap();
        fs::write(root.join("launcher.bin"), vec![0u8; 10]).unwrap();
        fs::write(root.join("apps/Game/data.bin"), vec![0u8; 1000]).unwrap();
        let key = root.join("apps/Game").to_string_lossy().to_ascii_lowercase().replace('/', "\\");
        let s = measure_excluding(&root, false, vec![key], &|| false);
        assert_eq!(s.bytes, 10);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn missing_dir_is_zero() {
        let s = measure(Path::new(r"C:\definitely\not\here"), true, &|| false);
        assert_eq!(s.bytes, 0);
    }
}
