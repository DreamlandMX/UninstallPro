//! 程序在注册表里的键：卸载项、SOFTWARE 下以它命名的键、以及各关联项登记的位置。

use crate::i18n::tr;
use super::{LinkItem, LinkKind};
use crate::inventory::Program;
use crate::names::Keys;
use serde::Serialize;
use winreg::RegKey;
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RegKeyItem {
    pub path: String,
    /// 键及其子键里一共多少个值；超过上限时为上限值并置 capped
    pub values: u32,
    pub capped: bool,
    /// 为什么认为它属于这个程序
    pub why: String,
}

#[derive(Clone, Copy)]
enum Hive {
    Lm,
    Cu,
}

impl Hive {
    fn key(self) -> RegKey {
        RegKey::predef(match self {
            Hive::Lm => HKEY_LOCAL_MACHINE,
            Hive::Cu => HKEY_CURRENT_USER,
        })
    }
}

struct Root {
    hive: Hive,
    flags: u32,
    open: &'static str,
    shown: &'static str,
    names: Vec<String>,
}

/// SOFTWARE 三处的顶层子键名（只读一次）
pub struct SoftwareRoots(Vec<Root>);

impl SoftwareRoots {
    pub fn scan() -> SoftwareRoots {
        let defs = [
            (Hive::Lm, KEY_WOW64_64KEY, "SOFTWARE", r"HKLM\SOFTWARE"),
            (Hive::Lm, KEY_WOW64_32KEY, "SOFTWARE", r"HKLM\SOFTWARE\WOW6432Node"),
            (Hive::Cu, 0, "Software", r"HKCU\Software"),
        ];
        SoftwareRoots(
            defs.into_iter()
                .map(|(hive, flags, open, shown)| {
                    let names = hive
                        .key()
                        .open_subkey_with_flags(open, KEY_READ | flags)
                        .map(|k| k.enum_keys().flatten().collect())
                        .unwrap_or_default();
                    Root { hive, flags, open, shown, names }
                })
                .collect(),
        )
    }
}

const MAX_VALUES: u32 = 50_000;

pub fn for_program(p: &Program, roots: &SoftwareRoots, links: &[&LinkItem]) -> Vec<RegKeyItem> {
    let mut out: Vec<RegKeyItem> = Vec::new();
    if let Some(k) = &p.reg_key {
        push(&mut out, k, tr("卸载项", "Uninstall entry"));
    }
    let keys = Keys::for_program(p);
    if !keys.is_empty() {
        for r in &roots.0 {
            let Ok(base) = r.hive.key().open_subkey_with_flags(r.open, KEY_READ | r.flags) else { continue };
            for n in &r.names {
                if keys.matches_top(n) {
                    push(&mut out, &format!(r"{}\{n}", r.shown), tr("以程序名命名", "Named after the program"));
                } else if keys.matches_publisher(n) {
                    let Ok(pk) = base.open_subkey_with_flags(n, KEY_READ | r.flags) else { continue };
                    for sub in pk.enum_keys().flatten() {
                        if keys.matches_product(&sub) || keys.matches_top(&sub) {
                            push(&mut out, &format!(r"{}\{n}\{sub}", r.shown), tr("发布者 \\ 程序名", "Publisher \\ program"));
                        }
                    }
                }
            }
        }
    }
    for l in links {
        if !l.location.starts_with("HK") {
            continue;
        }
        let why = match l.kind {
            LinkKind::Service => tr("服务", "Service"),
            LinkKind::Driver => tr("驱动", "Driver"),
            LinkKind::Startup => tr("开机自启", "Startup"),
            LinkKind::ContextMenu => tr("右键菜单", "Context menu"),
            LinkKind::FileAssoc => tr("文件关联", "File association"),
            LinkKind::AppPath => tr("程序路径", "App path"),
            LinkKind::Task => tr("计划任务", "Scheduled task"),
        };
        push(&mut out, &l.location, why);
    }
    for item in &mut out {
        let (n, capped) = count_values(&item.path);
        item.values = n;
        item.capped = capped;
    }
    out
}

fn push(out: &mut Vec<RegKeyItem>, path: &str, why: &str) {
    if out.iter().any(|x| x.path.eq_ignore_ascii_case(path)) {
        return;
    }
    out.push(RegKeyItem { path: path.to_string(), values: 0, capped: false, why: why.to_string() });
}

/// 把显示用路径拆成 (hive, 打开标志, 子路径)。Run 值这类「键\值名」的路径按值算 1。
fn open(path: &str) -> Option<RegKey> {
    let (hive_s, rest) = path.split_once('\\')?;
    let hive = match hive_s {
        "HKLM" => HKEY_LOCAL_MACHINE,
        "HKCU" => HKEY_CURRENT_USER,
        "HKCR" => HKEY_CLASSES_ROOT,
        _ => return None,
    };
    let (flags, sub) = if hive == HKEY_LOCAL_MACHINE {
        match rest.strip_prefix(r"SOFTWARE\WOW6432Node\") {
            Some(s) => (KEY_WOW64_32KEY, format!(r"SOFTWARE\{s}")),
            None => (KEY_WOW64_64KEY, rest.to_string()),
        }
    } else {
        (0, rest.to_string())
    };
    RegKey::predef(hive).open_subkey_with_flags(sub, KEY_READ | flags).ok()
}

pub fn count_values(path: &str) -> (u32, bool) {
    match open(path) {
        Some(k) => {
            let mut n = 0u32;
            walk(&k, 0, &mut n);
            (n.min(MAX_VALUES), n >= MAX_VALUES)
        }
        // 打不开的通常是「键\值名」（开机自启项），算一个值
        None => (1, false),
    }
}

fn walk(k: &RegKey, depth: usize, n: &mut u32) {
    if *n >= MAX_VALUES || depth > 12 {
        return;
    }
    *n += k.enum_values().count() as u32;
    for sub in k.enum_keys().flatten() {
        if let Ok(s) = k.open_subkey(&sub) {
            walk(&s, depth + 1, n);
        }
    }
}
