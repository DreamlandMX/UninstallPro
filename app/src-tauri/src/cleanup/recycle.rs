//! 文件和文件夹移到回收站。
//!
//! 用资源管理器同一套文件操作接口（IFileOperation）。删除每一项之前，系统会告诉我们这一项能不能进回收站；
//! 不能（回收站放不下、所在盘没有回收站）就中止这一项 —— 绝不会因此变成永久删除。

use crate::i18n::tr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::*;
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, implement};

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// 已进回收站；带上它在回收站里的实际路径（$R…），还原时用
    Recycled(Option<String>),
    /// 不能进回收站，已跳过
    NotRecyclable,
    /// 失败（通常是被占用）；文件还在
    Failed(String),
}

#[derive(Default)]
struct Seen {
    not_recyclable: bool,
    hr: Option<HRESULT>,
    new_path: Option<String>,
}

#[implement(IFileOperationProgressSink)]
struct Sink(Arc<Mutex<Seen>>);

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, flags: u32, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        if flags & (TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32) == 0 {
            self.0.lock().unwrap().not_recyclable = true;
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<'_, IShellItem>, hr: HRESULT, created: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        let mut s = self.0.lock().unwrap();
        // 只记第一个（顶层）结果
        if s.hr.is_none() {
            s.hr = Some(hr);
            if let Some(item) = created.as_ref() {
                s.new_path = unsafe { display_path(item) };
            }
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<'_, IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

unsafe fn display_path(item: &IShellItem) -> Option<String> {
    unsafe {
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// 逐项移到回收站。在单独的线程里跑（文件操作接口要求单线程套间）。
pub fn recycle(paths: Vec<PathBuf>) -> Vec<Outcome> {
    let n = paths.len();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let out: Vec<Outcome> = paths.iter().map(|p| one(p)).collect();
        CoUninitialize();
        out
    })
    .join()
    .unwrap_or_else(|_| vec![Outcome::Failed(tr("内部错误", "Internal error").into()); n])
}

unsafe fn one(p: &Path) -> Outcome {
    if std::fs::symlink_metadata(p).is_err() {
        return Outcome::Failed(tr("已经不存在", "No longer exists").into());
    }
    let seen = Arc::new(Mutex::new(Seen::default()));
    let r: windows::core::Result<()> = unsafe {
        (|| {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None)?;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FOF_NO_UI | FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
            let sink: IFileOperationProgressSink = Sink(seen.clone()).into();
            op.DeleteItem(&item, &sink)?;
            op.PerformOperations()
        })()
    };
    let s = seen.lock().unwrap();
    if s.not_recyclable {
        return Outcome::NotRecyclable;
    }
    let still_there = std::fs::symlink_metadata(p).is_ok();
    match (r, s.hr) {
        (Ok(()), Some(hr)) if hr.is_ok() && !still_there => Outcome::Recycled(s.new_path.clone()),
        (Ok(()), None) if !still_there => Outcome::Recycled(None),
        (_, Some(hr)) if hr.is_err() => Outcome::Failed(describe(hr)),
        (Err(e), _) => Outcome::Failed(describe(e.code())),
        _ => Outcome::Failed(tr("文件被占用，没有删掉", "File is in use; not deleted").into()),
    }
}

fn describe(hr: HRESULT) -> String {
    match hr.0 as u32 {
        0x8007_0020 | 0x8027_0022 => tr("文件被其他程序占用", "File is in use by another program").into(),
        0x8007_0005 => tr("没有权限", "Access denied").into(),
        _ => format!("{} (0x{:08X})", hr.message().trim(), hr.0 as u32),
    }
}

/// 从回收站放回原处：把 $R… 改名回原路径，再删掉对应的 $I…（回收站的记录文件）
pub fn restore(recycled: &Path, original: &Path) -> Result<(), String> {
    if !recycled.exists() {
        return Err(tr("回收站里已经没有了（可能被清空）", "No longer in the Recycle Bin (it may have been emptied)").into());
    }
    if original.exists() {
        return Err(tr("原位置已经有同名文件", "A file with the same name already exists at the original location").into());
    }
    if let Some(parent) = original.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::rename(recycled, original).map_err(|e| e.to_string())?;
    if let Some(name) = recycled.file_name().and_then(|n| n.to_str()) {
        if let Some(rest) = name.strip_prefix("$R") {
            let info = recycled.with_file_name(format!("$I{rest}"));
            let _ = std::fs::remove_file(info);
        }
    }
    Ok(())
}

/// 重启后删除（用户明确选择；不进回收站，不能还原）。文件夹要先登记里面的文件，再从深到浅登记文件夹。
pub fn delete_on_reboot(p: &Path) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    if p.is_dir() {
        for e in jwalk::WalkDir::new(p).skip_hidden(false).follow_links(false).into_iter().flatten() {
            if e.file_type().is_dir() {
                dirs.push((e.depth(), e.path()));
            } else {
                files.push(e.path());
            }
        }
        dirs.sort_by(|a, b| b.0.cmp(&a.0));
    } else {
        files.push(p.to_path_buf());
    }
    for f in files.iter().chain(dirs.iter().map(|d| &d.1)) {
        unsafe { MoveFileExW(&HSTRING::from(f.as_os_str()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT) }
            .map_err(|e| format!("{}: {}", f.display(), e.message()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用自己建的临时文件和文件夹：进回收站 → 原处消失 → 从回收站放回
    #[test]
    fn recycle_and_restore_temp_files() {
        let root = std::env::temp_dir().join(format!("uninstallpro-recycle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dir/sub")).unwrap();
        std::fs::write(root.join("one.txt"), b"hello").unwrap();
        std::fs::write(root.join("dir/sub/two.txt"), b"world").unwrap();

        let file = root.join("one.txt");
        let dir = root.join("dir");
        let out = recycle(vec![file.clone(), dir.clone(), root.join("missing")]);
        assert!(!file.exists() && !dir.exists(), "{out:?}");
        assert!(matches!(out[2], Outcome::Failed(_)));

        for (o, orig) in out.iter().zip([&file, &dir]) {
            let Outcome::Recycled(Some(r)) = o else { panic!("no recycle path: {o:?}") };
            assert!(r.to_ascii_lowercase().contains("$recycle.bin"), "{r}");
            restore(Path::new(r), orig).unwrap();
        }
        assert_eq!(std::fs::read(&file).unwrap(), b"hello");
        assert_eq!(std::fs::read(dir.join("sub/two.txt")).unwrap(), b"world");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn locked_file_is_reported_not_deleted() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("uninstallpro-locked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let f = root.join("locked.txt");
        std::fs::write(&f, b"x").unwrap();
        // 不共享删除权限地打开 → 别人删不掉
        let h = std::fs::OpenOptions::new().read(true).share_mode(1).open(&f).unwrap();
        let out = recycle(vec![f.clone()]);
        assert!(matches!(out[0], Outcome::Failed(_)), "{out:?}");
        assert!(f.exists());
        drop(h);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
