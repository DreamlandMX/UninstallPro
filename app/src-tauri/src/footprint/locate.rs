//! 找出每个程序拥有的文件夹（不算大小）。

use super::PartKind;
use crate::inventory::Program;
use crate::inventory::model::Kind;
use crate::names::Keys;
use crate::safety;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Candidate {
    pub kind: PartKind,
    pub path: PathBuf,
}

/// 数据目录的根，以及它下面的一层子目录名（只列一次，所有程序共用）
pub struct DataRoots {
    roots: Vec<(PartKind, PathBuf, Vec<String>)>,
    packages: Option<PathBuf>,
}

impl DataRoots {
    pub fn scan() -> DataRoots {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let locallow = local.as_ref().and_then(|l| l.parent()).map(|a| a.join("LocalLow"));
        let list = [
            (PartKind::Roaming, std::env::var_os("APPDATA").map(PathBuf::from)),
            (PartKind::Local, local.clone()),
            (PartKind::LocalLow, locallow),
            (PartKind::ProgramData, std::env::var_os("ProgramData").map(PathBuf::from)),
        ];
        let roots = list
            .into_iter()
            .filter_map(|(k, p)| p.map(|p| (k, p)))
            .map(|(k, p)| {
                let names = list_dirs(&p);
                (k, p, names)
            })
            .collect();
        DataRoots { roots, packages: local.map(|l| l.join("Packages")) }
    }

    #[cfg(test)]
    pub fn fake(roots: Vec<(PartKind, PathBuf, Vec<String>)>) -> DataRoots {
        DataRoots { roots, packages: None }
    }
}

fn list_dirs(p: &Path) -> Vec<String> {
    std::fs::read_dir(p)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// 一个程序在数据目录里匹配到的文件夹（纯名字匹配，读子目录时才碰文件系统）
pub fn data_dirs(keys: &Keys, roots: &DataRoots, list_sub: &dyn Fn(&Path) -> Vec<String>) -> Vec<Candidate> {
    let mut out = Vec::new();
    if keys.is_empty() {
        return out;
    }
    for (kind, root, names) in &roots.roots {
        for n in names {
            if keys.matches_top(n) {
                out.push(Candidate { kind: *kind, path: root.join(n) });
            } else if keys.matches_publisher(n) {
                for sub in list_sub(&root.join(n)) {
                    if keys.matches_product(&sub) || keys.matches_top(&sub) {
                        out.push(Candidate { kind: *kind, path: root.join(n).join(sub) });
                    }
                }
            }
        }
    }
    out
}

/// 所有程序的候选文件夹；返回 程序下标 → 候选列表，以及被多个程序认领的路径
pub fn locate_all(programs: &[Program]) -> (Vec<Vec<Candidate>>, HashMap<String, usize>) {
    let roots = DataRoots::scan();
    let protected = safety::protected_roots();
    let sub_cache: RefCell<HashMap<PathBuf, Vec<String>>> = RefCell::new(HashMap::new());
    let mut all = Vec::with_capacity(programs.len());

    for p in programs {
        let mut c = Vec::new();
        if let Some(loc) = p.install_location.as_deref().map(Path::new) {
            if loc.is_dir() && !safety::is_protected_with(loc, &protected) && !safety::is_under_windows(loc) {
                c.push(Candidate { kind: PartKind::Install, path: loc.to_path_buf() });
            }
        }
        if p.kind == Kind::Appx {
            if let (Some(fam), Some(pk)) = (&p.family_name, &roots.packages) {
                let d = pk.join(fam);
                if d.is_dir() {
                    c.push(Candidate { kind: PartKind::Package, path: d });
                }
            }
        } else {
            let keys = Keys::for_program(p);
            // 子目录列表缓存起来：几百个程序会反复查同一个发布者目录
            let found = data_dirs(&keys, &roots, &|d: &Path| {
                sub_cache.borrow_mut().entry(d.to_path_buf()).or_insert_with(|| list_dirs(d)).clone()
            });
            c.extend(found.into_iter().filter(|f| !safety::is_protected_with(&f.path, &protected)));
        }
        dedupe_nested(&mut c);
        all.push(c);
    }

    let mut claims: HashMap<String, usize> = HashMap::new();
    for c in &all {
        for x in c {
            *claims.entry(path_key(&x.path)).or_default() += 1;
        }
    }
    (all, claims)
}

/// 每个候选目录里嵌套着的「别的候选目录」（如 Steam 目录下的各个游戏）。
/// 统计大小时要跳过它们，否则同一份文件会算两次。键和值都是 path_key。
pub fn nested_claims(all: &[Vec<Candidate>]) -> HashMap<String, Vec<String>> {
    let mut keys: Vec<String> = all.iter().flatten().map(|c| path_key(&c.path)).collect();
    keys.sort();
    keys.dedup();
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for outer in &keys {
        let prefix = format!("{outer}\\");
        let inner: Vec<String> = keys.iter().filter(|k| k.starts_with(&prefix)).cloned().collect();
        if !inner.is_empty() {
            out.insert(outer.clone(), inner);
        }
    }
    out
}

pub fn path_key(p: &Path) -> String {
    p.to_string_lossy().to_ascii_lowercase().trim_end_matches('\\').to_string()
}

/// 去掉重复路径，以及被另一个候选包含的子路径（避免重复计数）
pub fn dedupe_nested(c: &mut Vec<Candidate>) {
    c.sort_by_key(|x| path_key(&x.path));
    let mut kept: Vec<Candidate> = Vec::new();
    for x in c.drain(..) {
        let k = path_key(&x.path);
        if kept.iter().any(|y| {
            let yk = path_key(&y.path);
            k == yk || k.starts_with(&(yk + "\\"))
        }) {
            continue;
        }
        kept.push(x);
    }
    *c = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_top_and_nested() {
        let roots = DataRoots::fake(vec![
            (PartKind::Roaming, PathBuf::from(r"R"), vec!["7-Zip".into(), "Code".into(), "Microsoft".into()]),
            (PartKind::Local, PathBuf::from(r"L"), vec!["Google".into(), "Temp".into()]),
        ]);
        let sub = |d: &Path| -> Vec<String> {
            match d.to_str().unwrap() {
                r"L\Google" => vec!["Chrome".into(), "DriveFS".into()],
                r"R\Microsoft" => vec!["Windows".into(), "Teams".into()],
                _ => vec![],
            }
        };
        let k = Keys::from_parts("Google Chrome", Some("Google LLC"), None);
        let got: Vec<_> = data_dirs(&k, &roots, &sub).into_iter().map(|c| c.path).collect();
        assert_eq!(got, vec![PathBuf::from(r"L\Google\Chrome")]);

        let k = Keys::from_parts("7-Zip 24.08 (x64)", Some("Igor Pavlov"), None);
        let got: Vec<_> = data_dirs(&k, &roots, &sub).into_iter().map(|c| c.path).collect();
        assert_eq!(got, vec![PathBuf::from(r"R\7-Zip")]);

        // 「Windows Terminal」不能匹配到 Microsoft\Windows
        let k = Keys::from_parts("Windows Terminal", Some("Microsoft Corporation"), None);
        assert!(data_dirs(&k, &roots, &sub).is_empty());
    }

    #[test]
    fn nested_dedupe() {
        let mut c = vec![
            Candidate { kind: PartKind::Install, path: PathBuf::from(r"C:\A\B") },
            Candidate { kind: PartKind::Install, path: PathBuf::from(r"C:\A") },
            Candidate { kind: PartKind::Install, path: PathBuf::from(r"C:\AB") },
            Candidate { kind: PartKind::Install, path: PathBuf::from(r"c:\a\") },
        ];
        dedupe_nested(&mut c);
        let got: Vec<_> = c.into_iter().map(|x| x.path).collect();
        assert_eq!(got, vec![PathBuf::from(r"C:\A"), PathBuf::from(r"C:\AB")]);
    }
}
