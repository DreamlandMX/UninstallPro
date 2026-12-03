//! 以当前登录用户的普通权限启动程序 / 打开网址。
//!
//! UninstallPro 以管理员身份运行，直接 ShellExecute 会让浏览器也以管理员身份运行（不安全，浏览器也会提示）。
//! 这里借桌面 Explorer 的 Shell.Application 去执行（微软文档里的做法：
//! IShellWindows → 桌面窗口 → IShellBrowser → 当前视图 → IShellFolderViewDual → IShellDispatch2::ShellExecute），
//! 新进程由 Explorer 启动，继承的是 Explorer 的普通权限。拿不到 Explorer 时报错，不退回到管理员身份启动。

use crate::i18n::tr;

#[cfg(windows)]
pub fn open_as_user(file: &str, args: &str) -> Result<(), String> {
    use windows::Win32::System::Com::{
        CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider,
    };
    use windows::Win32::UI::Shell::{
        IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellView, IShellWindows, SID_STopLevelBrowser, SVGIO_BACKGROUND,
        SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
    };
    use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I4, VariantClear};
    use windows::core::{BSTR, Interface};

    fn v_str(s: &str) -> VARIANT {
        let mut v = VARIANT::default();
        unsafe {
            (*v.Anonymous.Anonymous).vt = VT_BSTR;
            (*v.Anonymous.Anonymous).Anonymous.bstrVal = std::mem::ManuallyDrop::new(BSTR::from(s));
        }
        v
    }
    fn v_i32(n: i32) -> VARIANT {
        let mut v = VARIANT::default();
        unsafe {
            (*v.Anonymous.Anonymous).vt = VT_I4;
            (*v.Anonymous.Anonymous).Anonymous.lVal = n;
        }
        v
    }

    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = (|| -> windows::core::Result<()> {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let empty = VARIANT::default();
            let mut hwnd = 0i32;
            let disp: IDispatch = windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
            let sp: IServiceProvider = disp.cast()?;
            let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser)?;
            let view: IShellView = browser.QueryActiveShellView()?;
            let bg: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
            let folder: IShellFolderViewDual = bg.cast()?;
            let app: IShellDispatch2 = folder.Application()?.cast()?;
            let mut vs = [v_str(args), v_str(""), v_str("open"), v_i32(1)];
            let r = app.ShellExecute(&BSTR::from(file), &vs[0], &vs[1], &vs[2], &vs[3]);
            for v in &mut vs {
                let _ = VariantClear(v);
            }
            r
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        r.map_err(|e| tf!("无法以普通权限启动：{}", "Can't start without admin rights: {}", e.message()))
    }
}

#[cfg(not(windows))]
pub fn open_as_user(_file: &str, _args: &str) -> Result<(), String> {
    Err(tr("只支持 Windows", "Windows only").into())
}

/// 用默认浏览器打开网址（普通权限）。只接受 https 网址。
pub fn open_url_as_user(url: &str) -> Result<(), String> {
    let ok = url.starts_with("https://") && url.len() <= 2048 && !url.chars().any(|c| c.is_whitespace() || c == '"' || c.is_control());
    if !ok {
        return Err(tr("只能打开 https 网址", "Only https URLs can be opened").into());
    }
    open_as_user(url, "")
}
