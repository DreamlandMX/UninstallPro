//! 整盘扫描的快速方式：直接读 NTFS 的主文件表（MFT），几秒到十几秒扫完整个盘。
//!
//! 只读：以只读方式打开卷（`\\.\C:`），按顺序读出 MFT 里的每条文件记录，取名字、父文件夹、大小、修改时间，
//! 再拼成和 `read_dir` 遍历完全相同的结果（`ScanResult`）。需要管理员权限，只支持 NTFS。
//! 任何一步出错都返回 Err，由调用方退回普通的遍历方式，所以这里宁可报错也不猜。
//!
//! 和普通遍历保持一致的规则：
//! - 硬链接：每个名字都算一次（`read_dir` 在每个文件夹里都会列出它）。
//! - 符号链接、目录联接（名称代理类的重解析点）不跟随、不计；OneDrive 占位文件等其他重解析点照常计。
//! - 大小是文件的实际长度（主数据流），不是占用的簇。
//! - NTFS 自己的元文件（$MFT、$Extend 下的 $UsnJrnl 等）不计，`read_dir` 也看不到它们。

use crate::i18n::tr;
use super::{BigFile, ExtStat, NO_PARENT, Progress, Raw, ScanResult, TOP_FILES, ext_of, flatten};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

const ROOT: u32 = 5;
/// 0–15 号是 NTFS 元文件（5 号是根目录）
const FIRST_USER_RECORD: u32 = 16;
/// 先多记一些大文件：其中可能有最后发现不在目录树里的（元文件、孤立记录），过滤后再取前 TOP_FILES 个
const TOP_CANDIDATES: usize = TOP_FILES * 4;

const ATTR_STANDARD_INFORMATION: u32 = 0x10;
const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_REPARSE_POINT: u32 = 0xC0;
const ATTR_END: u32 = 0xFFFF_FFFF;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// 重解析标记的「名称代理」位：符号链接、目录联接都有这一位（std 的 is_symlink 也是按它判断的）
const REPARSE_TAG_NAME_SURROGATE: u32 = 0x2000_0000;
/// FILE_NAME 的命名空间：2 = 只有 8.3 短名
const NS_DOS: u8 = 2;

// ───────────── 解析一条文件记录（纯函数，单元测试直接喂字节） ─────────────

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()))
}
fn u64le(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap()))
}

/// 修正更新序列：每个扇区最后两个字节写盘时被换成了序列号，要换回原值。对不上说明记录损坏。
pub(crate) fn apply_fixup(rec: &mut [u8], sector: usize) -> bool {
    let (Some(off), Some(count)) = (u16le(rec, 4), u16le(rec, 6)) else { return false };
    let (off, count) = (off as usize, count as usize);
    if count < 2 || sector < 2 || off + count * 2 > rec.len() || (count - 1) * sector > rec.len() {
        return false;
    }
    let usn = [rec[off], rec[off + 1]];
    for i in 1..count {
        let end = i * sector;
        if rec[end - 2..end] != usn {
            return false;
        }
        rec[end - 2] = rec[off + i * 2];
        rec[end - 1] = rec[off + i * 2 + 1];
    }
    true
}

/// 一段数据在卷上的位置：从第 `lcn` 簇开始连续 `len` 簇；`lcn` 为 None 是稀疏（没有分配）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Run {
    pub lcn: Option<u64>,
    pub len: u64,
}

/// 解析非常驻属性的数据段列表（mapping pairs）
pub(crate) fn decode_runs(b: &[u8]) -> Option<Vec<Run>> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut lcn: i64 = 0;
    loop {
        let h = *b.get(i)?;
        if h == 0 {
            return Some(out);
        }
        let (ls, os) = ((h & 0x0F) as usize, (h >> 4) as usize);
        if ls == 0 || ls > 8 || os > 8 {
            return None;
        }
        i += 1;
        let lb = b.get(i..i + ls)?;
        let mut len = 0u64;
        for (k, &x) in lb.iter().enumerate() {
            len |= (x as u64) << (8 * k);
        }
        i += ls;
        if os == 0 {
            out.push(Run { lcn: None, len });
            continue;
        }
        let ob = b.get(i..i + os)?;
        let mut d = 0i64;
        for (k, &x) in ob.iter().enumerate() {
            d |= (x as i64) << (8 * k);
        }
        // 符号扩展
        if ob[os - 1] & 0x80 != 0 && os < 8 {
            d |= -1i64 << (8 * os);
        }
        i += os;
        lcn = lcn.checked_add(d)?;
        if lcn < 0 {
            return None;
        }
        out.push(Run { lcn: Some(lcn as u64), len });
    }
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Rec {
    pub in_use: bool,
    pub is_dir: bool,
    /// 扩展记录：属于哪条基本记录（0 = 自己就是基本记录）
    pub base: u32,
    pub has_attr_list: bool,
    /// (父文件夹记录号, 命名空间, 名字)
    pub names: Vec<(u32, u8, String)>,
    /// 主数据流的长度（只在起始 VCN 为 0 的那一段里有）
    pub size: Option<u64>,
    pub mtime: Option<i64>,
    pub attrs: Option<u32>,
    pub reparse_tag: Option<u32>,
    /// 主数据流的数据段（只有读 $MFT 自己时需要）：(起始 VCN, 段)
    pub runs: Option<(u64, Vec<Run>)>,
    /// 属性列表（只有 $MFT 自己需要）：主数据流各段所在的记录号和起始 VCN
    pub data_list: Vec<(u64, u32)>,
}

/// 常驻属性的内容
fn resident(a: &[u8]) -> Option<&[u8]> {
    let vl = u32le(a, 0x10)? as usize;
    let vo = u16le(a, 0x14)? as usize;
    a.get(vo..vo + vl)
}

/// FILETIME（1601 年起的 100 纳秒）→ Unix 毫秒
fn filetime_ms(ft: u64) -> i64 {
    (ft / 10_000) as i64 - 11_644_473_600_000
}

/// 解析一条已经修正过的文件记录。不是 "FILE" 开头或结构不对返回 None。
pub(crate) fn parse_record(r: &[u8], want_runs: bool) -> Option<Rec> {
    if r.get(0..4)? != b"FILE" {
        return None;
    }
    let flags = u16le(r, 0x16)?;
    let used = (u32le(r, 0x18)? as usize).min(r.len());
    let mut rec = Rec {
        in_use: flags & 1 != 0,
        is_dir: flags & 2 != 0,
        base: (u64le(r, 0x20)? & 0xFFFF_FFFF_FFFF) as u32,
        ..Default::default()
    };
    let mut o = u16le(r, 0x14)? as usize;
    while o + 16 <= used {
        let ty = u32le(r, o)?;
        if ty == ATTR_END {
            break;
        }
        let len = u32le(r, o + 4)? as usize;
        if len < 16 || o + len > used {
            return None;
        }
        let a = &r[o..o + len];
        let non_resident = a[8] != 0;
        let name_len = a[9];
        match ty {
            ATTR_STANDARD_INFORMATION if !non_resident => {
                let v = resident(a)?;
                rec.mtime = u64le(v, 8).map(filetime_ms);
                rec.attrs = u32le(v, 0x20);
            }
            ATTR_ATTRIBUTE_LIST => {
                rec.has_attr_list = true;
                if want_runs && !non_resident {
                    let v = resident(a)?;
                    let mut i = 0;
                    while i + 0x1A <= v.len() {
                        let et = u32le(v, i)?;
                        let el = u16le(v, i + 4)? as usize;
                        let enl = v[i + 6];
                        if el == 0 {
                            break;
                        }
                        if et == ATTR_DATA && enl == 0 {
                            let vcn = u64le(v, i + 8)?;
                            let at = (u64le(v, i + 0x10)? & 0xFFFF_FFFF_FFFF) as u32;
                            rec.data_list.push((vcn, at));
                        }
                        i += el;
                    }
                }
            }
            ATTR_FILE_NAME if !non_resident => {
                let v = resident(a)?;
                let parent = (u64le(v, 0)? & 0xFFFF_FFFF_FFFF) as u32;
                let n = *v.get(0x40)? as usize;
                let ns = *v.get(0x41)?;
                let units: Vec<u16> = v.get(0x42..0x42 + n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                rec.names.push((parent, ns, String::from_utf16_lossy(&units)));
            }
            ATTR_DATA if name_len == 0 => {
                if non_resident {
                    let lowest = u64le(a, 0x10)?;
                    if lowest == 0 {
                        rec.size = u64le(a, 0x30);
                    }
                    if want_runs {
                        let mp = u16le(a, 0x20)? as usize;
                        rec.runs = Some((lowest, decode_runs(a.get(mp..)?)?));
                    }
                } else {
                    rec.size = Some(u32le(a, 0x10)? as u64);
                }
            }
            ATTR_REPARSE_POINT => {
                if !non_resident {
                    rec.reparse_tag = resident(a).and_then(|v| u32le(v, 0));
                }
            }
            _ => {}
        }
        o += len;
    }
    Some(rec)
}

// ───────────── 把记录拼成目录树 ─────────────

struct FileEntry {
    parent: u32,
    ext: u32,
    size: u64,
    mtime: i64,
}

#[derive(Default)]
struct Pending {
    base_seen: bool,
    in_use: bool,
    is_dir: bool,
    names: Vec<(u32, u8, String)>,
    size: Option<u64>,
    mtime: i64,
    attrs: u32,
    tag: Option<u32>,
}

pub(crate) struct Builder {
    dirs: HashMap<u32, (u32, String)>,
    files: Vec<FileEntry>,
    exts: Vec<String>,
    ext_ids: HashMap<String, u32>,
    top: BinaryHeap<Reverse<(u64, u32, String, i64)>>,
    pending: HashMap<u32, Pending>,
}

impl Builder {
    pub fn new() -> Self {
        Builder { dirs: HashMap::new(), files: Vec::new(), exts: Vec::new(), ext_ids: HashMap::new(), top: BinaryHeap::new(), pending: HashMap::new() }
    }

    /// 喂一条记录（记录号 + 解析结果）
    pub fn add(&mut self, no: u32, r: Rec, progress: &Progress) {
        if r.base != 0 {
            // 扩展记录：并到它的基本记录上，等全部读完再处理
            if r.in_use && (r.base >= FIRST_USER_RECORD || r.base == ROOT) {
                let p = self.pending.entry(r.base).or_default();
                p.names.extend(r.names);
                if r.size.is_some() {
                    p.size = r.size;
                }
                if r.reparse_tag.is_some() {
                    p.tag = r.reparse_tag;
                }
            }
            return;
        }
        if no < FIRST_USER_RECORD && no != ROOT {
            return;
        }
        let p = Pending {
            base_seen: true,
            in_use: r.in_use,
            is_dir: r.is_dir,
            names: r.names,
            size: r.size,
            mtime: r.mtime.unwrap_or(0),
            attrs: r.attrs.unwrap_or(0),
            tag: r.reparse_tag,
        };
        if r.has_attr_list {
            let e = self.pending.entry(no).or_default();
            e.base_seen = true;
            e.in_use = p.in_use;
            e.is_dir = p.is_dir;
            e.names.extend(p.names);
            e.size = e.size.or(p.size);
            e.mtime = p.mtime;
            e.attrs = p.attrs;
            e.tag = e.tag.or(p.tag);
        } else {
            self.finalize(no, p, progress);
        }
    }

    fn finalize(&mut self, no: u32, p: Pending, progress: &Progress) {
        if !p.in_use || no == ROOT {
            return;
        }
        // 符号链接 / 目录联接：不跟随、不计
        if p.attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 && p.tag.is_some_and(|t| t & REPARSE_TAG_NAME_SURROGATE != 0) {
            return;
        }
        // 有长名时不要 8.3 短名；同一个 (父, 名字) 只算一次
        let has_long = p.names.iter().any(|n| n.1 != NS_DOS);
        let mut seen = HashSet::new();
        let names: Vec<(u32, String)> = p
            .names
            .into_iter()
            .filter(|n| !has_long || n.1 != NS_DOS)
            .filter(|n| seen.insert((n.0, n.2.to_lowercase())))
            .map(|n| (n.0, n.2))
            .collect();
        if p.is_dir {
            if let Some((parent, name)) = names.into_iter().next() {
                self.dirs.insert(no, (parent, name));
                progress.dirs.fetch_add(1, Relaxed);
            }
            return;
        }
        let size = p.size.unwrap_or(0);
        for (parent, name) in names {
            let e = ext_of(&name);
            let ext = match self.ext_ids.get(&e) {
                Some(&i) => i,
                None => {
                    let i = self.exts.len() as u32;
                    self.exts.push(e.clone());
                    self.ext_ids.insert(e, i);
                    i
                }
            };
            self.files.push(FileEntry { parent, ext, size, mtime: p.mtime });
            progress.files.fetch_add(1, Relaxed);
            progress.bytes.fetch_add(size, Relaxed);
            if self.top.len() < TOP_CANDIDATES {
                self.top.push(Reverse((size, parent, name, p.mtime)));
            } else if self.top.peek().is_some_and(|m| size > m.0.0) {
                self.top.pop();
                self.top.push(Reverse((size, parent, name, p.mtime)));
            }
        }
    }

    /// 全部记录读完：处理等着的记录，从根目录拼出树
    pub fn finish(mut self, root: &Path, progress: &Progress) -> (Vec<super::DirNode>, Vec<BigFile>, HashMap<String, ExtStat>, u64) {
        for (no, p) in std::mem::take(&mut self.pending) {
            if p.base_seen {
                self.finalize(no, p, progress);
            }
        }
        // 父 → 子
        let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
        for (&no, (parent, _)) in &self.dirs {
            if *parent != no {
                kids.entry(*parent).or_default().push(no);
            }
        }
        // 从根能走到的文件夹（元文件下的、父记录已经不在的都不算）
        let mut reach: HashSet<u32> = HashSet::from([ROOT]);
        let mut stack = vec![ROOT];
        while let Some(d) = stack.pop() {
            for &c in kids.get(&d).map(|v| v.as_slice()).unwrap_or(&[]) {
                if reach.insert(c) {
                    stack.push(c);
                }
            }
        }
        // 每个文件夹自己的文件
        let mut own: HashMap<u32, (u64, u32, i64)> = HashMap::new();
        let mut by_ext: HashMap<String, ExtStat> = HashMap::new();
        for f in &self.files {
            if !reach.contains(&f.parent) {
                continue;
            }
            let o = own.entry(f.parent).or_insert((0, 0, 0));
            o.0 += f.size;
            o.1 += 1;
            o.2 = o.2.max(f.mtime);
            let x = by_ext.entry(self.exts[f.ext as usize].clone()).or_default();
            x.bytes += f.size;
            x.files += 1;
        }
        let root_name = root.to_string_lossy().trim_end_matches('\\').to_string();
        let raw = build(ROOT, root_name, &kids, &self.dirs, &own);
        let mut dirs = Vec::new();
        let mut unreadable = 0;
        flatten(raw, NO_PARENT, &mut dirs, &mut unreadable);
        // 最大的文件：只要目录树里的
        let mut cands: Vec<(u64, u32, String, i64)> = self.top.into_iter().map(|Reverse(x)| x).filter(|x| reach.contains(&x.1)).collect();
        cands.sort_by(|a, b| b.0.cmp(&a.0));
        cands.truncate(TOP_FILES);
        let mut top: Vec<BigFile> = cands
            .into_iter()
            .map(|(size, parent, name, modified)| BigFile { path: dir_path(root, parent, &self.dirs).join(name).to_string_lossy().into_owned(), size, modified })
            .collect();
        top.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
        let files = dirs.first().map(|d| d.files).unwrap_or(0);
        (dirs, top, by_ext, files)
    }
}

fn build(no: u32, name: String, kids: &HashMap<u32, Vec<u32>>, dirs: &HashMap<u32, (u32, String)>, own: &HashMap<u32, (u64, u32, i64)>) -> Raw {
    let (own_size, own_files, modified) = own.get(&no).copied().unwrap_or((0, 0, 0));
    let children = kids
        .get(&no)
        .map(|v| v.iter().map(|&c| build(c, dirs[&c].1.clone(), kids, dirs, own)).collect())
        .unwrap_or_default();
    Raw { name, own_size, own_files, modified, denied: false, children }
}

fn dir_path(root: &Path, mut no: u32, dirs: &HashMap<u32, (u32, String)>) -> std::path::PathBuf {
    let mut names = Vec::new();
    while no != ROOT {
        let Some((parent, name)) = dirs.get(&no) else { break };
        names.push(name.as_str());
        if *parent == no {
            break;
        }
        no = *parent;
    }
    let mut p = root.to_path_buf();
    for n in names.into_iter().rev() {
        p.push(n);
    }
    p
}

// ───────────── 读卷 ─────────────

#[cfg(windows)]
mod volume {
    use super::*;
    use std::fs::File;
    use std::os::windows::fs::FileExt;
    use std::os::windows::io::AsRawHandle;

    pub struct Volume {
        file: File,
        pub sector: usize,
        pub record: usize,
        /// MFT 在卷上的各段：(字节偏移, 字节长度)，按 VCN 顺序
        pub extents: Vec<(u64, u64)>,
        pub valid: u64,
    }

    impl Volume {
        /// `drive` 形如 "C:"
        pub fn open(drive: &str) -> Result<Volume, String> {
            use windows::Win32::Foundation::HANDLE;
            use windows::Win32::System::IO::DeviceIoControl;
            use windows::Win32::System::Ioctl::{FSCTL_GET_NTFS_VOLUME_DATA, NTFS_VOLUME_DATA_BUFFER};
            let file = File::open(format!(r"\\.\{drive}")).map_err(|e| tf!("打开卷 {drive} 失败：{e}", "Opening volume {drive} failed: {e}"))?;
            let mut d = NTFS_VOLUME_DATA_BUFFER::default();
            let mut got = 0u32;
            unsafe {
                DeviceIoControl(
                    HANDLE(file.as_raw_handle()),
                    FSCTL_GET_NTFS_VOLUME_DATA,
                    None,
                    0,
                    Some(&mut d as *mut _ as *mut _),
                    size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32,
                    Some(&mut got),
                    None,
                )
            }
            .map_err(|e| tf!("{drive} 不是 NTFS 或读不到卷信息：{e}", "{drive} isn't NTFS or its volume info can't be read: {e}"))?;
            let sector = d.BytesPerSector as usize;
            let cluster = d.BytesPerCluster as u64;
            let record = d.BytesPerFileRecordSegment as usize;
            if !(512..=4096).contains(&sector) || record < 1024 || record > 4096 || cluster == 0 {
                return Err(tf!("卷参数不支持：扇区 {sector}，记录 {record}，簇 {cluster}", "Unsupported volume parameters: sector {sector}, record {record}, cluster {cluster}"));
            }
            let mut v = Volume { file, sector, record, extents: Vec::new(), valid: d.MftValidDataLength as u64 };
            let start = d.MftStartLcn as u64 * cluster;
            // 先只知道第 0 号记录在哪；读出 $MFT 自己的数据段
            let mut r0 = vec![0u8; record];
            v.read_at(start, &mut r0)?;
            if !apply_fixup(&mut r0, sector) {
                return Err(tr("$MFT 记录损坏", "$MFT record is corrupt").into());
            }
            let m = parse_record(&r0, true).ok_or(tr("$MFT 记录无法解析", "$MFT record can't be parsed"))?;
            let mut runs: Vec<(u64, Vec<Run>)> = m.runs.into_iter().collect();
            v.extents = to_extents(&runs, cluster)?;
            // MFT 很碎时，后面的数据段记在别的记录里（属性列表指过去）
            for (vcn, at) in m.data_list {
                if at == 0 || runs.iter().any(|r| r.0 == vcn) {
                    continue;
                }
                let mut b = vec![0u8; record];
                v.read_record(at, &mut b)?;
                if !apply_fixup(&mut b, sector) {
                    return Err(tr("$MFT 的扩展记录损坏", "$MFT extension record is corrupt").into());
                }
                let x = parse_record(&b, true).ok_or(tr("$MFT 的扩展记录无法解析", "$MFT extension record can't be parsed"))?;
                runs.extend(x.runs);
            }
            runs.sort_by_key(|r| r.0);
            v.extents = to_extents(&runs, cluster)?;
            Ok(v)
        }

        fn read_at(&self, mut off: u64, mut buf: &mut [u8]) -> Result<(), String> {
            while !buf.is_empty() {
                let n = self.file.seek_read(buf, off).map_err(|e| tf!("读卷失败：{e}", "Reading the volume failed: {e}"))?;
                if n == 0 {
                    return Err(tr("读卷时提前结束", "Volume read ended early").into());
                }
                off += n as u64;
                buf = &mut buf[n..];
            }
            Ok(())
        }

        /// 按记录号读一条（用已知的数据段换算位置）
        fn read_record(&self, no: u32, buf: &mut [u8]) -> Result<(), String> {
            let mut want = no as u64 * self.record as u64;
            for &(off, len) in &self.extents {
                if want < len {
                    return self.read_at(off + want, buf);
                }
                want -= len;
            }
            Err(tf!("记录 {no} 不在已知的 MFT 数据段里", "Record {no} isn't in any known MFT data run"))
        }

        /// 按顺序读出全部记录，每条交给 `f(记录号, 字节)`；`cancel` 置位时停下
        pub fn each_record(&self, cancel: &AtomicBool, mut f: impl FnMut(u32, &mut [u8]), mut tick: impl FnMut(u64, u64)) -> Result<(), String> {
            const CHUNK: usize = 8 * 1024 * 1024;
            let total = self.valid.min(self.extents.iter().map(|e| e.1).sum());
            let mut buf = vec![0u8; CHUNK];
            let mut done = 0u64;
            let mut no: u64 = 0;
            for &(off, len) in &self.extents {
                let mut pos = 0u64;
                while pos < len && done < total {
                    if cancel.load(Relaxed) {
                        return Ok(());
                    }
                    let n = (CHUNK as u64).min(len - pos).min(total - done) as usize;
                    let n = n - n % self.record;
                    if n == 0 {
                        break;
                    }
                    self.read_at(off + pos, &mut buf[..n])?;
                    for r in buf[..n].chunks_exact_mut(self.record) {
                        f(no as u32, r);
                        no += 1;
                    }
                    pos += n as u64;
                    done += n as u64;
                    tick(done, total);
                }
            }
            Ok(())
        }
    }

    fn to_extents(runs: &[(u64, Vec<Run>)], cluster: u64) -> Result<Vec<(u64, u64)>, String> {
        let mut out = Vec::new();
        for (_, rs) in runs {
            for r in rs {
                let lcn = r.lcn.ok_or(tr("MFT 里有稀疏段，不支持", "The MFT has a sparse run; not supported"))?;
                out.push((lcn * cluster, r.len * cluster));
            }
        }
        if out.is_empty() {
            return Err(tr("找不到 MFT 的数据段", "MFT data runs not found").into());
        }
        Ok(out)
    }
}

/// 扫描整个盘（`root` 必须是盘根，如 `C:\`）。失败返回 Err，调用方退回普通遍历。
#[cfg(windows)]
pub fn scan(root: &Path, cancel: &AtomicBool, progress: &Progress) -> Result<ScanResult, String> {
    let t = Instant::now();
    let s = root.to_string_lossy();
    let drive = s.trim_end_matches('\\');
    if drive.len() != 2 || !drive.ends_with(':') {
        return Err(tr("只能扫描整个盘", "Only whole drives can be scanned").into());
    }
    let v = volume::Volume::open(drive)?;
    let sector = v.sector;
    let mut b = Builder::new();
    let mut bad = 0u64;
    if let Ok(mut c) = progress.current.lock() {
        *c = format!("正在读取 {drive} 的 NTFS 主文件表");
    }
    v.each_record(
        cancel,
        |no, r| {
            if r[0..4] != *b"FILE" {
                return; // 没用过的记录
            }
            if !apply_fixup(r, sector) {
                bad += 1;
                return;
            }
            match parse_record(r, false) {
                Some(rec) => b.add(no, rec, progress),
                None => bad += 1,
            }
        },
        |done, total| {
            if let Ok(mut c) = progress.current.try_lock() {
                *c = format!("正在读取 {drive} 的 NTFS 主文件表（{}%）", done * 100 / total.max(1));
            }
        },
    )?;
    let cancelled = cancel.load(Relaxed);
    if cancelled {
        return Ok(ScanResult {
            root: root.to_path_buf(),
            dirs: vec![super::DirNode {
                name: drive.to_string(),
                parent: NO_PARENT,
                size: 0,
                files: 0,
                own_size: 0,
                own_files: 0,
                modified: 0,
                children: Vec::new(),
                denied: false,
                removed: false,
            }],
            top_files: Vec::new(),
            by_ext: HashMap::new(),
            unreadable: 0,
            files: 0,
            elapsed_ms: t.elapsed().as_millis() as u64,
            finished_at: crate::cleanup::journal::now_ms(),
            cancelled: true,
        });
    }
    // 损坏的记录太多就不信这次的结果
    if bad > 1000 {
        return Err(tf!("有 {bad} 条记录无法解析", "{bad} records can't be parsed"));
    }
    let (dirs, top_files, by_ext, files) = b.finish(root, progress);
    Ok(ScanResult {
        root: root.to_path_buf(),
        dirs,
        top_files,
        by_ext,
        unreadable: 0,
        files,
        elapsed_ms: t.elapsed().as_millis() as u64,
        finished_at: crate::cleanup::journal::now_ms(),
        cancelled: false,
    })
}

#[cfg(not(windows))]
pub fn scan(_root: &Path, _cancel: &AtomicBool, _progress: &Progress) -> Result<ScanResult, String> {
    Err(tr("只支持 Windows", "Windows only").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECTOR: usize = 512;
    const SIZE: usize = 1024;

    /// 拼一条文件记录：属性按给的顺序放，最后写好更新序列（模拟写盘后的样子）
    fn record(flags: u16, base: u32, attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut r = vec![0u8; SIZE];
        r[0..4].copy_from_slice(b"FILE");
        r[4..6].copy_from_slice(&0x30u16.to_le_bytes()); // 更新序列位置
        r[6..8].copy_from_slice(&3u16.to_le_bytes()); // 1 + 两个扇区
        r[0x14..0x16].copy_from_slice(&0x38u16.to_le_bytes());
        r[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
        r[0x20..0x28].copy_from_slice(&(base as u64 | (1u64 << 48)).to_le_bytes());
        let mut o = 0x38;
        for a in attrs {
            r[o..o + a.len()].copy_from_slice(a);
            o += a.len();
        }
        r[o..o + 4].copy_from_slice(&ATTR_END.to_le_bytes());
        o += 8;
        r[0x18..0x1C].copy_from_slice(&(o as u32).to_le_bytes());
        r[0x1C..0x20].copy_from_slice(&(SIZE as u32).to_le_bytes());
        // 更新序列：序列号 0x0707，原值存进数组，扇区末尾换成序列号
        r[0x30..0x32].copy_from_slice(&[7, 7]);
        for i in 1..3 {
            let end = i * SECTOR;
            let (x, y) = (r[end - 2], r[end - 1]);
            r[0x30 + i * 2] = x;
            r[0x31 + i * 2] = y;
            r[end - 2] = 7;
            r[end - 1] = 7;
        }
        r
    }

    fn attr(ty: u32, name_len: u8, body: Vec<u8>) -> Vec<u8> {
        // 常驻属性：头 0x18 字节 + 内容，按 8 对齐
        let mut a = vec![0u8; 0x18];
        a[0..4].copy_from_slice(&ty.to_le_bytes());
        a[9] = name_len;
        a[0x10..0x14].copy_from_slice(&(body.len() as u32).to_le_bytes());
        a[0x14..0x16].copy_from_slice(&0x18u16.to_le_bytes());
        a.extend(body);
        while a.len() % 8 != 0 {
            a.push(0);
        }
        let l = a.len() as u32;
        a[4..8].copy_from_slice(&l.to_le_bytes());
        a
    }

    fn std_info(mtime_ms: i64, attrs: u32) -> Vec<u8> {
        let mut b = vec![0u8; 0x48];
        let ft = ((mtime_ms + 11_644_473_600_000) as u64) * 10_000;
        b[8..16].copy_from_slice(&ft.to_le_bytes());
        b[0x20..0x24].copy_from_slice(&attrs.to_le_bytes());
        attr(ATTR_STANDARD_INFORMATION, 0, b)
    }

    fn file_name(parent: u32, ns: u8, name: &str) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut b = vec![0u8; 0x42];
        b[0..8].copy_from_slice(&(parent as u64 | (1u64 << 48)).to_le_bytes());
        b[0x40] = units.len() as u8;
        b[0x41] = ns;
        for u in units {
            b.extend(u.to_le_bytes());
        }
        attr(ATTR_FILE_NAME, 0, b)
    }

    fn data_resident(len: usize) -> Vec<u8> {
        attr(ATTR_DATA, 0, vec![0u8; len])
    }

    /// 非常驻 $DATA：只写头，数据段列表为一段 (lcn 100, len 簇)
    fn data_nonresident(lowest: u64, size: u64) -> Vec<u8> {
        let mut a = vec![0u8; 0x48];
        a[0..4].copy_from_slice(&ATTR_DATA.to_le_bytes());
        a[8] = 1;
        a[0x10..0x18].copy_from_slice(&lowest.to_le_bytes());
        a[0x20..0x22].copy_from_slice(&0x40u16.to_le_bytes());
        a[0x30..0x38].copy_from_slice(&size.to_le_bytes());
        a[0x40..0x44].copy_from_slice(&[0x11, 4, 100, 0]);
        let l = a.len() as u32;
        a[4..8].copy_from_slice(&l.to_le_bytes());
        a
    }

    fn reparse(tag: u32) -> Vec<u8> {
        let mut b = tag.to_le_bytes().to_vec();
        b.extend([0u8; 4]);
        attr(ATTR_REPARSE_POINT, 0, b)
    }

    fn attr_list() -> Vec<u8> {
        attr(ATTR_ATTRIBUTE_LIST, 0, vec![0u8; 0x20])
    }

    fn parsed(mut r: Vec<u8>) -> Rec {
        assert!(apply_fixup(&mut r, SECTOR));
        parse_record(&r, true).unwrap()
    }

    #[test]
    fn fixup_restores_and_detects_corruption() {
        let mut r = record(1, 0, &[file_name(5, 1, "a.txt")]);
        let saved = r.clone();
        assert!(apply_fixup(&mut r, SECTOR));
        assert_ne!(r[510..512], [7, 7]);
        let mut bad = saved;
        bad[1022] = 9; // 第二个扇区的结尾被改了
        assert!(!apply_fixup(&mut bad, SECTOR));
    }

    #[test]
    fn runs_decode() {
        // 0x21: 长度 1 字节、偏移 2 字节；第二段偏移为负（往回跳）；第三段稀疏
        let b = [0x21, 0x10, 0x00, 0x01, 0x21, 0x08, 0x00, 0xFF, 0x01, 0x05, 0x00];
        let r = decode_runs(&b).unwrap();
        assert_eq!(r, vec![
            Run { lcn: Some(256), len: 16 },
            Run { lcn: Some(0), len: 8 },
            Run { lcn: None, len: 5 },
        ]);
        assert!(decode_runs(&[0x21, 0x10]).is_none(), "截断的数据段要报错");
    }

    #[test]
    fn parses_attributes() {
        let r = parsed(record(1, 0, &[std_info(1_700_000_000_000, 0x20), file_name(42, 1, "Report.PDF"), data_resident(300)]));
        assert!(r.in_use && !r.is_dir);
        assert_eq!(r.mtime, Some(1_700_000_000_000));
        assert_eq!(r.names, vec![(42, 1, "Report.PDF".to_string())]);
        assert_eq!(r.size, Some(300));
        let big = parsed(record(1, 0, &[file_name(42, 3, "big.iso"), data_nonresident(0, 5_000_000_000)]));
        assert_eq!(big.size, Some(5_000_000_000));
        assert_eq!(big.runs, Some((0, vec![Run { lcn: Some(100), len: 4 }])));
        // 后面的段（起始 VCN 不为 0）不带长度
        let tail = parsed(record(1, 9, &[data_nonresident(4, 0)]));
        assert_eq!(tail.size, None);
        assert_eq!(tail.base, 9);
        // 命名流（如 Zone.Identifier）不算主数据流
        let named = parsed(record(1, 0, &[file_name(5, 1, "x"), attr(ATTR_DATA, 3, vec![0u8; 10])]));
        assert_eq!(named.size, None);
        assert!(parse_record(b"BAAD", false).is_none());
    }

    fn tree(records: Vec<(u32, Vec<u8>)>) -> (Vec<crate::diskscan::DirNode>, Vec<BigFile>, HashMap<String, ExtStat>, u64) {
        let p = Progress::default();
        let mut b = Builder::new();
        for (no, r) in records {
            b.add(no, parsed(r), &p);
        }
        b.finish(Path::new(r"C:\"), &p)
    }

    #[test]
    fn builds_tree_like_read_dir() {
        const DIR: u16 = 3;
        let (dirs, top, ext, files) = tree(vec![
            (5, record(DIR, 0, &[file_name(5, 3, ".")])),
            // 元文件和它下面的东西不算
            (11, record(DIR, 0, &[file_name(5, 3, "$Extend")])),
            (12, record(1, 0, &[file_name(11, 3, "$UsnJrnl"), data_nonresident(0, 9_000_000_000)])),
            (16, record(DIR, 0, &[file_name(5, 1, "Program Files"), file_name(5, 2, "PROGRA~1")])),
            (17, record(DIR, 0, &[file_name(16, 1, "App")])),
            (18, record(1, 0, &[std_info(1000, 0), file_name(17, 1, "app.exe"), file_name(17, 2, "APP~1.EXE"), data_nonresident(0, 700)])),
            // 硬链接：两个文件夹里各算一次
            (19, record(1, 0, &[std_info(2000, 0), file_name(17, 1, "lib.dll"), file_name(16, 1, "lib.dll"), data_resident(100)])),
            // 目录联接：不跟随
            (20, record(DIR, 0, &[std_info(0, FILE_ATTRIBUTE_REPARSE_POINT), file_name(5, 1, "Link"), reparse(0xA000_0003)])),
            // OneDrive 占位文件之类（不是名称代理）照常计
            (21, record(1, 0, &[std_info(0, FILE_ATTRIBUTE_REPARSE_POINT), file_name(5, 1, "cloud.docx"), reparse(0x9000_001A), data_resident(50)])),
            // 没在用的记录
            (22, record(0, 0, &[file_name(5, 1, "deleted.txt"), data_nonresident(0, 999)])),
            // 父记录不存在的孤立文件
            (23, record(1, 0, &[file_name(4000, 1, "orphan.bin"), data_nonresident(0, 888)])),
        ]);
        let root = &dirs[0];
        assert_eq!(root.name, "C:");
        assert_eq!(files, 4, "app.exe、lib.dll ×2、cloud.docx");
        assert_eq!(root.size, 700 + 100 + 100 + 50);
        assert_eq!(root.own_size, 50);
        let names: Vec<&str> = root.children.iter().map(|&c| dirs[c as usize].name.as_str()).collect();
        assert_eq!(names, vec!["Program Files"], "没有 $Extend，也没有目录联接");
        let pf = &dirs[root.children[0] as usize];
        assert_eq!((pf.size, pf.files, pf.own_size), (900, 3, 100));
        let app = &dirs[pf.children[0] as usize];
        assert_eq!((app.name.as_str(), app.size, app.modified), ("App", 800, 2000));
        assert_eq!(top[0].path, r"C:\Program Files\App\app.exe");
        assert!(top.iter().all(|f| !f.path.contains("$UsnJrnl") && !f.path.contains("orphan")));
        assert_eq!(ext[".dll"].files, 2);
        assert_eq!(ext[".exe"].bytes, 700);
        assert!(!ext.contains_key(".bin"));
        for (i, d) in dirs.iter().enumerate().skip(1) {
            assert!((d.parent as usize) < i, "父在子前");
        }
    }

    #[test]
    fn merges_extension_records() {
        const DIR: u16 = 3;
        // 大文件：基本记录有属性列表，名字在基本记录里，主数据流在扩展记录里；扩展记录可能先于基本记录读到
        let (dirs, _, _, files) = tree(vec![
            (5, record(DIR, 0, &[file_name(5, 3, ".")])),
            (30, record(1, 31, &[data_nonresident(0, 123_456)])),
            (31, record(1, 0, &[std_info(5, 0), attr_list(), file_name(5, 1, "frag.vhdx")])),
            (32, record(1, 31, &[data_nonresident(64, 0)])),
        ]);
        assert_eq!(files, 1);
        assert_eq!(dirs[0].size, 123_456);
    }
}
