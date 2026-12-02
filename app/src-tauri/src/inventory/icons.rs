//! 把程序图标转成 PNG data URL，交给界面直接放进 <img>。

use super::model::IconSource;
use base64::Engine;
use std::path::Path;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HBITMAP, ReleaseDC,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW};

/// 列表里显示 16px，按 2 倍屏取 32px
pub const SIZE: i32 = 32;

/// 商店 Logo 文件过大时不内联（避免把几 MB 的图发给界面）
const MAX_IMAGE_BYTES: u64 = 1024 * 1024;

pub fn load(src: &IconSource) -> Option<String> {
    match src {
        IconSource::Image(p) => image_data_url(p),
        IconSource::Resource { path, index } => resource_data_url(path, *index),
    }
}

fn image_data_url(p: &Path) -> Option<String> {
    let meta = std::fs::metadata(p).ok()?;
    if meta.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let ext = p.extension()?.to_string_lossy().to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    };
    let bytes = std::fs::read(p).ok()?;
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn resource_data_url(path: &Path, index: i32) -> Option<String> {
    let rgba = extract_rgba(path, index)?;
    let png = encode_png(&rgba, SIZE as u32, SIZE as u32)?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

fn extract_rgba(path: &Path, index: i32) -> Option<Vec<u8>> {
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    if wide.len() >= 260 {
        return None;
    }
    let mut buf = [0u16; 260];
    buf[..wide.len()].copy_from_slice(&wide);

    let mut icons = [HICON::default(); 1];
    let mut ids = [0u32; 1];
    let n = unsafe { PrivateExtractIconsW(&buf, index, SIZE, SIZE, Some(&mut icons), Some(ids.as_mut_ptr()), 0) };
    // 0 = 没有图标，0xFFFFFFFF = 文件不存在或打不开
    if n == 0 || n == u32::MAX || icons[0].is_invalid() {
        return None;
    }
    let hicon = icons[0];
    let result = hicon_to_rgba(hicon);
    unsafe {
        let _ = DestroyIcon(hicon);
    }
    result
}

fn hicon_to_rgba(hicon: HICON) -> Option<Vec<u8>> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(hicon, &mut info) }.ok()?;
    let color = read_bitmap(info.hbmColor);
    let mask = read_bitmap(info.hbmMask);
    unsafe {
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
    }
    let mut bgra = color?;
    // 老式图标没有 alpha 通道：全部 alpha 为 0 时用掩码推算透明度
    if bgra.chunks_exact(4).all(|p| p[3] == 0) {
        let mask = mask?;
        for (px, m) in bgra.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
            // 掩码为黑色（0）的像素可见
            px[3] = if m[0] == 0 { 255 } else { 0 };
        }
    }
    // BGRA → RGBA
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Some(bgra)
}

/// 用 32 位、自顶向下的格式读出位图（固定 SIZE×SIZE）
fn read_bitmap(hbm: HBITMAP) -> Option<Vec<u8>> {
    if hbm.is_invalid() {
        return None;
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (SIZE * SIZE * 4) as usize];
    unsafe {
        let dc = GetDC(None);
        let lines = GetDIBits(dc, hbm, 0, SIZE as u32, Some(buf.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }
    }
    Some(buf)
}

fn encode_png(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip_header() {
        let px = vec![255u8; 4 * 4 * 4];
        let png = encode_png(&px, 4, 4).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn extracts_system_icon() {
        // explorer.exe 在所有 Windows 上都有图标
        let windir = std::env::var("SystemRoot").unwrap();
        let src = IconSource::Resource { path: Path::new(&windir).join("explorer.exe"), index: 0 };
        let url = load(&src).expect("explorer icon");
        assert!(url.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn missing_file_is_none() {
        let src = IconSource::Resource { path: r"C:\does\not\exist.exe".into(), index: 0 };
        assert!(load(&src).is_none());
    }
}
